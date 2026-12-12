//! Continuous pre-roll tap + per-session capture spooling.
//!
//! One long-lived thread owns the CPAL input stream and the conditioning
//! pipeline. While idle, conditioned 16 kHz audio flows into a bounded
//! in-memory pre-roll ring (never journaled) so a session triggered by
//! the global hotkey can attach the speech that already existed before
//! key-down — including handler delay between the key event and this
//! process acting on it — instead of starting capture cold at handler
//! time and losing the first word. When a session begins, the tap
//! writes the backtrack segment (see `session_audio`) into the new
//! session spool first, then live blocks. On key-release the tap keeps
//! spooling through a post-roll hang (300 ms, extended while speech is
//! active, capped at 600 ms) so the last syllable is not cut, then
//! final-syncs, publishes and reports exactly as the old per-session
//! capture thread did. The ring is drained at every session boundary
//! so a previous dictation cannot leak into the next one. Hang audio
//! is dual-written to the ring, and a re-trigger during the hang
//! force-finishes the old session and adopts the new one from that
//! ring, so back-to-back dictation (<300 ms apart) keeps its onset.
//!
//! Nothing here gates audio: the conditioner and Silero activity
//! estimates are metadata/gain only, and every conditioned sample the
//! pipeline emits while a session is active reaches the spool.
use crate::audio::Pipeline;
use crate::audio_spool::Spool;
use crate::session_audio::{PostRoll, PreRoll, SR};
use crate::storage::{R, err};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_queue::ArrayQueue;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const RING_SECONDS: usize = 8;
const BLOCK: usize = 1024;
const FIRST_PUBLICATION_SAMPLES: u64 = 1280;
const CHECKPOINT_INTERVAL: Duration = Duration::from_millis(150);
const MAX_RECORDING: Duration = Duration::from_secs(30 * 60);

type StartedCb = Box<dyn FnOnce() + Send>;
type LevelCb = Box<dyn FnMut(f32, u64) + Send>;

struct Pending {
    dir: PathBuf,
    spool: Spool,
    publication: crate::audio_publication::Writer,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    result: mpsc::SyncSender<R<u64>>,
    started: Option<StartedCb>,
    level: LevelCb,
    external: bool,
    lateness_ms: f64,
}

/// Shared handle between `session.rs` and the tap thread.
pub struct Shared {
    pending: Mutex<Option<Pending>>,
    alive: AtomicBool,
    /// 0 = no live session, 1 = recording, 2 = post-roll hang after
    /// release. Lets `session.rs` allow an immediate re-trigger while
    /// the previous session is only hanging, not still recording.
    phase: std::sync::atomic::AtomicU8,
}
impl Shared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            pending: Mutex::new(None),
            alive: AtomicBool::new(false),
            phase: std::sync::atomic::AtomicU8::new(0),
        })
    }
    pub fn phase(&self) -> u8 {
        self.phase.load(Ordering::Acquire)
    }
    /// Spawn the tap thread if it is not running. Idempotent.
    pub fn ensure_thread(self: &Arc<Self>) -> R<()> {
        if self
            .alive
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Ok(());
        }
        let shared = self.clone();
        let spawned = thread::Builder::new()
            .name("superflow-preroll".into())
            .spawn(move || {
                tap_loop(shared.clone());
                // Only reached if the loop ever returns or unwinds past it:
                // allow a later ensure_thread to respawn the tap.
                shared.alive.store(false, Ordering::Release);
            });
        match spawned {
            Ok(_) => Ok(()),
            Err(e) => {
                self.alive.store(false, Ordering::Release);
                Err(err(e))
            }
        }
    }
    /// Begin a session: the tap adopts this on its next loop iteration,
    /// writes the pre-roll backtrack segment, then live audio.
    pub fn begin(
        self: &Arc<Self>,
        dir: &Path,
        publication: crate::audio_publication::Writer,
        stop: Arc<AtomicBool>,
        done: Arc<AtomicBool>,
        result: mpsc::SyncSender<R<u64>>,
        external: bool,
        lateness_ms: f64,
        started: impl FnOnce() + Send + 'static,
        level: impl FnMut(f32, u64) + Send + 'static,
    ) -> R<()> {
        let spool = Spool::create(dir)?;
        let mut slot = self.pending.lock().map_err(err)?;
        if slot.is_some() {
            return Err("Capture already active".into());
        }
        *slot = Some(Pending {
            dir: dir.to_path_buf(),
            spool,
            publication,
            stop,
            done,
            result,
            started: Some(Box::new(started)),
            level: Box::new(level),
            external,
            lateness_ms,
        });
        Ok(())
    }
}

struct Live {
    dir: PathBuf,
    spool: Spool,
    publication: crate::audio_publication::Writer,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    result: mpsc::SyncSender<R<u64>>,
    started: Option<StartedCb>,
    level: LevelCb,
    external: bool,
    began: Instant,
    published: u64,
    last_sync: Instant,
    source_pos: u64,
    seg_seconds: f64,
    post: PostRoll,
    last_active: bool,
    permission_check: Instant,
    failure: Option<String>,
}

impl Live {
    fn finish(self, result: R<u64>, ring: &mut PreRoll, clear_ring: bool) {
        let synced = self.spool.sync(&self.dir);
        let out = match synced {
            Ok(n) => {
                self.publication.publish(n);
                match result {
                    Ok(_) => Ok(n),
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        };
        let _ = self.result.send(out);
        self.done.store(true, Ordering::Release);
        // Session boundary: nothing from this dictation may attach to
        // the next one, however soon it starts. Sole exception: a
        // re-trigger forced this finish during the post-roll hang, in
        // which case the ring holds the next utterance's onset and
        // take_segment at adoption drains it (bounded by the onset
        // scan and max backtrack, so this session's words cannot leak
        // across a silence gap).
        if clear_ring {
            ring.clear();
        }
    }
}

struct Opened {
    // Held for its lifetime: dropping it stops the input stream.
    #[allow(dead_code)]
    stream: cpal::Stream,
    ring: Arc<ArrayQueue<f32>>,
    overrun: Arc<AtomicBool>,
    source_error: Arc<AtomicBool>,
    rate: u32,
}

fn open_stream() -> Option<Opened> {
    if crate::state(0) != "granted" {
        return None;
    }
    let device = cpal::default_host().default_input_device()?;
    let cfg = device.default_input_config().ok()?;
    let rate = cfg.sample_rate().0;
    if !(16000..=192000).contains(&rate) {
        return None;
    }
    let channels = cfg.channels() as usize;
    if channels == 0 || channels > 64 {
        return None;
    }
    let ring = Arc::new(ArrayQueue::new(rate as usize * RING_SECONDS));
    let overrun = Arc::new(AtomicBool::new(false));
    let source_error = Arc::new(AtomicBool::new(false));
    let queue = ring.clone();
    let lost = overrun.clone();
    let bad = source_error.clone();
    fn push<T: Copy>(
        data: &[T],
        channels: usize,
        queue: &ArrayQueue<f32>,
        lost: &AtomicBool,
        convert: impl Fn(T) -> f32,
    ) {
        for frame in data.chunks_exact(channels) {
            let x = frame.iter().copied().map(&convert).sum::<f32>() / channels as f32;
            if queue.push(x).is_err() {
                let _ = lost;
                lost.store(true, Ordering::Relaxed);
            }
        }
    }
    let config = cfg.config();
    let stream = match cfg.sample_format() {
        cpal::SampleFormat::F32 => device
            .build_input_stream(
                &config,
                move |data: &[f32], _| push(data, channels, &queue, &lost, |x| x),
                move |_| bad.store(true, Ordering::Release),
                None,
            )
            .ok()?,
        cpal::SampleFormat::I16 => device
            .build_input_stream(
                &config,
                move |data: &[i16], _| push(data, channels, &queue, &lost, |x| x as f32 / 32768.),
                move |_| bad.store(true, Ordering::Release),
                None,
            )
            .ok()?,
        cpal::SampleFormat::U16 => device
            .build_input_stream(
                &config,
                move |data: &[u16], _| {
                    push(data, channels, &queue, &lost, |x| {
                        (x as f32 - 32768.) / 32768.
                    })
                },
                move |_| bad.store(true, Ordering::Release),
                None,
            )
            .ok()?,
        _ => return None,
    };
    stream.play().ok()?;
    Some(Opened {
        stream,
        ring,
        overrun,
        source_error,
        rate,
    })
}

fn tap_loop(shared: Arc<Shared>) {
    let mut preroll = PreRoll::new();
    'reopen: loop {
        let opened = match open_stream() {
            Some(o) => o,
            None => {
                thread::sleep(Duration::from_millis(500));
                continue 'reopen;
            }
        };
        let mut pipeline = Pipeline::new(opened.rate as f64);
        let mut live: Option<Live> = None;
        let mut block: Vec<f32> = Vec::with_capacity(BLOCK);
        let mut conditioned: Vec<f32> = Vec::with_capacity(BLOCK);
        'run: loop {
            // Adopt a pending session before touching audio so the
            // backtrack segment is the freshest ring contents.
            // Take the pending session under the lock, but release the
            // lock before any callback runs: the started/level
            // callbacks lock Runtime.inner, while session start holds
            // inner and then this lock (inner -> pending).
            {
                let pending_opt = shared.pending.lock().ok().and_then(|mut slot| slot.take());
                if let Some(p) = pending_opt {
                    let forced = live
                        .as_ref()
                        .is_some_and(|l| l.stop.load(Ordering::Acquire));
                    if live.is_some() && !forced {
                        // Session start only begins while recording if
                        // it saw phase 2; a race here just retries.
                        if let Ok(mut slot) = shared.pending.lock() {
                            if slot.is_none() {
                                *slot = Some(p);
                            }
                        }
                    } else {
                        // Re-trigger during the post-roll hang: finish
                        // the old session NOW, keeping the ring (it
                        // dual-wrote hang audio, incl. this onset).
                        if let Some(l) = live.take() {
                            let r = match &l.failure {
                                Some(m) => Err(m.clone()),
                                None => Ok(0),
                            };
                            l.finish(r, &mut preroll, false);
                        }
                        let Pending {
                            dir,
                            mut spool,
                            publication,
                            stop,
                            done,
                            result,
                            mut started,
                            level,
                            external,
                            lateness_ms,
                        } = p;
                        let seg = preroll.take_segment(lateness_ms);
                        let seg_seconds = seg.len() as f64 / SR as f64;
                        if !seg.is_empty() {
                            // Journal the segment as a 16 kHz source
                            // packet (negative PTS) plus the identical
                            // conditioned samples, so replay/recovery
                            // sees the same audio the live path does.
                            let _ = spool.append_source(&seg, SR as f64, -seg_seconds);
                            let _ = spool.append_conditioned(&seg);
                            if let Some(cb) = started.take() {
                                cb();
                            }
                        }
                        live = Some(Live {
                            dir,
                            spool,
                            publication,
                            stop,
                            done,
                            result,
                            started,
                            level,
                            external,
                            began: Instant::now(),
                            published: 0,
                            last_sync: Instant::now(),
                            source_pos: 0,
                            seg_seconds: -seg_seconds,
                            post: PostRoll::new(),
                            last_active: false,
                            permission_check: Instant::now(),
                            failure: None,
                        });
                    }
                }
            }
            shared.phase.store(
                match live.as_ref() {
                    None => 0,
                    Some(l) if l.stop.load(Ordering::Acquire) => 2,
                    Some(_) => 1,
                },
                Ordering::Release,
            );
            if opened.source_error.load(Ordering::Acquire) {
                if let Some(l) = live.take() {
                    l.finish(
                        Err("Microphone disconnected; captured prefix retained".into()),
                        &mut preroll,
                        true,
                    );
                } else {
                    preroll.clear();
                }
                break 'run;
            }
            if let Some(l) = live.as_mut() {
                if l.failure.is_none() {
                    if l.began.elapsed() >= MAX_RECORDING {
                        l.failure =
                            Some("Recording reached the 30-minute limit; audio retained".into());
                    } else if l.permission_check.elapsed() >= Duration::from_secs(1) {
                        l.permission_check = Instant::now();
                        if crate::state(0) != "granted"
                            || (l.external
                                && (crate::state(1) != "granted" || crate::state(2) != "granted"))
                        {
                            l.failure = Some("Recording permission changed; audio retained".into());
                        }
                    } else if opened.overrun.load(Ordering::Acquire) {
                        l.failure = Some("Audio buffer overflow; captured prefix retained".into());
                    }
                }
            }
            block.clear();
            while block.len() < BLOCK {
                match opened.ring.pop() {
                    Some(x) => block.push(x),
                    None => break,
                }
            }
            if !block.is_empty() {
                match live.as_mut() {
                    Some(l) => {
                        let pts = l.seg_seconds + l.source_pos as f64 / opened.rate as f64;
                        if l.spool
                            .append_source(&block, opened.rate as f64, pts)
                            .is_err()
                        {
                            // Journal write failed; keep the session's
                            // failure sticky and drain what we can.
                            if l.failure.is_none() {
                                l.failure = Some(
                                    "Audio journal write failed; captured prefix retained".into(),
                                );
                            }
                        }
                        l.source_pos += block.len() as u64;
                        conditioned.clear();
                        let reading =
                            pipeline.process(&mut block, opened.rate as f64, &mut conditioned);
                        l.spool.set_clip_stats(pipeline.clip_stats());
                        l.last_active = reading.active;
                        let _ = l.spool.append_conditioned(&conditioned);
                        if l.stop.load(Ordering::Acquire) {
                            // Dual-write hang audio into the pre-roll
                            // ring: if the user re-triggers within the
                            // hang, the next session attaches this as
                            // its backtrack instead of losing the onset
                            // the hang captured into the old spool.
                            preroll.push(&conditioned);
                        }
                        if let Some(cb) = l.started.take() {
                            cb();
                        }
                        (l.level)(reading.rms, l.spool.samples);
                    }
                    None => {
                        conditioned.clear();
                        pipeline.process(&mut block, opened.rate as f64, &mut conditioned);
                        preroll.push(&conditioned);
                        // Idle overruns only cost pre-roll, never a session.
                        opened.overrun.store(false, Ordering::Relaxed);
                    }
                }
            }
            // Checkpoint publication, same cadence as the old thread.
            let mut finished: Option<R<u64>> = None;
            if let Some(l) = live.as_mut() {
                if l.spool.samples > l.published
                    && ((l.published == 0 && l.spool.samples >= FIRST_PUBLICATION_SAMPLES)
                        || l.last_sync.elapsed() >= CHECKPOINT_INTERVAL)
                {
                    match l.spool.sync(&l.dir) {
                        Ok(n) => {
                            l.published = n;
                            l.publication.publish(n);
                        }
                        Err(e) => {
                            if l.failure.is_none() {
                                l.failure = Some(e);
                            }
                        }
                    }
                    l.last_sync = Instant::now();
                }
                let stop_requested = l.stop.load(Ordering::Acquire);
                if stop_requested && l.failure.is_none() {
                    // Post-roll hang: keep spooling after key-release.
                    // The predicate only extends capture; it never
                    // discards audio. Finish once it expires AND the
                    // hardware ring has been fully drained.
                    let keep = l.post.poll(l.last_active);
                    if !keep && opened.ring.is_empty() {
                        finished = Some(Ok(l.spool.samples));
                    }
                }
                if let Some(msg) = &l.failure {
                    if opened.ring.is_empty() {
                        finished = Some(Err(msg.clone()));
                    }
                }
            }
            if let Some(result) = finished {
                if let Some(l) = live.take() {
                    l.finish(result, &mut preroll, true);
                }
                continue 'run;
            }
            if block.is_empty() {
                thread::sleep(Duration::from_millis(4));
            }
        }
        // Stream died or was torn down: drop it and reopen.
        drop(opened);
    }
}
