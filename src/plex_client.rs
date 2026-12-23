// src/plex_client.rs
//! All plex.tv (account/OAuth) and direct Plex Media Server HTTP calls live here — shared by
//! the OAuth device-linking flow (src/api/plex_oauth_routes.rs) and the Sonarr/Radarr -> Plex
//! notify-takeover (wired into src/api/arr_routes.rs's import handling), which together replace
//! Sonarr/Radarr's own built-in "Plex Media Server" notification connection.
//!
//! Every plex.tv/server call identifies Conduit as one stable registered device via
//! `X-Plex-Client-Identifier` (a UUID generated once at startup and persisted in
//! `PlexConfig.client_identifier` — see `ConfigManager::load_or_init`), matching the
//! Sonarr/Radarr/Ombi pattern this was modeled on.

use crate::config::PlexNodeConfig;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

const PLEX_PRODUCT: &str = "Conduit";
const PLEX_DEVICE_NAME: &str = "Conduit Media Server";
const PLEX_VERSION: &str = env!("CARGO_PKG_VERSION");

fn http_client() -> reqwest::Client {
    crate::api::shared_http_client().clone()
}

/// Every `X-Plex-*` identity header Plex expects on both plex.tv and direct-server calls.
fn identity_headers(req: reqwest::RequestBuilder, client_identifier: &str) -> reqwest::RequestBuilder {
    req.header("X-Plex-Client-Identifier", client_identifier)
        .header("X-Plex-Product", PLEX_PRODUCT)
        .header("X-Plex-Platform", "Conduit")
        .header("X-Plex-Device-Name", PLEX_DEVICE_NAME)
        .header("X-Plex-Version", PLEX_VERSION)
        .header("Accept", "application/json")
}

// ── The owner's account ────────────────────────────────────────────────────────────────────

/// Plex webhooks name the account by its plex.tv id. The server's own account list calls the
/// owner 1, and some setups send that, so both count as the owner.
pub const LOCAL_OWNER_ACCOUNT_ID: i64 = 1;

#[derive(Clone, Copy)]
enum OwnerLookup {
    Found(i64),
    Failed(std::time::Instant),
}

static OWNER_ACCOUNT: std::sync::LazyLock<parking_lot::Mutex<std::collections::HashMap<String, OwnerLookup>>> =
    std::sync::LazyLock::new(Default::default);

/// The plex.tv account id that `token` belongs to (`GET https://plex.tv/api/v2/user`), i.e. the
/// owner when it's the token Conduit was linked with. Cached per token; a failed lookup is
/// retried after 10 minutes. `None` for a server-only token plex.tv won't answer for.
pub async fn owner_account_id(token: &str, client_identifier: &str) -> Option<i64> {
    // Tests never call plex.tv; they see only the local owner id.
    if cfg!(test) || token.trim().is_empty() {
        return None;
    }
    match OWNER_ACCOUNT.lock().get(token).copied() {
        Some(OwnerLookup::Found(id)) => return Some(id),
        Some(OwnerLookup::Failed(at)) if at.elapsed() < std::time::Duration::from_secs(600) => return None,
        _ => {}
    }
    #[derive(serde::Deserialize)]
    struct PlexUser {
        id: i64,
    }
    let res = identity_headers(http_client().get("https://plex.tv/api/v2/user"), client_identifier)
        .header("X-Plex-Token", token)
        .send()
        .await
        .and_then(|r| r.error_for_status());
    let found = match res {
        Ok(r) => r.json::<PlexUser>().await.ok().map(|u| u.id),
        Err(e) => {
            tracing::debug!("plex.tv didn't say which account the Plex token belongs to: {e}");
            None
        }
    };
    OWNER_ACCOUNT.lock().insert(
        token.to_string(),
        found.map_or(OwnerLookup::Failed(std::time::Instant::now()), OwnerLookup::Found),
    );
    found
}

/// Every account id that means "the owner": the local id 1, plus the plex.tv id behind the
/// linked token (or, failing that, the first server token plex.tv recognises).
pub async fn owner_account_ids(config: &crate::config::PlexConfig) -> Vec<i64> {
    let mut ids = vec![LOCAL_OWNER_ACCOUNT_ID];
    let tokens = std::iter::once(config.token.as_str()).chain(config.nodes.iter().filter_map(|n| n.token_override.as_deref()));
    for token in tokens {
        if let Some(id) = owner_account_id(token, &config.client_identifier).await {
            if !ids.contains(&id) {
                ids.push(id);
            }
            break;
        }
    }
    ids
}

// ── plex.tv OAuth / PIN device linking ──────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct PlexPinStatus {
    pub id: i64,
    pub code: String,
    #[serde(rename = "authToken")]
    pub auth_token: Option<String>,
}

/// `POST https://plex.tv/api/v2/pins?strong=true` — step 1 of the OAuth flow. The returned
/// `code` is what the user enters (implicitly, via the sign-in URL) at plex.tv; `id` is what we
/// poll on next.
pub async fn create_pin(client_identifier: &str) -> anyhow::Result<PlexPinStatus> {
    let res = identity_headers(http_client().post("https://plex.tv/api/v2/pins"), client_identifier)
        .query(&[("strong", "true")])
        .send()
        .await?
        .error_for_status()?;
    Ok(res.json::<PlexPinStatus>().await?)
}

/// Builds the URL the frontend opens in a popup for the user to actually log in and approve —
/// this step has to happen in the browser, it's Plex's own hosted sign-in page.
pub fn build_signin_url(client_identifier: &str, pin_code: &str, forward_url: &str) -> String {
    let query = format!(
        "clientID={}&code={}&forwardUrl={}&context%5Bdevice%5D%5Bproduct%5D={}",
        urlencoding_encode(client_identifier),
        urlencoding_encode(pin_code),
        urlencoding_encode(forward_url),
        urlencoding_encode(PLEX_PRODUCT),
    );
    format!("https://app.plex.tv/auth#?{}", query)
}

fn urlencoding_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// `GET https://plex.tv/api/v2/pins/{id}` — step 2, polled every ~2s by the frontend via our
/// `/api/plex/oauth/poll/{pin_id}` endpoint. `auth_token` stays `None` until the user approves.
pub async fn poll_pin(client_identifier: &str, pin_id: i64) -> anyhow::Result<PlexPinStatus> {
    let res = identity_headers(
        http_client().get(format!("https://plex.tv/api/v2/pins/{}", pin_id)),
        client_identifier,
    )
    .send()
    .await?
    .error_for_status()?;
    Ok(res.json::<PlexPinStatus>().await?)
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PlexDiscoveredServer {
    pub name: String,
    pub connections: Vec<PlexDiscoveredConnection>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PlexDiscoveredConnection {
    pub uri: String,
    pub local: bool,
}

#[derive(Debug, Deserialize)]
struct PlexResource {
    name: String,
    provides: String,
    owned: bool,
    #[serde(rename = "connections", default)]
    connections: Vec<PlexResourceConnection>,
}

#[derive(Debug, Deserialize)]
struct PlexResourceConnection {
    uri: String,
    #[serde(default)]
    local: bool,
}

/// `GET https://plex.tv/api/v2/resources` — step 3, once we have an account token. The same
/// account token this returns alongside these resources works directly as each server's own
/// `X-Plex-Token` — no further per-server exchange needed.
pub async fn discover_owned_servers(client_identifier: &str, account_token: &str) -> anyhow::Result<Vec<PlexDiscoveredServer>> {
    let res = identity_headers(http_client().get("https://plex.tv/api/v2/resources"), client_identifier)
        .header("X-Plex-Token", account_token)
        .query(&[("includeHttps", "1")])
        .send()
        .await?
        .error_for_status()?;
    let resources: Vec<PlexResource> = res.json().await?;

    Ok(resources
        .into_iter()
        .filter(|r| r.owned && r.provides.split(',').any(|p| p == "server"))
        .map(|r| PlexDiscoveredServer {
            name: r.name,
            connections: r
                .connections
                .into_iter()
                .map(|c| PlexDiscoveredConnection { uri: c.uri, local: c.local })
                .collect(),
        })
        .collect())
}

// ── Direct Plex Media Server calls (notify-takeover) ────────────────────────────────────

#[derive(Debug, Deserialize)]
struct SectionsResponse {
    #[serde(rename = "MediaContainer")]
    media_container: SectionsContainer,
}

#[derive(Debug, Deserialize)]
struct SectionsContainer {
    #[serde(rename = "Directory", default)]
    directory: Vec<PlexSection>,
}

#[derive(Debug, Deserialize)]
struct PlexSection {
    key: String,
    #[serde(rename = "type")]
    section_type: String,
    #[serde(rename = "Location", default)]
    locations: Vec<PlexLocation>,
}

#[derive(Debug, Deserialize)]
struct PlexLocation {
    path: String,
}

async fn fetch_sections(base_url: &str, token: &str, client_identifier: &str) -> anyhow::Result<Vec<PlexSection>> {
    let url = format!("{}/library/sections", base_url.trim_end_matches('/'));
    let res = identity_headers(http_client().get(&url), client_identifier)
        .header("X-Plex-Token", token)
        .send()
        .await?
        .error_for_status()?;
    let parsed: SectionsResponse = res.json().await?;
    Ok(parsed.media_container.directory)
}

/// What Plex should rescan after an Arr import, rename or delete: the Arr app's root folder
/// (as the Arr app sees it), the item's folder below that root, and the instance's optional
/// "map from / map to" for the root. Mirrors Sonarr/Radarr's own Plex connection
/// (`external/Sonarr/src/NzbDrone.Core/Notifications/Plex/Server/PlexServerService.cs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlexScanTarget {
    pub root_folder: String,
    pub relative_path: String,
    pub map_from: Option<String>,
    pub map_to: Option<String>,
}

impl PlexScanTarget {
    /// Split an item folder into the longest Arr root folder containing it and the rest. With no
    /// known root folder that contains it, the parent folder is used as the root.
    pub fn from_item_path(item_path: &str, root_folders: &[String], map_from: Option<String>, map_to: Option<String>) -> Option<Self> {
        let item = trim_sep(item_path);
        if item.is_empty() {
            return None;
        }
        let root = root_folders
            .iter()
            .map(|r| trim_sep(r))
            .filter(|r| !r.is_empty() && is_under(item, r) && item.len() > r.len())
            .max_by_key(|r| r.len())
            .map(str::to_string)
            .or_else(|| item.rfind(['/', '\\']).map(|i| item[..i].to_string()).filter(|r| !r.is_empty()))?;
        let relative = item[root.len()..].trim_start_matches(['/', '\\']).to_string();
        if relative.is_empty() {
            return None;
        }
        Some(Self { root_folder: root, relative_path: relative, map_from, map_to })
    }

    /// The root folder as Plex should see it, after the optional mapping.
    fn mapped_root(&self) -> String {
        match (self.map_from.as_deref().map(trim_sep), self.map_to.as_deref().map(trim_sep)) {
            (Some(from), Some(to)) if !from.is_empty() && !to.is_empty() && is_under(&self.root_folder, from) => {
                // Join with exactly one separator ("/" → "/srv" used to give "/srvtv").
                let rest = self.root_folder[from.len()..].trim_start_matches(['/', '\\']);
                let base = to.trim_end_matches(['/', '\\']);
                if rest.is_empty() {
                    if base.is_empty() { to.to_string() } else { base.to_string() }
                } else {
                    format!("{base}/{rest}")
                }
            }
            _ => self.root_folder.clone(),
        }
    }
}

fn trim_sep(p: &str) -> &str {
    let t = p.trim().trim_end_matches(['/', '\\']);
    if t.is_empty() && p.trim().starts_with('/') { "/" } else { t }
}

fn is_under(path: &str, dir: &str) -> bool {
    let (p, d) = (trim_sep(path), trim_sep(dir));
    p == d || p.starts_with(&format!("{}/", d)) || p.starts_with(&format!("{}\\", d)) || d == "/"
}

/// Plex library paths to rescan for `target`, given each library's locations. Same rules as
/// Sonarr/Radarr: every location equal to the (mapped) root folder gets `<location>/<item>`;
/// when none matches, every location of every library of that type does, and Plex ignores
/// the ones where the folder doesn't exist.
fn scan_paths(sections: &[PlexSection], section_type: &str, target: &PlexScanTarget) -> (Vec<(String, String)>, bool) {
    let root = target.mapped_root();
    let of_type: Vec<&PlexSection> = sections.iter().filter(|s| s.section_type == section_type).collect();
    let join = |loc: &str| {
        let sep = if loc.contains('\\') { '\\' } else { '/' };
        let rel = target.relative_path.replace(['/', '\\'], &sep.to_string());
        format!("{}{}{}", loc.trim_end_matches(sep), sep, rel)
    };
    let matched: Vec<(String, String)> = of_type
        .iter()
        .flat_map(|s| s.locations.iter().filter(|l| trim_sep(&l.path) == root).map(|l| (s.key.clone(), join(&l.path))))
        .collect();
    if !matched.is_empty() {
        return (matched, true);
    }
    let all = of_type.iter().flat_map(|s| s.locations.iter().map(|l| (s.key.clone(), join(&l.path)))).collect();
    (all, false)
}

async fn trigger_section_refresh(base_url: &str, token: &str, client_identifier: &str, section_id: &str, item_path: &str) -> anyhow::Result<()> {
    let url = format!("{}/library/sections/{}/refresh", base_url.trim_end_matches('/'), section_id);
    identity_headers(http_client().get(&url), client_identifier)
        .header("X-Plex-Token", token)
        .query(&[("path", item_path)])
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

/// Scans already waiting to be sent, so a season of imports a few seconds apart becomes one scan.
static PENDING_SCANS: std::sync::LazyLock<parking_lot::Mutex<std::collections::HashSet<String>>> =
    std::sync::LazyLock::new(Default::default);
const SCAN_GROUPING_DELAY: std::time::Duration = std::time::Duration::from_secs(10);

/// Ask each Plex server to rescan just this show or movie folder (`section_type` is `"show"` or
/// `"movie"`). Called from the Sonarr/Radarr webhook handlers in place of the apps' own Plex
/// connection. Returns one readable message per server that couldn't be updated, for the System
/// Log; a server with no library of that type is skipped quietly.
pub async fn notify_library_update(nodes: &[PlexNodeConfig], shared_token: &str, client_identifier: &str, target: &PlexScanTarget, section_type: &str) -> Vec<String> {
    // Each server on its own, all at the same time (each waits out the grouping delay).
    let per_server = nodes.iter().map(|node| async move {
        let mut problems: Vec<String> = Vec::new();
        let token = node.token_override.as_deref().filter(|t| !t.is_empty()).unwrap_or(shared_token);
        if token.is_empty() {
            problems.push(format!("Plex server \"{}\" has no token, so it wasn't asked to scan \"{}\".", node.name, target.relative_path));
            return problems;
        }
        let key = format!("{}|{}|{}|{}", node.name, section_type, target.mapped_root(), target.relative_path);
        if !PENDING_SCANS.lock().insert(key.clone()) {
            debug!("Plex scan of '{}' on '{}' already waiting to be sent", target.relative_path, node.name);
            return problems;
        }
        // Removes the key even if this task is cancelled while waiting, so later scans of
        // the same folder aren't skipped forever.
        struct PendingGuard(String);
        impl Drop for PendingGuard {
            fn drop(&mut self) {
                PENDING_SCANS.lock().remove(&self.0);
            }
        }
        let guard = PendingGuard(key);
        tokio::time::sleep(SCAN_GROUPING_DELAY).await;
        drop(guard);

        let sections = match fetch_sections(&node.url, token, client_identifier).await {
            Ok(s) => s,
            Err(e) => {
                problems.push(format!("Couldn't ask Plex server \"{}\" to scan \"{}\": {}", node.name, target.relative_path, crate::api::arr_routes::describe_request_error_any(&e)));
                return problems;
            }
        };
        let (paths, matched) = scan_paths(&sections, section_type, target);
        if paths.is_empty() {
            debug!("Plex server '{}' has no {} library, skipping", node.name, section_type);
            return problems;
        }
        if !matched {
            debug!(
                "Plex server '{}': no {} library at '{}', asking every {} library to scan '{}'",
                node.name, section_type, target.mapped_root(), section_type, target.relative_path
            );
        }
        let mut failed = None;
        for (section, path) in &paths {
            match trigger_section_refresh(&node.url, token, client_identifier, section, path).await {
                Ok(()) => debug!("Asked Plex server '{}' (library {}) to scan '{}'", node.name, section, path),
                Err(e) => failed = Some(crate::api::arr_routes::describe_request_error_any(&e)),
            }
        }
        if let Some(e) = failed {
            warn!("Plex scan request to '{}' failed: {}", node.name, e);
            problems.push(format!("Plex server \"{}\" didn't accept the request to scan \"{}\": {}", node.name, target.relative_path, e));
        }
        problems
    });
    futures_util::future::join_all(per_server).await.into_iter().flatten().collect()
}

#[cfg(test)]
mod scan_tests {
    use super::*;

    fn section(key: &str, kind: &str, locs: &[&str]) -> PlexSection {
        PlexSection { key: key.into(), section_type: kind.into(), locations: locs.iter().map(|p| PlexLocation { path: p.to_string() }).collect() }
    }

    #[test]
    fn splits_item_folder_at_the_longest_root_folder() {
        let roots = vec!["/tv".to_string(), "/tv/anime/".to_string()];
        let t = PlexScanTarget::from_item_path("/tv/anime/Frieren/", &roots, None, None).unwrap();
        assert_eq!((t.root_folder.as_str(), t.relative_path.as_str()), ("/tv/anime", "Frieren"));
        let t = PlexScanTarget::from_item_path("/elsewhere/Show", &roots, None, None).unwrap();
        assert_eq!((t.root_folder.as_str(), t.relative_path.as_str()), ("/elsewhere", "Show"));
        assert!(PlexScanTarget::from_item_path("/tv", &roots, None, None).is_none());
    }

    #[test]
    fn unmatched_root_scans_the_folder_in_every_library_of_that_type() {
        let sections = vec![
            section("1", "movie", &["/srv/media/Movies"]),
            section("2", "show", &["/srv/media2/health"]),
            section("3", "show", &["/srv/media/Television/"]),
        ];
        let t = PlexScanTarget::from_item_path("/tv/Dexter - Resurrection", &["/tv".into()], None, None).unwrap();
        let (paths, matched) = scan_paths(&sections, "show", &t);
        assert!(!matched);
        assert_eq!(paths, vec![
            ("2".to_string(), "/srv/media2/health/Dexter - Resurrection".to_string()),
            ("3".to_string(), "/srv/media/Television/Dexter - Resurrection".to_string()),
        ]);
    }

    #[test]
    fn mapping_from_the_filesystem_root_keeps_a_separator() {
        let t = PlexScanTarget::from_item_path("/tv/Show", &["/tv".into()], Some("/".into()), Some("/srv".into())).unwrap();
        assert_eq!(t.mapped_root(), "/srv/tv");
        let t = PlexScanTarget::from_item_path("/tv/Show", &["/tv".into()], Some("/tv".into()), Some("/".into())).unwrap();
        assert_eq!(t.mapped_root(), "/");
    }

    #[test]
    fn mapped_root_scans_only_the_matching_library() {
        let sections = vec![section("2", "show", &["/srv/media2/health"]), section("3", "show", &["/srv/media/Television"])];
        let t = PlexScanTarget::from_item_path("/tv/Dexter", &["/tv/".into()], Some("/tv".into()), Some("/srv/media/Television/".into())).unwrap();
        let (paths, matched) = scan_paths(&sections, "show", &t);
        assert!(matched);
        assert_eq!(paths, vec![("3".to_string(), "/srv/media/Television/Dexter".to_string())]);
        // Same path on both sides: matches without a mapping.
        let t = PlexScanTarget::from_item_path("/data/TV/Show", &["/data/TV".into()], None, None).unwrap();
        let (paths, matched) = scan_paths(&[section("9", "show", &["/data/TV"])], "show", &t);
        assert!(matched && paths == vec![("9".to_string(), "/data/TV/Show".to_string())]);
    }
}

// ── Watch-status sync (Trakt-backed, multi-server) ──────────────────────────────────────

#[derive(Debug, Deserialize)]
struct IdentityResponse {
    #[serde(rename = "MediaContainer")]
    media_container: IdentityContainer,
}

#[derive(Debug, Deserialize)]
struct IdentityContainer {
    #[serde(rename = "machineIdentifier")]
    machine_identifier: String,
}

/// Plex's permanent per-server machine identifier — survives renames, unlike `Server.title`.
/// Used to match an incoming webhook's `Server.uuid` back to a configured `PlexNodeConfig`.
pub async fn fetch_server_identity(base_url: &str, token: &str, client_identifier: &str) -> anyhow::Result<String> {
    let url = format!("{}/identity", base_url.trim_end_matches('/'));
    let res = identity_headers(http_client().get(&url), client_identifier)
        .header("X-Plex-Token", token)
        .send()
        .await?
        .error_for_status()?;
    let parsed: IdentityResponse = res.json().await?;
    Ok(parsed.media_container.machine_identifier)
}

#[derive(Debug, Deserialize)]
struct LibraryItemsResponse {
    #[serde(rename = "MediaContainer")]
    media_container: LibraryItemsContainer,
}

#[derive(Debug, Deserialize)]
struct LibraryItemsContainer {
    #[serde(rename = "Metadata", default)]
    metadata: Vec<LibraryItem>,
}

#[derive(Debug, Deserialize)]
struct LibraryItem {
    #[serde(default)]
    title: String,
    #[serde(rename = "ratingKey")]
    rating_key: String,
    #[serde(rename = "viewCount", default)]
    view_count: i64,
    #[serde(rename = "parentIndex", default)]
    parent_index: Option<i64>,
    #[serde(default)]
    index: Option<i64>,
    #[serde(rename = "Guid", default)]
    guid: Vec<PlexItemGuid>,
}

#[derive(Debug, Deserialize)]
struct PlexItemGuid {
    id: String,
}

async fn fetch_section_items(base_url: &str, token: &str, client_identifier: &str, section_key: &str) -> anyhow::Result<Vec<LibraryItem>> {
    // Without `includeGuids` Plex leaves out the IMDb/TMDb/TVDb ids that everything here matches on.
    let url = format!("{}/library/sections/{}/all?includeGuids=1", base_url.trim_end_matches('/'), section_key);
    let res = identity_headers(http_client().get(&url), client_identifier)
        .header("X-Plex-Token", token)
        .send()
        .await?
        .error_for_status()?;
    let parsed: LibraryItemsResponse = res.json().await?;
    Ok(parsed.media_container.metadata)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlexItem {
    pub rating_key: String,
    pub watched: bool,
}

/// One server's movies or shows, looked up by `imdb://`/`tmdb://`/`tvdb://` id. A title can be
/// there more than once (several libraries), so an id leads to every copy.
#[derive(Debug, Default)]
pub struct LibraryIndex {
    by_guid: std::collections::HashMap<String, Vec<PlexItem>>,
}

impl LibraryIndex {
    /// Every copy that carries one of `guids`, each listed once.
    pub fn find(&self, guids: &[String]) -> Vec<PlexItem> {
        let mut found: Vec<PlexItem> = Vec::new();
        for item in guids.iter().filter_map(|g| self.by_guid.get(g)).flatten() {
            if !found.contains(item) {
                found.push(item.clone());
            }
        }
        found
    }
}

/// Copies of a title on this server, asking only for titles that contain it. `None`: the server
/// has no library of this type. One that Plex hasn't matched to anything counts by its name.
pub async fn find_title(base_url: &str, token: &str, client_identifier: &str, section_type: &str, title: &str, guids: &[String]) -> anyhow::Result<Option<Vec<PlexItem>>> {
    let sections = fetch_sections(base_url, token, client_identifier).await?;
    let mut any = false;
    let mut found = Vec::new();
    for section in sections.iter().filter(|s| s.section_type == section_type) {
        any = true;
        let url = format!("{}/library/sections/{}/all", base_url.trim_end_matches('/'), section.key);
        let res = identity_headers(http_client().get(&url), client_identifier)
            .header("X-Plex-Token", token)
            .query(&[("includeGuids", "1"), ("title", title)])
            .send()
            .await?
            .error_for_status()?;
        let items: LibraryItemsResponse = res.json().await?;
        found.extend(
            items
                .media_container
                .metadata
                .into_iter()
                .filter(|i| if i.guid.is_empty() { i.title.eq_ignore_ascii_case(title) } else { i.guid.iter().any(|g| guids.contains(&g.id)) })
                .map(|i| PlexItem { rating_key: i.rating_key, watched: i.view_count > 0 }),
        );
    }
    Ok(any.then_some(found))
}

/// Reads all of a server's `section_type` ("movie" or "show") libraries once, so that matching
/// many titles doesn't download them again for each one.
pub async fn index_library(base_url: &str, token: &str, client_identifier: &str, section_type: &str) -> anyhow::Result<LibraryIndex> {
    let mut index = LibraryIndex::default();
    let sections = fetch_sections(base_url, token, client_identifier).await?;
    for section in sections.iter().filter(|s| s.section_type == section_type) {
        for item in fetch_section_items(base_url, token, client_identifier, &section.key).await? {
            let entry = PlexItem { rating_key: item.rating_key, watched: item.view_count > 0 };
            for guid in item.guid {
                index.by_guid.entry(guid.id).or_default().push(entry.clone());
            }
        }
    }
    Ok(index)
}

/// A show's episodes on this server, by (season, episode).
pub async fn fetch_episodes(
    base_url: &str,
    token: &str,
    client_identifier: &str,
    show_rating_key: &str,
) -> anyhow::Result<std::collections::HashMap<(i64, i64), PlexItem>> {
    let url = format!("{}/library/metadata/{}/allLeaves", base_url.trim_end_matches('/'), show_rating_key);
    let res = identity_headers(http_client().get(&url), client_identifier)
        .header("X-Plex-Token", token)
        .send()
        .await?
        .error_for_status()?;
    let leaves: LibraryItemsResponse = res.json().await?;
    Ok(leaves
        .media_container
        .metadata
        .into_iter()
        .filter_map(|e| Some(((e.parent_index?, e.index?), PlexItem { rating_key: e.rating_key, watched: e.view_count > 0 })))
        .collect())
}

/// Marks an item watched on this server — Plex's own scrobble endpoint, the same one Sonarr/
/// Radarr/other tools use. Doing it to an already watched item adds another play to its count,
/// so callers check `PlexItem::watched` first.
pub async fn mark_watched(base_url: &str, token: &str, client_identifier: &str, rating_key: &str) -> anyhow::Result<()> {
    let url = format!("{}/:/scrobble", base_url.trim_end_matches('/'));
    identity_headers(http_client().get(&url), client_identifier)
        .header("X-Plex-Token", token)
        .query(&[("key", rating_key), ("identifier", "com.plexapp.plugins.library")])
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}
