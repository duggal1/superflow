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
const IDLE_WAIT: Duration = Duration::from_millis(10);
const JOURNAL_FAILED: &str = "Audio journal write failed; captured prefix retained";

/// First live-session failure, in priority order. Pure so the precedence
/// (and that a due-but-ok permission probe never masks an overrun) is
/// unit-testable without a microphone.
fn live_failure(
    max_reached: bool,
    permission_revoked: bool,
    overrun: bool,
) -> Option<&'static str> {
    if max_reached {
        Some("Recording reached the 30-minute limit; audio retained")
    } else if permission_revoked {
        Some("Recording permission changed; audio retained")
    } else if overrun {
        Some("Audio buffer overflow; captured prefix retained")
    } else {
        None
    }
}

type StartedCb = Box<dyn FnOnce() + Send>;
type LevelCb = Box<dyn FnMut(f32, u64) + Send>;

/// How long a queued session may wait for an input stream before it is
/// failed. Without this, a session begun while no microphone can be opened
/// would never be adopted, and the inference worker would block forever on
/// its capture result.
const PENDING_STREAM_TIMEOUT: Duration = Duration::from_millis(1500);

/// Everything the tap needs to journal and report one session.
pub struct Begin {
    pub publication: crate::audio_publication::Writer,
    /// Set by `Runtime::stop`; the tap then runs the post-roll hang.
    pub stop: Arc<AtomicBool>,
    /// Set by the tap once the journal is final-synced.
    pub done: Arc<AtomicBool>,
    pub result: mpsc::SyncSender<R<u64>>,
    /// External dictations also require Accessibility + Input Monitoring.
    pub external: bool,
    /// Hotkey handler delay, widens the pre-roll backtrack.
    pub lateness_ms: f64,
}

struct Pending {
    dir: PathBuf,
    spool: Spool,
    session: Begin,
    started: Option<StartedCb>,
    level: LevelCb,
    queued: Instant,
}

impl Pending {
    /// Fail a session that never reached the stream.
    fn reject(self, reason: &str) {
        // The receiver may already be gone if the session was torn down.
        let _ = self.session.result.send(Err(reason.into()));
        self.session.done.store(true, Ordering::Release);
    }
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
        session: Begin,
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
            session,
            started: Some(Box::new(started)),
            level: Box::new(level),
            queued: Instant::now(),
        });
        Ok(())
    }
    /// Fail a queued session that has waited too long for a stream.
    fn expire_pending(&self) {
        let expired = self.pending.lock().ok().and_then(|mut slot| {
            if slot
                .as_ref()
                .is_some_and(|p| p.queued.elapsed() >= PENDING_STREAM_TIMEOUT)
            {
                slot.take()
            } else {
                None
            }
        });
        if let Some(p) = expired {
            p.reject("No microphone input is available");
        }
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
        // The worker may have given up on this session already.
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
    /// Held for its lifetime: dropping it stops the input stream.
    _stream: cpal::Stream,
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
    // The tap thread parks when the ring is empty; the callback wakes it, so
    // idle capture costs one wakeup per hardware buffer instead of a 4 ms poll.
    let waker = thread::current();
    let lost = overrun.clone();
    let bad = source_error.clone();
    fn push<T: Copy>(
        data: &[T],
        channels: usize,
        queue: &ArrayQueue<f32>,
        lost: &AtomicBool,
        waker: &thread::Thread,
        convert: impl Fn(T) -> f32,
    ) {
        for frame in data.chunks_exact(channels) {
            let x = frame.iter().copied().map(&convert).sum::<f32>() / channels as f32;
            if queue.push(x).is_err() {
                lost.store(true, Ordering::Relaxed);
            }
        }
        // Lock-free (atomic swap, futex-style wake only if parked).
        waker.unpark();
    }
    let config = cfg.config();
    let stream = match cfg.sample_format() {
        cpal::SampleFormat::F32 => device
            .build_input_stream(
                &config,
                move |data: &[f32], _| push(data, channels, &queue, &lost, &waker, |x| x),
                move |_| bad.store(true, Ordering::Release),
                None,
            )
            .ok()?,
        cpal::SampleFormat::I16 => device
            .build_input_stream(
                &config,
                move |data: &[i16], _| {
                    push(data, channels, &queue, &lost, &waker, |x| x as f32 / 32768.)
                },
                move |_| bad.store(true, Ordering::Release),
                None,
            )
            .ok()?,
        cpal::SampleFormat::U16 => device
            .build_input_stream(
                &config,
                move |data: &[u16], _| {
                    push(data, channels, &queue, &lost, &waker, |x| {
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
        _stream: stream,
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
                shared.expire_pending();
                thread::sleep(Duration::from_millis(250));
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
                        if let Ok(mut slot) = shared.pending.lock()
                            && slot.is_none()
                        {
                            *slot = Some(p);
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
                            session,
                            mut started,
                            level,
                            queued: _,
                        } = p;
                        let seg = preroll.take_segment(session.lateness_ms);
                        let seg_seconds = seg.len() as f64 / SR as f64;
                        let mut failure = None;
                        if !seg.is_empty() {
                            // Journal the segment as a 16 kHz source
                            // packet (negative PTS) plus the identical
                            // conditioned samples, so replay/recovery
                            // sees the same audio the live path does.
                            if spool
                                .append_source(&seg, SR as f64, -seg_seconds)
                                .and_then(|()| spool.append_conditioned(&seg))
                                .is_err()
                            {
                                failure = Some(JOURNAL_FAILED.to_owned());
                            }
                            if let Some(cb) = started.take() {
                                cb();
                            }
                        }
                        let Begin {
                            publication,
                            stop,
                            done,
                            result,
                            external,
                            lateness_ms: _,
                        } = session;
                        // Session boundary: an overrun recorded while
                        // idle (or by the previous session, whose flag
                        // was never cleared) cost only pre-roll/that
                        // session and must not fail this one.
                        opened.overrun.store(false, Ordering::Relaxed);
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
                            failure,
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
            if let Some(l) = live.as_mut()
                && l.failure.is_none()
            {
                // Independent checks: a due permission probe must not
                // starve the overrun/limit checks for an iteration.
                let mut permission_revoked = false;
                if l.permission_check.elapsed() >= Duration::from_secs(1) {
                    l.permission_check = Instant::now();
                    permission_revoked = crate::state(0) != "granted"
                        || (l.external
                            && (crate::state(1) != "granted" || crate::state(2) != "granted"));
                }
                if let Some(reason) = live_failure(
                    l.began.elapsed() >= MAX_RECORDING,
                    permission_revoked,
                    opened.overrun.load(Ordering::Acquire),
                ) {
                    l.failure = Some(reason.into());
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
                        let source_ok = l
                            .spool
                            .append_source(&block, opened.rate as f64, pts)
                            .is_ok();
                        if !source_ok {
                            // Journal write failed; keep the session's
                            // failure sticky and drain what we can.
                            l.failure.get_or_insert_with(|| JOURNAL_FAILED.to_owned());
                        }
                        l.source_pos += block.len() as u64;
                        conditioned.clear();
                        let reading =
                            pipeline.process(&mut block, opened.rate as f64, &mut conditioned);
                        l.spool.set_clip_stats(pipeline.clip_stats());
                        l.last_active = reading.active;
                        // Only journal conditioned samples whose source
                        // packet landed (as the pre-roll path does), so
                        // published samples stay reconstructable from
                        // the source journal after a disk failure.
                        if source_ok && l.spool.append_conditioned(&conditioned).is_err() {
                            l.failure.get_or_insert_with(|| JOURNAL_FAILED.to_owned());
                        }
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
                if let Some(msg) = &l.failure
                    && opened.ring.is_empty()
                {
                    finished = Some(Err(msg.clone()));
                }
            }
            if let Some(result) = finished {
                if let Some(l) = live.take() {
                    l.finish(result, &mut preroll, true);
                }
                continue 'run;
            }
            if block.is_empty() {
                // Woken by the input callback; the timeout keeps stop,
                // post-roll and checkpoint deadlines serviced on silence.
                thread::park_timeout(IDLE_WAIT);
            }
        }
        // Stream died or was torn down: drop it and reopen.
        drop(opened);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(shared: &Arc<Shared>) -> (PathBuf, mpsc::Receiver<R<u64>>, Arc<AtomicBool>) {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let (publication, _reader) = crate::audio_publication::channel();
        let (result, rx) = mpsc::sync_channel(1);
        let done = Arc::new(AtomicBool::new(false));
        let session = Begin {
            publication,
            stop: Arc::new(AtomicBool::new(false)),
            done: done.clone(),
            result,
            external: false,
            lateness_ms: 0.,
        };
        shared.begin(&dir, session, || {}, |_, _| {}).unwrap();
        (dir, rx, done)
    }

    #[test]
    fn live_failure_precedence_and_overrun_not_masked() {
        assert_eq!(live_failure(false, false, false), None);
        // Overrun is reported when the permission probe was due but OK
        // (permission_revoked=false): the old else-if chain skipped it.
        assert_eq!(
            live_failure(false, false, true),
            Some("Audio buffer overflow; captured prefix retained")
        );
        assert_eq!(
            live_failure(false, true, true),
            Some("Recording permission changed; audio retained")
        );
        assert_eq!(
            live_failure(true, true, true),
            Some("Recording reached the 30-minute limit; audio retained")
        );
        assert_eq!(
            live_failure(true, false, false),
            Some("Recording reached the 30-minute limit; audio retained")
        );
    }

    #[test]
    fn queued_session_fails_when_no_stream_opens() {
        let shared = Shared::new();
        let (dir, rx, done) = queue(&shared);
        // Fresh: still waiting for the stream.
        shared.expire_pending();
        assert!(rx.try_recv().is_err());
        assert!(!done.load(Ordering::Acquire));
        // A second session cannot queue behind it.
        let (publication, _r) = crate::audio_publication::channel();
        let (result, _rx2) = mpsc::sync_channel(1);
        let other = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&other).unwrap();
        let second = Begin {
            publication,
            stop: Arc::new(AtomicBool::new(false)),
            done: Arc::new(AtomicBool::new(false)),
            result,
            external: false,
            lateness_ms: 0.,
        };
        assert!(shared.begin(&other, second, || {}, |_, _| {}).is_err());
        // Past the timeout: rejected with a reason, slot freed, worker unblocked.
        shared.pending.lock().unwrap().as_mut().unwrap().queued =
            Instant::now() - PENDING_STREAM_TIMEOUT;
        shared.expire_pending();
        let got = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(got.unwrap_err(), "No microphone input is available");
        assert!(done.load(Ordering::Acquire));
        assert!(shared.pending.lock().unwrap().is_none());
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }
}
