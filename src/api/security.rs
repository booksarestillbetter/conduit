//! Response headers and request guards applied to every route.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use axum::{
    extract::{FromRequestParts, Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use parking_lot::Mutex;

use crate::auth::AppState;

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
img-src * data: blob:; font-src 'self' data:; connect-src 'self' ws: wss:; object-src 'none'; \
base-uri 'self'; form-action 'self'; frame-ancestors 'none'";

fn is_docs(path: &str) -> bool {
    path.starts_with("/swagger-ui") || path.starts_with("/api-docs")
}

/// Standard hardening headers. The Content-Security-Policy is left off the API docs, whose
/// page needs its own scripts and styles.
pub async fn security_headers(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let https = crate::auth::middleware::native_tls()
        || req
            .headers()
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("https"));
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.entry("x-content-type-options").or_insert(HeaderValue::from_static("nosniff"));
    h.entry("x-frame-options").or_insert(HeaderValue::from_static("DENY"));
    h.entry("referrer-policy").or_insert(HeaderValue::from_static("same-origin"));
    h.entry("permissions-policy").or_insert(HeaderValue::from_static("camera=(), microphone=(), geolocation=()"));
    if !is_docs(&path) {
        h.entry("content-security-policy").or_insert(HeaderValue::from_static(CSP));
    }
    if https {
        h.entry(header::STRICT_TRANSPORT_SECURITY).or_insert(HeaderValue::from_static("max-age=31536000"));
    }
    resp
}

/// The API docs are public unless `system.docs_public` is turned off.
pub async fn docs_access(State(state): State<AppState>, req: Request, next: Next) -> Response {
    if is_docs(req.uri().path()) && !state.config.get().await.system.docs_public {
        let (mut parts, body) = req.into_parts();
        if crate::auth::RequireRead::from_request_parts(&mut parts, &state).await.is_err() {
            return (StatusCode::UNAUTHORIZED, "Sign in to view the API docs").into_response();
        }
        return next.run(Request::from_parts(parts, body)).await;
    }
    next.run(req).await
}

/// Inbound webhooks need no sign-in, so each sending address is limited to
/// [`WEBHOOK_LIMIT`] requests a minute (well above what an Arr app sends, even during a big
/// import) to keep a flood from filling the database or setting off notifications.
const WEBHOOK_LIMIT: u32 = 600;
const WEBHOOK_WINDOW: Duration = Duration::from_secs(60);

fn webhook_buckets() -> &'static Mutex<HashMap<IpAddr, (Instant, u32)>> {
    static B: OnceLock<Mutex<HashMap<IpAddr, (Instant, u32)>>> = OnceLock::new();
    B.get_or_init(|| Mutex::new(HashMap::new()))
}

fn is_webhook(path: &str) -> bool {
    path.ends_with("/inbound") || path.starts_with("/api/webhooks/")
}

pub async fn webhook_rate_limit(req: Request, next: Next) -> Response {
    if is_webhook(req.uri().path()) {
        // The real sender, not the container's own nginx (which every request passes through).
        let (parts, body) = req.into_parts();
        let ip: Option<IpAddr> = crate::auth::middleware::extract_client_ip(&parts).parse().ok();
        let req = Request::from_parts(parts, body);
        if let Some(ip) = ip {
            let now = Instant::now();
            let mut map = webhook_buckets().lock();
            if map.len() > 10_000 {
                map.retain(|_, (start, _)| now.duration_since(*start) < WEBHOOK_WINDOW);
            }
            let entry = map.entry(ip).or_insert((now, 0));
            if now.duration_since(entry.0) >= WEBHOOK_WINDOW {
                *entry = (now, 0);
            }
            entry.1 += 1;
            if entry.1 > WEBHOOK_LIMIT {
                return (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "60")], "Too many webhook requests").into_response();
            }
        }
        return next.run(req).await;
    }
    next.run(req).await
}
