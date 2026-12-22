use crate::{
    capture,
    inference::Engine as Inference,
    models, normalization,
    storage::{Entry, R, Store, err},
};

/// Level events to the UI/notch are throttled to ~33 Hz.
const LEVEL_INTERVAL: Duration = Duration::from_millis(30);
/// Download progress events are throttled to 10 Hz.
const DOWNLOAD_INTERVAL: Duration = Duration::from_millis(100);

/// Bound on waiting for the capture tap to report a session result. The tap
/// is normally already done when recognition has finished (its result is
/// queued before `done` is set), and after a stop signal it only owes the
/// post-roll hang (<=600 ms), a ring drain and a final sync — so 30 s never
/// fires on a healthy tap. It exists so a wedged tap (sender alive, result
/// never sent) fails the session visibly instead of blocking the single
/// inference worker forever.
const CAPTURE_RESULT_TIMEOUT: Duration = Duration::from_secs(30);
/// Poll slice for capture waits, so cancellation is observed promptly
/// instead of only at the deadline.
const CAPTURE_WAIT_POLL: Duration = Duration::from_millis(25);

/// Outcome of waiting for a capture result, distinguishing a wedged
/// producer (timeout) and a user cancellation from a reported result.
#[derive(Debug, PartialEq)]
enum CaptureWait {
    Reported(R<u64>),
    TimedOut,
    Cancelled,
}

/// Wait for the tap's result with a deadline and cancellation checks between
/// poll slices. A producer that drops its sender without reporting is a
/// reported Err, never a hang.
fn wait_capture_result(
    receiver: &mpsc::Receiver<R<u64>>,
    timeout: Duration,
    mut cancelled: impl FnMut() -> bool,
) -> CaptureWait {
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match receiver.recv_timeout(remaining.min(CAPTURE_WAIT_POLL)) {
            Ok(result) => return CaptureWait::Reported(result),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return CaptureWait::Reported(Err(
                    "Capture producer stopped without reporting a result".into(),
                ));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if cancelled() {
                    return CaptureWait::Cancelled;
                }
                if Instant::now() >= deadline {
                    return CaptureWait::TimedOut;
                }
            }
        }
    }
}

/// Whether semantic cleanup ran to completion for every group. A degraded
/// verdict means at least one group kept its raw ASR text (see
/// `inference::EDIT_FALLBACK_GROUPS`); that text must never be auto-inserted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CleanupVerdict {
    Complete,
    Degraded,
}

fn verdict_from_fallbacks(fallback_delta: usize) -> CleanupVerdict {
    if fallback_delta == 0 {
        CleanupVerdict::Complete
    } else {
        CleanupVerdict::Degraded
    }
}

/// Error recorded when degraded cleanup blocks an auto-insertion. The raw
/// transcript stays in history (copyable, recoverable); no final text is
/// committed and nothing is posted.
const DEGRADED_NOT_INSERTED: &str =
    "Cleanup did not complete; unverified text was not inserted and the original is retained";

/// Auto-insertion is only the External purpose, and only on a complete
/// cleanup. Every other purpose never posts by construction.
fn may_auto_insert(purpose: Purpose, verdict: CleanupVerdict) -> bool {
    matches!(purpose, Purpose::External(_)) && verdict == CleanupVerdict::Complete
}

/// A job handler run under panic containment, distinguishing a handler that
/// returned (Ok or session Err) from one that panicked.
#[derive(Debug, PartialEq)]
enum Guarded<T> {
    Completed(R<T>),
    Panicked(String),
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".into()
    }
}

/// Run one inference-worker job so a Rust panic in the handler becomes a
/// visible session failure instead of killing the worker thread silently.
/// Native (FFI) aborts cannot be caught in-process; the supervised helper
/// process in the recovery design is the fix for those.
fn guard_job<T>(job: impl FnOnce() -> R<T>) -> Guarded<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)) {
        Ok(result) => Guarded::Completed(result),
        Err(payload) => Guarded::Panicked(panic_message(&*payload)),
    }
}

/// One structured timing line on stderr, e.g. for latency measurement.
fn log_event(event: &str, session_id: &str, elapsed: Duration) {
    eprintln!(
        "{}",
        serde_json::json!({
            "event": event,
            "session_id": session_id,
            "elapsed_ms": elapsed.as_secs_f64() * 1000.,
        })
    );
}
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

/// Where the current (or last) dictation is. Serialized as the lowercase
/// name the frontend already switches on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Idle,
    Starting,
    Recording,
    Processing,
    Normalizing,
    Inserting,
    Complete,
    Failed,
}

/// Whether the local models are usable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Missing,
    Preparing,
    Ready,
    Failed,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Starting => "starting",
            Phase::Recording => "recording",
            Phase::Processing => "processing",
            Phase::Normalizing => "normalizing",
            Phase::Inserting => "inserting",
            Phase::Complete => "complete",
            Phase::Failed => "failed",
        }
    }
}
impl Engine {
    pub fn as_str(self) -> &'static str {
        match self {
            Engine::Missing => "missing",
            Engine::Preparing => "preparing",
            Engine::Ready => "ready",
            Engine::Failed => "failed",
        }
    }
}
// Lets callers keep comparing against the wire names (`phase == "recording"`).
impl PartialEq<&str> for Phase {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}
impl PartialEq<&str> for Engine {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

/// Notch display phase understood by `Permissions.swift` (`superflow_notch`).
pub mod notch_phase {
    pub const IDLE: i32 = 0;
    pub const RECORDING: i32 = 1;
    pub const PROCESSING: i32 = 2;
    pub const SAVED: i32 = 3;
    pub const NEEDS_YOU: i32 = 4;
    pub const STARTING: i32 = 5;
    pub const NO_SPEECH: i32 = 6;
    pub const MILESTONE: i32 = 7;
}

#[derive(Clone, Serialize)]
pub struct Snapshot {
    pub seq: u64,
    pub phase: Phase,
    pub engine: Engine,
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
    #[serde(rename = "modelBytes")]
    pub model_bytes: [u64; 3],
    pub multilingual: bool,
    pub milestone: Option<u64>,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            seq: 0,
            phase: Phase::Idle,
            engine: Engine::Missing,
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
            model_bytes: [0; 3],
            multilingual: false,
            milestone: None,
        }
    }
}
impl Snapshot {
    /// Map runtime state to the notch phase and its numeric argument
    /// (RMS level while recording, word milestone for `MILESTONE`).
    pub fn notch(&self) -> (i32, f32) {
        use notch_phase::*;
        let phase = match self.phase {
            Phase::Starting => STARTING,
            Phase::Recording => RECORDING,
            Phase::Processing | Phase::Normalizing | Phase::Inserting => PROCESSING,
            Phase::Complete => match self.insertion.as_str() {
                "no_speech" => NO_SPEECH,
                "blocked" | "failed_before_delivery" | "posted_unverified" => NEEDS_YOU,
                _ if self.milestone.is_some() => MILESTONE,
                _ => SAVED,
            },
            Phase::Failed => NEEDS_YOU,
            Phase::Idle => IDLE,
        };
        let level = if phase == MILESTONE {
            self.milestone.unwrap_or(0) as f32
        } else {
            self.level
        };
        (phase, level)
    }
    /// Reset per-session fields at the start of a new session.
    fn begin_session(&mut self, id: String, phase: Phase) {
        self.id = Some(id);
        self.phase = phase;
        self.partial.clear();
        self.final_text.clear();
        self.error.clear();
        self.insertion.clear();
        self.level = 0.;
        self.speech = false;
        self.milestone = None;
    }
}

struct Active {
    stop: Arc<AtomicBool>,
}
struct Inner {
    snapshot: Snapshot,
    active: Option<Active>,
    cancelled: std::collections::HashSet<String>,
}

impl Inner {
    fn cancel(&mut self) -> R<String> {
        if !matches!(self.snapshot.phase, Phase::Starting | Phase::Recording) {
            return Err("No active recording".into());
        }
        let active = self.active.as_ref().ok_or("No active recording")?;
        let id = self.snapshot.id.take().ok_or("Missing recording ID")?;
        self.cancelled.insert(id.clone());
        active.stop.store(true, Ordering::Release);
        self.active = None;
        self.snapshot.begin_session(String::new(), Phase::Idle);
        self.snapshot.id = None;
        Ok(id)
    }

    // Seal the decision under the same lock as Escape, even on a device error.
    fn accept_capture(&mut self, id: &str) -> bool {
        if self.cancelled.contains(id) {
            return false;
        }
        if self.snapshot.id.as_deref() == Some(id)
            && matches!(self.snapshot.phase, Phase::Starting | Phase::Recording)
        {
            self.snapshot.phase = Phase::Processing;
        }
        true
    }
}
#[derive(Clone, Copy)]
pub enum Purpose {
    Practice,
    Local,
    External(i32),
    Recovery,
}
enum Job {
    Shutdown(SyncSender<()>),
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
                cancelled: Default::default(),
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
                let message = std::mem::take(&mut i.snapshot.error);
                i.snapshot.begin_session(String::new(), Phase::Failed);
                i.snapshot.id = None;
                i.snapshot.error = message;
            }
        })
    }
    pub fn snapshot(&self) -> R<Snapshot> {
        Ok(self.inner.lock().map_err(err)?.snapshot.clone())
    }
    fn publish(&self, i: &mut Inner) {
        i.snapshot.seq = i.snapshot.seq.saturating_add(1);
        let v = i.snapshot.clone();
        let (phase, level) = v.notch();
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
        if let Ok(mut i) = self.inner.lock()
            && i.snapshot.id.as_deref() == Some(id)
            && i.active.is_some()
        {
            f(&mut i);
            self.publish(&mut i)
        }
    }
    pub fn prepare(&self, install: bool) -> R<()> {
        let mut i = self.inner.lock().map_err(err)?;
        if matches!(i.snapshot.engine, Engine::Ready | Engine::Preparing) {
            return Ok(());
        }
        if i.active.is_some() {
            return Err("Stop the current recording first".into());
        }
        i.snapshot.engine = Engine::Preparing;
        i.snapshot.error.clear();
        i.snapshot.bytes = 0;
        i.snapshot.total = 0;
        i.snapshot.model_bytes = [0; 3];
        if self.tx.try_send(Job::Prepare { install }).is_err() {
            i.snapshot.engine = Engine::Failed;
            i.snapshot.error = "Inference worker unavailable".into();
            self.publish(&mut i);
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
        match i.snapshot.engine {
            Engine::Ready => {}
            Engine::Preparing => return Err("Local models are preparing; wait until ready".into()),
            Engine::Missing | Engine::Failed => return Err("Install the local models first".into()),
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
        i.snapshot.begin_session(id.clone(), Phase::Starting);
        let capture_started = Instant::now();
        let worker_s = self.clone();
        let worker_l = self.clone();
        let capture_id = id.clone();
        let start_id = id.clone();
        let mut last = Instant::now() - LEVEL_INTERVAL;
        // The pre-roll tap owns the stream: it attaches backtrack audio
        // captured before this trigger, then journals live audio and the
        // post-roll hang, and reports through result_tx when finished.
        let on_first_sample = move || {
            log_event("capture_first_sample", &start_id, capture_started.elapsed());
            worker_s.update_session(&start_id, |i| {
                if i.snapshot.phase == Phase::Starting {
                    i.snapshot.phase = Phase::Recording
                }
            })
        };
        let on_level = move |level: f32, _samples: u64| {
            if last.elapsed() >= LEVEL_INTERVAL {
                last = Instant::now();
                worker_l.update_session(&capture_id, |i| {
                    if i.snapshot.phase == Phase::Recording {
                        i.snapshot.level = level
                    }
                })
            }
        };
        let session = capture::Begin {
            publication: published,
            stop: stop.clone(),
            done: done.clone(),
            result: result_tx,
            external: matches!(purpose, Purpose::External(_)),
            lateness_ms,
        };
        let begin_result = self
            .ensure_tap(true)
            .and_then(|()| self.tap.begin(&dir, session, on_first_sample, on_level));
        if let Err(e) = begin_result {
            i.active = None;
            i.snapshot.phase = Phase::Failed;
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
            i.snapshot.phase = Phase::Failed;
            i.snapshot.error = "Inference worker unavailable".into();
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
    pub fn cancel(&self) -> R<()> {
        let mut inner = self.inner.lock().map_err(err)?;
        let id = inner.cancel()?;
        let result = self.store.discard(&id);
        self.publish(&mut inner);
        result
    }
    pub fn stop(&self) -> R<()> {
        let mut i = self.inner.lock().map_err(err)?;
        if !matches!(i.snapshot.phase, Phase::Starting | Phase::Recording) {
            return Err("No active recording".into());
        }
        let a = i.active.as_ref().ok_or("No active recording")?;
        a.stop.store(true, Ordering::Release);
        i.snapshot.phase = Phase::Processing;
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
    pub fn shutdown(&self) {
        let _ = self.stop();
        let (tx, rx) = mpsc::sync_channel(1);
        if self.tx.try_send(Job::Shutdown(tx)).is_err()
            || rx.recv_timeout(Duration::from_secs(10)).is_err()
        {
            eprintln!("Inference shutdown did not finish within the exit deadline");
        }
    }
    fn work(&self, rx: mpsc::Receiver<Job>) {
        let mut engine: Option<Inference> = None;
        // Readiness first: the boot Prepare job queued by Runtime::new must
        // not wait behind the one-time legacy import. No Record job can be
        // queued before Ready (start/recover both require it), so the
        // import still runs before any recognition work is processed.
        if let Ok(job) = rx.recv() {
            self.handle_job(&mut engine, job);
        }
        self.import_legacy_once();
        while let Ok(job) = rx.recv() {
            let shutdown = matches!(&job, Job::Shutdown(_));
            self.handle_job(&mut engine, job);
            if shutdown {
                break;
            }
        }
    }
    fn handle_job(&self, engine: &mut Option<Inference>, job: Job) {
        match job {
                Job::Shutdown(reply) => {
                    drop(engine.take());
                    let _ = reply.send(());
                }
                Job::Prepare { install } => {
                    if let Guarded::Panicked(message) = guard_job(|| {
                        self.run_prepare(engine, install);
                        Ok(())
                    }) {
                        // Drop any partially loaded engine so the next
                        // prepare reloads from clean state. The snapshot
                        // must not keep claiming Ready from before the panic.
                        *engine = None;
                        self.update(|i| {
                            i.snapshot.engine = Engine::Failed;
                            i.snapshot.error = format!(
                                "Inference worker panicked during model preparation ({message}); prepare the models again"
                            );
                        });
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
                    let (result, panicked) = match engine.as_ref() {
                        Some(e) => match guard_job(|| {
                            self.run_record(
                                e,
                                &id,
                                &dir,
                                &done,
                                &mut capture_result,
                                publication.as_ref(),
                                purpose,
                            )
                        }) {
                            Guarded::Completed(result) => (result, None),
                            Guarded::Panicked(message) => (
                                Err(format!(
                                    "Inference worker panicked: {message}; original retained"
                                )),
                                Some(message),
                            ),
                        },
                        None => (Err("Models did not initialize".into()), None),
                    };
                    let session_error = result.as_ref().err().cloned();
                    let finish_guarded = guard_job(|| {
                        self.finish_record(&id, result, capture_result, &done);
                        Ok(())
                    });
                    let panic_message = match (panicked, finish_guarded) {
                        (Some(message), _) => Some(message),
                        (None, Guarded::Panicked(message)) => Some(message),
                        (None, Guarded::Completed(_)) => None,
                    };
                    if let Some(message) = panic_message {
                        // The engine may be mid-stream in an unknown state;
                        // drop it (releases the cleaner worker too) and say
                        // so. Preparing again reloads from clean state.
                        *engine = None;
                        self.update(|i| {
                            i.snapshot.engine = Engine::Failed;
                            i.snapshot.error =
                                match session_error.as_deref() {
                                    Some(e) => format!(
                                        "Inference worker panicked ({message}); prepare the models again. {e}"
                                    ),
                                    None => format!(
                                        "Inference worker panicked ({message}); prepare the models again"
                                    ),
                                };
                        });
                    }
                }
        }
    }
    /// The old Superflow 2 database lives outside this app's support
    /// directory; import it read-only once.
    fn import_legacy_once(&self) {
        #[cfg(target_os = "macos")]
        if let Some(home) = std::env::var_os("HOME") {
            let legacy =
                PathBuf::from(home).join("Library/Application Support/Superflow/Superflow.sqlite");
            let pending = self
                .store
                .setting("legacy_import")
                .is_ok_and(|v| v.as_deref() != Some("complete"));
            if legacy.is_file()
                && pending
                && let Err(e) = self.store.import_legacy(&legacy)
            {
                if let Err(write) = self.store.set("legacy_import", "failed") {
                    eprintln!("Legacy import status: {write}")
                }
                eprintln!("Legacy import failed: {e}")
            }
        }
    }
    fn run_prepare(&self, engine: &mut Option<Inference>, install: bool) {
        let root = self.root.join("models");
        let multilingual = models::legacy::installed(&root);
        self.update(|inner| inner.snapshot.multilingual = multilingual);
        let mut last = Instant::now() - DOWNLOAD_INTERVAL;
        let result = (|| -> R<Option<Inference>> {
            if install {
                models::install(&root, |bytes, total, groups| {
                    if bytes == total || last.elapsed() >= DOWNLOAD_INTERVAL {
                        last = Instant::now();
                        self.update(|i| {
                            i.snapshot.bytes = bytes;
                            i.snapshot.total = total;
                            i.snapshot.model_bytes = groups
                        })
                    }
                })?
            } else if !models::installed(&root) {
                return Ok(None);
            }
            let loaded = Inference::load(&root.join(models::VERSION))?;
            normalization::basic("warm up", &[])?;
            Ok(Some(loaded))
        })();
        match result {
            Ok(loaded) => {
                *engine = loaded;
                let state = if engine.is_some() {
                    Engine::Ready
                } else {
                    Engine::Missing
                };
                self.update(|i| {
                    i.snapshot.engine = state;
                    i.snapshot.error.clear()
                });
                // The pre-roll tap is optional at boot (start() forces it)
                // and its startup must not delay the Ready snapshot.
                if engine.is_some()
                    && let Err(e) = self.ensure_tap(false)
                {
                    eprintln!("Pre-roll tap: {e}")
                }
            }
            Err(e) => self.update(|i| {
                i.snapshot.engine = Engine::Failed;
                i.snapshot.error = e
            }),
        }
    }
    /// Recognize, clean up, normalize and deliver one session. Returns the
    /// final text (empty for no speech).
    #[allow(clippy::too_many_arguments)]
    fn run_record(
        &self,
        e: &Inference,
        id: &str,
        dir: &std::path::Path,
        done: &AtomicBool,
        capture_result: &mut Option<mpsc::Receiver<R<u64>>>,
        publication: Option<&crate::audio_publication::Reader>,
        purpose: Purpose,
    ) -> R<String> {
        let raw_from_history = if matches!(purpose, Purpose::Recovery) {
            let row = self.store.get_entry(id)?;
            if row.raw_text.is_empty() {
                crate::audio_spool::reconstruct(dir)?;
                None
            } else {
                Some((row.raw_text, row.samples.max(0) as u64))
            }
        } else {
            None
        };
        let recognize_started = Instant::now();
        let mut first_partial = true;
        let language = crate::inference::AsrLanguage::parse(
            self.store.setting("asr_language").ok().flatten().as_deref(),
        );
        let recognition = match raw_from_history {
            Some(value) => Ok(value),
            None => {
                e.recognize_with_language(language, dir, done, publication, |partial, speech| {
                    if first_partial && !partial.trim().is_empty() {
                        first_partial = false;
                        log_event("asr_first_partial", id, recognize_started.elapsed());
                    }
                    self.update_session(id, |i| {
                        i.snapshot.partial = partial;
                        i.snapshot.speech = speech
                    })
                })
            }
        };
        if recognition.is_err() {
            self.stop_capture(id)
        }
        // Bounded wait: a tap that hangs with its sender alive must fail
        // this session, not wedge the only inference worker. Cancellation
        // (Escape) is observed between poll slices and handled by the
        // accept_capture check below, exactly as a reported result was.
        let capture_status = match capture_result.take() {
            Some(receiver) => {
                match wait_capture_result(&receiver, CAPTURE_RESULT_TIMEOUT, || {
                    self.inner
                        .lock()
                        .map(|i| i.cancelled.contains(id))
                        .unwrap_or(false)
                }) {
                    CaptureWait::Reported(result) => result,
                    CaptureWait::TimedOut => Err(format!(
                        "Capture did not finish within {}s; captured audio prefix retained",
                        CAPTURE_RESULT_TIMEOUT.as_secs()
                    )),
                    CaptureWait::Cancelled => {
                        Err("Recording cancelled before capture finished".into())
                    }
                }
            }
            None => Ok(0),
        };
        if !self.inner.lock().map_err(err)?.accept_capture(id) {
            return Ok(String::new());
        }
        let (raw, samples) = match recognition {
            Ok(value) => value,
            Err(e) => {
                capture_status?;
                return Err(e);
            }
        };
        self.store.raw(id, &raw, samples)?;
        capture_status?;
        self.update_session(id, |i| {
            i.snapshot.phase = Phase::Normalizing;
            i.snapshot.partial = raw.clone()
        });
        let cleanup_start = Instant::now();
        let outcome = if raw.trim().is_empty() {
            None
        } else {
            Some(if language == crate::inference::AsrLanguage::English {
                e.cleanup_outcome(&raw)?
            } else {
                crate::inference::CleanupOutcome::Complete {
                    text: raw.clone(),
                    total_groups: 0,
                }
            })
        };
        let verdict = verdict_from_fallbacks(outcome.as_ref().map_or(0, |o| o.degraded_groups()));
        log_event("openwhispr_cleanup", id, cleanup_start.elapsed());
        let clean = outcome.as_ref().map_or("", |o| o.text());
        if clean.trim().is_empty() {
            if !raw.trim().is_empty() && !normalization::filler_only(&raw) {
                return Err(
                    "OpenWhispr returned empty text for substantive speech; original retained"
                        .into(),
                );
            }
            self.store.finish_empty(id)?;
            self.update_session(id, |i| i.snapshot.insertion = "no_speech".into());
            return Ok(String::new());
        }
        // Never auto-insert unverified cleanup. Fail before committing final
        // text: raw stays in history (copyable, explicitly recoverable) and
        // the storage guards keep this session un-postable. Non-External
        // purposes never insert, so they keep their existing save behavior.
        if matches!(purpose, Purpose::External(_)) && !may_auto_insert(purpose, verdict) {
            eprintln!(
                "{}",
                serde_json::json!({
                    "event": "cleanup_degraded_no_insert",
                    "session_id": id,
                })
            );
            return Err(DEGRADED_NOT_INSERTED.into());
        }
        let final_text =
            normalization::format(&normalization::basic(clean, &self.store.dictionary()?)?);
        // Degraded cleanup is never auto-inserted (release contract). FLAGGED
        // a04->a07 minimal gate: a07 owns session.rs; drop/replace freely if
        // a07's own gate lands instead. Recovery keeps final_text empty so the
        // session stays recoverable; other purposes persist the partially
        // cleaned text (raw stays in raw_text) for manual copy, then fail.
        if let Some(outcome) = &outcome
            && outcome.is_degraded()
        {
            let reason = format!(
                "OpenWhispr cleanup degraded: {} of {} groups unverified ({}); nothing was inserted",
                outcome.degraded_groups(),
                outcome.total_groups(),
                outcome.reasons().join("; ")
            );
            if matches!(purpose, Purpose::Recovery) {
                return Err(reason);
            }
            self.store.final_text(id, &final_text)?;
            return Err(reason);
        }
        self.store.final_text(id, &final_text)?;
        self.update_session(id, |i| {
            i.snapshot.phase = Phase::Inserting;
            i.snapshot.final_text = final_text.clone()
        });
        let outcome = match purpose {
            Purpose::Practice => "practice".to_owned(),
            Purpose::Local => "saved".to_owned(),
            Purpose::Recovery => "recovered".to_owned(),
            Purpose::External(target) => {
                self.store.posting(id)?;
                crate::native::insert(&self.app, target, &final_text)?
            }
        };
        let milestone = self.store.finish(id, &outcome)?;
        if matches!(purpose, Purpose::Practice) {
            self.store.set("practice_passed", "true")?;
        }
        self.update_session(id, |i| {
            i.snapshot.insertion = outcome;
            i.snapshot.milestone = milestone
        });
        Ok(final_text)
    }
    /// Persist a failure (raw text and audio are kept) and publish the
    /// terminal phase.
    fn finish_record(
        &self,
        id: &str,
        result: R<String>,
        mut capture_result: Option<mpsc::Receiver<R<u64>>>,
        done: &Arc<AtomicBool>,
    ) {
        let mut capture_unfinished = false;
        if result.is_err() {
            self.stop_capture(id);
            if let Some(receiver) = capture_result.take() {
                // Wait (bounded) for the tap to final-sync so the journal is
                // complete before the failure is recorded. A wedged tap must
                // not wedge the worker here either; `capture_unfinished`
                // keeps the cancelled-session cleanup below from racing it.
                match wait_capture_result(&receiver, CAPTURE_RESULT_TIMEOUT, || {
                    self.inner
                        .lock()
                        .map(|i| i.cancelled.contains(id))
                        .unwrap_or(false)
                }) {
                    CaptureWait::Reported(_) => {}
                    CaptureWait::TimedOut | CaptureWait::Cancelled => {
                        capture_unfinished = true;
                        eprintln!(
                            "{}",
                            serde_json::json!({
                                "event": "capture_result_wait_unfinished",
                                "session_id": id,
                            })
                        );
                    }
                }
            }
        }
        // Normally the tap has closed its files here; on a capture-wait
        // timeout it may still own them (handled below). A new session may
        // already own the UI.
        let cancelled = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            inner.accept_capture(id);
            inner.cancelled.remove(id)
        };
        if cancelled {
            let dir = self.root.join("sessions").join(id);
            if capture_unfinished {
                // The tap may still own the journal (its result never came).
                // Removing the directory now would race its final sync, so a
                // detached cleanup waits for the tap's done flag (bounded)
                // and only then discards the audio.
                let done = done.clone();
                thread::spawn(move || {
                    let deadline = Instant::now() + Duration::from_secs(120);
                    while !done.load(Ordering::Acquire) && Instant::now() < deadline {
                        thread::sleep(Duration::from_millis(25));
                    }
                    let _ = std::fs::remove_dir_all(dir);
                });
            } else if let Err(e) = std::fs::remove_dir_all(dir) {
                self.report_error(format!("Could not discard recording audio: {e}"));
            }
            return;
        }
        if let Err(ref msg) = result
            && let Err(e) = self.store.fail(id, msg)
        {
            eprintln!("Could not persist failed session {id}: {e}")
        }
        self.update_session(id, |i| {
            i.active = None;
            i.snapshot.level = 0.;
            i.snapshot.speech = false;
            match result {
                Ok(t) => {
                    i.snapshot.phase = Phase::Complete;
                    i.snapshot.final_text = t
                }
                Err(e) => {
                    i.snapshot.phase = Phase::Failed;
                    i.snapshot.error = e
                }
            }
        });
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
        if i.active.is_some() || i.snapshot.engine != Engine::Ready {
            return Err("Wait for the engine and current recording".into());
        }
        if !self.store.recoverable(&id)? {
            return Err("This session cannot be recovered automatically".into());
        }
        let dir = self.root.join("sessions").join(&id);
        self.store.state(&id, "processing")?;
        let stop = Arc::new(AtomicBool::new(true));
        i.active = Some(Active { stop: stop.clone() });
        i.snapshot.begin_session(id.clone(), Phase::Processing);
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
            i.snapshot.phase = Phase::Failed;
            i.snapshot.error = "Inference worker unavailable".into();
            self.publish(&mut i);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(phase: Phase, insertion: &str, milestone: Option<u64>) -> Snapshot {
        Snapshot {
            phase,
            insertion: insertion.into(),
            milestone,
            level: 0.25,
            ..Snapshot::default()
        }
    }

    #[test]
    fn cancel_stops_capture_and_survives_a_new_recording() {
        let stop = Arc::new(AtomicBool::new(false));
        let mut inner = Inner {
            snapshot: Snapshot::default(),
            active: Some(Active { stop: stop.clone() }),
            cancelled: Default::default(),
        };
        inner
            .snapshot
            .begin_session("first".into(), Phase::Recording);
        inner.snapshot.partial = "private".into();
        assert_eq!(inner.cancel().unwrap(), "first");
        assert!(stop.load(Ordering::Acquire));
        assert_eq!(inner.snapshot.phase, Phase::Idle);
        assert!(inner.snapshot.id.is_none() && inner.snapshot.partial.is_empty());
        assert!(inner.cancel().is_err());
        inner
            .snapshot
            .begin_session("second".into(), Phase::Starting);
        assert!(!inner.accept_capture("first"));
        assert_eq!(inner.snapshot.phase, Phase::Starting);
        assert!(inner.accept_capture("second"));
        assert!(inner.cancel().is_err());
    }

    #[test]
    fn phases_serialize_to_frontend_names() {
        for (phase, name) in [
            (Phase::Idle, "idle"),
            (Phase::Starting, "starting"),
            (Phase::Recording, "recording"),
            (Phase::Processing, "processing"),
            (Phase::Normalizing, "normalizing"),
            (Phase::Inserting, "inserting"),
            (Phase::Complete, "complete"),
            (Phase::Failed, "failed"),
        ] {
            assert_eq!(serde_json::to_value(phase).unwrap(), name);
            assert_eq!(phase.as_str(), name);
            assert!(phase == name);
        }
        for engine in [
            Engine::Missing,
            Engine::Preparing,
            Engine::Ready,
            Engine::Failed,
        ] {
            assert_eq!(serde_json::to_value(engine).unwrap(), engine.as_str());
        }
        assert!(Engine::Preparing == "preparing");
        assert!(Engine::Missing != "ready");
    }

    #[test]
    fn notch_phase_mapping() {
        use notch_phase::*;
        assert_eq!(snap(Phase::Idle, "", None).notch().0, IDLE);
        assert_eq!(snap(Phase::Starting, "", None).notch().0, STARTING);
        assert_eq!(snap(Phase::Recording, "", None).notch(), (RECORDING, 0.25));
        for p in [Phase::Processing, Phase::Normalizing, Phase::Inserting] {
            assert_eq!(snap(p, "", None).notch().0, PROCESSING);
        }
        assert_eq!(snap(Phase::Complete, "confirmed", None).notch().0, SAVED);
        assert_eq!(
            snap(Phase::Complete, "no_speech", None).notch().0,
            NO_SPEECH
        );
        for outcome in ["blocked", "failed_before_delivery", "posted_unverified"] {
            assert_eq!(
                snap(Phase::Complete, outcome, Some(5000)).notch().0,
                NEEDS_YOU
            );
        }
        assert_eq!(
            snap(Phase::Complete, "confirmed", Some(5000)).notch(),
            (MILESTONE, 5000.)
        );
        assert_eq!(snap(Phase::Failed, "", None).notch().0, NEEDS_YOU);
    }

    #[test]
    fn capture_wait_returns_the_producers_result() {
        let (tx, rx) = mpsc::sync_channel(1);
        tx.send(Ok(16_000)).unwrap();
        match wait_capture_result(&rx, Duration::from_secs(5), || false) {
            CaptureWait::Reported(Ok(16_000)) => {}
            other => panic!("unexpected capture wait outcome: {other:?}"),
        }
        let (tx, rx) = mpsc::sync_channel(1);
        tx.send(Err("journal failed".to_string())).unwrap();
        match wait_capture_result(&rx, Duration::from_secs(5), || false) {
            CaptureWait::Reported(Err(e)) => assert_eq!(e, "journal failed"),
            other => panic!("unexpected capture wait outcome: {other:?}"),
        }
    }

    #[test]
    fn capture_wait_times_out_when_the_producer_hangs() {
        // The sender stays alive but never sends: the tap-thread hang mode
        // that blocked the inference worker forever with a bare recv().
        let (_tx, rx) = mpsc::sync_channel::<R<u64>>(1);
        let started = Instant::now();
        let outcome = wait_capture_result(&rx, Duration::from_millis(60), || false);
        assert_eq!(outcome, CaptureWait::TimedOut);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "bounded wait took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn capture_wait_reports_a_dead_producer_without_hanging() {
        let (tx, rx) = mpsc::sync_channel::<R<u64>>(1);
        drop(tx);
        match wait_capture_result(&rx, Duration::from_secs(5), || false) {
            CaptureWait::Reported(Err(e)) => {
                assert!(e.contains("stopped without reporting"), "got: {e}")
            }
            other => panic!("unexpected capture wait outcome: {other:?}"),
        }
    }

    #[test]
    fn capture_wait_observes_cancellation_promptly() {
        let (_tx, rx) = mpsc::sync_channel::<R<u64>>(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            flag.store(true, Ordering::Release);
        });
        let started = Instant::now();
        let outcome = wait_capture_result(&rx, Duration::from_secs(30), || {
            cancelled.load(Ordering::Acquire)
        });
        assert_eq!(outcome, CaptureWait::Cancelled);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "cancellation took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn capture_wait_prefers_an_already_queued_result_over_cancellation() {
        let (tx, rx) = mpsc::sync_channel(1);
        tx.send(Ok(42)).unwrap();
        match wait_capture_result(&rx, Duration::from_millis(60), || true) {
            CaptureWait::Reported(Ok(42)) => {}
            other => panic!("unexpected capture wait outcome: {other:?}"),
        }
    }

    #[test]
    fn degraded_cleanup_never_auto_inserts() {
        assert_eq!(verdict_from_fallbacks(0), CleanupVerdict::Complete);
        assert_eq!(verdict_from_fallbacks(1), CleanupVerdict::Degraded);
        assert_eq!(verdict_from_fallbacks(48), CleanupVerdict::Degraded);
        // External dictation is the only auto-insertion path.
        assert!(may_auto_insert(
            Purpose::External(7),
            CleanupVerdict::Complete
        ));
        assert!(!may_auto_insert(
            Purpose::External(7),
            CleanupVerdict::Degraded
        ));
        for purpose in [Purpose::Practice, Purpose::Local, Purpose::Recovery] {
            assert!(!may_auto_insert(purpose, CleanupVerdict::Complete));
            assert!(!may_auto_insert(purpose, CleanupVerdict::Degraded));
        }
    }

    #[test]
    fn job_guard_contains_a_panic_as_a_session_error() {
        match guard_job(|| Ok::<u32, String>(7)) {
            Guarded::Completed(Ok(7)) => {}
            other => panic!("unexpected guard outcome: {other:?}"),
        }
        match guard_job(|| Err::<u32, String>("nope".into())) {
            Guarded::Completed(Err(e)) => assert_eq!(e, "nope"),
            other => panic!("unexpected guard outcome: {other:?}"),
        }
        match guard_job::<u32>(|| panic!("boom in worker")) {
            Guarded::Panicked(message) => {
                assert!(message.contains("boom in worker"), "got: {message}")
            }
            other => panic!("unexpected guard outcome: {other:?}"),
        }
    }

    #[test]
    fn torn_conditioned_journal_fails_checkpoint_and_raw_replay_recovers() {
        // Fault leg: the conditioned file is torn after a durable sync while
        // the raw source journal is intact. checkpoint() must refuse the
        // torn journal (never invent samples) and reconstruct() — the
        // recovery path run_record uses when raw_text is empty — must rebuild
        // the same durable prefix from raw packets.
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        {
            let mut spool = crate::audio_spool::Spool::create(&dir).unwrap();
            let data = vec![0.01f32; 4800];
            spool.append(&data, 48_000., 0., &data[..1600]).unwrap();
            spool.sync(&dir).unwrap();
        }
        assert_eq!(crate::audio_spool::checkpoint(&dir).unwrap(), 1600);
        // Tear the conditioned tail: chop two bytes off the last float.
        let pcm = dir.join("audio.asr.f32le");
        let len = std::fs::metadata(&pcm).unwrap().len();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&pcm)
            .unwrap()
            .set_len(len - 2)
            .unwrap();
        assert!(crate::audio_spool::checkpoint(&dir).is_err());
        assert_eq!(crate::audio_spool::reconstruct(&dir).unwrap(), 1600);
        assert_eq!(crate::audio_spool::checkpoint(&dir).unwrap(), 1600);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn begin_session_clears_previous_session() {
        let mut s = snap(Phase::Complete, "confirmed", Some(1000));
        s.partial = "old".into();
        s.final_text = "old".into();
        s.error = "old".into();
        s.speech = true;
        s.begin_session("new".into(), Phase::Starting);
        assert_eq!(s.id.as_deref(), Some("new"));
        assert_eq!(s.phase, Phase::Starting);
        assert!(s.partial.is_empty() && s.final_text.is_empty() && s.error.is_empty());
        assert!(s.insertion.is_empty() && s.milestone.is_none() && !s.speech);
        assert_eq!(s.level, 0.);
    }
}
