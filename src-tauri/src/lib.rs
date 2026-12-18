mod challenge_ui;
mod config;
mod matcher;
mod mcq;
mod platform;
mod server;
mod state;
mod stats;
mod typing;
mod voice;
mod watchdog;

use std::sync::Arc;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

use crate::config::{load_config, BlockedSite, McqQuestion, Passage, VoiceConfig};
use crate::mcq::McqOption;
use crate::state::{
    AppSnapshot, AppState, BulkAddMcqResult, BulkAddPassagesResult, BulkAddSitesResult,
    IssuedChallenge, McqAnswerResult,
};
use crate::stats::McqStatsReport;
use crate::typing::TypingEvaluation;
use crate::voice::ipa_aligner::AlignmentProgress;
use crate::voice::models::ModelStatus;
use crate::voice::VoiceStatusSnapshot;

#[tauri::command]
fn get_snapshot(state: State<'_, Arc<AppState>>) -> AppSnapshot {
    state.snapshot()
}

#[tauri::command]
fn add_blocked_site(
    state: State<'_, Arc<AppState>>,
    pattern: String,
) -> Result<BlockedSite, String> {
    state.add_blocked_site(&pattern)
}

#[tauri::command]
fn add_blocked_sites_bulk(
    state: State<'_, Arc<AppState>>,
    raw_input: String,
    batch_label: Option<String>,
) -> Result<BulkAddSitesResult, String> {
    state.add_blocked_sites_bulk(&raw_input, batch_label.as_deref())
}

#[tauri::command]
fn remove_blocked_site(state: State<'_, Arc<AppState>>, id: String) -> Result<(), String> {
    state.remove_blocked_site(&id)
}

#[tauri::command]
fn remove_blocked_site_batch(
    state: State<'_, Arc<AppState>>,
    batch_id: String,
) -> Result<usize, String> {
    state.remove_blocked_site_batch(&batch_id)
}

#[tauri::command]
fn remove_all_blocked_sites(state: State<'_, Arc<AppState>>) -> Result<usize, String> {
    state.remove_all_blocked_sites()
}

#[tauri::command]
fn add_passage(
    state: State<'_, Arc<AppState>>,
    title: String,
    text: String,
) -> Result<Passage, String> {
    state.add_passage(&title, &text)
}

#[tauri::command]
fn add_passages_bulk(
    state: State<'_, Arc<AppState>>,
    raw_input: String,
    batch_label: Option<String>,
) -> Result<BulkAddPassagesResult, String> {
    state.add_passages_bulk(&raw_input, batch_label.as_deref())
}

#[tauri::command]
fn update_passage(
    state: State<'_, Arc<AppState>>,
    id: String,
    title: String,
    text: String,
) -> Result<Passage, String> {
    state.update_passage(&id, &title, &text)
}

#[tauri::command]
fn remove_passage(state: State<'_, Arc<AppState>>, id: String) -> Result<(), String> {
    state.remove_passage(&id)
}

#[tauri::command]
fn remove_passage_batch(
    state: State<'_, Arc<AppState>>,
    batch_id: String,
) -> Result<usize, String> {
    state.remove_passage_batch(&batch_id)
}

#[tauri::command]
fn remove_all_passages(state: State<'_, Arc<AppState>>) -> Result<usize, String> {
    state.remove_all_passages()
}

#[tauri::command]
fn add_mcq_question(
    state: State<'_, Arc<AppState>>,
    question: String,
    options: Vec<McqOption>,
    explanation: String,
    batch_label: Option<String>,
) -> Result<McqQuestion, String> {
    state.add_mcq_question(&question, options, &explanation, batch_label.as_deref())
}

#[tauri::command]
fn add_mcq_questions_bulk(
    state: State<'_, Arc<AppState>>,
    raw_input: String,
    batch_label: Option<String>,
) -> Result<BulkAddMcqResult, String> {
    state.add_mcq_questions_bulk(&raw_input, batch_label.as_deref())
}

#[tauri::command]
fn remove_mcq_question(state: State<'_, Arc<AppState>>, id: String) -> Result<(), String> {
    state.remove_mcq_question(&id)
}

#[tauri::command]
fn remove_mcq_batch(
    state: State<'_, Arc<AppState>>,
    batch_id: String,
) -> Result<usize, String> {
    state.remove_mcq_batch(&batch_id)
}

#[tauri::command]
fn remove_all_mcq_questions(state: State<'_, Arc<AppState>>) -> Result<usize, String> {
    state.remove_all_mcq_questions()
}

#[tauri::command]
fn get_mcq_stats(
    state: State<'_, Arc<AppState>>,
    group: Option<String>,
    days: Option<u32>,
) -> McqStatsReport {
    state.get_mcq_stats(group.as_deref(), days.unwrap_or(30))
}

#[tauri::command]
fn reset_mcq_stats(
    state: State<'_, Arc<AppState>>,
    group: Option<String>,
) -> Result<usize, String> {
    state.reset_mcq_stats(group.as_deref())
}

#[tauri::command]
fn set_browser_watched(
    state: State<'_, Arc<AppState>>,
    browser_id: String,
    enabled: bool,
) -> Result<(), String> {
    state.set_browser_watched(&browser_id, enabled)
}

#[tauri::command]
fn set_autostart(state: State<'_, Arc<AppState>>, enabled: bool) -> Result<(), String> {
    state.set_autostart_config(enabled)
}

#[tauri::command]
fn complete_onboarding(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.complete_onboarding()
}

#[tauri::command]
fn lock_now(state: State<'_, Arc<AppState>>) {
    state.lock("manual");
}

#[tauri::command]
fn issue_challenge(state: State<'_, Arc<AppState>>) -> Result<IssuedChallenge, String> {
    state.issue_challenge()
}

#[tauri::command]
fn submit_mcq_answer(
    state: State<'_, Arc<AppState>>,
    challenge_id: String,
    selected_indices: Vec<usize>,
    duration_minutes: Option<u32>,
) -> Result<McqAnswerResult, String> {
    state.submit_mcq_answer(&challenge_id, selected_indices, duration_minutes)
}

#[tauri::command]
fn submit_challenge(
    state: State<'_, Arc<AppState>>,
    challenge_id: String,
    typed_text: String,
    duration_minutes: Option<u32>,
) -> Result<TypingEvaluation, String> {
    state.submit_challenge(&challenge_id, &typed_text, duration_minutes)
}

#[tauri::command]
fn open_challenge_url(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let url = format!("http://127.0.0.1:{}/challenge", state.server_port());
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .spawn()
            .map_err(|e| format!("Failed to open browser: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {}", e))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {}", e))?;
    }
    Ok(())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StartVoiceReadingResponse {
    device_name: String,
    progress: AlignmentProgress,
}

#[tauri::command]
async fn get_voice_status(state: State<'_, Arc<AppState>>) -> Result<VoiceStatusSnapshot, String> {
    let voice = state.voice_manager();
    tauri::async_runtime::spawn_blocking(move || voice.status_snapshot())
        .await
        .map_err(|e| format!("Failed reading voice status: {}", e))
}

#[tauri::command]
fn set_voice_config(
    state: State<'_, Arc<AppState>>,
    device_id: Option<String>,
    accuracy_percent: Option<u32>,
    preferred_mode: Option<String>,
) -> Result<VoiceConfig, String> {
    state.set_voice_config(device_id, accuracy_percent, preferred_mode)
}

#[tauri::command]
async fn download_voice_model(state: State<'_, Arc<AppState>>) -> Result<ModelStatus, String> {
    Ok(state.voice_manager().start_model_download(None))
}

#[tauri::command]
async fn download_gop_model(state: State<'_, Arc<AppState>>) -> Result<ModelStatus, String> {
    Ok(state.voice_manager().start_gop_download(None))
}

#[tauri::command]
async fn start_voice_reading(
    state: State<'_, Arc<AppState>>,
    challenge_id: String,
    duration_minutes: Option<u32>,
) -> Result<StartVoiceReadingResponse, String> {
    let app_state = Arc::clone(state.inner());
    let (device_name, progress) = tauri::async_runtime::spawn_blocking(move || {
        app_state.start_voice_reading(&challenge_id, duration_minutes)
    })
    .await
    .map_err(|e| format!("Voice session task failed: {}", e))??;
    Ok(StartVoiceReadingResponse {
        device_name,
        progress,
    })
}

#[tauri::command]
async fn stop_voice_reading(
    state: State<'_, Arc<AppState>>,
    challenge_id: Option<String>,
) -> Result<(), String> {
    let app_state = Arc::clone(state.inner());
    let _ = tauri::async_runtime::spawn_blocking(move || {
        app_state.stop_voice_reading(challenge_id.as_deref());
    })
    .await;
    Ok(())
}

#[tauri::command]
async fn start_mic_test(state: State<'_, Arc<AppState>>) -> Result<String, String> {
    let pref = state.voice_config().device_id;
    let voice = state.voice_manager();
    tauri::async_runtime::spawn_blocking(move || voice.start_mic_test(pref))
        .await
        .map_err(|e| format!("Mic test task failed: {}", e))?
}

#[tauri::command]
async fn stop_mic_test(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let voice = state.voice_manager();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        voice.stop_mic_test();
    })
    .await;
    Ok(())
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn setup_tray(app: &AppHandle, state: Arc<AppState>) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, "open", "Open Type Toll", true, None::<&str>)?;
    let lock_item = MenuItem::with_id(app, "lock", "Lock Now", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit Type Toll", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open_item, &lock_item, &quit_item])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Type Toll — Website Blocker")
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => show_main_window(app),
            "lock" => state.lock("tray_menu"),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "type_toll_lib=info".into());

    if !cfg!(debug_assertions) {
        let log_path = crate::config::log_file_path();
        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(meta) = std::fs::metadata(&log_path) {
            if meta.len() > 1_048_576 {
                let _ = std::fs::write(&log_path, b"");
            }
        }
        if let Ok(file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
        {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(file))
                .init();
            return;
        }
    }

    tracing_subscriber::fmt().with_env_filter(filter).init();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_logging();

    let cfg = load_config();
    let app_state = Arc::new(AppState::new(cfg));
    let start_minimized = std::env::args().any(|a| a == "--minimized");

    let managed_state = Arc::clone(&app_state);

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .manage(managed_state)
        .setup(move |app| {
            let handle = app.handle().clone();

            // Notify dashboard UI whenever backend state changes
            let emit_handle = handle.clone();
            app_state.set_ui_change_callback(move || {
                let _ = emit_handle.emit("state-changed", ());
            });

            // Start OS session/power/screen-lock hooks
            let hook_state = Arc::clone(&app_state);
            platform::start_session_and_power_hooks(Arc::new(move |reason| {
                hook_state.lock(reason);
            }));

            // Forward live voice events (word progress, auto-unlock, mic test, download progress)
            // directly to the Tauri desktop WebView UI
            let voice_emit_handle = handle.clone();
            let voice_mgr = app_state.voice_manager();
            tauri::async_runtime::spawn(async move {
                let mut rx = voice_mgr.subscribe();
                loop {
                    match rx.recv().await {
                        Ok(ev) => {
                            let _ = voice_emit_handle.emit("voice-event", &ev);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });

            // Start local HTTP + WebSocket server and heartbeat watchdog
            tauri::async_runtime::spawn({
                let server_state = Arc::clone(&app_state);
                let watchdog_state = Arc::clone(&app_state);
                async move {
                    server::spawn_local_server(server_state);
                    watchdog::spawn_watchdog_and_timer(watchdog_state);
                }
            });

            // Configure system tray
            setup_tray(&handle, Arc::clone(&app_state))?;

            if start_minimized {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window minimizes to the system tray so protection stays active
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            add_blocked_site,
            add_blocked_sites_bulk,
            remove_blocked_site,
            remove_blocked_site_batch,
            remove_all_blocked_sites,
            add_passage,
            add_passages_bulk,
            update_passage,
            remove_passage,
            remove_passage_batch,
            remove_all_passages,
            add_mcq_question,
            add_mcq_questions_bulk,
            remove_mcq_question,
            remove_mcq_batch,
            remove_all_mcq_questions,
            get_mcq_stats,
            reset_mcq_stats,
            set_browser_watched,
            set_autostart,
            complete_onboarding,
            lock_now,
            issue_challenge,
            submit_mcq_answer,
            submit_challenge,
            open_challenge_url,
            get_voice_status,
            set_voice_config,
            download_voice_model,
            download_gop_model,
            start_voice_reading,
            stop_voice_reading,
            start_mic_test,
            stop_mic_test,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Type Toll");
}
