// src/auth/middleware.rs
use super::jwt::verify_jwt;
use super::hash_api_token;
use super::rate_limit::RateLimiter;
use super::ws_ticket::WsTicketStore;
use crate::config::ConfigManager;
use crate::db::Database;
use axum::{
    extract::{FromRef, FromRequestParts},
    http::{header, request::Parts, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::sync::Arc;

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct AuthContext {
    pub user_id: String,
    pub username: String,
    pub is_admin: bool,
    pub role: String,
    pub scopes: Vec<String>,
    pub is_api_token: bool,
    /// The sign-in behind this request; none for API tokens and Basic auth.
    pub session: Option<super::Claims>,
}

pub fn scopes_for_role(role: &str) -> Vec<String> {
    match crate::db::normalize_role(role) {
        "admin" => vec!["*".to_string()],
        "operator" => vec![
            "torrents:read".to_string(),
            "torrents:write".to_string(),
            "system:read".to_string(),
            "fetcher".to_string(),
            "sync".to_string(),
            "sync:write".to_string(),
            "arr:write".to_string(),
        ],
        "requester" => vec![
            "torrents:read".to_string(),
            "system:read".to_string(),
            "arr:write".to_string(),
        ],
        _ => vec![
            "torrents:read".to_string(),
            "system:read".to_string(),
        ],
    }
}

impl AuthContext {
    #[allow(dead_code)]
    pub fn has_scope(&self, required_scope: &str) -> bool {
        self.has_any_scope(&[required_scope])
    }

    pub fn has_any_scope(&self, required_scopes: &[&str]) -> bool {
        if self.is_admin {
            return true;
        }
        self.scopes
            .iter()
            .any(|s| s == "*" || required_scopes.contains(&s.as_str()))
    }
}

#[derive(Clone)]
pub struct RequireAuth(pub AuthContext);
#[derive(Clone)]
pub struct OptionalAuth(pub Option<AuthContext>);
#[derive(Clone)]
pub struct RequireAdmin(#[allow(dead_code)] pub AuthContext);
#[derive(Clone)]
pub struct RequireRead(#[allow(dead_code)] pub AuthContext);
#[derive(Clone)]
pub struct RequireTorrentsWrite(pub AuthContext);
#[derive(Clone)]
pub struct RequireSync(#[allow(dead_code)] pub AuthContext);
#[derive(Clone)]
pub struct RequireArrWrite(#[allow(dead_code)] pub AuthContext);

#[derive(Clone, Debug)]
pub struct ClientIp(pub String);

/// True once the daemon itself is serving HTTPS (not behind a proxy).
static NATIVE_TLS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_native_tls(on: bool) {
    NATIVE_TLS.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn native_tls() -> bool {
    NATIVE_TLS.load(std::sync::atomic::Ordering::Relaxed)
}

/// True when the request arrived over HTTPS (natively or via a trusted reverse proxy).
pub fn is_https_request(headers: &axum::http::HeaderMap) -> bool {
    native_tls()
        || headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("https"))
        || headers
            .get("x-forwarded-ssl")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("on"))
}

/// Configured trusted proxies (`system.trusted_proxies`), as (network, prefix length).
static TRUSTED_PROXIES: std::sync::OnceLock<parking_lot::RwLock<Vec<(std::net::IpAddr, u8)>>> = std::sync::OnceLock::new();

fn trusted_proxies() -> &'static parking_lot::RwLock<Vec<(std::net::IpAddr, u8)>> {
    TRUSTED_PROXIES.get_or_init(|| parking_lot::RwLock::new(Vec::new()))
}

/// Parses `a.b.c.d`, `a.b.c.d/nn`, `::1` or `fd00::/8`.
pub fn parse_cidr(raw: &str) -> Option<(std::net::IpAddr, u8)> {
    let raw = raw.trim();
    let (ip_s, len_s) = raw.split_once('/').map(|(a, b)| (a, Some(b))).unwrap_or((raw, None));
    let ip: std::net::IpAddr = ip_s.trim().parse().ok()?;
    let max = if ip.is_ipv4() { 32 } else { 128 };
    let len = match len_s {
        Some(l) => l.trim().parse::<u8>().ok().filter(|l| *l <= max)?,
        None => max,
    };
    Some((ip, len))
}

fn cidr_contains((net, len): (std::net::IpAddr, u8), ip: std::net::IpAddr) -> bool {
    match (net, ip) {
        (std::net::IpAddr::V4(n), std::net::IpAddr::V4(i)) => {
            let mask = if len == 0 { 0 } else { u32::MAX << (32 - u32::from(len)) };
            (u32::from(n) & mask) == (u32::from(i) & mask)
        }
        (std::net::IpAddr::V6(n), std::net::IpAddr::V6(i)) => {
            let mask = if len == 0 { 0 } else { u128::MAX << (128 - u32::from(len)) };
            (u128::from(n) & mask) == (u128::from(i) & mask)
        }
        _ => false,
    }
}

/// Replaces the trusted proxy list (called when the config is loaded or saved). Bad entries
/// are skipped with a warning.
pub fn set_trusted_proxies(entries: &[String]) {
    let parsed = entries
        .iter()
        .filter(|e| !e.trim().is_empty())
        .filter_map(|e| {
            let p = parse_cidr(e);
            if p.is_none() {
                tracing::warn!("Ignoring trusted proxy entry '{}': not an IP address or CIDR range", e);
            }
            p
        })
        .collect();
    *trusted_proxies().write() = parsed;
}

pub fn is_trusted_proxy_ip(ip: std::net::IpAddr) -> bool {
    let ip = match ip {
        std::net::IpAddr::V6(v6) => v6.to_ipv4_mapped().map(std::net::IpAddr::V4).unwrap_or(ip),
        other => other,
    };
    ip.is_loopback() || trusted_proxies().read().iter().any(|c| cidr_contains(*c, ip))
}

pub fn extract_client_ip(parts: &Parts) -> String {
    let peer_ip = parts
        .extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip());

    if let Some(ip) = peer_ip {
        if is_trusted_proxy_ip(ip) {
            if let Some(xff) = parts.headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
                // A trusted proxy appends the peer IP *it* saw to the end of the list, so the
                // client-supplied prefix is otherwise attacker-controlled. Walk from the right
                // and return the first entry that isn't itself another trusted-proxy hop.
                for candidate in xff.split(',').rev().map(str::trim) {
                    if let Ok(parsed) = candidate.parse::<std::net::IpAddr>() {
                        if !is_trusted_proxy_ip(parsed) {
                            return parsed.to_string();
                        }
                    }
                }
            }
            if let Some(xri) = parts.headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
                let trimmed = xri.trim();
                if trimmed.parse::<std::net::IpAddr>().is_ok() {
                    return trimmed.to_string();
                }
            }
        }
        return ip.to_string();
    }

    "unknown".to_string()
}

impl<S> FromRequestParts<S> for ClientIp
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(ClientIp(extract_client_ip(parts)))
    }
}

#[derive(Clone)]
pub struct AppState {
    pub config: ConfigManager,
    pub db: Database,
    pub fetcher_pool: Arc<crate::fetcher::FetcherPool>,
    pub notifiers: Arc<crate::notify::NotificationManager>,
    pub rate_limiter: RateLimiter,
    pub ws_tickets: WsTicketStore,
    pub mobile_pairs: crate::auth::mobile::MobilePairingStore,
    pub arr_stats_cache: crate::engines::arr_stats_poller::ArrStatsCache,
    pub engine_registry: crate::engines::registry::EngineRegistry,
    pub event_bus: crate::events::EventBus,
    pub ip_asn_db: crate::ip_asn::IpAsnCache,
    pub hardlink_cache: crate::engines::hardlink_checker::HardlinkCache,
    pub oidc_states: crate::auth::oidc::OidcStateStore,
}

impl FromRef<AppState> for ConfigManager {
    fn from_ref(state: &AppState) -> Self {
        state.config.clone()
    }
}

impl FromRef<AppState> for Database {
    fn from_ref(state: &AppState) -> Self {
        state.db.clone()
    }
}

impl FromRef<AppState> for Arc<crate::fetcher::FetcherPool> {
    fn from_ref(state: &AppState) -> Self {
        state.fetcher_pool.clone()
    }
}

impl FromRef<AppState> for Arc<crate::notify::NotificationManager> {
    fn from_ref(state: &AppState) -> Self {
        state.notifiers.clone()
    }
}

impl FromRef<AppState> for RateLimiter {
    fn from_ref(state: &AppState) -> Self {
        state.rate_limiter.clone()
    }
}

impl FromRef<AppState> for WsTicketStore {
    fn from_ref(state: &AppState) -> Self {
        state.ws_tickets.clone()
    }
}

impl FromRef<AppState> for crate::ip_asn::IpAsnCache {
    fn from_ref(state: &AppState) -> Self {
        state.ip_asn_db.clone()
    }
}

/// Where this request came from, for the "last used" of a paired device.
fn seen(parts: &Parts) -> crate::db::devices::Seen {
    crate::db::devices::Seen {
        ip: extract_client_ip(parts),
        app_version: parts.headers.get("x-conduit-app").and_then(|v| v.to_str().ok()).map(str::to_string),
    }
}

fn session_context(user: crate::db::UserRecord, claims: super::Claims) -> AuthContext {
    AuthContext {
        user_id: user.id,
        username: user.username,
        is_admin: user.is_admin,
        scopes: scopes_for_role(&user.role),
        role: user.role,
        is_api_token: false,
        session: Some(claims),
    }
}

impl<S> FromRequestParts<S> for RequireAuth
where
    S: Send + Sync,
    AppState: FromRef<S>,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app_state = AppState::from_ref(state);
        let config = app_state.config.get().await;
        let db = app_state.db;

        // 1. Check Authorization header
        if let Some(auth_header) = parts.headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()) {
            if let Some(token) = auth_header.strip_prefix("Bearer ") {
                let token = token.trim();
                
                // Try JWT first
                if let Ok(claims) = verify_jwt(token, &config.system.jwt_secret) {
                    if let Ok(Some(user_rec)) = db.session_user_async(&claims, seen(parts)).await {
                        return Ok(RequireAuth(session_context(user_rec, claims)));
                    }
                }

                // Try API Token hash lookup in DB
                let token_hash = hash_api_token(token);
                if let Ok(Some(tok_rec)) = db.verify_and_touch_token_async(&token_hash).await.map(|t| t.filter(|t| !crate::dlclient::is_download_client_token(&t.scopes))) {
                    let tok_is_admin = tok_rec.scopes.contains(&"admin".to_string()) || tok_rec.scopes.contains(&"*".to_string());
                    return Ok(RequireAuth(AuthContext {
                        user_id: tok_rec.id,
                        username: tok_rec.name,
                        is_admin: tok_is_admin,
                        role: if tok_is_admin { "admin".to_string() } else { "token".to_string() },
                        scopes: tok_rec.scopes,
                        is_api_token: true,
                        session: None,
                    }));
                }
            } else if let Some(basic_b64) = auth_header.strip_prefix("Basic ") {
                // Support Basic Auth (username:password or username:password:totp_code when 2FA enabled)
                if let Ok(decoded) = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, basic_b64.trim()) {
                    if let Ok(creds) = String::from_utf8(decoded) {
                        if let Some((user, pass_and_totp)) = creds.split_once(':') {
                            let client_ip = extract_client_ip(parts);
                            let limiter = &app_state.rate_limiter;
                            if limiter.check_login(&client_ip, user).is_ok() {
                                // Always do exactly one password check, so the response time
                                // doesn't reveal whether the user exists or has 2FA.
                                let user_rec = db.get_user_by_username_async(user).await.ok().flatten();
                                let (pass, totp_code) = match &user_rec {
                                    Some(u) if u.totp_enabled => match pass_and_totp.rsplit_once(':') {
                                        Some((p, c)) => (p, Some(c)),
                                        None => (pass_and_totp, None),
                                    },
                                    _ => (pass_and_totp, None),
                                };
                                let hash = user_rec
                                    .as_ref()
                                    .map(|u| u.password_hash.clone())
                                    .unwrap_or_else(|| super::DUMMY_ARGON2_HASH.to_string());
                                let password_ok = super::verify_password_async(pass.to_string(), hash).await;
                                if let Some(user_rec) = user_rec {
                                    let mut authenticated = false;
                                    if password_ok {
                                        if user_rec.totp_enabled {
                                            let secret = user_rec.totp_secret.as_deref().unwrap_or("");
                                            if let Some(step) = totp_code.and_then(|c| super::totp::verify_totp_code_at(secret, c, user_rec.totp_last_step)) {
                                                if db.consume_totp_step_async(&user_rec.id, step as i64).await.unwrap_or(false) {
                                                    authenticated = true;
                                                }
                                            }
                                        } else {
                                            authenticated = true;
                                        }
                                    }

                                    if authenticated {
                                        limiter.record_login_success(&client_ip, user);
                                        return Ok(RequireAuth(AuthContext {
                                            user_id: user_rec.id,
                                            username: user_rec.username,
                                            is_admin: user_rec.is_admin,
                                            scopes: scopes_for_role(&user_rec.role),
                                            role: user_rec.role,
                                            is_api_token: false,
                                            session: None,
                                        }));
                                    }
                                }
                                limiter.record_login_failure(&client_ip, user);
                            }
                        }
                    }
                }
            }
        }

        // 2. Check X-Api-Key header (for fetcher scripts, copy2queue, etc.)
        if let Some(api_key_header) = parts.headers.get("X-Api-Key")
            .or_else(|| parts.headers.get("x-api-key"))
            .or_else(|| parts.headers.get("X-API-KEY"))
            .and_then(|h| h.to_str().ok())
        {
            let token_hash = hash_api_token(api_key_header.trim());
            if let Ok(Some(tok_rec)) = db.verify_and_touch_token_async(&token_hash).await.map(|t| t.filter(|t| !crate::dlclient::is_download_client_token(&t.scopes))) {
                let tok_is_admin = tok_rec.scopes.contains(&"admin".to_string()) || tok_rec.scopes.contains(&"*".to_string());
                return Ok(RequireAuth(AuthContext {
                    user_id: tok_rec.id,
                    username: tok_rec.name,
                    is_admin: tok_is_admin,
                    role: if tok_is_admin { "admin".to_string() } else { "token".to_string() },
                    scopes: tok_rec.scopes,
                    is_api_token: true,
                    session: None,
                }));
            }
        }

        // 3. Check Cookie. Browsers send cookies on their own, so a request that changes
        // something must come from Conduit's own pages (SameSite=Strict covers most of this;
        // the Origin check covers older browsers and the Lax cookie set after OIDC sign-in).
        if !parts.method.is_safe() && !same_origin_request(parts) {
            return Err((
                StatusCode::FORBIDDEN,
                Json(json!({"error": "Forbidden", "message": "Cross-site request refused"})),
            ).into_response());
        }
        if let Some(cookie_header) = parts.headers.get(header::COOKIE).and_then(|h| h.to_str().ok()) {
            for cookie in cookie_header.split(';') {
                let cookie = cookie.trim();
                if let Some(token) = cookie.strip_prefix("conduit_session=") {
                    if let Ok(claims) = verify_jwt(token, &config.system.jwt_secret) {
                        if let Ok(Some(user_rec)) = db.session_user_async(&claims, seen(parts)).await {
                            return Ok(RequireAuth(session_context(user_rec, claims)));
                        }
                    }
                }
            }
        }

        Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "error": "Unauthorized",
                "message": "Valid JWT, API Token, or session cookie required"
            })),
        ).into_response())
    }
}

/// True when the browser says the request came from a page on this same host (or says
/// nothing, as non-browser clients don't send Origin/Sec-Fetch-Site).
fn same_origin_request(parts: &Parts) -> bool {
    if let Some(site) = parts.headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        return matches!(site, "same-origin" | "none");
    }
    let Some(origin) = parts.headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let host = parts.headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    let origin_host = origin.split("://").nth(1).unwrap_or("");
    !host.is_empty() && origin_host.eq_ignore_ascii_case(host)
}

impl<S> FromRequestParts<S> for RequireAdmin
where
    S: Send + Sync,
    AppState: FromRef<S>,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let auth = RequireAuth::from_request_parts(parts, state).await?;
        if !auth.0.is_admin {
            return Err((
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": "Forbidden",
                    "message": "Administrator privileges required"
                })),
            ).into_response());
        }
        Ok(RequireAdmin(auth.0))
    }
}

macro_rules! impl_scope_extractor {
    ($name:ident, $scopes:expr, $msg:expr) => {
        impl<S> FromRequestParts<S> for $name
        where
            S: Send + Sync,
            AppState: FromRef<S>,
        {
            type Rejection = Response;

            async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
                let auth = RequireAuth::from_request_parts(parts, state).await?;
                if !auth.0.has_any_scope($scopes) {
                    return Err((
                        StatusCode::FORBIDDEN,
                        Json(json!({
                            "error": "Forbidden",
                            "message": $msg
                        })),
                    )
                        .into_response());
                }
                Ok($name(auth.0))
            }
        }
    };
}

impl_scope_extractor!(
    RequireRead,
    &["torrents:read", "system:read", "fetcher"],
    "Read scope required (torrents:read, system:read, or fetcher)"
);
impl_scope_extractor!(
    RequireTorrentsWrite,
    &["torrents:write", "fetcher"],
    "Torrent write scope required (torrents:write or fetcher)"
);
impl_scope_extractor!(
    RequireSync,
    &["sync", "sync:write"],
    "Sync scope required (sync or sync:write)"
);
impl_scope_extractor!(
    RequireArrWrite,
    &["arr:write", "fetcher"],
    "Arr write scope required (arr:write or fetcher)"
);

impl<S> FromRequestParts<S> for OptionalAuth
where
    S: Send + Sync,
    AppState: FromRef<S>,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match RequireAuth::from_request_parts(parts, state).await {
            Ok(auth) => Ok(OptionalAuth(Some(auth.0))),
            Err(_) => Ok(OptionalAuth(None)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rbac_role_scopes() {
        let admin = AuthContext {
            user_id: "1".into(),
            username: "a".into(),
            is_admin: true,
            role: "admin".into(),
            scopes: scopes_for_role("admin"),
            is_api_token: false,
            session: None,
        };
        assert!(admin.has_any_scope(&["torrents:write"]));
        assert!(admin.has_any_scope(&["sync:write"]));

        let viewer = AuthContext {
            user_id: "2".into(),
            username: "v".into(),
            is_admin: false,
            role: "viewer".into(),
            scopes: scopes_for_role("viewer"),
            is_api_token: false,
            session: None,
        };
        assert!(viewer.has_any_scope(&["torrents:read", "system:read"]));
        assert!(!viewer.has_any_scope(&["torrents:write"]));
        assert!(!viewer.has_any_scope(&["arr:write"]));

        let requester = AuthContext {
            user_id: "3".into(),
            username: "r".into(),
            is_admin: false,
            role: "requester".into(),
            scopes: scopes_for_role("requester"),
            is_api_token: false,
            session: None,
        };
        assert!(requester.has_any_scope(&["arr:write"]));
        assert!(!requester.has_any_scope(&["torrents:write"]));

        let operator = AuthContext {
            user_id: "4".into(),
            username: "o".into(),
            is_admin: false,
            role: "operator".into(),
            scopes: scopes_for_role("operator"),
            is_api_token: false,
            session: None,
        };
        assert!(operator.has_any_scope(&["torrents:write"]));
        assert!(operator.has_any_scope(&["sync:write"]));
    }

    fn parts_from_trusted_peer(peer: &str, xff: Option<&str>) -> Parts {
        let mut req = axum::http::Request::builder().body(()).unwrap();
        req.extensions_mut().insert(axum::extract::ConnectInfo(
            peer.parse::<std::net::SocketAddr>().unwrap(),
        ));
        if let Some(xff) = xff {
            req.headers_mut().insert("x-forwarded-for", xff.parse().unwrap());
        }
        req.into_parts().0
    }

    /// Tests that change the global trusted-proxy list take this lock.
    pub(super) static PROXY_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

    #[test]
    fn client_ip_ignores_a_spoofed_prefix_and_uses_the_hop_the_trusted_proxy_appended() {
        let _g = PROXY_LOCK.lock();
        // The container's nginx (loopback) appends the address it saw; anything before that
        // came from the client. A LAN machine is not a proxy unless it's listed.
        set_trusted_proxies(&[]);
        let parts = parts_from_trusted_peer("127.0.0.1:1234", Some("203.0.113.9, 10.0.0.5"));
        assert_eq!(extract_client_ip(&parts), "10.0.0.5");
        // With 10.0.0.0/8 listed as a proxy, the hop before it is the client.
        set_trusted_proxies(&["10.0.0.0/8".to_string()]);
        let parts = parts_from_trusted_peer("127.0.0.1:1234", Some("203.0.113.9, 10.0.0.5"));
        assert_eq!(extract_client_ip(&parts), "203.0.113.9");
        set_trusted_proxies(&[]);
    }

    #[test]
    fn client_ip_is_the_last_untrusted_hop() {
        let _g = PROXY_LOCK.lock();
        set_trusted_proxies(&[]);
        let parts = parts_from_trusted_peer("127.0.0.1:1234", Some("10.0.0.1, 10.0.0.2"));
        assert_eq!(extract_client_ip(&parts), "10.0.0.2");
    }

    #[test]
    fn client_ip_from_an_untrusted_peer_ignores_forwarded_for_entirely() {
        // No reverse proxy in front — the header is whatever the direct, untrusted caller sent.
        let parts = parts_from_trusted_peer("203.0.113.1:1234", Some("1.2.3.4"));
        assert_eq!(extract_client_ip(&parts), "203.0.113.1");
    }
}

#[cfg(test)]
mod proxy_tests {
    use super::*;

    #[test]
    fn only_loopback_and_listed_proxies_are_trusted() {
        let _g = super::tests::PROXY_LOCK.lock();
        set_trusted_proxies(&["10.0.0.0/8".into(), "192.168.1.5".into(), "nonsense".into()]);
        assert!(is_trusted_proxy_ip("127.0.0.1".parse().unwrap()));
        assert!(is_trusted_proxy_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(is_trusted_proxy_ip("10.9.8.7".parse().unwrap()));
        assert!(is_trusted_proxy_ip("192.168.1.5".parse().unwrap()));
        assert!(!is_trusted_proxy_ip("192.168.1.6".parse().unwrap()));
        set_trusted_proxies(&[]);
        assert!(!is_trusted_proxy_ip("10.9.8.7".parse().unwrap()));
    }
}
