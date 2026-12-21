// src/api/poster_routes.rs
use crate::api::validate_integration_url;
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

/// Configured Arr and Plex server URLs: the only local addresses posters may come from.
async fn configured_media_urls(state: &AppState) -> Vec<reqwest::Url> {
    let cfg = state.config.get().await;
    crate::config::ArrApp::ALL
        .into_iter()
        .flat_map(|app| cfg.all_arr_nodes(app))
        .map(|n| n.base_url.clone())
        .chain(cfg.plex.nodes.iter().map(|n| n.url.clone()))
        .filter_map(|raw| reqwest::Url::parse(raw.trim()).ok())
        .collect()
}

async fn is_allowed_poster_url(state: &AppState, url: &reqwest::Url) -> bool {
    let host = match url.host_str() {
        Some(h) => h.to_ascii_lowercase(),
        None => return false,
    };
    let configured = configured_media_urls(state).await;
    // Let the poster client resolve the configured host names to local addresses.
    crate::net::set_local_hosts(configured.iter().filter_map(|u| u.host_str().map(str::to_ascii_lowercase)).collect());
    poster_url_allowed(url, &host, &configured)
}

/// The decision itself, without the config lookup (so it can be tested).
fn poster_url_allowed(url: &reqwest::Url, host: &str, configured: &[reqwest::Url]) -> bool {
    let same_server = |u: &reqwest::Url| {
        u.scheme() == url.scheme() && u.host_str().is_some_and(|h| h.eq_ignore_ascii_case(host)) && u.port_or_known_default() == url.port_or_known_default()
    };
    // A configured server's host may resolve to a local address (split-horizon DNS), so its
    // name is only good for that server itself: same scheme and port, never another port.
    if configured.iter().any(|u| u.host_str().is_some_and(|h| h.eq_ignore_ascii_case(host))) {
        return configured.iter().any(same_server);
    }

    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let is_local_name = bare == "localhost"
        || bare.ends_with(".local")
        || bare.ends_with(".internal")
        || bare.ends_with(".lan")
        || bare.ends_with(".home.arpa")
        || bare.parse::<IpAddr>().map(crate::net::is_private).unwrap_or(false);

    if !is_local_name {
        // Public names are checked again after DNS by the poster client.
        return true;
    }

    // Local addresses only when scheme, host and port all match a configured server.
    configured.iter().any(same_server)
}

/// The image type from the file's own first bytes. The server's Content-Type is not trusted:
/// anything that isn't really a JPEG, PNG, WebP or GIF is refused (and never cached).
fn detect_image_mime(bytes: &[u8]) -> Option<&'static str> {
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
                    HeaderValue::from_static("private, max-age=604800, immutable"),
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
            HeaderValue::from_static("private, max-age=604800, immutable"),
        )
        .header(header::ETAG, poster.etag.as_str())
        .header("X-Poster-Cache", cache_status)
        .header("X-Content-Type-Options", "nosniff")
        .body(Body::from(poster.bytes.as_ref().clone()))
        .unwrap()
}

/// Upper bound on the poster disk cache.
const MAX_DISK_CACHE_BYTES: u64 = 512 * 1024 * 1024;

/// Deletes the least recently modified cached posters until the folder fits in `max_bytes`.
fn trim_disk_cache(dir: &std::path::Path, max_bytes: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|f| f.0);
    for (_, len, path) in files {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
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
        if let Some(ct) = detect_image_mime(&bytes) {
            let cached = CachedPoster {
                bytes: Arc::new(bytes),
                content_type: ct,
                etag,
            };
            mem_cache().lock().insert(key, cached.clone());
            return build_poster_response(&req_headers, &cached, "HIT-DISK");
        }
    }

    // 3. Upstream fetch, streamed so an endless or oversized body stops at the cap.
    let mut resp = match crate::net::poster_client()
        .get(parsed.as_str())
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        _ => return StatusCode::BAD_GATEWAY.into_response(),
    };

    if let Some(len) = resp.content_length() {
        if len as usize > MAX_POSTER_BYTES {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response();
        }
    }

    let mut bytes: Vec<u8> = Vec::new();
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if bytes.len() + chunk.len() > MAX_POSTER_BYTES {
                    return StatusCode::PAYLOAD_TOO_LARGE.into_response();
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(_) => return StatusCode::BAD_GATEWAY.into_response(),
        }
    }

    let ct = match detect_image_mime(&bytes) {
        Some(ct) => ct,
        None => return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response(),
    };

    // Best-effort persist to disk cache: written to a temp file and renamed, so a half-written
    // file is never served, then the cache is trimmed to its size limit.
    let bytes_arc = Arc::new(bytes);
    let write_bytes = bytes_arc.clone();
    let write_path = file_path.clone();
    tokio::spawn(async move {
        if tokio::fs::create_dir_all(&dir).await.is_ok() {
            // A unique temp name, so two requests for the same poster can't write one file.
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let tmp = write_path.with_extension(format!("{}.{n}.part", std::process::id()));
            if tokio::fs::write(&tmp, write_bytes.as_slice()).await.is_ok() && tokio::fs::rename(&tmp, &write_path).await.is_err() {
                let _ = tokio::fs::remove_file(&tmp).await;
            }
            let _ = tokio::task::spawn_blocking(move || trim_disk_cache(&dir, MAX_DISK_CACHE_BYTES)).await;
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
    fn a_configured_hosts_name_only_reaches_that_server() {
        let configured = vec![reqwest::Url::parse("http://media.example.com:8989").unwrap(), reqwest::Url::parse("https://plex.example.com:32400").unwrap()];
        let ok = |u: &str| {
            let url = reqwest::Url::parse(u).unwrap();
            let host = url.host_str().unwrap().to_ascii_lowercase();
            poster_url_allowed(&url, &host, &configured)
        };
        assert!(ok("http://media.example.com:8989/MediaCover/1/poster.jpg"));
        // Same (possibly split-horizon) host name, other port or scheme: refused.
        assert!(!ok("http://media.example.com:6379/"));
        assert!(!ok("https://media.example.com:8989/x.jpg"));
        assert!(ok("https://plex.example.com:32400/photo"));
        // Unconfigured public names are still fine (the resolver blocks private addresses).
        assert!(ok("https://image.tmdb.org/t/p/w342/abc.jpg"));
        assert!(!ok("http://192.168.1.10:8080/x.jpg"));
    }

    #[test]
    fn detects_magic_image_headers() {
        assert_eq!(detect_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(detect_image_mime(b"\x89PNG\r\n\x1a\nxxxx"), Some("image/png"));
        assert_eq!(detect_image_mime(b"RIFF\x00\x00\x00\x00WEBP"), Some("image/webp"));
        assert_eq!(detect_image_mime(b"<html>nope</html>"), None);
    }
}
