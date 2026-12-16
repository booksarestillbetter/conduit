// src/api/poster_routes.rs
use crate::api::{shared_http_client, validate_integration_url};
use crate::auth::{AppState, RequireRead};
use axum::{
    body::Body,
    extract::{Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use parking_lot::Mutex;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const MAX_POSTER_BYTES: usize = 5 * 1024 * 1024;
const MEM_CACHE_MAX_ITEMS: usize = 256;
const MEM_CACHE_MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Deserialize)]
pub struct PosterQuery {
    pub url: String,
}

#[derive(Clone)]
struct CachedPoster {
    bytes: Arc<Vec<u8>>,
    content_type: &'static str,
    etag: String,
}

struct PosterMemCache {
    entries: HashMap<String, CachedPoster>,
    order: VecDeque<String>,
    total_bytes: usize,
}

impl PosterMemCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            total_bytes: 0,
        }
    }

    fn get(&self, key: &str) -> Option<CachedPoster> {
        self.entries.get(key).cloned()
    }

    fn insert(&mut self, key: String, item: CachedPoster) {
        let item_len = item.bytes.len();
        if item_len > MEM_CACHE_MAX_BYTES / 4 {
            return;
        }
        if let Some(prev) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.bytes.len());
            self.order.retain(|k| k != &key);
        }
        while self.entries.len() >= MEM_CACHE_MAX_ITEMS
            || self.total_bytes + item_len > MEM_CACHE_MAX_BYTES
        {
            if let Some(oldest) = self.order.pop_front() {
                if let Some(removed) = self.entries.remove(&oldest) {
                    self.total_bytes = self.total_bytes.saturating_sub(removed.bytes.len());
                }
            } else {
                break;
            }
        }
        self.total_bytes += item_len;
        self.order.push_back(key.clone());
        self.entries.insert(key, item);
    }
}

static POSTER_MEM_CACHE: OnceLock<Mutex<PosterMemCache>> = OnceLock::new();

fn mem_cache() -> &'static Mutex<PosterMemCache> {
    POSTER_MEM_CACHE.get_or_init(|| Mutex::new(PosterMemCache::new()))
}

/// Rewrites oversized TMDB original/backdrop poster URLs to `w342`, which is sharp for
/// card/row thumbnails and ~50-100x smaller than `/original/`.
pub fn optimize_poster_url(raw: &str) -> String {
    if let Ok(mut parsed) = reqwest::Url::parse(raw.trim()) {
        if parsed.host_str() == Some("image.tmdb.org") {
            let path = parsed.path().to_string();
            for prefix in ["/t/p/original/", "/t/p/w1280/", "/t/p/w780/"] {
                if let Some(rest) = path.strip_prefix(prefix) {
                    parsed.set_path(&format!("/t/p/w342/{}", rest));
                    return parsed.to_string();
                }
            }
        }
        return parsed.to_string();
    }
    raw.trim().to_string()
}

fn is_private_or_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unicast_link_local()
                || v6.is_unique_local()
                || v6.is_unspecified()
        }
    }
}

async fn is_allowed_poster_url(state: &AppState, url: &reqwest::Url) -> bool {
    let host = match url.host_str() {
        Some(h) => h.to_ascii_lowercase(),
        None => return false,
    };
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let is_local_name = bare == "localhost"
        || bare.ends_with(".local")
        || bare.ends_with(".internal")
        || bare
            .parse::<IpAddr>()
            .map(is_private_or_loopback_ip)
            .unwrap_or(false);

    if !is_local_name {
        return true;
    }

    // Allow local/LAN URLs only when they match a configured media integration host
    let cfg = state.config.get().await;
    let configured_urls = cfg
        .sonarr
        .primary
        .iter()
        .chain(cfg.sonarr.replicas.iter())
        .chain(cfg.radarr.primary.iter())
        .chain(cfg.radarr.replicas.iter())
        .chain(cfg.lidarr.primary.iter())
        .chain(cfg.lidarr.replicas.iter())
        .map(|n| n.base_url.as_str())
        .chain(cfg.plex.nodes.iter().map(|n| n.url.as_str()));

    configured_urls.into_iter().any(|raw| {
        !raw.is_empty()
            && reqwest::Url::parse(raw)
                .ok()
                .and_then(|u| u.host_str().map(|h| h.eq_ignore_ascii_case(&host)))
                .unwrap_or(false)
    })
}

fn detect_image_mime(bytes: &[u8], header_ct: Option<&str>) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if let Some(ct) = header_ct {
        let lower = ct.to_ascii_lowercase();
        if lower.starts_with("image/jpeg") || lower.starts_with("image/jpg") {
            return Some("image/jpeg");
        }
        if lower.starts_with("image/png") {
            return Some("image/png");
        }
        if lower.starts_with("image/webp") {
            return Some("image/webp");
        }
        if lower.starts_with("image/gif") {
            return Some("image/gif");
        }
    }
    None
}

fn cache_key(url: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn poster_cache_dir(state: &AppState) -> PathBuf {
    state
        .db
        .db_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("poster_cache")
}

fn build_poster_response(
    req_headers: &HeaderMap,
    poster: &CachedPoster,
    cache_status: &'static str,
) -> Response {
    if let Some(inm) = req_headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        if inm.trim() == poster.etag {
            return Response::builder()
                .status(StatusCode::NOT_MODIFIED)
                .header(header::ETAG, poster.etag.as_str())
                .header(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("public, max-age=604800, immutable"),
                )
                .header("X-Poster-Cache", cache_status)
                .body(Body::empty())
                .unwrap();
        }
    }

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, HeaderValue::from_static(poster.content_type))
        .header(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=604800, immutable"),
        )
        .header(header::ETAG, poster.etag.as_str())
        .header("X-Poster-Cache", cache_status)
        .header("X-Content-Type-Options", "nosniff")
        .body(Body::from(poster.bytes.as_ref().clone()))
        .unwrap()
}

pub async fn get_poster(
    State(state): State<AppState>,
    _auth: RequireRead,
    req_headers: HeaderMap,
    Query(params): Query<PosterQuery>,
) -> Response {
    let optimized = optimize_poster_url(&params.url);
    let parsed = match validate_integration_url(&optimized) {
        Ok(u) => u,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };

    if !is_allowed_poster_url(&state, &parsed).await {
        return StatusCode::FORBIDDEN.into_response();
    }

    let key = cache_key(parsed.as_str());
    let etag = format!("\"{}\"", &key[..16]);

    // 1. In-memory cache
    if let Some(cached) = mem_cache().lock().get(&key) {
        return build_poster_response(&req_headers, &cached, "HIT-MEM");
    }

    // 2. Disk cache
    let dir = poster_cache_dir(&state);
    let file_path = dir.join(&key);
    if let Ok(bytes) = tokio::fs::read(&file_path).await {
        if let Some(ct) = detect_image_mime(&bytes, None) {
            let cached = CachedPoster {
                bytes: Arc::new(bytes),
                content_type: ct,
                etag,
            };
            mem_cache().lock().insert(key, cached.clone());
            return build_poster_response(&req_headers, &cached, "HIT-DISK");
        }
    }

    // 3. Upstream fetch
    let resp = match shared_http_client()
        .get(parsed.as_str())
        .timeout(Duration::from_secs(8))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        _ => return StatusCode::BAD_GATEWAY.into_response(),
    };

    let header_ct = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    if let Some(len) = resp.content_length() {
        if len as usize > MAX_POSTER_BYTES {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response();
        }
    }

    let bytes = match resp.bytes().await {
        Ok(b) if b.len() <= MAX_POSTER_BYTES => b.to_vec(),
        _ => return StatusCode::BAD_GATEWAY.into_response(),
    };

    let ct = match detect_image_mime(&bytes, header_ct.as_deref()) {
        Some(ct) => ct,
        None => return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response(),
    };

    // Best-effort persist to disk cache
    let bytes_arc = Arc::new(bytes);
    let write_bytes = bytes_arc.clone();
    let write_path = file_path.clone();
    tokio::spawn(async move {
        if tokio::fs::create_dir_all(&dir).await.is_ok() {
            let _ = tokio::fs::write(&write_path, write_bytes.as_slice()).await;
        }
    });

    let cached = CachedPoster {
        bytes: bytes_arc,
        content_type: ct,
        etag,
    };
    mem_cache().lock().insert(key, cached.clone());
    build_poster_response(&req_headers, &cached, "MISS")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optimizes_tmdb_original_and_large_posters() {
        assert_eq!(
            optimize_poster_url("https://image.tmdb.org/t/p/original/abc123.jpg"),
            "https://image.tmdb.org/t/p/w342/abc123.jpg"
        );
        assert_eq!(
            optimize_poster_url("https://image.tmdb.org/t/p/w1280/abc123.jpg"),
            "https://image.tmdb.org/t/p/w342/abc123.jpg"
        );
        assert_eq!(
            optimize_poster_url("https://artworks.thetvdb.com/banners/posters/123.jpg"),
            "https://artworks.thetvdb.com/banners/posters/123.jpg"
        );
    }

    #[test]
    fn detects_magic_image_headers() {
        assert_eq!(detect_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0], None), Some("image/jpeg"));
        assert_eq!(detect_image_mime(b"\x89PNG\r\n\x1a\nxxxx", None), Some("image/png"));
        assert_eq!(detect_image_mime(b"RIFF\x00\x00\x00\x00WEBP", None), Some("image/webp"));
        assert_eq!(detect_image_mime(b"<html>nope</html>", None), None);
    }
}
