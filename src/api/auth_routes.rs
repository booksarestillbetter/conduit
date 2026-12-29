// src/api/auth_routes.rs
use crate::auth::{
    create_jwt, generate_totp_secret, get_otpauth_url, hash_api_token,
    verify_totp_code_at, AppState, ClientIp, CreatePairTokenResponse, MobilePairRequest,
    MobilePairResponse, RateLimiter, RequireAdmin, RequireAuth, WsTicketStore,
};
use serde_json::Value;
use crate::config::{ConfigManager, FetcherNodeConfig};
use crate::db::devices::{clean_text, NewDevice, PairedDevice};
use crate::db::{ApiTokenRecord, Database, UserRecord};
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use chrono::Utc;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

/// Returns " Secure;" when the request reached us over HTTPS (directly, or via a reverse proxy
/// that sets X-Forwarded-Proto), so session cookies aren't marked Secure on a plain-HTTP-only
/// deployment — which would otherwise make the browser silently refuse to send them back.
fn secure_cookie_attr(headers: &HeaderMap) -> &'static str {
    if crate::auth::middleware::is_https_request(headers) { " Secure;" } else { "" }
}

fn require_user_session(auth: &crate::auth::AuthContext) -> Result<(), (StatusCode, Json<Value>)> {
    if auth.is_api_token {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({"error": "This action requires a signed-in user session, not an API token"})),
        ));
    }
    Ok(())
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetupStatusResponse {
    /// True if no admin user exists and setup wizard is needed
    pub setup_needed: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetupRequest {
    /// Initial administrator username
    pub admin_username: String,
    /// Initial administrator password (minimum 4 characters)
    pub admin_password: String,
    /// Optional first fetcher daemon node to connect
    pub initial_node: Option<FetcherNodeConfig>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LoginRequest {
    /// Administrator or user username
    pub username: String,
    /// User password
    pub password: String,
    /// Optional 6-digit TOTP two-factor authentication code
    pub totp_code: Option<String>,
    /// Sent by the mobile app: the session belongs to this device, which can be signed out by itself
    #[serde(default)]
    pub device: Option<crate::auth::LoginDevice>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthResponse {
    /// JWT Bearer access token
    pub token: String,
    /// Authenticated user record
    pub user: UserRecord,
    /// True if 2FA code is required to complete authentication
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires_2fa: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateProfileRequest {
    /// Updated account username
    pub username: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ChangePasswordRequest {
    /// Existing password
    pub current_password: String,
    /// New password (minimum 4 characters)
    pub new_password: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Setup2FaResponse {
    /// Base32 secret key for manual entry
    pub secret: String,
    /// otpauth:// URI for scanning with Authenticator apps
    pub otpauth_url: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct Verify2FaRequest {
    /// 6-digit code from authenticator app
    pub code: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct Disable2FaRequest {
    /// User password to confirm 2FA deactivation
    pub password: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateTokenRequest {
    /// Human-readable label for the token (e.g. "HomeAssistant", "CLI")
    pub name: String,
    /// Scopes granted to this token (e.g. ["torrents:read", "torrents:write", "*"])
    pub scopes: Vec<String>,
    /// Optional expiration duration in days
    pub expires_days: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreateTokenResponse {
    /// Metadata record of the created token
    pub token_record: ApiTokenRecord,
    /// Plaintext token key (cnd_...) - only shown once upon generation
    pub raw_token: String,
}

#[utoipa::path(
    get,
    path = "/api/auth/setup-status",
    tag = "Auth",
    summary = "Check first-run setup status",
    description = "Returns whether the Conduit first-run onboarding setup wizard is required (i.e. no users exist).",
    responses(
        (status = 200, description = "Setup status response", body = SetupStatusResponse)
    )
)]
pub async fn get_setup_status(State(db): State<Database>) -> Result<Json<SetupStatusResponse>, StatusCode> {
    let has_users = db.has_users().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(SetupStatusResponse {
        setup_needed: !has_users,
    }))
}

#[utoipa::path(
    post,
    path = "/api/auth/setup",
    tag = "Auth",
    summary = "Complete first-run setup wizard",
    description = "Initializes the root administrator account and optionally registers the first fetcher daemon node.",
    request_body = SetupRequest,
    responses(
        (status = 200, description = "Setup completed successfully and session initialized", body = AuthResponse),
        (status = 400, description = "Setup has already been completed or invalid credentials provided")
    )
)]
pub async fn complete_setup(
    State(db): State<Database>,
    State(config_mgr): State<ConfigManager>,
    headers_in: HeaderMap,
    Json(payload): Json<SetupRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    // A database error must not read as "no accounts yet": that would let anyone create an admin.
    let has_users = db
        .has_users()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": format!("Could not check for accounts: {e}")}))))?;
    if has_users {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "Setup has already been completed"}))));
    }

    if payload.admin_username.trim().is_empty() || payload.admin_password.len() < 12 {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "Username cannot be empty and password must be at least 12 characters"}))));
    }

    let password_hash = crate::auth::hash_password_async(&payload.admin_password).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    let user = db.create_first_admin(payload.admin_username.trim(), &password_hash)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?
        .ok_or_else(|| (StatusCode::BAD_REQUEST, Json(json!({"error": "Setup has already been completed"}))))?;

    if let Some(node) = payload.initial_node {
        let mut cfg = (*config_mgr.get().await).clone();
        cfg.nodes.insert(node.name.clone(), node);
        let _ = config_mgr.update(cfg).await;
    }

    let config = config_mgr.get().await;
    let token = create_jwt(&user.id, &user.username, user.is_admin, user.token_version, &config.system.jwt_secret, 30)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    let mut headers = HeaderMap::new();
    headers.insert(
        header::SET_COOKIE,
        format!("conduit_session={}; Path=/; HttpOnly; SameSite=Strict;{} Max-Age={}", token, secure_cookie_attr(&headers_in), 30 * 86400)
            .parse()
            .unwrap(),
    );

    Ok((headers, Json(AuthResponse { token, user, requires_2fa: None })))
}

#[utoipa::path(
    post,
    path = "/api/auth/login",
    tag = "Auth",
    summary = "User login",
    description = "Authenticates username and password against Argon2id hash. If 2FA is active, verifies TOTP code before returning session token.",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Authentication successful or 2FA required", body = AuthResponse),
        (status = 401, description = "Invalid username, password, or 2FA passcode")
    )
)]
pub async fn login(
    State(db): State<Database>,
    State(config_mgr): State<ConfigManager>,
    State(rate_limiter): State<RateLimiter>,
    ClientIp(client_ip): ClientIp,
    headers_in: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(retry_secs) = rate_limiter.check_login(&client_ip, &payload.username) {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({"error": format!("Too many failed attempts. Try again in {} seconds.", retry_secs)})),
        ));
    }

    let user_opt = db.get_user_by_username_async(&payload.username).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    let user = match user_opt {
        Some(u) => u,
        None => {
            // Constant-time dummy verification to defeat username enumeration timing attacks
            let _ = crate::auth::verify_password_async(payload.password.clone(), crate::auth::DUMMY_ARGON2_HASH.to_string()).await;
            rate_limiter.record_login_failure(&client_ip, &payload.username);
            return Err((StatusCode::UNAUTHORIZED, Json(json!({"error": "Invalid username or password"}))));
        }
    };

    if !crate::auth::verify_password_async(payload.password.clone(), user.password_hash.clone()).await {
        rate_limiter.record_login_failure(&client_ip, &payload.username);
        return Err((StatusCode::UNAUTHORIZED, Json(json!({"error": "Invalid username or password"}))));
    }

    // Two-factor authentication verification if enabled
    if user.totp_enabled {
        match payload.totp_code {
            None => {
                return Ok((
                    HeaderMap::new(),
                    Json(json!({
                        "requires_2fa": true,
                        "message": "Two-factor authentication code required"
                    })),
                ));
            }
            Some(ref code) => {
                let secret = user.totp_secret.as_deref().unwrap_or("");
                match verify_totp_code_at(secret, code, user.totp_last_step) {
                    Some(step) if db.consume_totp_step(&user.id, step as i64).unwrap_or(false) => {}
                    _ => {
                        rate_limiter.record_login_failure(&client_ip, &payload.username);
                        return Err((StatusCode::UNAUTHORIZED, Json(json!({"error": "Invalid or already-used two-factor authentication passcode"}))));
                    }
                }
            }
        }
    }

    rate_limiter.record_login_success(&client_ip, &payload.username);

    if let Some(d) = payload.device {
        let new = NewDevice { name: d.name, install_id: d.id, platform: d.platform, app_version: d.app_version, ip: Some(client_ip) };
        let token = start_device_session(&db, &config_mgr, &user, new).await?;
        return Ok((HeaderMap::new(), Json(json!({ "token": token, "user": user, "requires_2fa": false }))));
    }

    let config = config_mgr.get().await;
    let token = create_jwt(&user.id, &user.username, user.is_admin, user.token_version, &config.system.jwt_secret, 30)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    let mut headers = HeaderMap::new();
    headers.insert(
        header::SET_COOKIE,
        format!("conduit_session={}; Path=/; HttpOnly; SameSite=Strict;{} Max-Age={}", token, secure_cookie_attr(&headers_in), 30 * 86400)
            .parse()
            .unwrap(),
    );

    Ok((headers, Json(json!({
        "token": token,
        "user": user,
        "requires_2fa": false
    }))))
}

#[utoipa::path(
    post,
    path = "/api/auth/logout",
    tag = "Auth",
    summary = "User logout",
    description = "Signs out this browser or device only. Changing the password signs out all of them.",
    responses(
        (status = 200, description = "Session terminated successfully")
    )
)]
pub async fn logout(
    auth: crate::auth::OptionalAuth,
    State(db): State<Database>,
    headers_in: HeaderMap,
) -> impl IntoResponse {
    if let Some(a) = auth.0 {
        if let Some(session) = &a.session {
            let _ = db.end_session(session);
        }
    }
    let mut headers = HeaderMap::new();
    headers.insert(
        header::SET_COOKIE,
        format!("conduit_session=; Path=/; HttpOnly; SameSite=Strict;{} Max-Age=0", secure_cookie_attr(&headers_in))
            .parse()
            .unwrap(),
    );
    (headers, Json(json!({"message": "Logged out successfully"})))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WsTicketResponse {
    /// Single-use ticket, valid for 30 seconds, to authenticate the WebSocket upgrade at
    /// /api/ws?ticket=... — used instead of the JWT itself so the long-lived session token
    /// never has to appear in a URL (proxy logs, browser history).
    pub ticket: String,
}

#[utoipa::path(
    post,
    path = "/api/auth/ws-ticket",
    tag = "Auth",
    summary = "Issue a one-time WebSocket auth ticket",
    description = "Exchanges the caller's existing auth (JWT/cookie/API token) for a short-lived, single-use ticket used to authenticate the /api/ws upgrade without putting the session token itself in a URL.",
    responses(
        (status = 200, description = "Ticket issued", body = WsTicketResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn issue_ws_ticket(
    auth: crate::auth::RequireRead,
    State(tickets): State<WsTicketStore>,
) -> Result<Json<WsTicketResponse>, StatusCode> {
    let ctx = auth.0;
    Ok(Json(WsTicketResponse {
        ticket: tickets.issue(crate::auth::WsGrant {
            user_id: ctx.user_id,
            is_api_token: ctx.is_api_token,
            is_admin: ctx.is_admin,
            session: ctx.session,
        }),
    }))
}

#[utoipa::path(
    get,
    path = "/api/auth/me",
    tag = "Auth",
    summary = "Get current authenticated profile",
    description = "Returns profile details for the currently authenticated session.",
    responses(
        (status = 200, description = "Current user profile", body = UserRecord),
        (status = 401, description = "Unauthenticated")
    )
)]
pub async fn get_me(
    auth: RequireAuth,
    State(db): State<Database>,
) -> Result<Json<UserRecord>, StatusCode> {
    if let Ok(Some(user)) = db.get_user_by_id(&auth.0.user_id) {
        Ok(Json(user))
    } else {
        Ok(Json(UserRecord {
            id: auth.0.user_id,
            username: auth.0.username,
            password_hash: String::new(),
            is_admin: auth.0.is_admin,
            role: auth.0.role,
            totp_enabled: false,
            totp_secret: None,
            token_version: 1,
            totp_last_step: 0,
            created_at: Utc::now(),
        }))
    }
}

#[utoipa::path(
    post,
    path = "/api/auth/profile",
    tag = "Auth",
    summary = "Update user profile",
    description = "Updates the current user's profile username.",
    request_body = UpdateProfileRequest,
    responses(
        (status = 200, description = "Profile updated successfully"),
        (status = 400, description = "Invalid username"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn update_profile(
    auth: RequireAuth,
    State(db): State<Database>,
    Json(payload): Json<UpdateProfileRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    require_user_session(&auth.0)?;
    let username_clean = payload.username.trim();
    if username_clean.is_empty() {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "Username cannot be empty"}))));
    }

    db.update_user_profile(&auth.0.user_id, username_clean)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    Ok(Json(json!({"success": true, "message": "Profile updated successfully"})))
}

#[utoipa::path(
    post,
    path = "/api/auth/change-password",
    tag = "Auth",
    summary = "Change account password",
    description = "Verifies the current password and hashes the new password with Argon2id.",
    request_body = ChangePasswordRequest,
    responses(
        (status = 200, description = "Password changed successfully"),
        (status = 400, description = "Invalid password length or incorrect current password"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn change_password(
    auth: RequireAuth,
    State(db): State<Database>,
    State(rate_limiter): State<RateLimiter>,
    Json(payload): Json<ChangePasswordRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    require_user_session(&auth.0)?;
    rate_limiter.check_action("password", &auth.0.user_id).map_err(|secs| (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error": format!("Too many attempts. Try again in {} minutes.", secs.div_ceil(60).max(1))}))))?;
    let user = db.get_user_by_id(&auth.0.user_id)
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "Database error"}))))?
        .ok_or((StatusCode::UNAUTHORIZED, Json(json!({"error": "User not found"}))))?;

    if !crate::auth::verify_password_async(payload.current_password, user.password_hash).await {
        rate_limiter.record_action_failure("password", &auth.0.user_id);
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "Current password is incorrect"}))));
    }
    rate_limiter.record_action_success("password", &auth.0.user_id);

    if payload.new_password.len() < 12 {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "New password must be at least 12 characters long"}))));
    }

    let new_hash = crate::auth::hash_password_async(&payload.new_password).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    db.update_user_password(&auth.0.user_id, &new_hash)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    Ok(Json(json!({"success": true, "message": "Password changed successfully"})))
}

#[utoipa::path(
    post,
    path = "/api/auth/2fa/setup",
    tag = "Auth",
    summary = "Initialize Two-Factor Authentication setup",
    description = "Generates a new RFC 6238 TOTP secret key and otpauth URL for Google Authenticator / 1Password.",
    responses(
        (status = 200, description = "2FA setup parameters", body = Setup2FaResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn setup_2fa(
    auth: RequireAuth,
    State(db): State<Database>,
) -> Result<Json<Setup2FaResponse>, (StatusCode, Json<serde_json::Value>)> {
    require_user_session(&auth.0)?;
    let user = db
        .get_user_by_id(&auth.0.user_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, Json(json!({"error": "User not found"}))))?;

    if user.totp_enabled {
        return Err((
            StatusCode::CONFLICT,
            Json(json!({"error": "2FA is already enabled. Disable 2FA before re-enrolling."})),
        ));
    }

    let secret = generate_totp_secret();
    let otpauth_url = get_otpauth_url(&secret, &auth.0.username, "Conduit");

    db.set_totp_secret(&auth.0.user_id, &secret)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    Ok(Json(Setup2FaResponse {
        secret,
        otpauth_url,
    }))
}

#[utoipa::path(
    post,
    path = "/api/auth/2fa/verify",
    tag = "Auth",
    summary = "Verify and enable Two-Factor Authentication",
    description = "Verifies the 6-digit TOTP code and marks 2FA as active for the user account.",
    request_body = Verify2FaRequest,
    responses(
        (status = 200, description = "2FA enabled successfully"),
        (status = 400, description = "Invalid code or secret missing"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn verify_and_enable_2fa(
    auth: RequireAuth,
    State(db): State<Database>,
    State(rate_limiter): State<RateLimiter>,
    Json(payload): Json<Verify2FaRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    require_user_session(&auth.0)?;
    rate_limiter.check_action("2fa", &auth.0.user_id).map_err(|secs| (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error": format!("Too many attempts. Try again in {} minutes.", secs.div_ceil(60).max(1))}))))?;
    let user = db.get_user_by_id(&auth.0.user_id)
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "Database error"}))))?
        .ok_or((StatusCode::UNAUTHORIZED, Json(json!({"error": "User not found"}))))?;

    let secret = match user.totp_secret {
        Some(s) if !s.is_empty() => s,
        _ => return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "No 2FA setup in progress. Please click Setup first."})))),
    };

    let step = match verify_totp_code_at(&secret, &payload.code, user.totp_last_step) {
        Some(s) => s,
        None => {
            rate_limiter.record_action_failure("2fa", &auth.0.user_id);
            return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "Invalid 6-digit verification code. Please check your authenticator clock and try again."}))));
        }
    };
    rate_limiter.record_action_success("2fa", &auth.0.user_id);

    db.enable_totp(&auth.0.user_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;
    let _ = db.consume_totp_step(&auth.0.user_id, step as i64);
    let _ = db.increment_user_token_version(&auth.0.user_id);

    Ok(Json(json!({"success": true, "message": "Two-Factor Authentication is now enabled on your account"})))
}

#[utoipa::path(
    post,
    path = "/api/auth/2fa/disable",
    tag = "Auth",
    summary = "Disable Two-Factor Authentication",
    description = "Verifies account password and deactivates 2FA on the account.",
    request_body = Disable2FaRequest,
    responses(
        (status = 200, description = "2FA disabled successfully"),
        (status = 400, description = "Incorrect password"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn disable_2fa(
    auth: RequireAuth,
    State(db): State<Database>,
    State(rate_limiter): State<RateLimiter>,
    Json(payload): Json<Disable2FaRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    require_user_session(&auth.0)?;
    rate_limiter.check_action("password", &auth.0.user_id).map_err(|secs| (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error": format!("Too many attempts. Try again in {} minutes.", secs.div_ceil(60).max(1))}))))?;
    let user = db.get_user_by_id(&auth.0.user_id)
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "Database error"}))))?
        .ok_or((StatusCode::UNAUTHORIZED, Json(json!({"error": "User not found"}))))?;

    if !crate::auth::verify_password_async(payload.password, user.password_hash).await {
        rate_limiter.record_action_failure("password", &auth.0.user_id);
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "Password is incorrect"}))));
    }
    rate_limiter.record_action_success("password", &auth.0.user_id);

    db.disable_totp(&auth.0.user_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;
    let _ = db.increment_user_token_version(&auth.0.user_id);

    Ok(Json(json!({"success": true, "message": "Two-Factor Authentication disabled successfully"})))
}

#[utoipa::path(
    get,
    path = "/api/auth/tokens",
    tag = "Auth",
    summary = "List all API tokens",
    description = "Lists all generated API tokens and their assigned scopes.",
    responses(
        (status = 200, description = "List of API tokens", body = [ApiTokenRecord]),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn list_tokens(
    _admin: RequireAdmin,
    State(db): State<Database>,
) -> Result<Json<Vec<ApiTokenRecord>>, StatusCode> {
    let tokens = db.list_api_tokens().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(tokens))
}

#[utoipa::path(
    post,
    path = "/api/auth/tokens",
    tag = "Auth",
    summary = "Generate scoped API token",
    description = "Generates a new secure API token (cnd_...) with designated access scopes.",
    request_body = CreateTokenRequest,
    responses(
        (status = 200, description = "API token created", body = CreateTokenResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn create_token(
    _admin: RequireAdmin,
    State(db): State<Database>,
    Json(payload): Json<CreateTokenRequest>,
) -> Result<Json<CreateTokenResponse>, (StatusCode, Json<serde_json::Value>)> {
    let mut raw_bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut raw_bytes);
    let raw_token = format!("cnd_{}", base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, raw_bytes));
    let token_hash = hash_api_token(&raw_token);

    // Up to 10 years; a huge number used to overflow and crash the request.
    let expires_at = match payload.expires_days {
        None => None,
        Some(d) if (1..=3650).contains(&d) => Some(Utc::now() + chrono::Duration::days(d)),
        Some(_) => {
            return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "expires_days must be between 1 and 3650"}))));
        }
    };

    let record = db.create_api_token(&payload.name, &token_hash, &payload.scopes, expires_at)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    Ok(Json(CreateTokenResponse {
        token_record: record,
        raw_token,
    }))
}

#[utoipa::path(
    delete,
    path = "/api/auth/tokens/{id}",
    tag = "Auth",
    summary = "Revoke API token",
    description = "Deletes and immediately revokes an active API token.",
    params(
        ("id" = String, Path, description = "Unique ID of the token to revoke")
    ),
    responses(
        (status = 200, description = "Token revoked successfully"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn delete_token(
    _admin: RequireAdmin,
    State(db): State<Database>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    db.delete_api_token(&id).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({"message": "Token revoked successfully"})))
}

#[utoipa::path(
    post,
    path = "/api/auth/mobile/pair-token",
    tag = "Auth",
    summary = "Generate Mobile QR Pairing Token",
    description = "Generates a single-use, 3-minute QR pairing token for Flutter mobile app onboarding.",
    responses(
        (status = 200, description = "Pairing session created", body = CreatePairTokenResponse),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn create_mobile_pair_token(
    auth: RequireAuth,
    headers: HeaderMap,
    State(state): State<crate::auth::AppState>,
) -> Result<Json<crate::auth::CreatePairTokenResponse>, (StatusCode, Json<serde_json::Value>)> {
    require_user_session(&auth.0)?;
    let session = state.mobile_pairs.create_session(&auth.0.user_id, &auth.0.username, auth.0.is_admin);

    let config = state.config.get().await;
    let scheme = headers.get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or(if config.system.ssl_enabled { "https" } else { "http" });

    let host = headers.get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    let base_url = if !host.is_empty() && !host.starts_with("0.0.0.0") && !host.starts_with("127.0.0.1") {
        format!("{}://{}", scheme, host)
    } else {
        format!("{}://{}:{}", scheme, config.system.bind_addr, config.system.port)
    };

    let qr_payload = json!({
        "conduit_url": base_url,
        "pair_code": session.pair_code,
        "user_id": session.user_id,
        "username": session.username,
        "expires_at": session.expires_at.to_rfc3339(),
    }).to_string();

    Ok(Json(crate::auth::CreatePairTokenResponse {
        pair_code: session.pair_code,
        qr_payload,
        server_url: Some(base_url),
        expires_in_secs: 180,
    }))
}

#[utoipa::path(
    post,
    path = "/api/auth/mobile/pair",
    tag = "Auth",
    summary = "Redeem Mobile QR Pairing Token",
    description = "Exchanges a scanned QR pairing code for an authenticated session token for the Flutter mobile app.",
    request_body = MobilePairRequest,
    responses(
        (status = 200, description = "Mobile paired successfully", body = MobilePairResponse),
        (status = 400, description = "Invalid or expired pair code")
    )
)]
pub async fn redeem_mobile_pair(
    State(state): State<crate::auth::AppState>,
    ClientIp(client_ip): ClientIp,
    Json(payload): Json<crate::auth::MobilePairRequest>,
) -> Result<Json<crate::auth::MobilePairResponse>, (StatusCode, Json<serde_json::Value>)> {
    state.rate_limiter.check_action("pair", &client_ip).map_err(|secs| (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error": format!("Too many attempts. Try again in {} minutes.", secs.div_ceil(60).max(1))}))))?;
    let session = match state.mobile_pairs.redeem_session(&payload.pair_code) {
        Some(s) => s,
        None => {
            state.rate_limiter.record_action_failure("pair", &client_ip);
            return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "Invalid or expired mobile pairing code"}))));
        }
    };

    let user = state.db.get_user_by_id(&session.user_id)
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "Database error"}))))?
        .ok_or_else(|| (StatusCode::UNAUTHORIZED, Json(json!({"error": "User not found"}))))?;

    let new = NewDevice {
        name: payload.device_name.unwrap_or_default(),
        install_id: payload.device_id,
        platform: payload.platform,
        app_version: payload.app_version,
        ip: Some(client_ip),
    };
    let token = start_device_session(&state.db, &state.config, &user, new).await?;

    Ok(Json(crate::auth::MobilePairResponse {
        token,
        user,
        server_version: env!("CARGO_PKG_VERSION").to_string(),
        ws_endpoint: "/api/ws".to_string(),
    }))
}

/// How long a paired device stays signed in.
const DEVICE_DAYS: i64 = 90;

/// Puts a device on the list, signs it in, and says so in the bell, the System Log and chat, so a
/// device nobody expected doesn't go unnoticed.
async fn start_device_session(db: &Database, config: &ConfigManager, user: &UserRecord, new: NewDevice) -> Result<String, (StatusCode, Json<Value>)> {
    let fail = |e: anyhow::Error| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()})));
    let device = db.device_add(user, &new, DEVICE_DAYS).map_err(fail)?;
    let cfg = config.get().await;
    let token = crate::auth::create_device_jwt(&user.id, &user.username, user.is_admin, user.token_version, &cfg.system.jwt_secret, DEVICE_DAYS, &device.id).map_err(fail)?;

    let title = format!("{} was paired with Conduit", device.name);
    let from = device.last_ip.as_deref().map(|ip| format!(" from {ip}")).unwrap_or_default();
    let message = format!("It's signed in as {}{from}. If that wasn't you, revoke it under your username → Mobile App and change your password.", user.username);
    let _ = db.log_event("auth", "info", &format!("Mobile device '{}' paired for user '{}'{from}", device.name, user.username), None);
    db.notice_info(&title, &message, None);
    let notifications = cfg.notifications.clone();
    tokio::spawn(async move {
        crate::notify::NotificationManager::dispatch(&notifications, "security.device_paired", None, &title, &message, Some("#38BDF8")).await;
    });
    Ok(token)
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct DevicesQuery {
    /// Every user's devices (admins only) instead of your own.
    #[serde(default)]
    pub all: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeviceEntry {
    #[serde(flatten)]
    pub device: PairedDevice,
    /// The device this request came from.
    pub current: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RenameDeviceRequest {
    pub name: String,
}

#[utoipa::path(
    get,
    path = "/api/auth/devices",
    tag = "Auth",
    summary = "List paired devices",
    description = "Phones and tablets signed in with the mobile app: yours, or everyone's with `all=true` as an admin.",
    params(DevicesQuery),
    responses((status = 200, description = "Paired devices, most recently used first", body = [DeviceEntry]))
)]
pub async fn list_devices(auth: RequireAuth, State(db): State<Database>, Query(q): Query<DevicesQuery>) -> Result<Json<Vec<DeviceEntry>>, StatusCode> {
    if q.all && !auth.0.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }
    let own = auth.0.session.as_ref().and_then(|s| s.device.clone());
    let devices = db.devices((!q.all).then_some(auth.0.user_id.as_str())).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(devices.into_iter().map(|device| DeviceEntry { current: own.as_deref() == Some(device.id.as_str()), device }).collect()))
}

/// A device the caller may change: their own, or anyone's for an admin. Someone else's looks the
/// same as one that doesn't exist.
fn changeable_device(auth: &crate::auth::AuthContext, db: &Database, id: &str) -> Result<PairedDevice, (StatusCode, Json<Value>)> {
    db.device_get(id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?
        .filter(|d| auth.is_admin || d.user_id == auth.user_id)
        .ok_or_else(|| (StatusCode::NOT_FOUND, Json(json!({"error": "That device isn't paired any more"}))))
}

#[utoipa::path(
    put,
    path = "/api/auth/devices/{id}",
    tag = "Auth",
    summary = "Rename a paired device",
    params(("id" = String, Path, description = "Device id")),
    request_body = RenameDeviceRequest,
    responses((status = 200, description = "Renamed"), (status = 400, description = "Empty name"), (status = 404, description = "Not paired, or not yours"))
)]
pub async fn rename_device(auth: RequireAuth, State(db): State<Database>, Path(id): Path<String>, Json(req): Json<RenameDeviceRequest>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let device = changeable_device(&auth.0, &db, &id)?;
    let name = clean_text(&req.name, 60).ok_or((StatusCode::BAD_REQUEST, Json(json!({"error": "Give the device a name"}))))?;
    db.device_rename(&device.id, &name).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;
    Ok(Json(json!({"success": true, "name": name})))
}

#[utoipa::path(
    delete,
    path = "/api/auth/devices/{id}",
    tag = "Auth",
    summary = "Revoke a paired device",
    description = "Signs the device out right away, live updates included. It has to be paired again to get back in.",
    params(("id" = String, Path, description = "Device id")),
    responses((status = 200, description = "Revoked"), (status = 404, description = "Not paired, or not yours"))
)]
pub async fn revoke_device(auth: RequireAuth, State(db): State<Database>, Path(id): Path<String>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let device = changeable_device(&auth.0, &db, &id)?;
    db.device_remove(&device.id).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;
    let _ = db.log_event("auth", "info", &format!("{} revoked the mobile device '{}' of user '{}'", auth.0.username, device.name, device.username), None);
    Ok(Json(json!({"success": true})))
}

#[derive(Debug, Serialize)]
pub struct OidcPublicConfigResponse {
    pub enabled: bool,
    pub provider_name: String,
}

pub async fn get_oidc_config(State(state): State<AppState>) -> Json<OidcPublicConfigResponse> {
    let cfg = state.config.get().await;
    let enabled = cfg.oidc.enabled
        && !cfg.oidc.issuer_url.trim().is_empty()
        && !cfg.oidc.client_id.trim().is_empty();
    Json(OidcPublicConfigResponse {
        enabled,
        provider_name: cfg.oidc.provider_name.clone(),
    })
}

/// The callback address sent to the provider. Set `oidc.redirect_url` to pin it; otherwise it's
/// built from the `Host` header (the provider only accepts addresses registered with it, so a
/// wrong one fails there). `X-Forwarded-Host` isn't used: any client could set it.
fn effective_oidc_redirect_uri(cfg: &crate::config::model::AppConfig, headers: &HeaderMap) -> String {
    if !cfg.oidc.redirect_url.trim().is_empty() {
        return cfg.oidc.redirect_url.trim().to_string();
    }
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .filter(|h| h.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c)))
        .unwrap_or("localhost:8787");
    let proto = if secure_cookie_attr(headers).is_empty() { "http" } else { "https" };
    format!("{}://{}/api/auth/oidc/callback", proto, host)
}

const OIDC_STATE_COOKIE: &str = "conduit_oidc_state";

fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

pub async fn oidc_login(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, (StatusCode, Json<Value>)> {
    let cfg = state.config.get().await;
    if !cfg.oidc.enabled || cfg.oidc.issuer_url.trim().is_empty() || cfg.oidc.client_id.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "OIDC/SSO is not enabled or configured"})),
        ));
    }

    let doc = crate::auth::oidc::discover_endpoints(crate::api::shared_http_client(), &cfg.oidc)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, Json(json!({"error": e.to_string()}))))?;

    let state_tok = crate::auth::oidc::random_urlsafe_token(24);
    let nonce = crate::auth::oidc::random_urlsafe_token(24);
    let (verifier, challenge) = crate::auth::oidc::generate_pkce_pair();
    state.oidc_states.insert(
        state_tok.clone(),
        crate::auth::oidc::OidcPendingAuth {
            code_verifier: verifier,
            nonce: nonce.clone(),
            created_at: std::time::Instant::now(),
        },
    );

    let redirect_uri = effective_oidc_redirect_uri(&cfg, &headers);
    let scopes = if cfg.oidc.scopes.trim().is_empty() {
        "openid profile email"
    } else {
        cfg.oidc.scopes.trim()
    };

    let sep = if doc.authorization_endpoint.contains('?') { '&' } else { '?' };
    let auth_url = format!(
        "{}{}response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&nonce={}&code_challenge={}&code_challenge_method=S256",
        doc.authorization_endpoint,
        sep,
        urlencoding::encode(&cfg.oidc.client_id),
        urlencoding::encode(&redirect_uri),
        urlencoding::encode(scopes),
        urlencoding::encode(&state_tok),
        urlencoding::encode(&nonce),
        urlencoding::encode(&challenge),
    );

    // Tie the sign-in to this browser: the callback must come back with the same cookie, so
    // nobody can sign a victim into the attacker's account with a crafted callback link.
    let mut out = HeaderMap::new();
    out.insert(
        header::SET_COOKIE,
        format!(
            "{OIDC_STATE_COOKIE}={state_tok}; Path=/api/auth/oidc; HttpOnly; SameSite=Lax;{} Max-Age=600",
            secure_cookie_attr(&headers)
        )
        .parse()
        .unwrap(),
    );
    Ok((out, axum::response::Redirect::temporary(&auth_url)))
}

#[derive(Debug, Deserialize)]
pub struct OidcCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

pub async fn oidc_callback(
    State(state): State<AppState>,
    headers_in: HeaderMap,
    axum::extract::Query(query): axum::extract::Query<OidcCallbackQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<Value>)> {
    if let Some(err) = query.error {
        let desc = query.error_description.unwrap_or_default();
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": err, "detail": desc})),
        ));
    }

    let code = query.code.ok_or_else(|| {
        (StatusCode::BAD_REQUEST, Json(json!({"error": "Missing OIDC authorization code"})))
    })?;
    let state_tok = query.state.ok_or_else(|| {
        (StatusCode::BAD_REQUEST, Json(json!({"error": "Missing OIDC state"})))
    })?;

    let cookie_ok = cookie_value(&headers_in, OIDC_STATE_COOKIE)
        .is_some_and(|c| subtle::ConstantTimeEq::ct_eq(c.as_bytes(), state_tok.as_bytes()).into());
    if !cookie_ok {
        return Err((StatusCode::UNAUTHORIZED, Json(json!({"error": "This sign-in wasn't started in this browser. Start it again from the sign-in page."}))));
    }
    let pending = state.oidc_states.take(&state_tok).ok_or_else(|| {
        (StatusCode::UNAUTHORIZED, Json(json!({"error": "Invalid or expired OIDC state"})))
    })?;

    let cfg = state.config.get().await;
    if !cfg.oidc.enabled {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "OIDC is disabled"}))));
    }

    let redirect_uri = effective_oidc_redirect_uri(&cfg, &headers_in);
    let identity = crate::auth::oidc::exchange_code_for_user(
        crate::api::shared_http_client(),
        &cfg.oidc,
        &code,
        &pending.code_verifier,
        &pending.nonce,
        &redirect_uri,
    )
    .await
    .map_err(|e| (StatusCode::UNAUTHORIZED, Json(json!({"error": e.to_string()}))))?;

    let user = state
        .db
        .resolve_oidc_user(
            &identity.issuer,
            &identity.subject,
            &identity.username,
            &identity.role,
            cfg.oidc.auto_provision_users,
            cfg.oidc.link_local_accounts,
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?
        .map_err(|reason| (StatusCode::FORBIDDEN, Json(json!({"error": reason}))))?;

    let jwt = crate::auth::create_jwt(
        &user.id,
        &user.username,
        user.is_admin,
        user.token_version,
        &cfg.system.jwt_secret,
        30,
    )
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    let _ = state.db.log_event(
        "auth",
        "info",
        &format!("OIDC user '{}' signed in (role: {})", user.username, user.role),
        None,
    );

    let mut headers = HeaderMap::new();
    headers.insert(
        header::SET_COOKIE,
        format!(
            // Lax: this response ends a redirect from the provider's site, and a Strict cookie
            // set here wouldn't come back on the first page load.
            "conduit_session={}; Path=/; HttpOnly; SameSite=Lax;{} Max-Age={}",
            jwt,
            secure_cookie_attr(&headers_in),
            30 * 86400
        )
        .parse()
        .unwrap(),
    );
    headers.append(
        header::SET_COOKIE,
        format!("{OIDC_STATE_COOKIE}=; Path=/api/auth/oidc; HttpOnly; SameSite=Lax; Max-Age=0").parse().unwrap(),
    );

    Ok((headers, axum::response::Redirect::temporary("/")))
}

#[derive(Debug, Deserialize)]
pub struct CreateUserRequest {
    pub username: String,
    pub password: String,
    #[serde(default = "default_role_viewer")]
    pub role: String,
}

fn default_role_viewer() -> String {
    "viewer".to_string()
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserRoleRequest {
    pub role: String,
}

pub async fn list_users(
    _admin: RequireAdmin,
    State(db): State<Database>,
) -> Result<Json<Vec<UserRecord>>, (StatusCode, Json<Value>)> {
    db.list_users()
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))
}

pub async fn create_user_admin(
    _admin: RequireAdmin,
    State(db): State<Database>,
    Json(req): Json<CreateUserRequest>,
) -> Result<(StatusCode, Json<UserRecord>), (StatusCode, Json<Value>)> {
    let username = req.username.trim();
    // Same minimum as setup and password changes.
    if username.is_empty() || req.password.chars().count() < 12 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "Username required and password must be at least 12 characters"})),
        ));
    }
    let hash = crate::auth::hash_password_async(&req.password).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;
    let user = db
        .create_user_with_role(username, &hash, &req.role)
        .map_err(|e| (StatusCode::CONFLICT, Json(json!({"error": e.to_string()}))))?;
    Ok((StatusCode::CREATED, Json(user)))
}

pub async fn update_user_role_admin(
    _admin: RequireAdmin,
    State(db): State<Database>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(req): Json<UpdateUserRoleRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match db.update_user_role(&id, &req.role) {
        Ok(true) => Ok(Json(json!({"status": "updated", "role": crate::db::normalize_role(&req.role)}))),
        Ok(false) => Err((StatusCode::NOT_FOUND, Json(json!({"error": "User not found"})))),
        Err(e) => Err((StatusCode::BAD_REQUEST, Json(json!({"error": e.to_string()})))),
    }
}

pub async fn delete_user_admin(
    admin: RequireAdmin,
    State(db): State<Database>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if admin.0.user_id == id {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "Cannot delete your own active account"})),
        ));
    }
    match db.delete_user(&id) {
        Ok(true) => Ok(Json(json!({"status": "deleted"}))),
        Ok(false) => Err((StatusCode::NOT_FOUND, Json(json!({"error": "User not found"})))),
        Err(e) => Err((StatusCode::BAD_REQUEST, Json(json!({"error": e.to_string()})))),
    }
}

