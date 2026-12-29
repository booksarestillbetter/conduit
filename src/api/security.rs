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
img-src 'self' data: blob: https:; font-src 'self' data:; connect-src 'self' ws: wss:; object-src 'none'; \
base-uri 'self'; form-action 'self'; frame-ancestors 'none'";

fn is_docs(path: &str) -> bool {
    path.starts_with("/swagger-ui") || path.starts_with("/api-docs")
}

/// Headers only a reverse proxy should set. From anyone else they're removed before any handler
/// sees them, so a client can't claim HTTPS (Secure cookies, HSTS, pairing links) or another host.
const FORWARDED_HEADERS: [&str; 7] =
    ["x-forwarded-proto", "x-forwarded-host", "x-forwarded-port", "x-forwarded-ssl", "x-forwarded-for", "x-real-ip", "forwarded"];

/// Drops the forwarded headers unless the connection comes from a trusted proxy (loopback, which
/// includes the image's own nginx, or `system.trusted_proxies`).
pub async fn strip_untrusted_forwarded(mut req: Request, next: Next) -> Response {
    let peer = req.extensions().get::<axum::extract::ConnectInfo<std::net::SocketAddr>>().map(|c| c.0.ip());
    if let Some(ip) = peer {
        if !crate::auth::middleware::is_trusted_proxy_ip(ip) {
            strip_forwarded(req.headers_mut());
        }
    }
    next.run(req).await
}

fn strip_forwarded(h: &mut axum::http::HeaderMap) {
    for name in FORWARDED_HEADERS {
        h.remove(name);
    }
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
const BLOCKLIST_LIMIT: u32 = 60;
const WEBHOOK_WINDOW: Duration = Duration::from_secs(60);

type RateBuckets = Mutex<HashMap<(IpAddr, bool), (Instant, u32)>>;

fn rate_buckets() -> &'static RateBuckets {
    static B: OnceLock<RateBuckets> = OnceLock::new();
    B.get_or_init(|| Mutex::new(HashMap::new()))
}

fn is_webhook(path: &str) -> bool {
    path.ends_with("/inbound") || path.starts_with("/api/webhooks/") || path.starts_with("/api/webhook/") || path.starts_with("/webhook/")
}

fn is_hosted_blocklist(path: &str) -> bool {
    path.starts_with("/api/blocklist/")
}

pub async fn webhook_rate_limit(req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let (limited, is_blocklist, limit) = if is_webhook(path) {
        (true, false, WEBHOOK_LIMIT)
    } else if is_hosted_blocklist(path) {
        (true, true, BLOCKLIST_LIMIT)
    } else {
        (false, false, 0)
    };
    if limited {
        // The real sender, not the container's own nginx (which every request passes through).
        let (parts, body) = req.into_parts();
        let ip: Option<IpAddr> = crate::auth::middleware::extract_client_ip(&parts).parse().ok();
        let req = Request::from_parts(parts, body);
        if let Some(ip) = ip {
            let now = Instant::now();
            let mut map = rate_buckets().lock();
            if map.len() > 10_000 {
                map.retain(|_, (start, _)| now.duration_since(*start) < WEBHOOK_WINDOW);
                // Still full (a burst from many addresses): drop the oldest windows.
                if map.len() > 10_000 {
                    let mut starts: Vec<Instant> = map.values().map(|(s, _)| *s).collect();
                    starts.sort_unstable();
                    let cutoff = starts[map.len() - 10_000];
                    map.retain(|_, (start, _)| *start > cutoff);
                }
            }
            let entry = map.entry((ip, is_blocklist)).or_insert((now, 0));
            if now.duration_since(entry.0) >= WEBHOOK_WINDOW {
                *entry = (now, 0);
            }
            entry.1 += 1;
            if entry.1 > limit {
                return (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "60")], "Too many requests").into_response();
            }
        }
        return next.run(req).await;
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    #[test]
    fn forwarded_headers_are_all_removed() {
        let mut h = axum::http::HeaderMap::new();
        for n in super::FORWARDED_HEADERS {
            h.insert(n, "x".parse().unwrap());
        }
        h.insert("x-api-key", "k".parse().unwrap());
        super::strip_forwarded(&mut h);
        assert_eq!(h.len(), 1);
    }

    #[test]
    fn every_webhook_alias_is_rate_limited() {
        for path in ["/api/sonarr/inbound", "/api/webhooks/plex", "/api/webhook/ombi", "/webhook/sonarr"] {
            assert!(super::is_webhook(path), "{path}");
        }
        assert!(super::is_hosted_blocklist("/api/blocklist/abc/all.p2p"));
        assert!(!super::is_hosted_blocklist("/api/blocklists"));
        assert!(!super::is_webhook("/api/torrents"));
    }
}
