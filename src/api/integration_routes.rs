// src/api/integration_routes.rs
use crate::auth::{AppState, RequireAdmin};
use axum::{
    extract::State,
    http::StatusCode,
    Json,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

#[derive(Debug, Deserialize, ToSchema)]
pub struct PlexTestRequest {
    pub url: String,
    pub token: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct IntegrationTestResponse {
    pub success: bool,
    pub message: String,
    pub server_name: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PlexRefreshRequest {
    pub url: String,
    pub token: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TraktTestRequest {
    pub client_id: String,
    pub access_token: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TestNotificationRequest {
    /// The `NotificationTarget.id` to test — one config can now have multiple targets of the
    /// same channel type, so this replaces the old bare channel-type string.
    pub target_id: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TestRegexRequest {
    pub pattern: String,
    pub test_string: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TestRegexResponse {
    pub matched: bool,
    pub pattern_valid: bool,
    pub error: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/plex/test-connection",
    tag = "Settings",
    summary = "Test Plex Media Server connectivity",
    description = "Tests authentication and reachability against a remote Plex Media Server instance. Connectivity failures are reported as `success: false` in the 200 response body, not as an HTTP error.",
    request_body = PlexTestRequest,
    responses(
        (status = 200, description = "Plex test response (check `success`)", body = IntegrationTestResponse),
        (status = 401, description = "Unauthorized — admin session required"),
        (status = 500, description = "Failed to build the outbound HTTP client")
    )
)]
pub async fn test_plex_connection(
    _admin: RequireAdmin,
    Json(req): Json<PlexTestRequest>,
) -> Result<Json<IntegrationTestResponse>, StatusCode> {
    if let Err(msg) = crate::api::validate_integration_url(&req.url) {
        return Ok(Json(IntegrationTestResponse {
            success: false,
            message: msg.to_string(),
            server_name: None,
            version: None,
        }));
    }
    let client = crate::api::shared_http_client();

    let identity_url = format!("{}/identity", req.url.trim_end_matches('/'));
    match client
        .get(&identity_url)
        .header("X-Plex-Token", &req.token)
        .header("Accept", "application/json")
        .send()
        .await
    {
        Ok(res) if res.status().is_success() => {
            let body: serde_json::Value = res.json().await.unwrap_or_default();
            let server_name = body
                .get("MediaContainer")
                .and_then(|c| c.get("friendlyName"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let version = body
                .get("MediaContainer")
                .and_then(|c| c.get("version"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());

            Ok(Json(IntegrationTestResponse {
                success: true,
                message: "Successfully connected to Plex Media Server!".to_string(),
                server_name,
                version,
            }))
        }
        Ok(res) => Ok(Json(IntegrationTestResponse {
            success: false,
            message: format!("Plex server returned HTTP {}", res.status()),
            server_name: None,
            version: None,
        })),
        Err(e) => Ok(Json(IntegrationTestResponse {
            success: false,
            message: format!("Failed to reach Plex server: {}", e),
            server_name: None,
            version: None,
        })),
    }
}

#[utoipa::path(
    post,
    path = "/api/plex/refresh",
    tag = "Settings",
    summary = "Refresh Plex Library Sections",
    description = "Commands a Plex server to scan and refresh all library sections.",
    request_body = PlexRefreshRequest,
    responses(
        (status = 200, description = "Refresh command dispatched")
    )
)]
pub async fn refresh_plex_sections(
    _admin: RequireAdmin,
    Json(req): Json<PlexRefreshRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    if let Err(msg) = crate::api::validate_integration_url(&req.url) {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": msg}))));
    }
    let client = crate::api::shared_http_client();

    let refresh_url = format!("{}/library/sections/all/refresh", req.url.trim_end_matches('/'));
    match client
        .get(&refresh_url)
        .header("X-Plex-Token", &req.token)
        .send()
        .await
    {
        Ok(res) if res.status().is_success() => {
            Ok(Json(json!({"status": "ok", "message": "Plex library refresh triggered"})))
        }
        Ok(res) => Err((StatusCode::BAD_REQUEST, Json(json!({"error": format!("Plex returned HTTP {}", res.status())})))),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": format!("Plex request failed: {}", e)})))),
    }
}

#[utoipa::path(
    post,
    path = "/api/trakt/test-connection",
    tag = "Settings",
    summary = "Test Trakt API credentials",
    description = "Validates Trakt API Client ID and OAuth access token. Connectivity/auth failures are reported as `success: false` in the 200 response body, not as an HTTP error.",
    request_body = TraktTestRequest,
    responses(
        (status = 200, description = "Trakt test response (check `success`)", body = IntegrationTestResponse),
        (status = 401, description = "Unauthorized — admin session required")
    )
)]
pub async fn test_trakt_connection(
    _admin: RequireAdmin,
    Json(req): Json<TraktTestRequest>,
) -> Result<Json<IntegrationTestResponse>, StatusCode> {
    let client = crate::api::shared_http_client();

    let mut request = client
        .get("https://api.trakt.tv/users/settings")
        .header("trakt-api-version", "2")
        .header("trakt-api-key", &req.client_id)
        .header("Content-Type", "application/json");

    if let Some(ref token) = req.access_token {
        request = request.header("Authorization", format!("Bearer {}", token));
    }

    match request.send().await {
        Ok(res) if res.status().is_success() => {
            let data: serde_json::Value = res.json().await.unwrap_or_default();
            let username = data.get("user").and_then(|u| u.get("username")).and_then(|v| v.as_str());
            Ok(Json(IntegrationTestResponse {
                success: true,
                message: format!("Successfully authenticated with Trakt as '{}'!", username.unwrap_or("user")),
                server_name: username.map(|s| s.to_string()),
                version: None,
            }))
        }
        Ok(res) => Ok(Json(IntegrationTestResponse {
            success: false,
            message: format!("Trakt API returned HTTP {}", res.status()),
            server_name: None,
            version: None,
        })),
        Err(e) => Ok(Json(IntegrationTestResponse {
            success: false,
            message: format!("Failed to reach Trakt API: {}", e),
            server_name: None,
            version: None,
        })),
    }
}

#[derive(Clone)]
struct PendingTraktPkce {
    client_id: String,
    client_secret: String,
    code_verifier: String,
    redirect_uri: String,
    created_at: std::time::Instant,
}

static TRAKT_PKCE_STATES: std::sync::OnceLock<
    parking_lot::Mutex<std::collections::HashMap<String, PendingTraktPkce>>,
> = std::sync::OnceLock::new();

fn pkce_store() -> &'static parking_lot::Mutex<std::collections::HashMap<String, PendingTraktPkce>> {
    TRAKT_PKCE_STATES.get_or_init(|| parking_lot::Mutex::new(std::collections::HashMap::new()))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TraktPkceStartRequest {
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    pub redirect_uri: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TraktPkceStartResponse {
    pub authorize_url: String,
    pub state: String,
    pub redirect_uri: String,
}

pub async fn start_trakt_pkce(
    _admin: RequireAdmin,
    Json(req): Json<TraktPkceStartRequest>,
) -> Result<Json<TraktPkceStartResponse>, (StatusCode, String)> {
    use base64::Engine;
    use rand::RngCore;
    use sha2::{Digest, Sha256};

    let client_id = req.client_id.trim().to_string();
    if client_id.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Client ID is required".to_string()));
    }

    let redirect_uri = req
        .redirect_uri
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("urn:ietf:wg:oauth:2.0:oob")
        .to_string();

    let mut verifier_bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut verifier_bytes);
    let code_verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(verifier_bytes);

    let challenge_digest = Sha256::digest(code_verifier.as_bytes());
    let code_challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(challenge_digest);

    let mut state_bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut state_bytes);
    let state = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(state_bytes);

    let authorize_url = format!(
        "https://trakt.tv/oauth/authorize?response_type=code&client_id={}&redirect_uri={}&state={}&code_challenge={}&code_challenge_method=S256",
        urlencoding::encode(&client_id),
        urlencoding::encode(&redirect_uri),
        urlencoding::encode(&state),
        urlencoding::encode(&code_challenge),
    );

    let mut store = pkce_store().lock();
    store.retain(|_, v| v.created_at.elapsed() < std::time::Duration::from_secs(900));
    store.insert(
        state.clone(),
        PendingTraktPkce {
            client_id,
            client_secret: req.client_secret,
            code_verifier,
            redirect_uri: redirect_uri.clone(),
            created_at: std::time::Instant::now(),
        },
    );

    Ok(Json(TraktPkceStartResponse {
        authorize_url,
        state,
        redirect_uri,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TraktPkceExchangeRequest {
    pub state: String,
    pub code: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TraktPkceExchangeResponse {
    pub success: bool,
    pub message: String,
    pub expires_at: i64,
}

pub async fn exchange_trakt_pkce(
    _admin: RequireAdmin,
    State(app_state): State<AppState>,
    Json(req): Json<TraktPkceExchangeRequest>,
) -> Result<Json<TraktPkceExchangeResponse>, (StatusCode, String)> {
    let pending = {
        let mut store = pkce_store().lock();
        store.remove(req.state.trim())
    }
    .ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "PKCE authorization session expired or not found; please start again".to_string(),
        )
    })?;

    if pending.created_at.elapsed() > std::time::Duration::from_secs(900) {
        return Err((
            StatusCode::BAD_REQUEST,
            "PKCE authorization session expired; please start again".to_string(),
        ));
    }

    let code = req.code.trim();
    if code.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Authorization code is required".to_string()));
    }

    let secret = if pending.client_secret == "********" {
        app_state.config.get().await.trakt.client_secret
    } else {
        pending.client_secret
    };

    let tokens = crate::trakt_client::exchange_pkce_code(
        crate::trakt_client::API_BASE,
        &pending.client_id,
        &secret,
        code,
        &pending.redirect_uri,
        &pending.code_verifier,
    )
    .await
    .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;

    let mut cfg = app_state.config.get().await;
    cfg.trakt.enabled = true;
    cfg.trakt.client_id = pending.client_id;
    if !secret.trim().is_empty() {
        cfg.trakt.client_secret = secret;
    }
    cfg.trakt.access_token = Some(tokens.access_token);
    cfg.trakt.refresh_token = Some(tokens.refresh_token);
    cfg.trakt.token_expiry = Some(tokens.expires_at);
    app_state
        .config
        .update(cfg)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(TraktPkceExchangeResponse {
        success: true,
        message: "Connected to Trakt via PKCE and saved tokens!".to_string(),
        expires_at: tokens.expires_at,
    }))
}

#[utoipa::path(
    post,
    path = "/api/notifications/test",
    tag = "Settings",
    summary = "Send Test Notification Ping",
    description = "Dispatches a rich markdown test notification to configured Mattermost, Discord, or Webhook channels.",
    request_body = TestNotificationRequest,
    responses(
        (status = 200, description = "Test notification dispatched")
    )
)]
pub async fn send_test_notification(
    _admin: RequireAdmin,
    State(state): State<AppState>,
    Json(req): Json<TestNotificationRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let config = state.config.get().await;
    let Some(target) = config.notifications.targets.iter().find(|t| t.id == req.target_id) else {
        return Err((StatusCode::NOT_FOUND, Json(json!({
            "status": "error",
            "message": format!("Unknown notification target '{}'", req.target_id)
        }))));
    };

    // Mattermost with a bot token gets the richer living-card round-trip test (create, then
    // edit in-place) since that's the one behavior worth specifically verifying works.
    if let crate::config::NotificationChannel::Mattermost(mm) = &target.channel {
        if mm.bot_token.as_deref().map(|t| !t.trim().is_empty()).unwrap_or(false) {
            let test_title = "🐕🐾 Conduit Living Card Test";
            let test_overview = "Testing Mattermost Bot Token permissions and in-place card updates.";
            let fields = vec![
                ("🤖 Mode", "Mattermost Bot Token REST API v4", true),
                ("⚙️ In-Place Edit", "Testing Live Edit...", true),
            ];
            let post_res = crate::notify::mattermost::dispatch_or_update_mattermost_card(
                mm, None, None, test_title, test_overview, None, fields, Some("#10B981"),
            ).await;

            match post_res {
                Ok(Some(post_id)) => {
                    let mm_clone = mm.clone();
                    let target_post_id = post_id.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(tokio::time::Duration::from_millis(1500)).await;
                        let updated_fields = vec![
                            ("🤖 Mode", "Mattermost Bot Token REST API v4", true),
                            ("⚙️ In-Place Edit", "✅ Live Edit Tested & Verified!", true),
                        ];
                        let _ = crate::notify::mattermost::dispatch_or_update_mattermost_card(
                            &mm_clone, Some(&target_post_id), None,
                            "🐕✨ Conduit Living Card (Updated In-Place)",
                            "Post was successfully updated in-place via Mattermost Bot Token!",
                            None, updated_fields, Some("#3B82F6"),
                        ).await;
                    });

                    return Ok(Json(json!({
                        "status": "ok",
                        "message": format!("Mattermost Bot card created (ID: {}) and in-place update scheduled!", post_id)
                    })));
                }
                Ok(None) => {}
                Err(e) => {
                    return Err((StatusCode::BAD_REQUEST, Json(json!({
                        "status": "error",
                        "message": format!("Mattermost Bot API error: {}", e)
                    }))));
                }
            }
        }
    }

    let test_msg = format!(
        "🐕 **Conduit Notification Test**\nTarget: `{}`\nTime: `{}`\nAll systems operational!",
        target.name,
        chrono::Utc::now().to_rfc3339()
    );

    let send_result: anyhow::Result<()> = match &target.channel {
        crate::config::NotificationChannel::Mattermost(mm) => {
            crate::notify::mattermost::send_mattermost_notification(mm, "Conduit Test Alert", &test_msg, Some("#0ea5e9")).await
        }
        crate::config::NotificationChannel::Discord(dc) => {
            crate::notify::discord::send_discord_notification(dc, "Conduit Test Alert", &test_msg, Some("#0ea5e9")).await
        }
        crate::config::NotificationChannel::Pushover(po) => {
            crate::notify::pushover::send_pushover_notification(po, "Conduit Test Alert", &test_msg).await
        }
        crate::config::NotificationChannel::Webhook(wh) => {
            crate::notify::webhook::send_generic_webhook(wh, "test", "Conduit Test Alert", &test_msg, None).await
        }
    };

    if let Err(e) = send_result {
        return Err((StatusCode::BAD_REQUEST, Json(json!({
            "status": "error",
            "message": format!("Test notification to '{}' failed: {}", target.name, e)
        }))));
    }

    let _ = state.db.log_event(
        "notification",
        "info",
        &format!("Dispatched test notification to target '{}'", target.name),
        None,
    );

    Ok(Json(json!({
        "status": "ok",
        "message": format!("Test notification dispatched to {}", target.name)
    })))
}

#[utoipa::path(
    post,
    path = "/api/pipeline/test-regex",
    tag = "Settings",
    summary = "Test Pipeline Regex Pattern",
    description = "Tests whether a given tracker error string matches the specified regular expression.",
    request_body = TestRegexRequest,
    responses(
        (status = 200, description = "Regex evaluation result", body = TestRegexResponse)
    )
)]
pub async fn test_pipeline_regex(
    _admin: RequireAdmin,
    Json(req): Json<TestRegexRequest>,
) -> Result<Json<TestRegexResponse>, StatusCode> {
    match Regex::new(&req.pattern) {
        Ok(re) => {
            let matched = re.is_match(&req.test_string);
            Ok(Json(TestRegexResponse {
                matched,
                pattern_valid: true,
                error: None,
            }))
        }
        Err(e) => Ok(Json(TestRegexResponse {
            matched: false,
            pattern_valid: false,
            error: Some(e.to_string()),
        })),
    }
}
