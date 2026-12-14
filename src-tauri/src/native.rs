use crate::storage::{R, err};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    collections::HashSet,
    ffi::CString,
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};
static SHORTCUT_ARMED: AtomicBool = AtomicBool::new(false);
static SHORTCUT_DOWN: AtomicBool = AtomicBool::new(false);
/// Cached `hands_free` setting; written by `set_hands_free`, read on every key event.
static HANDS_FREE: AtomicBool = AtomicBool::new(false);
static RUNTIME: OnceLock<Arc<crate::session::Runtime>> = OnceLock::new();
static APP: OnceLock<AppHandle> = OnceLock::new();
static HOTKEY: Mutex<Hotkey> = Mutex::new(Hotkey::Idle);
pub fn arm_shortcut() {
    SHORTCUT_DOWN.store(false, Ordering::Release);
    SHORTCUT_ARMED.store(true, Ordering::Release);
}
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn superflow_insert(target: i32, text: *const std::ffi::c_char) -> i32;
    fn superflow_verify_insert() -> i32;
    fn superflow_notch(phase: i32, level: f32);
    fn superflow_notch_mode(mode: i32);
    fn superflow_feedback(data: *const u8, len: usize, volume: f32);
    fn superflow_install_hotkey(callback: extern "C" fn(i32, i32, f64)) -> i32;
    fn superflow_watch_permissions(callback: extern "C" fn(i32, i32, i32), fast: i32) -> i32;
}

// ---------------------------------------------------------------------------
// Shortcut state machine. Pure: no clocks, no IO, so it is unit-tested below.
//
// Hold (default): key-down starts, key-up stops.
// Hands-free (opt-in): a short tap followed by a second press within
// `LATCH_WINDOW_MS` of the release latches recording; one more press stops it.
// A lone short tap still behaves like a (very short) hold once the window
// lapses, so hold-to-talk never changes meaning.
// ---------------------------------------------------------------------------
/// A press shorter than this may be the first half of a double press.
pub const TAP_MS: u64 = 300;
/// Second press must land within this many ms of the first release.
pub const LATCH_WINDOW_MS: u64 = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hotkey {
    Idle,
    /// Key down, recording; `since` = key-down time (ms).
    Holding { since: u64 },
    /// Short tap released; still recording while waiting for a second press.
    Pending { until: u64 },
    /// Hands-free recording. `held` = the latching press has not been released yet.
    Latched { held: bool },
    /// The stopping press is still down; swallow its release.
    Releasing,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEvent {
    /// `can_start`: onboarding finished and a target app is frontmost.
    Down { now: u64, can_start: bool },
    Up { now: u64 },
    /// Deadline check for `Pending`; stale ticks are ignored.
    Tick { now: u64 },
    /// The session ended some other way (UI stop, failure, cap).
    Ended,
    Escape,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Start,
    Stop,
    Cancel,
    /// Call back with `Tick` after this many ms.
    Schedule(u64),
}
impl Hotkey {
    /// Mode shown in the notch and dashboard: 0 none, 1 hold, 2 hands-free.
    pub fn mode(self) -> i32 {
        match self {
            Hotkey::Idle | Hotkey::Releasing => 0,
            Hotkey::Holding { .. } | Hotkey::Pending { .. } => 1,
            Hotkey::Latched { .. } => 2,
        }
    }
    pub fn name(self) -> &'static str {
        match self.mode() {
            1 => "hold",
            2 => "handsFree",
            _ => "idle",
        }
    }
    pub fn step(self, event: KeyEvent, hands_free: bool) -> (Hotkey, Option<KeyAction>) {
        use {Hotkey::*, KeyAction::*, KeyEvent::*};
        match (self, event) {
            (Latched { .. }, Escape) => (Idle, Some(Cancel)),
            (_, Ended) => (Idle, None),
            (Idle, Down { now, can_start: true }) => (Holding { since: now }, Some(Start)),
            (Holding { since }, Up { now }) => {
                if hands_free && now.saturating_sub(since) < TAP_MS {
                    (
                        Pending {
                            until: now + LATCH_WINDOW_MS,
                        },
                        Some(Schedule(LATCH_WINDOW_MS)),
                    )
                } else {
                    (Idle, Some(Stop))
                }
            }
            (Pending { until }, Down { now, .. }) if now <= until => {
                (Latched { held: true }, None)
            }
            // Second press arrived after the window but before its tick ran.
            (Pending { .. }, Down { .. }) => (Releasing, Some(Stop)),
            (Pending { until }, Tick { now }) if now >= until => (Idle, Some(Stop)),
            (Latched { held: true }, Up { .. }) => (Latched { held: false }, None),
            (Latched { held: false }, Down { .. }) => (Releasing, Some(Stop)),
            (Releasing, Up { .. }) => (Idle, None),
            (state, _) => (state, None),
        }
    }
}
fn now_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}
#[derive(Clone, Serialize)]
struct HotkeyEvent {
    state: &'static str,
    down: bool,
}
fn emit_hotkey(state: Hotkey, down: bool) {
    if let Some(app) = APP.get() {
        let _ = app.emit(
            "hotkey",
            HotkeyEvent {
                state: state.name(),
                down,
            },
        );
    }
}
/// Apply one event; perform the resulting action. Runs on the main thread
/// (NSEvent monitors, notch closures, tick closures all land there).
fn drive(event: KeyEvent, target: i32, latency_ms: f64) {
    let Some(r) = RUNTIME.get() else { return };
    let hands_free = HANDS_FREE.load(Ordering::Acquire);
    let (before, after, action) = {
        let Ok(mut state) = HOTKEY.lock() else { return };
        let before = *state;
        let (after, action) = before.step(event, hands_free);
        *state = after;
        (before, after, action)
    };
    match action {
        Some(KeyAction::Start) => {
            #[cfg(target_os = "macos")]
            unsafe {
                superflow_feedback(std::ptr::null(), 0, 0.)
            }
            if let Err(e) =
                r.start_with_trigger_latency(crate::session::Purpose::External(target), latency_ms)
            {
                if let Ok(mut state) = HOTKEY.lock() {
                    *state = Hotkey::Idle
                }
                r.report_error(e);
                emit_hotkey(Hotkey::Idle, false);
                return;
            }
        }
        Some(KeyAction::Cancel) => {
            if let Err(e) = r.cancel() {
                r.report_error(e);
            }
        }
        Some(KeyAction::Stop) => {
            let _ = r.stop();
        }
        Some(KeyAction::Schedule(ms)) => {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(ms));
                if let Some(app) = APP.get() {
                    let _ = app.run_on_main_thread(|| drive(KeyEvent::Tick { now: now_ms() }, 0, 0.));
                }
            });
        }
        None => {}
    }
    if before.mode() != after.mode() {
        #[cfg(target_os = "macos")]
        unsafe {
            superflow_notch_mode(after.mode())
        }
    }
    let down = matches!(event, KeyEvent::Down { .. });
    if before != after || matches!(event, KeyEvent::Down { .. } | KeyEvent::Up { .. }) {
        emit_hotkey(after, down);
    }
}
extern "C" fn hotkey(down: i32, target: i32, latency_ms: f64) {
    let Some(r) = RUNTIME.get() else { return };
    if down == 2 {
        drive(KeyEvent::Escape, 0, 0.);
        return;
    }
    if SHORTCUT_ARMED.load(Ordering::Acquire) {
        if down == 1 && target == 0 {
            SHORTCUT_DOWN.store(true, Ordering::Release);
            emit_hotkey(Hotkey::Idle, true);
            return;
        }
        if down == 0 && SHORTCUT_DOWN.swap(false, Ordering::AcqRel) {
            SHORTCUT_ARMED.store(false, Ordering::Release);
            emit_hotkey(Hotkey::Idle, false);
            if let Err(e) = r.store.set("shortcut_verified", "true") {
                r.report_error(e)
            } else {
                r.shortcut_verified()
            }
            return;
        }
    }
    let now = now_ms();
    let event = if down == 1 {
        KeyEvent::Down {
            now,
            can_start: target != 0
                && r
                    .store
                    .setting("onboarding")
                    .is_ok_and(|v| v.as_deref() == Some("true")),
        }
    } else {
        KeyEvent::Up { now }
    };
    drive(event, target, latency_ms);
}
pub fn hands_free() -> bool {
    HANDS_FREE.load(Ordering::Acquire)
}
pub fn set_hands_free(enabled: bool) {
    HANDS_FREE.store(enabled, Ordering::Release)
}
/// Current shortcut mode name for the UI (`idle`, `hold`, `handsFree`).
pub fn hotkey_state() -> &'static str {
    HOTKEY.lock().map(|s| s.name()).unwrap_or("idle")
}

// ---------------------------------------------------------------------------
// Permission push. Swift observes TCC/AX changes and calls back with the three
// raw status codes; only real changes are emitted as the `permissions` event.
// ---------------------------------------------------------------------------
pub fn permission_name(code: i32) -> &'static str {
    match code {
        0 => "notDetermined",
        1 => "granted",
        2 => "denied",
        4 => "notGranted",
        5 => "restricted",
        6 => "inconsistent",
        _ => "unknown",
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    pub microphone: &'static str,
    pub accessibility: &'static str,
    pub input_monitoring: &'static str,
}
impl Permissions {
    pub fn from_codes(mic: i32, ax: i32, im: i32) -> Self {
        Self {
            microphone: permission_name(mic),
            accessibility: permission_name(ax),
            input_monitoring: permission_name(im),
        }
    }
}
/// Bound on the wait for the native (main-thread) permission request. Swift
/// returns after initiating (prompt shown / pane open started), so this is
/// generous; callers run the wait on a blocking thread, never the async one.
pub const PERMISSION_REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// Swift return codes: 1 = initiated (prompt shown, pane open started, or
/// already granted), anything else = could not initiate. Initiation is never
/// a grant; the UI re-reads status and follows permission pushes.
pub fn permission_request_outcome(code: i32) -> Result<(), String> {
    match code {
        1 => Ok(()),
        _ => Err(
            "Could not request permission. Open System Settings > Privacy & Security and try again."
                .into(),
        ),
    }
}
/// Per-kind single flight for permission requests: one native request per
/// permission at a time. Duplicate clicks coalesce (the duplicate returns
/// immediately); the guard releases on drop, including timeouts and panics.
pub struct PermissionRequestGate {
    in_flight: Mutex<HashSet<i32>>,
}
pub struct PermissionRequestGuard {
    gate: Arc<PermissionRequestGate>,
    kind: i32,
}
impl PermissionRequestGate {
    pub fn new() -> Self {
        Self {
            in_flight: Mutex::new(HashSet::new()),
        }
    }
    pub fn begin(self: &Arc<Self>, kind: i32) -> Option<PermissionRequestGuard> {
        let mut in_flight = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        if !in_flight.insert(kind) {
            return None;
        }
        Some(PermissionRequestGuard {
            gate: self.clone(),
            kind,
        })
    }
}
impl Drop for PermissionRequestGuard {
    fn drop(&mut self) {
        if let Ok(mut in_flight) = self.gate.in_flight.lock() {
            in_flight.remove(&self.kind);
        }
    }
}
static PERMISSION_REQUEST_GATE: OnceLock<Arc<PermissionRequestGate>> = OnceLock::new();
pub fn begin_permission_request(kind: i32) -> Option<PermissionRequestGuard> {
    PERMISSION_REQUEST_GATE
        .get_or_init(|| Arc::new(PermissionRequestGate::new()))
        .clone()
        .begin(kind)
}
static LAST_PERMISSIONS: Mutex<Option<Permissions>> = Mutex::new(None);
/// Record `next`; return it only if it differs from the last emitted value.
fn permission_change(last: &mut Option<Permissions>, next: Permissions) -> Option<Permissions> {
    if *last == Some(next) {
        None
    } else {
        *last = Some(next);
        Some(next)
    }
}
extern "C" fn permissions_changed(mic: i32, ax: i32, im: i32) {
    let next = Permissions::from_codes(mic, ax, im);
    let Some(changed) = LAST_PERMISSIONS
        .lock()
        .ok()
        .and_then(|mut last| permission_change(&mut last, next))
    else {
        return;
    };
    if let Some(app) = APP.get() {
        let _ = app.emit("permissions", changed);
        // Input Monitoring granted after launch: install the shortcut now
        // instead of waiting for a relaunch or a UI repair call.
        if changed.input_monitoring == "granted"
            && changed.accessibility == "granted"
            && RUNTIME.get().is_some_and(|r| {
                r.store
                    .setting("onboarding")
                    .is_ok_and(|v| v.as_deref() == Some("true"))
            })
        {
            let app = app.clone();
            std::thread::spawn(move || {
                if let Err(e) = refresh_hotkey(&app) {
                    eprintln!("Shortcut refresh after permission change: {e}")
                }
            });
        }
    }
}
/// Start (or retune) the native permission observers. `fast` adds a 250 ms
/// Input Monitoring/Accessibility check while a permission screen is visible.
pub fn watch_permissions(app: &AppHandle, fast: bool) -> R<()> {
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = mpsc::sync_channel(1);
        app.run_on_main_thread(move || {
            let _ = tx.send(unsafe { superflow_watch_permissions(permissions_changed, fast as i32) });
        })
        .map_err(err)?;
        if rx.recv_timeout(Duration::from_secs(3)).map_err(err)? != 1 {
            return Err("Permission observers could not start".into());
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, fast);
    Ok(())
}
pub fn register(app: &AppHandle, runtime: Arc<crate::session::Runtime>) -> R<()> {
    HANDS_FREE.store(
        runtime
            .store
            .setting("hands_free")
            .is_ok_and(|v| v.as_deref() == Some("true")),
        Ordering::Release,
    );
    RUNTIME
        .set(runtime)
        .map_err(|_| "Runtime already registered".to_string())?;
    let _ = APP.set(app.clone());
    if crate::state(2) == "granted" {
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = refresh_hotkey(&app)
                && let Some(r) = RUNTIME.get()
            {
                r.report_error(e)
            }
        });
    }
    {
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = watch_permissions(&app, false) {
                eprintln!("{e}")
            }
        });
    }
    Ok(())
}
pub fn refresh_hotkey(app: &AppHandle) -> R<()> {
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = mpsc::sync_channel(1);
        app.run_on_main_thread(move || {
            let _ = tx.send(unsafe { superflow_install_hotkey(hotkey) });
        })
        .map_err(err)?;
        if rx.recv_timeout(Duration::from_secs(3)).map_err(err)? != 1 {
            return Err("Global shortcut could not register".into());
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
    Ok(())
}
pub fn insert(app: &AppHandle, target: i32, text: &str) -> R<String> {
    #[cfg(target_os = "macos")]
    {
        let text = CString::new(text).map_err(err)?;
        let (tx, rx) = mpsc::sync_channel(1);
        app.run_on_main_thread(move || {
            let _ = tx.send(unsafe { superflow_insert(target, text.as_ptr()) });
        })
        .map_err(err)?;
        let code = rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Insertion result unknown; never automatically retry".to_string())?;
        if code == 1 {
            std::thread::sleep(Duration::from_millis(180));
            let (tx, rx) = mpsc::sync_channel(1);
            if app
                .run_on_main_thread(move || {
                    let _ = tx.send(unsafe { superflow_verify_insert() });
                })
                .is_ok()
                && rx
                    .recv_timeout(Duration::from_secs(2))
                    .is_ok_and(|x| x == 1)
            {
                return Ok("confirmed".into());
            }
            return Ok("posted_unverified".into());
        }
        Ok(match code {
            0 => "confirmed",
            2 => "blocked",
            _ => "failed_before_delivery",
        }
        .into())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, target, text);
        Ok("blocked".into())
    }
}
pub fn notch(app: &AppHandle, seq: u64, phase: i32, level: f32) {
    #[cfg(target_os = "macos")]
    {
        let _ = app.run_on_main_thread(move || {
            static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            static PHASE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
            if seq > LAST.load(Ordering::Relaxed) {
                LAST.store(seq, Ordering::Relaxed);
                let previous = PHASE.swap(phase, Ordering::Relaxed);
                unsafe { superflow_notch(phase, level) }
                // A session that ended by any other route releases the shortcut.
                if phase != 1
                    && phase != 5
                    && HOTKEY.lock().is_ok_and(|s| *s != Hotkey::Idle)
                {
                    drive(KeyEvent::Ended, 0, 0.)
                }
                if phase != previous {
                    if phase == 1 || phase == 5 {
                        unsafe { superflow_feedback(std::ptr::null(), 0, 0.) }
                    } else if [4, 7].contains(&phase)
                        && RUNTIME.get().is_some_and(|r| {
                            r.store
                                .setting("sound")
                                .is_ok_and(|v| v.as_deref() != Some("false"))
                        })
                    {
                        let bytes: &[u8] = if phase == 4 {
                            include_bytes!("../../web/sounds/control-invalid.wav")
                        } else {
                            include_bytes!("../../web/sounds/confirm-choice.wav")
                        };
                        let volume = RUNTIME
                            .get()
                            .and_then(|r| r.store.setting("sound_volume").ok().flatten())
                            .and_then(|s| s.parse::<u8>().ok())
                            .unwrap_or(100)
                            .min(100) as f32
                            / 100.;
                        if volume > 0. {
                            unsafe { superflow_feedback(bytes.as_ptr(), bytes.len(), volume) }
                        }
                    }
                }
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, seq, phase, level);
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn superflow_copy(text: *const std::ffi::c_char) -> i32;
    fn superflow_play(path: *const std::ffi::c_char) -> i32;
}
pub fn copy(app: &AppHandle, text: &str) -> R<()> {
    #[cfg(target_os = "macos")]
    {
        let value = CString::new(text).map_err(err)?;
        let (tx, rx) = mpsc::sync_channel(1);
        app.run_on_main_thread(move || {
            let _ = tx.send(unsafe { superflow_copy(value.as_ptr()) });
        })
        .map_err(err)?;
        if rx.recv_timeout(Duration::from_secs(3)).map_err(err)? == 1 {
            Ok(())
        } else {
            Err("Clipboard write failed".into())
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, text);
        Err("Clipboard requires macOS".into())
    }
}
pub fn play(app: &AppHandle, path: &std::path::Path) -> R<()> {
    #[cfg(target_os = "macos")]
    {
        let value = CString::new(path.to_string_lossy().as_bytes()).map_err(err)?;
        let (tx, rx) = mpsc::sync_channel(1);
        app.run_on_main_thread(move || {
            let _ = tx.send(unsafe { superflow_play(value.as_ptr()) });
        })
        .map_err(err)?;
        if rx.recv_timeout(Duration::from_secs(3)).map_err(err)? == 1 {
            Ok(())
        } else {
            Err("Audio playback failed".into())
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, path);
        Err("Playback requires macOS".into())
    }
}
/// Exact bytes of a 16 kHz mono PCM16 WAV file holding `samples` samples.
fn wave_header(samples: u64) -> R<[u8; 44]> {
    let bytes =
        u32::try_from(samples.checked_mul(2).ok_or("Audio length overflow")?).map_err(err)?;
    let total = bytes.checked_add(36).ok_or("Audio file exceeds WAV size")?;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&total.to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    for (i, v) in [16u32, 0x00010001, 16000, 32000, 0x00100002]
        .into_iter()
        .enumerate()
    {
        h[16 + i * 4..20 + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&bytes.to_le_bytes());
    Ok(h)
}
fn write_wave(dir: &std::path::Path, samples: u64, out: &mut impl std::io::Write) -> R<()> {
    out.write_all(&wave_header(samples)?).map_err(err)?;
    let mut pcm = std::fs::File::open(dir.join("audio.asr.f32le")).map_err(err)?;
    let mut remaining = samples;
    while remaining > 0 {
        let n = remaining.min(4096) as usize;
        let block = crate::audio_spool::read_samples(&mut pcm, n)?;
        let buffer: Vec<u8> = block
            .into_iter()
            .flat_map(|x| ((x.clamp(-1., 1.) * 32767.) as i16).to_le_bytes())
            .collect();
        out.write_all(&buffer).map_err(err)?;
        remaining -= n as u64
    }
    Ok(())
}
pub fn make_wave(dir: &std::path::Path, samples: u64, path: &std::path::Path) -> R<()> {
    let tmp = path.with_extension("tmp");
    let mut out = std::fs::File::create(&tmp).map_err(err)?;
    write_wave(dir, samples, &mut out)?;
    out.sync_all().map_err(err)?;
    drop(out);
    std::fs::rename(tmp, path).map_err(err)?;
    Ok(())
}
/// The journaled, conditioned 16 kHz audio of a session as an in-memory WAV
/// (for the in-app waveform preview). Only the fsynced checkpoint prefix.
pub fn wave_bytes(dir: &std::path::Path, samples: u64) -> R<Vec<u8>> {
    let mut out = Vec::with_capacity(44 + samples as usize * 2);
    write_wave(dir, samples, &mut out)?;
    Ok(out)
}

/// Largest preview chunk the backend will hand over in one IPC call (10 s of
/// 16 kHz mono PCM16). The webview asks for 5 s; the cap keeps any single
/// response bounded regardless of caller.
pub const MAX_PREVIEW_CHUNK_SAMPLES: u64 = 16_000 * 10;
/// (bucket seconds, max buckets) per precomputed peak level, coarse to fine.
/// Bucket counts are capped, so the peaks payload stays bounded no matter how
/// long the recording is; the webview pools from the finest level that still
/// covers its column count (multiresolution without rescanning the audio).
pub const PEAK_SPECS: [(f64, usize); 3] = [(1.0, 512), (0.1, 4096), (0.01, 32_768)];

/// Precomputed multiresolution peaks for a session, computed in Rust by a
/// single streaming pass over the journaled f32 audio (never decoded in the
/// webview). Each level is max |sample| per bucket, sqrt-normalised to the
/// loudest bucket and stored as a byte 0–255 — the webview pools these to its
/// canvas width instead of scanning decoded audio itself.
pub fn preview_peaks(dir: &std::path::Path, samples: u64) -> R<Vec<Vec<u8>>> {
    if samples == 0 {
        return Err("No audio was saved for this dictation".into());
    }
    let duration = samples as f64 / 16_000.0;
    let counts: Vec<usize> = PEAK_SPECS
        .iter()
        .map(|&(bucket_seconds, cap)| {
            (duration / bucket_seconds)
                .ceil()
                .clamp(1.0, cap as f64)
                .min(samples as f64) as usize
        })
        .collect();
    let spans: Vec<u64> = counts
        .iter()
        .map(|&c| samples.div_ceil(c.max(1) as u64))
        .collect();
    let mut peaks: Vec<Vec<f32>> = counts.iter().map(|&c| vec![0.0; c]).collect();
    let mut loudest = 1e-4f32;
    let mut file = std::fs::File::open(dir.join("audio.asr.f32le")).map_err(err)?;
    let mut remaining = samples;
    let mut index = 0u64;
    while remaining > 0 {
        let n = remaining.min(8192) as usize;
        let block = crate::audio_spool::read_samples(&mut file, n)?;
        for value in block {
            let v = value.clamp(-1.0, 1.0).abs();
            if v > loudest {
                loudest = v;
            }
            for (level, out) in peaks.iter_mut().enumerate() {
                let bucket = (index / spans[level]).min(out.len() as u64 - 1) as usize;
                if v > out[bucket] {
                    out[bucket] = v;
                }
            }
            index += 1;
        }
        remaining -= n as u64;
    }
    Ok(peaks
        .iter()
        .map(|level| {
            level
                .iter()
                .map(|&v| (v / loudest).sqrt().clamp(0.0, 1.0).mul_add(255.0, 0.5) as u8)
                .collect()
        })
        .collect())
}

/// A bounded slice of a session's audio as a standalone 16 kHz mono PCM16 WAV
/// (`start`/`count` in samples, clamped to the checkpointed prefix). Seeking
/// anywhere in a long recording costs one slice, not the whole file. The
/// slice reads only the requested range from disk.
pub fn wave_slice(dir: &std::path::Path, samples: u64, start: u64, count: u64) -> R<Vec<u8>> {
    use std::io::{Seek, SeekFrom, Write as _};
    if count == 0 || count > MAX_PREVIEW_CHUNK_SAMPLES {
        return Err("Preview chunk size out of range".into());
    }
    if start >= samples {
        return Err("Preview chunk out of range".into());
    }
    let actual = count.min(samples - start);
    let mut file = std::fs::File::open(dir.join("audio.asr.f32le")).map_err(err)?;
    file.seek(SeekFrom::Start(
        start.checked_mul(4).ok_or("Audio offset overflow")?,
    ))
    .map_err(err)?;
    let mut out = Vec::with_capacity(44 + actual as usize * 2);
    out.write_all(&wave_header(actual)?).map_err(err)?;
    let mut remaining = actual;
    while remaining > 0 {
        let n = remaining.min(4096) as usize;
        let block = crate::audio_spool::read_samples(&mut file, n)?;
        let pcm: Vec<u8> = block
            .into_iter()
            .flat_map(|x| ((x.clamp(-1., 1.) * 32767.) as i16).to_le_bytes())
            .collect();
        out.write_all(&pcm).map_err(err)?;
        remaining -= n as u64;
    }
    Ok(out)
}
pub fn stop_feedback(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    if let Err(e) =
        app.run_on_main_thread(|| unsafe { superflow_feedback(std::ptr::null(), 0, 0.) })
    {
        eprintln!("Stop feedback: {e}")
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

#[cfg(test)]
mod tests {
    use super::*;
    use Hotkey::*;
    use KeyAction::*;
    use KeyEvent::*;
    fn down(now: u64) -> KeyEvent {
        Down {
            now,
            can_start: true,
        }
    }
    /// Run a script of events, collecting every non-empty action.
    fn run(events: &[KeyEvent], hands_free: bool) -> (Hotkey, Vec<KeyAction>) {
        let mut state = Idle;
        let mut actions = vec![];
        for e in events {
            let (next, action) = state.step(*e, hands_free);
            state = next;
            actions.extend(action);
        }
        (state, actions)
    }
    #[test]
    fn escape_only_cancels_a_latched_recording() {
        for held in [true, false] {
            assert_eq!(Latched { held }.step(Escape, true), (Idle, Some(Cancel)));
        }
        for state in [
            Idle,
            Holding { since: 0 },
            Pending { until: 500 },
            Releasing,
        ] {
            assert_eq!(state.step(Escape, true), (state, None));
        }
        assert_eq!(
            run(
                &[
                    down(0),
                    Up { now: 50 },
                    down(100),
                    Escape,
                    Up { now: 120 },
                    Tick { now: 500 }
                ],
                true
            ),
            (Idle, vec![Start, Schedule(LATCH_WINDOW_MS), Cancel])
        );
    }

    #[test]
    fn hold_starts_on_down_and_stops_on_up() {
        for hands_free in [false, true] {
            let (state, actions) = run(&[down(0), Up { now: 900 }], hands_free);
            assert_eq!(state, Idle);
            assert_eq!(actions, vec![Start, Stop]);
        }
    }
    #[test]
    fn short_tap_without_hands_free_is_still_a_hold() {
        let (state, actions) = run(&[down(0), Up { now: 80 }], false);
        assert_eq!((state, actions), (Idle, vec![Start, Stop]));
    }
    #[test]
    fn double_press_latches_and_single_press_stops() {
        let (state, actions) = run(
            &[down(0), Up { now: 120 }, down(300), Up { now: 380 }],
            true,
        );
        assert_eq!(state, Latched { held: false });
        assert_eq!(actions, vec![Start, Schedule(LATCH_WINDOW_MS)]);
        assert_eq!(state.mode(), 2);
        // The stale deadline tick must not stop a latched session.
        assert_eq!(state.step(Tick { now: 520 }, true), (state, None));
        let (state, stop) = state.step(down(5_000), true);
        assert_eq!((state, stop), (Releasing, Some(Stop)));
        // Releasing the stopping press does not start anything.
        assert_eq!(state.step(Up { now: 5_100 }, true), (Idle, None));
    }
    #[test]
    fn lone_tap_stops_when_the_window_lapses() {
        let (state, actions) = run(&[down(0), Up { now: 100 }], true);
        assert_eq!(state, Pending { until: 500 });
        assert_eq!(state.mode(), 1);
        assert_eq!(actions, vec![Start, Schedule(LATCH_WINDOW_MS)]);
        // An early tick is ignored; the on-time tick stops.
        assert_eq!(state.step(Tick { now: 499 }, true), (state, None));
        assert_eq!(state.step(Tick { now: 500 }, true), (Idle, Some(Stop)));
    }
    #[test]
    fn late_second_press_stops_instead_of_latching() {
        let (state, actions) = run(&[down(0), Up { now: 100 }, down(650)], true);
        assert_eq!(state, Releasing);
        assert_eq!(actions, vec![Start, Schedule(LATCH_WINDOW_MS), Stop]);
        assert_eq!(state.step(Up { now: 700 }, true), (Idle, None));
    }
    #[test]
    fn second_press_exactly_at_window_edge_latches() {
        let (state, _) = run(&[down(0), Up { now: 100 }, down(500)], true);
        assert_eq!(state, Latched { held: true });
    }
    #[test]
    fn long_hold_never_latches_even_in_hands_free() {
        let (state, actions) = run(&[down(0), Up { now: TAP_MS }], true);
        assert_eq!((state, actions), (Idle, vec![Start, Stop]));
    }
    #[test]
    fn ended_session_resets_every_state() {
        for state in [
            Holding { since: 1 },
            Pending { until: 9 },
            Latched { held: false },
            Latched { held: true },
            Releasing,
        ] {
            assert_eq!(state.step(Ended, true), (Idle, None));
        }
        // After an external end, the next press starts a fresh hold.
        assert_eq!(Idle.step(down(10), true), (Holding { since: 10 }, Some(Start)));
    }
    #[test]
    fn press_without_target_or_onboarding_does_nothing() {
        let blocked = Down {
            now: 0,
            can_start: false,
        };
        assert_eq!(Idle.step(blocked, true), (Idle, None));
        assert_eq!(Idle.step(Up { now: 5 }, true), (Idle, None));
    }
    #[test]
    fn repeated_down_while_holding_is_ignored() {
        let state = Holding { since: 0 };
        assert_eq!(state.step(down(50), true), (state, None));
    }
    #[test]
    fn permission_request_outcome_only_initiated_is_ok() {
        assert_eq!(permission_request_outcome(1), Ok(()));
        for code in [0, 2, -1, 99] {
            assert!(
                permission_request_outcome(code).is_err(),
                "code {code} must not be treated as initiated"
            );
        }
    }
    #[test]
    fn permission_gate_coalesces_per_kind_and_releases_on_drop() {
        let gate = Arc::new(PermissionRequestGate::new());
        let first = gate.begin(1).expect("first request starts");
        assert!(gate.begin(1).is_none(), "duplicate kind coalesces");
        assert!(gate.begin(0).is_some(), "a different kind is independent");
        drop(first);
        assert!(gate.begin(1).is_some(), "released kind can be retried");
    }
    #[test]
    fn permission_gate_admits_exactly_one_of_many_threads() {
        use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
        let gate = Arc::new(PermissionRequestGate::new());
        let winners = Arc::new(AtomicUsize::new(0));
        let threads: Vec<_> = (0..16)
            .map(|_| {
                let gate = gate.clone();
                let winners = winners.clone();
                std::thread::spawn(move || {
                    if let Some(_guard) = gate.begin(2) {
                        winners.fetch_add(1, AtomicOrdering::SeqCst);
                        std::thread::sleep(Duration::from_millis(50));
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(winners.load(AtomicOrdering::SeqCst), 1);
    }
    #[test]
    fn permission_changes_emit_once() {
        let mut last = None;
        let denied = Permissions::from_codes(2, 4, 0);
        assert_eq!(permission_change(&mut last, denied), Some(denied));
        assert_eq!(permission_change(&mut last, denied), None);
        let granted = Permissions::from_codes(1, 1, 1);
        assert_eq!(permission_change(&mut last, granted), Some(granted));
        assert_eq!(granted.input_monitoring, "granted");
        assert_eq!(denied.accessibility, "notGranted");
        assert_eq!(Permissions::from_codes(6, 5, 3).microphone, "inconsistent");
        assert_eq!(Permissions::from_codes(6, 5, 3).input_monitoring, "unknown");
    }
    #[test]
    fn wave_bytes_match_header_and_journal() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let samples = [0.0f32, 0.5, -0.5, 1.5, -2.0];
        let raw: Vec<u8> = samples.iter().flat_map(|v| v.to_le_bytes()).collect();
        std::fs::write(dir.join("audio.asr.f32le"), raw).unwrap();
        let wav = wave_bytes(&dir, 4).unwrap();
        assert_eq!(wav.len(), 44 + 8);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 36 + 8);
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16000);
        assert_eq!(&wav[36..40], b"data");
        let pcm: Vec<i16> = wav[44..]
            .chunks(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect();
        // Only the requested prefix; out-of-range samples clamp.
        assert_eq!(pcm, vec![0, 16383, -16383, 32767]);
        std::fs::remove_dir_all(dir).unwrap();
    }
    fn journal(dir: &std::path::Path, samples: &[f32]) {
        std::fs::create_dir_all(dir).unwrap();
        let raw: Vec<u8> = samples.iter().flat_map(|v| v.to_le_bytes()).collect();
        std::fs::write(dir.join("audio.asr.f32le"), raw).unwrap();
    }
    #[test]
    fn preview_peaks_are_multiresolution_and_normalised() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        // 10 s: level bucket counts are 10 / 100 / 1000 by the PEAK_SPECS rule.
        let mut samples = vec![0.0f32; 160_000];
        samples[0] = 1.0;
        samples[80_000] = 0.25;
        journal(&dir, &samples);
        let levels = preview_peaks(&dir, 160_000).unwrap();
        assert_eq!(
            levels.iter().map(|l| l.len()).collect::<Vec<_>>(),
            vec![10, 100, 1000]
        );
        // Loudest bucket normalises to 255; the quarter-level bucket to half
        // after the sqrt curve (sqrt(0.25) * 255, rounded).
        assert_eq!(levels[0][0], 255);
        assert_eq!(levels[0][5], 128);
        assert_eq!(levels[2][0], 255);
        assert_eq!(levels[2][500], 128);
        // Exactly the two spike buckets are non-zero at every one of the
        // three resolution levels (2 spikes x 3 levels).
        assert_eq!(levels.iter().flatten().filter(|&&b| b != 0).count(), 6);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn preview_peaks_silence_is_zero() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        journal(&dir, &vec![0.0f32; 16_000]);
        let levels = preview_peaks(&dir, 16_000).unwrap();
        assert_eq!(
            levels.iter().map(|l| l.len()).collect::<Vec<_>>(),
            vec![1, 10, 100]
        );
        assert!(levels.iter().flatten().all(|&b| b == 0));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn wave_slice_reads_only_the_requested_range() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        journal(&dir, &[0.0, 0.5, -0.5, 1.5, -2.0, 0.25]);
        let wav = wave_slice(&dir, 6, 4, 10).unwrap();
        assert_eq!(wav.len(), 44 + 4);
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 4);
        let pcm: Vec<i16> = wav[44..]
            .chunks(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(pcm, vec![-32767, 8191]);
        assert!(wave_slice(&dir, 6, 6, 1).is_err());
        assert!(wave_slice(&dir, 6, 0, 0).is_err());
        assert!(wave_slice(&dir, 6, 0, MAX_PREVIEW_CHUNK_SAMPLES + 1).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
