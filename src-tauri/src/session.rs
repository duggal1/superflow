use crate::{
    capture,
    inference::Engine,
    models, normalization,
    storage::{Entry, R, Store, err},
};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};
#[derive(Clone, Serialize)]
pub struct Snapshot {
    pub seq: u64,
    pub phase: String,
    pub engine: String,
    pub error: String,
    pub id: Option<String>,
    pub partial: String,
    pub final_text: String,
    pub level: f32,
    pub speech: bool,
    pub insertion: String,
    pub bytes: u64,
    pub total: u64,
    pub model: String,
    pub milestone: Option<u64>,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            seq: 0,
            phase: "idle".into(),
            engine: "missing".into(),
            error: String::new(),
            id: None,
            partial: String::new(),
            final_text: String::new(),
            level: 0.,
            speech: false,
            insertion: String::new(),
            bytes: 0,
            total: 0,
            model: String::new(),
            milestone: None,
        }
    }
}
struct Active {
    stop: Arc<AtomicBool>,
}
struct Inner {
    snapshot: Snapshot,
    active: Option<Active>,
}
#[derive(Clone, Copy)]
pub enum Purpose {
    Practice,
    Local,
    External(i32),
    Recovery,
}
enum Job {
    Prepare {
        install: bool,
    },
    Record {
        id: String,
        dir: PathBuf,
        done: Arc<AtomicBool>,
        capture_result: Option<mpsc::Receiver<R<u64>>>,
        publication: Option<crate::audio_publication::Reader>,
        purpose: Purpose,
    },
}
pub struct Runtime {
    inner: Mutex<Inner>,
    pub store: Store,
    root: PathBuf,
    tx: SyncSender<Job>,
    app: AppHandle,
    tap: Arc<capture::Shared>,
}
impl Runtime {
    pub fn new(root: PathBuf, app: AppHandle) -> R<Arc<Self>> {
        let store = Store::open(&root)?;
        let (tx, rx) = mpsc::sync_channel(2);
        let this = Arc::new(Self {
            inner: Mutex::new(Inner {
                snapshot: Snapshot::default(),
                active: None,
            }),
            store,
            root,
            tx,
            app,
            tap: capture::Shared::new(),
        });
        let worker = this.clone();
        thread::Builder::new()
            .name("superflow-inference".into())
            .spawn(move || worker.work(rx))
            .map_err(err)?;
        this.prepare(false)?;
        Ok(this)
    }
    pub fn shortcut_verified(&self) {
        if let Err(e) = self.app.emit("shortcut-verified", true) {
            eprintln!("Shortcut verification event: {e}")
        }
    }
    pub fn report_error(&self, message: String) {
        self.update(|i| {
            i.snapshot.error = message;
            // A rejected global shortcut is an actionable failure even without a session.
            // Never replace the phase or identity of an active recording.
            if i.active.is_none() {
                i.snapshot.phase = "failed".into();
                i.snapshot.id = None;
                i.snapshot.partial.clear();
                i.snapshot.final_text.clear();
                i.snapshot.insertion.clear();
                i.snapshot.milestone = None;
                i.snapshot.level = 0.;
                i.snapshot.speech = false;
            }
        })
    }
    pub fn snapshot(&self) -> R<Snapshot> {
        Ok(self.inner.lock().map_err(err)?.snapshot.clone())
    }
    fn publish(&self, i: &mut Inner) {
        i.snapshot.seq = i.snapshot.seq.saturating_add(1);
        let v = i.snapshot.clone();
        let phase = match v.phase.as_str() {
            "starting" => 5,
            "recording" => 1,
            "processing" | "normalizing" | "inserting" => 2,
            "complete" => {
                if v.insertion == "no_speech" {
                    6
                } else if ["blocked", "failed_before_delivery", "posted_unverified"]
                    .contains(&v.insertion.as_str())
                {
                    4
                } else if v.milestone.is_some() {
                    7
                } else {
                    3
                }
            }
            "failed" => 4,
            _ => 0,
        };
        let level = if phase == 7 {
            v.milestone.unwrap_or(0) as f32
        } else {
            v.level
        };
        crate::native::notch(&self.app, v.seq, phase, level);
        if let Err(e) = self.app.emit("runtime", v) {
            eprintln!("Runtime event delivery: {e}")
        }
    }
    fn update(&self, f: impl FnOnce(&mut Inner)) {
        if let Ok(mut i) = self.inner.lock() {
            f(&mut i);
            self.publish(&mut i)
        }
    }
    fn update_session(&self, id: &str, f: impl FnOnce(&mut Inner)) {
        if let Ok(mut i) = self.inner.lock() {
            if i.snapshot.id.as_deref() == Some(id) && i.active.is_some() {
                f(&mut i);
                self.publish(&mut i)
            }
        }
    }
    pub fn prepare(&self, install: bool) -> R<()> {
        let mut i = self.inner.lock().map_err(err)?;
        if i.snapshot.engine == "ready" || i.snapshot.engine == "preparing" {
            return Ok(());
        }
        if i.active.is_some() {
            return Err("Stop the current recording first".into());
        }
        i.snapshot.engine = "preparing".into();
        i.snapshot.error.clear();
        i.snapshot.bytes = 0;
        i.snapshot.total = 0;
        if self.tx.try_send(Job::Prepare { install }).is_err() {
            i.snapshot.engine = "failed".into();
            return Err("Inference worker unavailable".into());
        }
        self.publish(&mut i);
        Ok(())
    }
    /// Start the continuous pre-roll tap if needed. Unforced calls only
    /// run after onboarding completes, so the microphone is not held
    /// open during setup; an explicit dictation always forces it.
    pub fn ensure_tap(&self, force: bool) -> R<()> {
        if !force && self.store.setting("onboarding").ok().flatten().as_deref() != Some("true") {
            return Ok(());
        }
        self.tap.ensure_thread()
    }
    pub fn start(self: &Arc<Self>, purpose: Purpose) -> R<()> {
        self.start_with_trigger_latency(purpose, 0.0)
    }
    pub fn start_with_trigger_latency(
        self: &Arc<Self>,
        purpose: Purpose,
        lateness_ms: f64,
    ) -> R<()> {
        let mut i = self.inner.lock().map_err(err)?;
        // A re-trigger while the previous session is only in its post-roll
        // hang (tap phase 2) is accepted: the tap force-finishes that
        // session (its spool is final-synced before the new session adopts
        // the stream) and the new session backtracks into audio the hang
        // dual-wrote to the pre-roll ring. Still recording (phase 1) or a
        // live lower phase means a genuine conflict.
        if i.active.is_some() && self.tap.phase() != 2 {
            return Err("A dictation is already active".into());
        }
        if i.snapshot.engine != "ready" {
            return Err(if i.snapshot.engine == "preparing" {
                "Local models are preparing; wait until ready"
            } else {
                "Install the local models first"
            }
            .into());
        }
        if crate::state(0) != "granted" {
            return Err("Grant microphone access first".into());
        }
        if matches!(purpose, Purpose::External(_))
            && (crate::state(1) != "granted" || crate::state(2) != "granted")
        {
            return Err("Grant accessibility and input monitoring first".into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let dir = self.root.join("sessions").join(&id);
        std::fs::create_dir_all(&dir).map_err(err)?;
        self.store.begin(&id)?;
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let (result_tx, result_rx) = mpsc::sync_channel(1);
        let (published, reader) = crate::audio_publication::channel();
        i.active = Some(Active { stop: stop.clone() });
        i.snapshot.id = Some(id.clone());
        i.snapshot.phase = "starting".into();
        i.snapshot.partial.clear();
        i.snapshot.final_text.clear();
        i.snapshot.error.clear();
        i.snapshot.insertion.clear();
        i.snapshot.level = 0.;
        i.snapshot.speech = false;
        i.snapshot.milestone = None;
        let capture_started = Instant::now();
        let worker_s = self.clone();
        let worker_l = self.clone();
        let capture_id = id.clone();
        let start_id = id.clone();
        let mut last = Instant::now() - Duration::from_millis(33);
        // The pre-roll tap owns the stream: it attaches backtrack audio
        // captured before this trigger, then journals live audio and the
        // post-roll hang, and reports through result_tx when finished.
        let begin_result = (|| {
            self.ensure_tap(true)?;
            self.tap.begin(&dir,published,stop.clone(),done.clone(),result_tx,matches!(purpose,Purpose::External(_)),lateness_ms,
    move||{eprintln!("{}",serde_json::json!({"event":"capture_first_sample","session_id":start_id,"elapsed_ms":capture_started.elapsed().as_secs_f64()*1000.}));worker_s.update_session(&start_id,|i|{if i.snapshot.phase=="starting"{i.snapshot.phase="recording".into()}})},
    move |level:f32,_:u64|{if last.elapsed()>=Duration::from_millis(30){last=Instant::now();worker_l.update_session(&capture_id,|i|{if i.snapshot.phase=="recording"{i.snapshot.level=level}})}})
        })();
        if let Err(e) = begin_result {
            i.active = None;
            i.snapshot.phase = "failed".into();
            i.snapshot.error = e.clone();
            self.store.fail(&id, &e)?;
            self.publish(&mut i);
            return Err(e);
        }
        if self
            .tx
            .try_send(Job::Record {
                id: id.clone(),
                dir,
                done,
                capture_result: Some(result_rx),
                publication: Some(reader),
                purpose,
            })
            .is_err()
        {
            if let Some(a) = i.active.as_ref() {
                a.stop.store(true, Ordering::Release)
            }
            i.snapshot.phase = "failed".into();
            self.store.fail(&id, "Inference worker unavailable")?;
            // The tap observes the stop flag, drains and finishes the journal
            // on its own thread; there is no per-session thread left to join.
            drop(i);
            self.update(|i| i.active = None);
            return Err("Inference worker unavailable".into());
        }
        self.publish(&mut i);
        Ok(())
    }
    pub fn stop(&self) -> R<()> {
        let mut i = self.inner.lock().map_err(err)?;
        if !["starting", "recording"].contains(&i.snapshot.phase.as_str()) {
            return Err("No active recording".into());
        }
        let a = i.active.as_ref().ok_or("No active recording")?;
        a.stop.store(true, Ordering::Release);
        i.snapshot.phase = "processing".into();
        i.snapshot.level = 0.;
        self.publish(&mut i);
        Ok(())
    }
    fn stop_capture(&self, id: &str) {
        self.update_session(id, |i| {
            if let Some(a) = i.active.as_ref() {
                a.stop.store(true, Ordering::Release)
            }
        })
    }
    fn work(&self, rx: mpsc::Receiver<Job>) {
        let mut engine: Option<Engine> = None;
        let root = self.root.join("models");
        // The old database lives outside the new application support directory.
        #[cfg(target_os = "macos")]
        if let Some(home) = std::env::var_os("HOME") {
            let legacy = std::path::PathBuf::from(home)
                .join("Library/Application Support/Superflow/Superflow.sqlite");
            if legacy.is_file()
                && self
                    .store
                    .setting("legacy_import")
                    .is_ok_and(|v| v.as_deref() != Some("complete"))
            {
                if let Err(e) = self.store.import_legacy(&legacy) {
                    let _ = self.store.set("legacy_import", "failed");
                    eprintln!("Legacy import failed: {e}")
                }
            }
        }
        while let Ok(job) = rx.recv() {
            match job {
                Job::Prepare { install } => {
                    let mut last = Instant::now() - Duration::from_millis(120);
                    let result = (|| {
                        if install {
                            models::install(&root, |bytes, total, label| {
                                if bytes == total || last.elapsed() >= Duration::from_millis(100) {
                                    last = Instant::now();
                                    self.update(|i| {
                                        i.snapshot.bytes = bytes;
                                        i.snapshot.total = total;
                                        i.snapshot.model = label.into()
                                    })
                                }
                            })?
                        } else if !models::installed(&root) {
                            return Ok(None);
                        }
                        let engine = Engine::load(&root)?;
                        normalization::basic("warm up", &[])?;
                        Ok(Some(engine))
                    })();
                    match result {
                        Ok(e) => {
                            engine = e;
                            if engine.is_some() {
                                let _ = self.ensure_tap(false);
                            }
                            self.update(|i| {
                                i.snapshot.engine =
                                    if engine.is_some() { "ready" } else { "missing" }.into();
                                i.snapshot.error.clear()
                            })
                        }
                        Err(e) => self.update(|i| {
                            i.snapshot.engine = "failed".into();
                            i.snapshot.error = e
                        }),
                    }
                }
                Job::Record {
                    id,
                    dir,
                    done,
                    capture_result,
                    publication,
                    purpose,
                } => {
                    let mut capture_result = capture_result;
                    let result = (|| -> R<String> {
                        let e = engine.as_ref().ok_or("Models did not initialize")?;
                        let raw_from_history = if matches!(purpose, Purpose::Recovery) {
                            let row = self.store.get_entry(&id)?;
                            if row.raw_text.is_empty() {
                                crate::audio_spool::reconstruct(&dir)?;
                                None
                            } else {
                                Some((row.raw_text, row.samples.max(0) as u64))
                            }
                        } else {
                            None
                        };
                        let recognize_started = Instant::now();
                        let mut first_partial = true;
                        let recognition=match raw_from_history{Some(value)=>Ok(value),None=>e.recognize(&dir,&done,publication.as_ref(),|partial,speech|{if first_partial&&!partial.trim().is_empty(){first_partial=false;eprintln!("{}",serde_json::json!({"event":"asr_first_partial","session_id":id,"elapsed_ms":recognize_started.elapsed().as_secs_f64()*1000.}));}self.update_session(&id,|i|{i.snapshot.partial=partial;i.snapshot.speech=speech})})};
                        if recognition.is_err() {
                            self.stop_capture(&id)
                        }
                        let capture_status = if let Some(receiver) = capture_result.take() {
                            receiver.recv().map_err(err)?
                        } else {
                            Ok(0)
                        };
                        let (raw, samples) = match recognition {
                            Ok(value) => value,
                            Err(e) => {
                                capture_status?;
                                return Err(e);
                            }
                        };
                        self.store.raw(&id, &raw, samples)?;
                        capture_status?;
                        self.update_session(&id, |i| {
                            i.snapshot.phase = "normalizing".into();
                            i.snapshot.partial = raw.clone()
                        });
                        // Give S1-mini raw ASR as trained. Apply app terminology after semantic cleanup.
                        let cleanup_start = Instant::now();
                        let clean = if raw.trim().is_empty() {
                            String::new()
                        } else {
                            e.cleanup(&raw)?
                        };
                        eprintln!(
                            "{}",
                            serde_json::json!({"event":"s1_cleanup","session_id":id,"elapsed_ms":cleanup_start.elapsed().as_secs_f64()*1000.})
                        );
                        if clean.trim().is_empty() {
                            if !raw.trim().is_empty() && !normalization::filler_only(&raw) {
                                return Err("S1-mini returned empty text for substantive speech; original retained".into());
                            }
                            self.store.finish_empty(&id)?;
                            self.update_session(&id, |i| i.snapshot.insertion = "no_speech".into());
                            return Ok(String::new());
                        }
                        let final_text = normalization::format(&normalization::basic(
                            &clean,
                            &self.store.dictionary()?,
                        )?);
                        self.store.final_text(&id, &final_text)?;
                        self.update_session(&id, |i| {
                            i.snapshot.phase = "inserting".into();
                            i.snapshot.final_text = final_text.clone()
                        });
                        let outcome = match purpose {
                            Purpose::Practice => "practice".to_owned(),
                            Purpose::Local => "saved".to_owned(),
                            Purpose::Recovery => "recovered".to_owned(),
                            Purpose::External(target) => {
                                self.store.posting(&id)?;
                                crate::native::insert(&self.app, target, &final_text)?
                            }
                        };
                        let milestone = self.store.finish(&id, &outcome)?;
                        if matches!(purpose, Purpose::Practice) {
                            self.store.set("practice_passed", "true")?;
                        }
                        self.update_session(&id, |i| {
                            i.snapshot.insertion = outcome;
                            i.snapshot.milestone = milestone
                        });
                        Ok(final_text)
                    })();
                    if let Err(ref msg) = result {
                        self.stop_capture(&id);
                        if let Some(receiver) = capture_result.take() {
                            let _ = receiver.recv();
                        }
                        if let Err(e) = self.store.fail(&id, msg) {
                            eprintln!("Could not persist failed session {id}: {e}")
                        }
                    }
                    self.update_session(&id, |i| {
                        i.active = None;
                        i.snapshot.level = 0.;
                        i.snapshot.speech = false;
                        match result {
                            Ok(t) => {
                                i.snapshot.phase = "complete".into();
                                i.snapshot.final_text = t
                            }
                            Err(e) => {
                                i.snapshot.phase = "failed".into();
                                i.snapshot.error = e
                            }
                        }
                    });
                }
            }
        }
    }
    pub fn play_audio(&self, id: &str, app: &AppHandle) -> R<()> {
        if self.inner.lock().map_err(err)?.active.is_some() {
            return Err("Finish dictation before playing audio".into());
        }
        let id = uuid::Uuid::parse_str(id).map_err(err)?.to_string();
        let row = self.store.get_entry(&id)?;
        if ["recording", "processing", "inserting"].contains(&row.status.as_str()) {
            return Err("Wait until recording ends".into());
        }
        let dir = self.root.join("sessions").join(id);
        let samples = crate::audio_spool::checkpoint(&dir)?;
        let path = dir.join("playback.wav");
        crate::native::make_wave(&dir, samples, &path)?;
        crate::native::play(app, &path)
    }
    pub fn recover(self: &Arc<Self>, id: &str) -> R<()> {
        let id = uuid::Uuid::parse_str(id).map_err(err)?.to_string();
        let mut i = self.inner.lock().map_err(err)?;
        if i.active.is_some() || i.snapshot.engine != "ready" {
            return Err("Wait for the engine and current recording".into());
        }
        if !self.store.recoverable(&id)? {
            return Err("This session cannot be recovered automatically".into());
        }
        let dir = self.root.join("sessions").join(&id);
        self.store.state(&id, "processing")?;
        let stop = Arc::new(AtomicBool::new(true));
        i.active = Some(Active { stop: stop.clone() });
        i.snapshot.id = Some(id.clone());
        i.snapshot.phase = "processing".into();
        i.snapshot.error.clear();
        i.snapshot.partial.clear();
        i.snapshot.final_text.clear();
        i.snapshot.insertion.clear();
        i.snapshot.milestone = None;
        if self
            .tx
            .try_send(Job::Record {
                id: id.clone(),
                dir,
                done: stop,
                capture_result: None,
                publication: None,
                purpose: Purpose::Recovery,
            })
            .is_err()
        {
            i.active = None;
            self.store.fail(&id, "Inference worker unavailable")?;
            return Err("Inference worker unavailable".into());
        }
        self.publish(&mut i);
        Ok(())
    }
    pub fn history(&self, offset: u32, q: &str) -> R<Vec<Entry>> {
        if q.len() > 256 {
            return Err("Search is too long".into());
        }
        self.store.history(offset, q)
    }
}
