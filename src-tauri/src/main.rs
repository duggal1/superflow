mod audio;
mod audio_publication;
mod audio_spool;
mod capture;
mod inference;
mod models;
mod native;
mod normalization;
mod session;
mod session_audio;
mod storage;
use serde::Serialize;
use session::{Purpose, Runtime, Snapshot};
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn superflow_permission_status(kind: i32) -> i32;
    fn superflow_request_permission(kind: i32, settings: i32) -> i32;
}
use native::Permissions;
#[derive(Serialize)]
struct AppError {
    code: &'static str,
    message: String,
    request_id: String,
}
fn error(code: &'static str, message: &'static str) -> AppError {
    AppError {
        code,
        message: message.into(),
        request_id: uuid::Uuid::new_v4().to_string(),
    }
}
fn state(kind: i32) -> &'static str {
    #[cfg(target_os = "macos")]
    {
        native::permission_name(unsafe { superflow_permission_status(kind) })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = kind;
        "unknown"
    }
}
#[tauri::command]
fn permission_status() -> Permissions {
    Permissions {
        microphone: state(0),
        accessibility: state(1),
        input_monitoring: state(2),
    }
}
#[tauri::command]
async fn request_permission(
    app: AppHandle,
    permission: String,
    settings: bool,
) -> Result<(), AppError> {
    let kind = match permission.as_str() {
        "microphone" => 0,
        "accessibility" => 1,
        "inputMonitoring" => 2,
        _ => return Err(error("invalid_permission", "Unknown permission.")),
    };
    #[cfg(target_os = "macos")]
    {
        // Duplicate clicks coalesce: a second request for the same permission
        // while one is in flight returns immediately instead of re-prompting.
        // The bounded main-thread wait runs on a blocking thread, never on the
        // async runtime; Swift returns after initiating (prompt shown or pane
        // open started), so this normally settles in milliseconds.
        match native::begin_permission_request(kind) {
            None => Ok(()),
            Some(_guard) => {
                match tauri::async_runtime::spawn_blocking(move || {
                    let (tx, rx) = std::sync::mpsc::sync_channel(1);
                    app.run_on_main_thread(move || {
                        let _ = tx.send(unsafe {
                            superflow_request_permission(kind, if settings { 1 } else { 0 })
                        });
                    })
                    .map_err(|e| e.to_string())?;
                    let code = rx
                        .recv_timeout(native::PERMISSION_REQUEST_TIMEOUT)
                        .map_err(|_| "Permission request timed out.".to_string())?;
                    native::permission_request_outcome(code)
                })
                .await
                {
                    Ok(result) => result.map_err(|message| AppError {
                        code: "permission_request_failed",
                        message,
                        request_id: uuid::Uuid::new_v4().to_string(),
                    }),
                    Err(_) => Err(AppError {
                        code: "permission_request_failed",
                        message: "Permission request did not complete.".into(),
                        request_id: uuid::Uuid::new_v4().to_string(),
                    }),
                }
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, kind, settings);
        Err(error(
            "unsupported_platform",
            "Permission setup requires macOS.",
        ))
    }
}
fn command<T>(r: Result<T, String>) -> Result<T, AppError> {
    r.map_err(|message| AppError {
        code: "runtime_error",
        message,
        request_id: uuid::Uuid::new_v4().to_string(),
    })
}
#[tauri::command]
fn snapshot(runtime: State<'_, Arc<Runtime>>) -> Result<Snapshot, AppError> {
    command(runtime.snapshot())
}
#[tauri::command]
fn prepare_models(runtime: State<'_, Arc<Runtime>>) -> Result<(), AppError> {
    command(runtime.prepare(true))
}
#[tauri::command]
fn begin_dictation(runtime: State<'_, Arc<Runtime>>, practice: bool) -> Result<(), AppError> {
    command(runtime.inner().start(if practice {
        Purpose::Practice
    } else {
        Purpose::Local
    }))
}
#[tauri::command]
fn end_dictation(runtime: State<'_, Arc<Runtime>>) -> Result<(), AppError> {
    command(runtime.stop())
}
#[tauri::command]
fn history(
    runtime: State<'_, Arc<Runtime>>,
    offset: u32,
    query: String,
) -> Result<Vec<storage::Entry>, AppError> {
    command(runtime.history(offset, &query))
}
#[tauri::command]
fn stats(runtime: State<'_, Arc<Runtime>>) -> Result<(i64, i64), AppError> {
    command(runtime.store.stats())
}
#[tauri::command]
fn setup_complete(runtime: State<'_, Arc<Runtime>>) -> Result<bool, AppError> {
    command(
        runtime
            .store
            .setting("onboarding")
            .map(|v| v.as_deref() == Some("true")),
    )
}
#[tauri::command]
async fn finish_setup(runtime: State<'_, Arc<Runtime>>, app: AppHandle) -> Result<(), AppError> {
    command((|| {
        if runtime.snapshot()?.engine != "ready"
            || state(0) != "granted"
            || state(1) != "granted"
            || state(2) != "granted"
            || runtime.store.setting("practice_passed")?.as_deref() != Some("true")
            || runtime.store.setting("shortcut_verified")?.as_deref() != Some("true")
        {
            return Err(
                "Finish permissions, model setup, shortcut verification and practice first".into(),
            );
        }
        native::refresh_hotkey(&app)?;
        runtime.store.set("onboarding", "true")
    })())
}
#[tauri::command]
async fn copy_text(app: AppHandle, text: String) -> Result<(), AppError> {
    if text.len() > 1024 * 1024 {
        return command(Err("Text exceeds clipboard limit".into()));
    }
    command(native::copy(&app, &text))
}
#[tauri::command]
async fn play_audio(
    runtime: State<'_, Arc<Runtime>>,
    id: String,
    app: AppHandle,
) -> Result<(), AppError> {
    command(runtime.play_audio(&id, &app))
}
#[tauri::command]
fn recover_session(runtime: State<'_, Arc<Runtime>>, id: String) -> Result<(), AppError> {
    command(runtime.inner().recover(&id))
}
#[tauri::command]
fn remove_word(runtime: State<'_, Arc<Runtime>>, spoken: String) -> Result<(), AppError> {
    command(runtime.store.remove_word(&spoken))
}
#[tauri::command]
fn dictionary(runtime: State<'_, Arc<Runtime>>) -> Result<Vec<(String, String)>, AppError> {
    command(runtime.store.dictionary())
}
#[tauri::command]
fn add_word(
    runtime: State<'_, Arc<Runtime>>,
    spoken: String,
    canonical: String,
) -> Result<(), AppError> {
    command(runtime.store.add_word(&spoken, &canonical))
}
#[tauri::command]
fn sound_volume(runtime: State<'_, Arc<Runtime>>) -> Result<u8, AppError> {
    command(runtime.store.setting("sound_volume").and_then(|v| match v {
        Some(s) => s.parse::<u8>().map_err(crate::storage::err).and_then(|n| {
            if n <= 100 {
                Ok(n)
            } else {
                Err("Invalid saved sound volume".into())
            }
        }),
        None => Ok(100),
    }))
}
#[tauri::command]
fn set_sound_volume(
    app: AppHandle,
    runtime: State<'_, Arc<Runtime>>,
    volume: u8,
) -> Result<(), AppError> {
    if volume > 100 {
        return Err(error("invalid_volume", "Volume must be 0–100."));
    }
    command(runtime.store.set("sound_volume", &volume.to_string()))?;
    if volume == 0 {
        native::stop_feedback(&app)
    }
    Ok(())
}
#[tauri::command]
fn sound_enabled(runtime: State<'_, Arc<Runtime>>) -> Result<bool, AppError> {
    command(
        runtime
            .store
            .setting("sound")
            .map(|v| v.as_deref() != Some("false")),
    )
}
#[tauri::command]
fn set_sound(
    app: AppHandle,
    runtime: State<'_, Arc<Runtime>>,
    enabled: bool,
) -> Result<(), AppError> {
    command(
        runtime
            .store
            .set("sound", if enabled { "true" } else { "false" }),
    )?;
    if !enabled {
        native::stop_feedback(&app)
    }
    Ok(())
}
#[tauri::command]
fn asr_language(runtime: State<'_, Arc<Runtime>>) -> Result<String, AppError> {
    command(runtime.store.setting("asr_language").map(|v| {
        inference::AsrLanguage::parse(v.as_deref())
            .as_str()
            .to_string()
    }))
}
#[tauri::command]
fn set_asr_language(
    runtime: State<'_, Arc<Runtime>>,
    language: String,
) -> Result<String, AppError> {
    match language.as_str() {
        "en" | "auto" | "hi" | "hinglish" => {
            command(runtime.store.set("asr_language", &language))?;
            Ok(language)
        }
        _ => Err(error(
            "invalid_language",
            "Language must be en, auto, hi or hinglish.",
        )),
    }
}
#[tauri::command]
fn legacy_status(runtime: State<'_, Arc<Runtime>>) -> Result<String, AppError> {
    command(
        runtime
            .store
            .setting("legacy_import")
            .map(|v| v.unwrap_or_else(|| "not_found".into())),
    )
}
#[tauri::command]
async fn arm_shortcut(runtime: State<'_, Arc<Runtime>>, app: AppHandle) -> Result<(), AppError> {
    command((|| {
        if state(1) != "granted" || state(2) != "granted" {
            return Err("Grant shortcut permissions first".into());
        }
        native::refresh_hotkey(&app)?;
        runtime.store.set("shortcut_verified", "false")?;
        native::arm_shortcut();
        Ok(())
    })())
}
#[tauri::command]
async fn repair_shortcut(app: AppHandle, runtime: State<'_, Arc<Runtime>>) -> Result<(), AppError> {
    command((|| {
        if runtime.snapshot()?.phase == "recording" || runtime.snapshot()?.phase == "starting" {
            return Err("Finish recording before repairing shortcut".into());
        }
        if state(1) != "granted" || state(2) != "granted" {
            return Err("Grant shortcut permissions first".into());
        }
        native::refresh_hotkey(&app)
    })())
}
#[tauri::command]
fn shortcut_verified(runtime: State<'_, Arc<Runtime>>) -> Result<bool, AppError> {
    command(
        runtime
            .store
            .setting("shortcut_verified")
            .map(|v| v.as_deref() == Some("true")),
    )
}
/// Resolve a previewable session: uuid-scoped id (no path traversal), a
/// finished store row, and the fsynced checkpoint sample count. Shared by
/// every preview command below.
fn preview_dir(
    app: &AppHandle,
    runtime: &Runtime,
    id: &str,
) -> Result<(std::path::PathBuf, u64), String> {
    let id = uuid::Uuid::parse_str(id).map_err(storage::err)?.to_string();
    let row = runtime.store.get_entry(&id)?;
    if ["recording", "processing", "inserting"].contains(&row.status.as_str()) {
        return Err("Wait until recording ends".into());
    }
    let dir = app
        .path()
        .app_data_dir()
        .map_err(storage::err)?
        .join("sessions")
        .join(&id);
    let samples = audio_spool::checkpoint(&dir)?;
    if samples == 0 {
        return Err("No audio was saved for this dictation".into());
    }
    Ok((dir, samples))
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewInfo {
    samples: u64,
    sample_rate: u64,
    duration_seconds: f64,
    /// Multiresolution peak levels, coarse to fine (see `native::PEAK_SPECS`).
    peaks: Vec<Vec<u8>>,
}
/// Bounded preview metadata: total length plus Rust-precomputed peaks for
/// every length of recording, with no audio bytes transferred.
#[tauri::command]
async fn session_preview(
    app: AppHandle,
    runtime: State<'_, Arc<Runtime>>,
    id: String,
) -> Result<PreviewInfo, AppError> {
    command((|| {
        let (dir, samples) = preview_dir(&app, &runtime, &id)?;
        Ok(PreviewInfo {
            samples,
            sample_rate: 16_000,
            duration_seconds: samples as f64 / 16_000.0,
            peaks: native::preview_peaks(&dir, samples)?,
        })
    })())
}
/// One bounded slice of a session's audio as a standalone WAV, scoped to the
/// session id and clamped to the checkpointed prefix. The webview seeks by
/// requesting the chunk that holds the target position, at any length.
#[tauri::command]
async fn session_audio_chunk(
    app: AppHandle,
    runtime: State<'_, Arc<Runtime>>,
    id: String,
    start_sample: u64,
    sample_count: u64,
) -> Result<tauri::ipc::Response, AppError> {
    command((|| {
        let (dir, samples) = preview_dir(&app, &runtime, &id)?;
        native::wave_slice(&dir, samples, start_sample, sample_count).map(tauri::ipc::Response::new)
    })())
}
/// Legacy whole-file preview WAV, kept for compatibility with older webviews.
/// Capped at ten minutes; the current preview uses `session_preview` +
/// `session_audio_chunk` above and never needs this path for long sessions.
const PREVIEW_MAX_SAMPLES: u64 = 16_000 * 60 * 10;
#[tauri::command]
async fn session_audio(
    app: AppHandle,
    runtime: State<'_, Arc<Runtime>>,
    id: String,
) -> Result<tauri::ipc::Response, AppError> {
    command((|| {
        let (dir, samples) = preview_dir(&app, &runtime, &id)?;
        if samples > PREVIEW_MAX_SAMPLES {
            return Err("Recording too long to preview".into());
        }
        native::wave_bytes(&dir, samples).map(tauri::ipc::Response::new)
    })())
}
#[derive(Serialize)]
struct Overview {
    dictations: i64,
    words: u64,
    samples: i64,
    /// `[started_at, words, samples]` for completed dictations in the window.
    recent: Vec<(String, u64, i64)>,
}
#[tauri::command]
fn overview(runtime: State<'_, Arc<Runtime>>, days: u32) -> Result<Overview, AppError> {
    command(runtime.store.overview(days.min(31)).map(|o| Overview {
        dictations: o.dictations,
        words: o.words,
        samples: o.samples,
        recent: o.recent,
    }))
}
#[tauri::command]
fn hands_free() -> bool {
    native::hands_free()
}
#[tauri::command]
fn set_hands_free(runtime: State<'_, Arc<Runtime>>, enabled: bool) -> Result<(), AppError> {
    command(
        runtime
            .store
            .set("hands_free", if enabled { "true" } else { "false" }),
    )?;
    native::set_hands_free(enabled);
    Ok(())
}
#[tauri::command]
fn hotkey_state() -> &'static str {
    native::hotkey_state()
}
#[tauri::command]
async fn watch_permissions(app: AppHandle, fast: bool) -> Result<(), AppError> {
    // native::watch_permissions waits (bounded) for the main thread; keep that
    // wait off the async runtime.
    match tauri::async_runtime::spawn_blocking(move || native::watch_permissions(&app, fast)).await
    {
        Ok(result) => command(result),
        Err(e) => Err(AppError {
            code: "runtime_error",
            message: format!("Permission watch did not complete: {e}"),
            request_id: uuid::Uuid::new_v4().to_string(),
        }),
    }
}
fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let root = app.path().app_data_dir()?;
            let runtime =
                Runtime::new(root, app.handle().clone()).map_err(std::io::Error::other)?;
            app.manage(runtime.clone());
            native::register(app.handle(), runtime).map_err(std::io::Error::other)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            permission_status,
            request_permission,
            snapshot,
            prepare_models,
            begin_dictation,
            end_dictation,
            history,
            stats,
            setup_complete,
            finish_setup,
            dictionary,
            add_word,
            copy_text,
            play_audio,
            recover_session,
            remove_word,
            sound_enabled,
            set_sound,
            asr_language,
            set_asr_language,
            sound_volume,
            set_sound_volume,
            legacy_status,
            arm_shortcut,
            shortcut_verified,
            repair_shortcut,
            session_audio,
            session_preview,
            session_audio_chunk,
            overview,
            hands_free,
            set_hands_free,
            hotkey_state,
            watch_permissions
        ])
        .build(tauri::generate_context!())
        .expect("Superflow runtime failed")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit)
                && let Some(runtime) = app.try_state::<Arc<Runtime>>()
            {
                runtime.shutdown();
            }
        });
}
