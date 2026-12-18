use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::challenge_ui::CHALLENGE_HTML;
use crate::state::AppState;

fn is_local_origin(headers: &HeaderMap, port: u16) -> bool {
    let Some(origin) = headers.get("origin").and_then(|v| v.to_str().ok()) else {
        // Same-origin GET requests often omit Origin; verify Sec-Fetch-Site if present
        if let Some(sfs) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
            return sfs == "same-origin" || sfs == "none";
        }
        return true;
    };
    origin == format!("http://127.0.0.1:{}", port) || origin == format!("http://localhost:{}", port)
}

fn is_extension_or_local_origin(headers: &HeaderMap, port: u16) -> bool {
    let Some(origin) = headers.get("origin").and_then(|v| v.to_str().ok()) else {
        return true;
    };
    // Firefox intentionally sends `Origin: null` for moz-extension WebSockets
    // (Bug 1607936) to avoid leaking the per-install extension UUID.
    origin == "null"
        || origin.starts_with("chrome-extension://")
        || origin.starts_with("moz-extension://")
        || origin.starts_with("extension://")
        || origin == format!("http://127.0.0.1:{}", port)
        || origin == format!("http://localhost:{}", port)
}

async fn get_challenge_page() -> Response {
    let mut res = Html(CHALLENGE_HTML).into_response();
    let headers = res.headers_mut();
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static(
            "default-src 'self' 'unsafe-inline'; connect-src 'self' ws://127.0.0.1:* ws://localhost:*; frame-ancestors 'none'",
        ),
    );
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert("cache-control", HeaderValue::from_static("no-store"));
    res
}

async fn api_health(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let mut res = Json(json!({
        "ok": true,
        "locked": state.is_locked(),
        "port": state.server_port(),
    }))
    .into_response();
    res.headers_mut().insert(
        "access-control-allow-origin",
        HeaderValue::from_static("*"),
    );
    res
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeartbeatRequest {
    browser: String,
    #[serde(default)]
    version: String,
}

async fn api_heartbeat(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: String,
) -> Response {
    if !is_extension_or_local_origin(&headers, state.server_port()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden origin" })),
        )
            .into_response();
    }

    let Ok(req) = serde_json::from_str::<HeartbeatRequest>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Invalid heartbeat payload" })),
        )
            .into_response();
    };

    state.record_heartbeat(&req.browser, &req.version);
    let mut res = Json(state.sync_payload()).into_response();
    res.headers_mut().insert(
        "access-control-allow-origin",
        HeaderValue::from_static("*"),
    );
    res.headers_mut().insert(
        "cache-control",
        HeaderValue::from_static("no-store"),
    );
    res
}

async fn api_challenge(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !is_local_origin(&headers, state.server_port()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden origin" })),
        );
    }

    match state.issue_challenge() {
        Ok(challenge) => {
            let mut val = serde_json::to_value(&challenge).unwrap_or_else(|_| json!({}));
            if let Some(obj) = val.as_object_mut() {
                obj.insert("currentlyUnlocked".into(), json!(!state.is_locked()));
                obj.insert("remainingSeconds".into(), json!(state.remaining_seconds()));
                obj.insert(
                    "maxMinutesPerUnlock".into(),
                    json!(crate::state::MAX_MINUTES_PER_UNLOCK),
                );
            }
            (StatusCode::OK, Json(val))
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct McqAnswerRequest {
    challenge_id: String,
    #[serde(default)]
    selected_indices: Vec<usize>,
    selected_index: Option<usize>,
    duration_minutes: Option<u32>,
}

async fn api_mcq_answer(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<McqAnswerRequest>,
) -> impl IntoResponse {
    if !is_local_origin(&headers, state.server_port()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden origin" })),
        );
    }

    let indices = if !body.selected_indices.is_empty() {
        body.selected_indices
    } else if let Some(idx) = body.selected_index {
        vec![idx]
    } else {
        Vec::new()
    };

    match state.submit_mcq_answer(&body.challenge_id, indices, body.duration_minutes) {
        Ok(res) => (StatusCode::OK, Json(json!(res))),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnlockRequest {
    challenge_id: String,
    typed_text: String,
    duration_minutes: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UnlockResponse {
    unlocked: bool,
    added_minutes: u32,
    remaining_seconds: Option<i64>,
    evaluation: crate::typing::TypingEvaluation,
}

async fn api_unlock(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<UnlockRequest>,
) -> impl IntoResponse {
    if !is_local_origin(&headers, state.server_port()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden origin" })),
        );
    }

    let clamped_mins = body
        .duration_minutes
        .unwrap_or(crate::state::MAX_MINUTES_PER_UNLOCK)
        .clamp(1, crate::state::MAX_MINUTES_PER_UNLOCK);

    match state.submit_challenge(&body.challenge_id, &body.typed_text, Some(clamped_mins)) {
        Ok(eval) => {
            let unlocked = eval.passed;
            (
                StatusCode::OK,
                Json(json!(UnlockResponse {
                    unlocked,
                    added_minutes: if unlocked { clamped_mins } else { 0 },
                    remaining_seconds: state.remaining_seconds(),
                    evaluation: eval,
                })),
            )
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

async fn api_lock(State(state): State<Arc<AppState>>, headers: HeaderMap) -> impl IntoResponse {
    if !is_extension_or_local_origin(&headers, state.server_port()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden origin" })),
        );
    }
    state.lock("manual_api");
    (StatusCode::OK, Json(json!({ "locked": true })))
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ClientWsMessage {
    Heartbeat {
        browser: String,
        #[serde(default)]
        version: String,
    },
    Lock,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if !is_extension_or_local_origin(&headers, state.server_port()) {
        return (StatusCode::FORBIDDEN, "Forbidden origin").into_response();
    }
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();
    let mut sync_rx = state.subscribe_sync();

    // Send initial lock state + rules immediately on connect
    if let Ok(initial) = serde_json::to_string(&state.sync_payload()) {
        if sender.send(Message::Text(initial.into())).await.is_err() {
            return;
        }
    }

    let send_task = tokio::spawn(async move {
        while let Ok(payload) = sync_rx.recv().await {
            if let Ok(text) = serde_json::to_string(&payload) {
                if sender.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    let recv_state = Arc::clone(&state);
    let recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            match msg {
                Message::Text(txt) => {
                    if let Ok(parsed) = serde_json::from_str::<ClientWsMessage>(&txt) {
                        match parsed {
                            ClientWsMessage::Heartbeat { browser, version } => {
                                recv_state.record_heartbeat(&browser, &version);
                            }
                            ClientWsMessage::Lock => {
                                recv_state.lock("extension_popup");
                            }
                        }
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    });

    tokio::select! {
        _ = send_task => {},
        _ = recv_task => {},
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VoiceStartRequest {
    challenge_id: String,
    duration_minutes: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VoiceStopRequest {
    challenge_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VoiceConfigRequest {
    device_id: Option<String>,
    accuracy_percent: Option<u32>,
    preferred_mode: Option<String>,
}

async fn api_voice_status(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !is_local_origin(&headers, state.server_port()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden origin" })),
        );
    }
    let voice = state.voice_manager();
    let status = tokio::task::spawn_blocking(move || voice.status_snapshot())
        .await
        .unwrap_or_else(|_| state.voice_manager().status_snapshot());
    (
        StatusCode::OK,
        Json(json!({
            "status": status,
            "voiceConfig": state.voice_config(),
        })),
    )
}

async fn api_voice_download(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !is_local_origin(&headers, state.server_port()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden origin" })),
        );
    }
    let status = state.voice_manager().start_model_download(None);
    (StatusCode::OK, Json(json!(status)))
}

async fn api_voice_download_gop(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !is_local_origin(&headers, state.server_port()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden origin" })),
        );
    }
    let status = state.voice_manager().start_gop_download(None);
    (StatusCode::OK, Json(json!(status)))
}

async fn api_voice_config(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<VoiceConfigRequest>,
) -> impl IntoResponse {
    if !is_local_origin(&headers, state.server_port()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden origin" })),
        );
    }
    match state.set_voice_config(body.device_id, body.accuracy_percent, body.preferred_mode) {
        Ok(cfg) => (StatusCode::OK, Json(json!(cfg))),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

async fn api_voice_start(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<VoiceStartRequest>,
) -> impl IntoResponse {
    if !is_local_origin(&headers, state.server_port()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden origin" })),
        );
    }
    let st = Arc::clone(&state);
    let cid = body.challenge_id;
    let mins = body.duration_minutes;
    let res = tokio::task::spawn_blocking(move || st.start_voice_reading(&cid, mins)).await;
    match res {
        Ok(Ok((device_name, progress))) => (
            StatusCode::OK,
            Json(json!({
                "deviceName": device_name,
                "progress": progress,
            })),
        ),
        Ok(Err(err)) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("Voice task failed: {}", e) })),
        ),
    }
}

async fn api_voice_stop(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<VoiceStopRequest>,
) -> impl IntoResponse {
    if !is_local_origin(&headers, state.server_port()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden origin" })),
        );
    }
    let st = Arc::clone(&state);
    let cid = body.challenge_id;
    let _ = tokio::task::spawn_blocking(move || st.stop_voice_reading(cid.as_deref())).await;
    (StatusCode::OK, Json(json!({ "stopped": true })))
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum VoiceWsClientMsg {
    #[serde(rename_all = "camelCase")]
    Bind { challenge_id: String },
}

async fn ws_voice_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if !is_local_origin(&headers, state.server_port()) {
        return (StatusCode::FORBIDDEN, "Forbidden origin").into_response();
    }
    ws.on_upgrade(move |socket| handle_voice_ws(socket, state))
}

async fn handle_voice_ws(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();
    let voice = state.voice_manager();
    let mut rx = voice.subscribe();

    // Send initial model + device status on connect
    let init_payload = json!({
        "type": "init",
        "status": voice.status_snapshot(),
        "voiceConfig": state.voice_config(),
    });
    if let Ok(text) = serde_json::to_string(&init_payload) {
        if sender.send(Message::Text(text.into())).await.is_err() {
            return;
        }
    }

    let bound_challenge: Arc<std::sync::Mutex<Option<String>>> =
        Arc::new(std::sync::Mutex::new(None));
    let bound_recv = Arc::clone(&bound_challenge);

    let send_task = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let Ok(text) = serde_json::to_string(&ev) {
                        if sender.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            match msg {
                Message::Text(txt) => {
                    if let Ok(VoiceWsClientMsg::Bind { challenge_id }) =
                        serde_json::from_str::<VoiceWsClientMsg>(&txt)
                    {
                        if let Ok(mut g) = bound_recv.lock() {
                            *g = Some(challenge_id);
                        }
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    });

    tokio::select! {
        _ = send_task => {},
        _ = recv_task => {},
    }

    // If the browser tab owning an active voice session closes, release the microphone right away!
    let bound_cid = bound_challenge.lock().ok().and_then(|g| g.clone());
    if let Some(cid) = bound_cid {
        state.stop_voice_reading(Some(&cid));
    }
}

fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/challenge", get(get_challenge_page))
        .route("/api/health", get(api_health))
        .route("/api/heartbeat", post(api_heartbeat))
        .route("/api/challenge", get(api_challenge))
        .route("/api/mcq-answer", post(api_mcq_answer))
        .route("/api/unlock", post(api_unlock))
        .route("/api/lock", post(api_lock))
        .route("/api/voice/status", get(api_voice_status))
        .route("/api/voice/download", post(api_voice_download))
        .route("/api/voice/download-gop", post(api_voice_download_gop))
        .route("/api/voice/config", post(api_voice_config))
        .route("/api/voice/start", post(api_voice_start))
        .route("/api/voice/stop", post(api_voice_stop))
        .route("/ws", get(ws_handler))
        .route("/ws/voice", get(ws_voice_handler))
        .with_state(state)
}

/// Spread across distinct port bands so a single Windows Hyper-V/HNS dynamic
/// NAT reservation block (e.g. 45000-487xx) cannot swallow every port.
pub const FALLBACK_SERVER_PORTS: &[u16] = &[47823, 17823, 27823, 37823, 18723];

fn candidate_ports(preferred: u16) -> Vec<u16> {
    let mut ports = Vec::with_capacity(FALLBACK_SERVER_PORTS.len() + 1);
    if preferred > 0 {
        ports.push(preferred);
    }
    for &p in FALLBACK_SERVER_PORTS {
        if !ports.contains(&p) {
            ports.push(p);
        }
    }
    ports
}

async fn bind_first_available_port(preferred: u16) -> Result<(tokio::net::TcpListener, u16), String> {
    let ports = candidate_ports(preferred);
    let mut errors = Vec::new();
    for port in ports {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        match tokio::net::TcpListener::bind(addr).await {
            Ok(listener) => {
                if port != preferred {
                    tracing::warn!(
                        "Preferred port {} unavailable; bound fallback local server on http://{}",
                        preferred,
                        addr
                    );
                }
                return Ok((listener, port));
            }
            Err(e) => {
                tracing::warn!("Could not bind local server on {}: {}", addr, e);
                errors.push(format!("{}: {}", port, e));
            }
        }
    }
    Err(format!(
        "Failed to bind local server on any candidate port ({})",
        errors.join("; ")
    ))
}

pub fn spawn_local_server(state: Arc<AppState>) {
    let preferred_port = state.configured_server_port();
    tokio::spawn(async move {
        let mut backoff = Duration::from_secs(1);
        const MAX_BACKOFF: Duration = Duration::from_secs(10);

        loop {
            match bind_first_available_port(preferred_port).await {
                Ok((listener, bound_port)) => {
                    backoff = Duration::from_secs(1);
                    state.set_server_listening(true, Some(bound_port), None);
                    tracing::info!(
                        "Type Toll local server listening on http://127.0.0.1:{}",
                        bound_port
                    );

                    let app = build_router(Arc::clone(&state));
                    if let Err(e) = axum::serve(listener, app).await {
                        let msg = format!("Local server exited with error: {}", e);
                        tracing::error!("{}", msg);
                        state.set_server_listening(false, None, Some(msg));
                    } else {
                        let msg = "Local server stopped unexpectedly".to_string();
                        tracing::warn!("{}", msg);
                        state.set_server_listening(false, None, Some(msg));
                    }
                }
                Err(msg) => {
                    tracing::error!("{}", msg);
                    state.set_server_listening(false, None, Some(msg));
                }
            }

            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(MAX_BACKOFF);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_checks_allow_firefox_null_and_extensions_but_block_web_sites() {
        let mut h = HeaderMap::new();
        h.insert("origin", HeaderValue::from_static("null"));
        assert!(is_extension_or_local_origin(&h, 47823));
        assert!(!is_local_origin(&h, 47823));

        h.insert("origin", HeaderValue::from_static("moz-extension://abc"));
        assert!(is_extension_or_local_origin(&h, 47823));

        h.insert("origin", HeaderValue::from_static("chrome-extension://xyz"));
        assert!(is_extension_or_local_origin(&h, 47823));

        h.insert("origin", HeaderValue::from_static("https://evil.example.com"));
        assert!(!is_extension_or_local_origin(&h, 47823));
        assert!(!is_local_origin(&h, 47823));
    }

    #[test]
    fn candidate_ports_puts_preferred_first_without_duplicates() {
        assert_eq!(candidate_ports(47823), vec![47823, 17823, 27823, 37823, 18723]);
        assert_eq!(
            candidate_ports(12345),
            vec![12345, 47823, 17823, 27823, 37823, 18723]
        );
        assert_eq!(candidate_ports(17823), vec![17823, 47823, 27823, 37823, 18723]);
    }
}
