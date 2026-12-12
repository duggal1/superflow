use crate::storage::{R, err};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::AppHandle;
static SHORTCUT_ARMED: AtomicBool = AtomicBool::new(false);
static SHORTCUT_DOWN: AtomicBool = AtomicBool::new(false);
pub fn arm_shortcut() {
    SHORTCUT_DOWN.store(false, Ordering::Release);
    SHORTCUT_ARMED.store(true, Ordering::Release);
}
use std::{
    ffi::CString,
    sync::{Arc, OnceLock, mpsc},
    time::Duration,
};
static RUNTIME: OnceLock<Arc<crate::session::Runtime>> = OnceLock::new();
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn superflow_insert(target: i32, text: *const std::ffi::c_char) -> i32;
    fn superflow_verify_insert() -> i32;
    fn superflow_notch(phase: i32, level: f32);
    fn superflow_feedback(data: *const u8, len: usize, volume: f32);
    fn superflow_install_hotkey(callback: extern "C" fn(i32, i32, f64)) -> i32;
}
extern "C" fn hotkey(down: i32, target: i32, latency_ms: f64) {
    static OWNS: AtomicBool = AtomicBool::new(false);
    if let Some(r) = RUNTIME.get() {
        if SHORTCUT_ARMED.load(Ordering::Acquire) {
            if down == 1 && target == 0 {
                SHORTCUT_DOWN.store(true, Ordering::Release);
                return;
            }
            if down == 0 && SHORTCUT_DOWN.swap(false, Ordering::AcqRel) {
                SHORTCUT_ARMED.store(false, Ordering::Release);
                if let Err(e) = r.store.set("shortcut_verified", "true") {
                    r.report_error(e)
                } else {
                    r.shortcut_verified()
                }
                return;
            }
        }
        let r = r.clone();
        if down == 1 {
            if target != 0
                && r.store
                    .setting("onboarding")
                    .is_ok_and(|v| v.as_deref() == Some("true"))
            {
                #[cfg(target_os = "macos")]
                unsafe {
                    superflow_feedback(std::ptr::null(), 0, 0.)
                }
                match r.start_with_trigger_latency(
                    crate::session::Purpose::External(target),
                    latency_ms,
                ) {
                    Ok(()) => OWNS.store(true, Ordering::Release),
                    Err(e) => r.report_error(e),
                }
            }
        } else if OWNS.swap(false, Ordering::AcqRel) {
            let _ = r.stop();
        }
    }
}
pub fn register(app: &AppHandle, runtime: Arc<crate::session::Runtime>) -> R<()> {
    RUNTIME
        .set(runtime)
        .map_err(|_| "Runtime already registered".to_string())?;
    if crate::state(2) == "granted" {
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = refresh_hotkey(&app) {
                if let Some(r) = RUNTIME.get() {
                    r.report_error(e)
                }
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
pub fn make_wave(dir: &std::path::Path, samples: u64, path: &std::path::Path) -> R<()> {
    use std::io::Write;
    let bytes =
        u32::try_from(samples.checked_mul(2).ok_or("Audio length overflow")?).map_err(err)?;
    let total = bytes.checked_add(36).ok_or("Audio file exceeds WAV size")?;
    let mut pcm = std::fs::File::open(dir.join("audio.asr.f32le")).map_err(err)?;
    let tmp = path.with_extension("tmp");
    let mut out = std::fs::File::create(&tmp).map_err(err)?;
    out.write_all(b"RIFF")
        .and_then(|_| out.write_all(&total.to_le_bytes()))
        .and_then(|_| out.write_all(b"WAVEfmt "))
        .map_err(err)?;
    for v in [16u32, 0x00010001, 16000, 32000, 0x00100002] {
        out.write_all(&v.to_le_bytes()).map_err(err)?;
    }
    out.write_all(b"data")
        .and_then(|_| out.write_all(&bytes.to_le_bytes()))
        .map_err(err)?;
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
    out.sync_all().map_err(err)?;
    drop(out);
    std::fs::rename(tmp, path).map_err(err)?;
    Ok(())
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
