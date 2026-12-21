// src/trakt_client.rs
//! Trakt API calls: signing in, keeping the token fresh, and reading and adding to the account's
//! watch history (`engines::watch_sync`).

use crate::config::ConfigManager;
use serde::Deserialize;
use tracing::{info, warn};

pub const API_BASE: &str = "https://api.trakt.tv";

/// Refresh this long before the token actually expires, so a request in flight when it lapses
/// doesn't fail.
const REFRESH_MARGIN_SECS: i64 = 3600;

fn http_client() -> reqwest::Client {
    crate::api::shared_http_client().clone()
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TraktIds {
    pub imdb: Option<String>,
    pub tmdb: Option<i64>,
    pub tvdb: Option<i64>,
}

impl TraktIds {
    /// In the form Plex uses for an item's ids.
    pub fn plex_guids(&self) -> Vec<String> {
        [
            self.imdb.as_ref().map(|id| format!("imdb://{id}")),
            self.tmdb.map(|id| format!("tmdb://{id}")),
            self.tvdb.map(|id| format!("tvdb://{id}")),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TraktTitle {
    pub ids: TraktIds,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TraktEpisode {
    pub season: i64,
    pub number: i64,
}

/// One play in the account's history: a movie, or an episode together with its show.
#[derive(Debug, Clone, Deserialize)]
pub struct HistoryEntry {
    pub watched_at: String,
    #[serde(default)]
    pub movie: Option<TraktTitle>,
    #[serde(default)]
    pub episode: Option<TraktEpisode>,
    #[serde(default)]
    pub show: Option<TraktTitle>,
}

fn auth_headers(req: reqwest::RequestBuilder, client_id: &str, access_token: &str) -> reqwest::RequestBuilder {
    req.header("Content-Type", "application/json")
        .header("trakt-api-version", "2")
        .header("trakt-api-key", client_id)
        .header("Authorization", format!("Bearer {}", access_token))
}

/// Sends a request, waiting and retrying (twice at most) when Trakt says "too many requests".
/// Trakt's limits are per user, and the `Retry-After` header says how long to wait.
async fn send_with_retry(req: reqwest::RequestBuilder) -> anyhow::Result<reqwest::Response> {
    let mut attempt = 0;
    loop {
        let Some(this) = req.try_clone() else {
            return Ok(req.send().await?);
        };
        let res = this.send().await?;
        if res.status().as_u16() != 429 || attempt >= 2 {
            return Ok(res);
        }
        let wait = res
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(10)
            .clamp(1, 60);
        tracing::info!("Trakt asked to slow down; retrying in {wait}s");
        tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
        attempt += 1;
    }
}

/// `GET /sync/history`: every play since `since` (or ever), newest first, read page by page.
pub async fn fetch_history(
    base_url: &str,
    client_id: &str,
    access_token: &str,
    since: Option<chrono::DateTime<chrono::Utc>>,
) -> anyhow::Result<Vec<HistoryEntry>> {
    let mut all = Vec::new();
    let mut page = 1u32;
    loop {
        let mut query = vec![("page", page.to_string()), ("limit", "250".to_string())];
        if let Some(since) = since {
            query.push(("start_at", since.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)));
        }
        let req = http_client()
            .get(format!("{}/sync/history", base_url.trim_end_matches('/')))
            .query(&query);
        let res = send_with_retry(auth_headers(req, client_id, access_token)).await?.error_for_status()?;
        let pages: u32 = res
            .headers()
            .get("x-pagination-page-count")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        all.extend(res.json::<Vec<HistoryEntry>>().await?);
        if page >= pages {
            return Ok(all);
        }
        page += 1;
    }
}

/// `POST /sync/history`. Returns how many plays Trakt recorded.
pub async fn add_to_history(base_url: &str, client_id: &str, access_token: &str, body: &serde_json::Value) -> anyhow::Result<i64> {
    let req = http_client().post(format!("{}/sync/history", base_url.trim_end_matches('/')));
    let res: serde_json::Value = send_with_retry(auth_headers(req, client_id, access_token).json(body))
        .await?
        .error_for_status()?
        .json()
        .await?;
    let added = |kind: &str| res["added"][kind].as_i64().unwrap_or(0);
    Ok(added("movies") + added("episodes"))
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: i64,
    #[serde(default)]
    created_at: Option<i64>,
}

/// A fresh token pair from Trakt. `expires_at` is a Unix timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshedTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: i64,
}

/// `POST /oauth/token` with the `refresh_token` grant. Trakt refresh tokens are single use: the
/// response carries a new one, and the old one stops working, so the caller must store the
/// result before doing anything else.
pub async fn refresh_tokens(
    base_url: &str,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> anyhow::Result<RefreshedTokens> {
    let mut body = serde_json::json!({
        "refresh_token": refresh_token,
        "client_id": client_id,
        "redirect_uri": "urn:ietf:wg:oauth:2.0:oob",
        "grant_type": "refresh_token",
    });
    if !client_secret.trim().is_empty() {
        body["client_secret"] = serde_json::Value::String(client_secret.to_string());
    }
    let res = http_client()
        .post(format!("{}/oauth/token", base_url.trim_end_matches('/')))
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await?;
    let status = res.status();
    if !status.is_success() {
        anyhow::bail!("Trakt refused the token refresh (HTTP {status}); re-authorize Trakt in Settings");
    }
    let t: TokenResponse = res.json().await?;
    Ok(RefreshedTokens {
        access_token: t.access_token,
        refresh_token: t.refresh_token,
        expires_at: t.created_at.unwrap_or_else(|| chrono::Utc::now().timestamp()) + t.expires_in,
    })
}

/// What `POST /oauth/device/code` returns: the user types `user_code` at `verification_url`
/// while we poll with `device_code` every `interval` seconds.
#[derive(Debug, Clone, Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_url: String,
    pub expires_in: u64,
    pub interval: u64,
}

/// Starts a device login. It needs no redirect: the `urn:ietf:wg:oauth:2.0:oob` address makes
/// browsers open whatever app is registered for `urn:` links.
pub async fn start_device_login(base_url: &str, client_id: &str) -> anyhow::Result<DeviceCode> {
    let res = http_client()
        .post(format!("{}/oauth/device/code", base_url.trim_end_matches('/')))
        .json(&serde_json::json!({ "client_id": client_id.trim() }))
        .send()
        .await?;
    match res.status().as_u16() {
        200 => Ok(res.json().await?),
        401 => anyhow::bail!("Trakt doesn't recognise this Client ID; check it against your app on Trakt"),
        s => anyhow::bail!("Trakt refused to start the sign-in (HTTP {s})"),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum DevicePoll {
    /// Not approved yet (or Trakt is briefly unavailable): ask again after the interval.
    Pending,
    Connected(RefreshedTokens),
    /// This login is over; the text says why.
    Failed(String),
}

/// Asks once whether the user has approved the device login.
pub async fn poll_device_login(
    base_url: &str,
    client_id: &str,
    client_secret: &str,
    device_code: &str,
) -> anyhow::Result<DevicePoll> {
    let mut body = serde_json::json!({ "code": device_code, "client_id": client_id.trim() });
    if !client_secret.trim().is_empty() {
        body["client_secret"] = serde_json::Value::String(client_secret.trim().to_string());
    }
    let res = http_client()
        .post(format!("{}/oauth/device/token", base_url.trim_end_matches('/')))
        .json(&body)
        .send()
        .await?;
    let status = res.status();
    if status.is_success() {
        let t: TokenResponse = res.json().await?;
        return Ok(DevicePoll::Connected(RefreshedTokens {
            access_token: t.access_token,
            refresh_token: t.refresh_token,
            expires_at: t.created_at.unwrap_or_else(|| chrono::Utc::now().timestamp()) + t.expires_in,
        }));
    }
    if status.as_u16() == 429 || status.is_server_error() {
        return Ok(DevicePoll::Pending);
    }
    // Trakt answers with bare status codes; a standard OAuth error in the body is honoured too.
    let error = res
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
        .unwrap_or_default();
    Ok(match (status.as_u16(), error.as_str()) {
        (_, "authorization_pending" | "slow_down") | (400, "") => DevicePoll::Pending,
        (418, _) | (_, "access_denied") => DevicePoll::Failed("The sign-in was declined on Trakt.".into()),
        (410, _) | (_, "expired_token") => {
            DevicePoll::Failed("The Trakt code expired before it was approved; please start again.".into())
        }
        (404 | 409, _) => DevicePoll::Failed("This Trakt code is no longer valid; please start again.".into()),
        (401, _) | (_, "invalid_client") => DevicePoll::Failed(
            "Trakt rejected the app's credentials. Check the Client ID, and enter the Client Secret from your app on Trakt.".into(),
        ),
        (s, _) => DevicePoll::Failed(format!("Trakt refused the sign-in (HTTP {s} {error}).")),
    })
}

/// Whether a stored token should be refreshed now: we hold what a refresh needs (`client_id`
/// and `refresh_token`; `client_secret` is optional for PKCE apps) and the token's expiry is
/// within the margin, past, or not recorded yet (a token pasted in by hand has none; refreshing
/// once records one).
fn needs_refresh(trakt: &crate::config::TraktConfig, now: i64) -> bool {
    let has_refresh = trakt.refresh_token.as_deref().is_some_and(|t| !t.is_empty());
    !trakt.client_id.trim().is_empty()
        && has_refresh
        && trakt.token_expiry.is_none_or(|exp| now >= exp - REFRESH_MARGIN_SECS)
}

/// Protects freshly refreshed tokens from a settings page that was opened before the refresh.
/// Refreshing only ever moves `token_expiry` forward, so an incoming config whose expiry is
/// older than the stored one carries a stale token pair (and a refresh token Trakt has already
/// retired); the stored pair is kept instead of being overwritten by it.
pub fn keep_newer_tokens(stored: &crate::config::TraktConfig, incoming: &mut crate::config::TraktConfig) {
    let stale = match (stored.token_expiry, incoming.token_expiry) {
        (Some(s), Some(i)) => i < s,
        (Some(_), None) => incoming.refresh_token == stored.refresh_token || incoming.refresh_token.is_none(),
        _ => false,
    };
    if stale {
        incoming.access_token = stored.access_token.clone();
        incoming.refresh_token = stored.refresh_token.clone();
        incoming.token_expiry = stored.token_expiry;
    }
}

/// The access token to use for this sync cycle, refreshing it first when it is about to
/// expire and saving the new pair to the config. Returns `None` if Trakt isn't set up. If a
/// refresh fails, the current token is returned anyway (it may still work, and the failure is
/// logged); the next cycle tries again.
pub async fn current_access_token(config_mgr: &ConfigManager, base_url: &str, now: i64) -> Option<String> {
    // Trakt refresh tokens work once. Two callers refreshing at the same moment would spend
    // the same token twice and lose the session, so refreshes take turns, and each re-checks
    // after waiting (the other may already have refreshed).
    static REFRESH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = REFRESH.lock().await;
    let config = config_mgr.get().await;
    let trakt = &config.trakt;
    let access = trakt.access_token.clone().filter(|t| !t.is_empty());

    if !needs_refresh(trakt, now) {
        return access;
    }

    let refresh_token = trakt.refresh_token.clone().unwrap_or_default();
    match refresh_tokens(base_url, &trakt.client_id, &trakt.client_secret, &refresh_token).await {
        Ok(new) => {
            // Read the config again just before saving so edits made in the meantime survive;
            // only the three token fields change.
            let access_token = new.access_token.clone();
            let saved = config_mgr
                .modify(|latest| {
                    latest.trakt.access_token = Some(new.access_token);
                    latest.trakt.refresh_token = Some(new.refresh_token);
                    latest.trakt.token_expiry = Some(new.expires_at);
                })
                .await;
            match saved {
                Ok(()) => info!("Refreshed the Trakt access token"),
                Err(e) => warn!(
                    "Refreshed the Trakt token but could not save it ({e}); Trakt may need to be re-authorized after a restart"
                ),
            }
            Some(access_token)
        }
        Err(e) => {
            warn!("Trakt token refresh failed: {e}");
            access
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::TraktConfig;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// One-shot Trakt stand-in: answers every request with `status`/`body` and records the
    /// request bodies it received.
    async fn trakt(status: u16, body: serde_json::Value) -> (String, Arc<Mutex<Vec<serde_json::Value>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        tokio::spawn(async move {
            loop {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let start = loop {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break None;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break Some(i + 4);
                    }
                };
                let Some(start) = start else { continue };
                let head = String::from_utf8_lossy(&buf[..start]).to_ascii_lowercase();
                let len: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0);
                while buf.len() < start + len {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                // Trakt blocks requests without a User-Agent, so this stand-in does too.
                let (status, body) = if head.contains("\r\nuser-agent: conduit/") {
                    (status, body.clone())
                } else {
                    (403, serde_json::Value::Null)
                };
                if let Ok(v) = serde_json::from_slice(&buf[start..start + len]) {
                    seen2.lock().unwrap().push(v);
                }
                let text = body.to_string();
                let resp = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    text.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        (base, seen)
    }

    #[tokio::test]
    async fn device_login_start_returns_the_code_to_type() {
        let (base, seen) = trakt(200, serde_json::json!({
            "device_code": "dev", "user_code": "ABCD1234",
            "verification_url": "https://auth.trakt.tv/activate", "expires_in": 600, "interval": 6
        }))
        .await;
        let d = start_device_login(&base, " cid ").await.unwrap();
        assert_eq!((d.user_code.as_str(), d.interval), ("ABCD1234", 6));
        assert_eq!(seen.lock().unwrap()[0], serde_json::json!({ "client_id": "cid" }));

        let (base, _) = trakt(401, serde_json::json!({ "error": "invalid_client" })).await;
        let err = start_device_login(&base, "cid").await.unwrap_err().to_string();
        assert!(err.contains("Client ID"), "{err}");
    }

    #[tokio::test]
    async fn device_login_poll_tells_waiting_from_finished() {
        let none = serde_json::Value::Null;
        for (status, body) in [
            (400, none.clone()),
            (400, serde_json::json!({ "error": "authorization_pending" })),
            (429, none.clone()),
            (503, none.clone()),
        ] {
            let (base, _) = trakt(status, body).await;
            assert_eq!(poll_device_login(&base, "cid", "", "dev").await.unwrap(), DevicePoll::Pending, "{status}");
        }
        for (status, body, text) in [
            (404, none.clone(), "no longer valid"),
            (409, none.clone(), "no longer valid"),
            (410, none.clone(), "expired"),
            (418, none.clone(), "declined"),
            (401, none.clone(), "Client Secret"),
            (400, serde_json::json!({ "error": "access_denied" }), "declined"),
        ] {
            let (base, _) = trakt(status, body).await;
            match poll_device_login(&base, "cid", "", "dev").await.unwrap() {
                DevicePoll::Failed(m) => assert!(m.contains(text), "{status}: {m}"),
                other => panic!("{status}: {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn device_login_poll_returns_tokens_and_sends_the_secret_only_when_set() {
        let (base, seen) = trakt(200, serde_json::json!({
            "access_token": "a", "refresh_token": "r", "expires_in": 100, "created_at": 1000
        }))
        .await;
        let want = DevicePoll::Connected(RefreshedTokens {
            access_token: "a".into(),
            refresh_token: "r".into(),
            expires_at: 1100,
        });
        assert_eq!(poll_device_login(&base, "cid", "", "dev").await.unwrap(), want);
        assert_eq!(poll_device_login(&base, "cid", "shh", "dev").await.unwrap(), want);
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0], serde_json::json!({ "code": "dev", "client_id": "cid" }));
        assert_eq!(seen[1]["client_secret"], "shh");
    }

    fn cfg(expiry: Option<i64>) -> TraktConfig {
        TraktConfig {
            enabled: true,
            client_id: "cid".into(),
            client_secret: "secret".into(),
            access_token: Some("old-access".into()),
            refresh_token: Some("old-refresh".into()),
            token_expiry: expiry,
            sync_interval_mins: 360,
            sync_watched_back_to_plex: false,
        }
    }

    async fn manager(trakt: TraktConfig) -> (ConfigManager, tempfile::NamedTempFile) {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let mgr = ConfigManager::load_or_init(tmp.path().to_str().unwrap()).await.unwrap();
        let mut c = (*mgr.get().await).clone();
        c.trakt = trakt;
        mgr.update(c).await.unwrap();
        (mgr, tmp)
    }

    #[test]
    fn only_a_token_that_is_close_to_expiring_and_refreshable_is_refreshed() {
        let now = 1_000_000;
        assert!(!needs_refresh(&cfg(Some(now + 7200)), now), "plenty of time left");
        assert!(needs_refresh(&cfg(Some(now + 600)), now), "inside the margin");
        assert!(needs_refresh(&cfg(Some(now - 5)), now), "already expired");
        assert!(needs_refresh(&cfg(None), now), "unknown expiry: refresh once to learn it");

        let mut no_secret = cfg(Some(now - 5));
        no_secret.client_secret.clear();
        assert!(needs_refresh(&no_secret, now), "PKCE apps refresh without a client_secret");
        let mut no_client_id = cfg(Some(now - 5));
        no_client_id.client_id.clear();
        assert!(!needs_refresh(&no_client_id, now));
        let mut no_refresh = cfg(Some(now - 5));
        no_refresh.refresh_token = None;
        assert!(!needs_refresh(&no_refresh, now));
    }

    #[tokio::test]
    async fn an_expiring_token_is_refreshed_and_the_new_pair_is_saved() {
        let (base, seen) = trakt(
            200,
            serde_json::json!({"access_token":"new-access","refresh_token":"new-refresh","expires_in":86400,"created_at":2_000_000}),
        )
        .await;
        let now = 1_999_990;
        let (mgr, _tmp) = manager(cfg(Some(now + 60))).await;

        let token = current_access_token(&mgr, &base, now).await;
        assert_eq!(token.as_deref(), Some("new-access"));

        let saved = mgr.get().await.trakt.clone();
        assert_eq!(saved.access_token.as_deref(), Some("new-access"));
        assert_eq!(saved.refresh_token.as_deref(), Some("new-refresh"), "refresh tokens are single use");
        assert_eq!(saved.token_expiry, Some(2_000_000 + 86400));
        assert_eq!(saved.client_secret, "secret", "nothing else changes");

        let sent = seen.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["grant_type"], "refresh_token");
        assert_eq!(sent[0]["refresh_token"], "old-refresh");
        assert_eq!(sent[0]["client_id"], "cid");
        assert_eq!(sent[0]["client_secret"], "secret");
    }

    #[tokio::test]
    async fn a_token_with_time_left_is_used_without_calling_trakt() {
        let (base, seen) = trakt(500, serde_json::json!({})).await;
        let now = 1_000;
        let (mgr, _tmp) = manager(cfg(Some(now + 100_000))).await;
        assert_eq!(current_access_token(&mgr, &base, now).await.as_deref(), Some("old-access"));
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_refused_refresh_keeps_the_current_token_and_the_saved_config() {
        let (base, _seen) = trakt(401, serde_json::json!({"error":"invalid_grant"})).await;
        let now = 5_000;
        let (mgr, _tmp) = manager(cfg(Some(now - 1))).await;

        assert_eq!(current_access_token(&mgr, &base, now).await.as_deref(), Some("old-access"));
        let saved = mgr.get().await.trakt.clone();
        assert_eq!(saved.refresh_token.as_deref(), Some("old-refresh"));
        assert_eq!(saved.token_expiry, Some(now - 1));
    }

    #[test]
    fn a_stale_settings_page_cannot_overwrite_refreshed_tokens() {
        let mut stored = cfg(Some(2_000));
        stored.access_token = Some("new-access".into());
        stored.refresh_token = Some("new-refresh".into());

        // Opened before the refresh: older expiry, old tokens.
        let mut stale = cfg(Some(1_000));
        keep_newer_tokens(&stored, &mut stale);
        assert_eq!(stale.access_token.as_deref(), Some("new-access"));
        assert_eq!(stale.refresh_token.as_deref(), Some("new-refresh"));
        assert_eq!(stale.token_expiry, Some(2_000));

        // Unrelated edits in the same save are untouched.
        let mut edited = cfg(Some(1_000));
        edited.sync_interval_mins = 30;
        keep_newer_tokens(&stored, &mut edited);
        assert_eq!(edited.sync_interval_mins, 30);

        // Same or newer expiry (an intentional change) is respected.
        let mut manual = cfg(Some(2_000));
        manual.access_token = Some("pasted".into());
        keep_newer_tokens(&stored, &mut manual);
        assert_eq!(manual.access_token.as_deref(), Some("pasted"));
    }

    #[tokio::test]
    async fn no_token_means_no_sync() {
        let mut t = cfg(None);
        t.access_token = None;
        t.refresh_token = None; // nothing to refresh with either
        let (mgr, _tmp) = manager(t).await;
        assert_eq!(current_access_token(&mgr, API_BASE, 0).await, None);
    }
}
