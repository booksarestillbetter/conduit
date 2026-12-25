//! "Connect this fetcher": the guided setup for a fetcher's done-hook (media routing).
//!
//! The hook script runs inside the fetcher (Transmission, qBittorrent or Deluge, usually a container) when a
//! download finishes. It asks Conduit where the download belongs and copies it into a queue
//! folder, which Sonarr/Radarr's Torrent Blackhole client imports from. Setting that up by hand
//! means a token, a download, a setting in the fetcher and folders that line up in three apps.
//! This module gives the setup page what it needs to check each part and to do the parts it can:
//!
//! - `GET /api/fetchers/{node}/setup`: one status report (can Conduit reach the fetcher, is the
//!   hook turned on, what the hook last reported, do the Arr blackhole folders match).
//! - `POST /api/fetchers/{node}/hook`: turns the done-script setting on or off through the
//!   fetcher's own API, so nobody edits its settings files.
//! - `GET`/`POST /api/sync/hook-check`: the script's `--check` mode asks which folders it must be
//!   able to write to, tests them from inside the fetcher, and reports back.
//! - `GET /api/sync/hook-script/install`: the script with the caller's own token baked in, so the
//!   install command is one `curl` that needs nothing but a sync-scoped token.
//!
//! What the hooks report is kept in memory only, like the Arr webhook "last event" times.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::{IntoParams, ToSchema};

use crate::auth::{AppState, RequireAdmin, RequireSync};
use crate::config::{AppConfig, ArrApp, ConfigManager, FetcherNodeConfig, RetrieverClientType};
use crate::engines::arr_sync::api_base;
use crate::fetcher::FetcherPool;

/// Name of the script file the guide installs next to Transmission's settings.
pub const HOOK_FILE_NAME: &str = "conduit-fetch-hook.sh";

// ── What the hooks have reported ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HookDirResult {
    pub dir: String,
    pub writable: bool,
    /// False when the folder doesn't exist yet (the check then tests its nearest parent).
    #[serde(default = "yes")]
    pub exists: bool,
}

fn yes() -> bool {
    true
}

/// What `conduit-fetch-hook.sh --check` sends after testing the folders from inside the fetcher.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HookCheckReport {
    pub node: String,
    #[serde(default)]
    pub script_path: Option<String>,
    /// The user the check ran as (Transmission's user, when run as the guide says).
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub dirs: Vec<HookDirResult>,
    /// Transmission's watch folder, read from the settings.json next to the script.
    #[serde(default)]
    pub watch_dir: Option<String>,
    #[serde(default)]
    pub watch_dir_enabled: Option<bool>,
    /// Name of the hidden marker file the check left in the watch folder and each queue folder.
    #[serde(default)]
    pub marker: Option<String>,
    /// Set by Conduit when the report arrives.
    #[serde(default)]
    pub at: Option<DateTime<Utc>>,
}

/// The last download the hook asked Conduit about.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HookRunInfo {
    pub at: DateTime<Utc>,
    pub name: String,
    pub queue: String,
    pub target_dir: String,
    /// True once the script reported the copy as done (`/api/sync/notify-download`).
    pub staged: bool,
    /// False when the script said its copy command failed.
    pub copy_ok: bool,
}

#[derive(Default)]
struct NodeHookActivity {
    check: Option<HookCheckReport>,
    run: Option<HookRunInfo>,
}

static ACTIVITY: LazyLock<Mutex<HashMap<String, NodeHookActivity>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn activity_key(node: &str) -> String {
    node.trim().to_lowercase()
}

/// Reports come from scripts, so the node name is whatever they send: keep at most this many.
const MAX_ACTIVITY_NODES: usize = 256;

fn activity_entry<'a>(map: &'a mut HashMap<String, NodeHookActivity>, node: &str) -> Option<&'a mut NodeHookActivity> {
    let key = activity_key(node);
    if !map.contains_key(&key) && map.len() >= MAX_ACTIVITY_NODES {
        return None;
    }
    Some(map.entry(key).or_default())
}

/// Called by `/api/sync/classify` (not for dry runs).
pub fn record_classify(node: &str, name: &str, queue: &str, target_dir: &str) {
    if node.trim().is_empty() {
        return;
    }
    if let Some(entry) = ACTIVITY.lock().ok().as_mut().and_then(|m| activity_entry(m, node)) {
        entry.run = Some(HookRunInfo {
            at: Utc::now(),
            name: name.to_string(),
            queue: queue.to_string(),
            target_dir: target_dir.to_string(),
            staged: false,
            copy_ok: true,
        });
    }
}

/// Called by `/api/sync/notify-download` once the script has copied a download.
pub fn record_staged(node: &str, name: &str, copy_ok: bool) {
    if let Some(entry) = ACTIVITY.lock().ok().as_mut().and_then(|m| activity_entry(m, node)) {
        match entry.run.as_mut() {
            Some(run) if run.name == name => {
                run.staged = true;
                run.copy_ok = copy_ok;
                run.at = Utc::now();
            }
            _ => {
                entry.run = Some(HookRunInfo { at: Utc::now(), name: name.to_string(), queue: String::new(), target_dir: String::new(), staged: true, copy_ok });
            }
        }
    }
}

/// The hook reports under whatever node name is baked into it: the node's key or its display name.
fn activity_for(key: &str, name: &str) -> (Option<HookCheckReport>, Option<HookRunInfo>) {
    let Ok(map) = ACTIVITY.lock() else { return (None, None) };
    let pick = |k: &str| map.get(&activity_key(k));
    let a = pick(key);
    let b = pick(name);
    let newest_check = [a.and_then(|x| x.check.clone()), b.and_then(|x| x.check.clone())]
        .into_iter()
        .flatten()
        .max_by_key(|c| c.at);
    let newest_run = [a.and_then(|x| x.run.clone()), b.and_then(|x| x.run.clone())].into_iter().flatten().max_by_key(|r| r.at);
    (newest_check, newest_run)
}

// ── Folders ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct QueueDirInfo {
    /// Media type id (`tv`, `movie`, …).
    pub media_type: String,
    /// `"standard"`, `"uhd"` or `"node override"`.
    pub kind: String,
    pub dir: String,
}

/// Every folder the hook may copy into for this node, as the fetcher sees them.
pub fn queue_dirs_for_node(config: &AppConfig, node_key: &str) -> Vec<QueueDirInfo> {
    let mut out: Vec<QueueDirInfo> = Vec::new();
    let mut push = |media_type: &str, kind: &str, dir: &str| {
        let dir = dir.trim();
        if !dir.is_empty() && !out.iter().any(|d| d.dir.trim_end_matches('/') == dir.trim_end_matches('/')) {
            out.push(QueueDirInfo { media_type: media_type.to_string(), kind: kind.to_string(), dir: dir.to_string() });
        }
    };
    let overrides = find_node(config, node_key).map(|(_, n)| n.media_dir_overrides.clone()).unwrap_or_default();
    let overridden = |key: &str| overrides.get(key).is_some_and(|d| !d.trim().is_empty());
    let mut sorted: Vec<_> = overrides.iter().collect();
    sorted.sort();
    for (key, dir) in sorted {
        // "tvUHD" is the UHD folder for "tv".
        match key.strip_suffix("UHD").filter(|m| config.queue_routing.media_types.iter().any(|t| t.id == *m)) {
            Some(media) => push(media, "uhd node override", dir),
            None => push(key, "node override", dir),
        }
    }
    // The classifier uses a node's override for the queue ("tvUHD") or the media type ("tv")
    // before the global folders, so an overridden global folder is never used by this node.
    for m in &config.queue_routing.media_types {
        if !overridden(&m.id) {
            push(&m.id, "standard", &m.default_queue_dir);
        }
        if let Some(uhd) = &m.uhd_queue_dir {
            if !overridden(&format!("{}UHD", m.id)) && !overridden(&m.id) {
                push(&m.id, "uhd", uhd);
            }
        }
    }
    out
}

/// The last part of a folder path, for comparing folders that each app sees under its own path.
pub fn folder_name(path: &str) -> String {
    path.trim().trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("").to_lowercase()
}

fn find_node<'a>(config: &'a AppConfig, node: &str) -> Option<(&'a String, &'a FetcherNodeConfig)> {
    config
        .nodes
        .get_key_value(node)
        .or_else(|| config.nodes.iter().find(|(k, n)| k.eq_ignore_ascii_case(node) || n.name.eq_ignore_ascii_case(node)))
}

fn media_type_for(app: ArrApp) -> &'static str {
    match app {
        ArrApp::Sonarr => "tv",
        ArrApp::Radarr => "movie",
        ArrApp::Lidarr => "music",
    }
}

// ── Arr Torrent Blackhole check ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BlackholeCheck {
    pub app: String,
    pub instance: String,
    pub zone_name: Option<String>,
    /// Download client name in the Arr app (empty when none was found).
    pub client: String,
    /// Where the Arr app saves .torrent files (Transmission must watch this folder).
    pub torrent_folder: Option<String>,
    /// Where the Arr app imports finished downloads from (the hook must copy here).
    pub watch_folder: Option<String>,
    /// `Some(true)`/`Some(false)` when Conduit could compare, `None` when it couldn't.
    pub torrent_folder_ok: Option<bool>,
    pub watch_folder_ok: Option<bool>,
    /// Plain-words findings, one per line.
    pub notes: Vec<String>,
    pub error: Option<String>,
}

/// Compares one Arr app's blackhole folders with Conduit's routing and the fetcher's watch folder.
/// Pure, so it can be tested without an Arr app.
pub fn judge_blackhole(
    app: ArrApp,
    client_name: &str,
    torrent_folder: &str,
    watch_folder: &str,
    queue_dirs: &[QueueDirInfo],
    fetcher_watch: Option<(&str, Option<bool>)>,
    // Whether the Arr app sees the hook's marker file in its torrent folder / import folder
    // (`None` when there's no marker yet or the app couldn't be asked).
    seen: (Option<bool>, Option<bool>),
) -> (Option<bool>, Option<bool>, Vec<String>) {
    let label = app.label();
    let mut notes = Vec::new();
    let media = media_type_for(app);
    let wanted: Vec<&QueueDirInfo> = queue_dirs.iter().filter(|d| d.media_type == media).collect();

    let watch_ok = if watch_folder.trim().is_empty() {
        notes.push(format!("{label}'s download client \"{client_name}\" has no import folder (Watch Folder) set."));
        Some(false)
    } else if seen.1 == Some(true) {
        notes.push(format!("{label} imports from {watch_folder}: confirmed, it sees the marker the hook left in one of Conduit's queue folders."));
        Some(true)
    } else if seen.1 == Some(false) {
        let names: Vec<String> = wanted.iter().map(|d| d.dir.clone()).collect();
        notes.push(format!(
            "{label} imports from {watch_folder}, but that isn't the folder the script copies {media} downloads into ({}): {label} can't see the marker the hook left there. Point both at the same folder on disk.",
            if names.is_empty() { "none set".to_string() } else { names.join(" or ") }
        ));
        Some(false)
    } else if let Some(hit) = wanted.iter().find(|d| folder_name(&d.dir) == folder_name(watch_folder)) {
        notes.push(format!("{label} imports from {watch_folder}, which matches Conduit's {} folder {}.", hit.media_type, hit.dir));
        Some(true)
    } else if wanted.is_empty() {
        notes.push(format!("Conduit has no queue folder for {media}, so finished downloads can't reach {label}'s import folder {watch_folder}."));
        Some(false)
    } else {
        let names: Vec<String> = wanted.iter().map(|d| d.dir.clone()).collect();
        notes.push(format!(
            "{label} imports from {watch_folder}, but Conduit copies {media} downloads to {}. Make the last folder names match (or change one of them).",
            names.join(" or ")
        ));
        Some(false)
    };

    let torrent_ok = if torrent_folder.trim().is_empty() {
        notes.push(format!("{label}'s download client \"{client_name}\" has no Torrent Folder set."));
        Some(false)
    } else {
        match fetcher_watch {
            Some((dir, enabled)) if !dir.trim().is_empty() => {
                if enabled == Some(false) {
                    notes.push(format!("Transmission's watch folder is turned off, so it won't pick up the .torrent files {label} saves to {torrent_folder}. Turn on \"watch-dir-enabled\"."));
                    Some(false)
                } else if seen.0 == Some(true) {
                    notes.push(format!("{label} saves .torrent files to {torrent_folder}, and Transmission watches it as {dir}: confirmed the same folder (the hook's marker is there)."));
                    Some(true)
                } else if seen.0 == Some(false) {
                    notes.push(format!("{label} saves .torrent files to {torrent_folder}, but Transmission watches {dir}, a different folder: {label} can't see the marker the hook left there. They must be the same folder on disk."));
                    Some(false)
                } else if folder_name(dir) == folder_name(torrent_folder) {
                    notes.push(format!("{label} saves .torrent files to {torrent_folder} and Transmission watches {dir}: these look like the same folder."));
                    Some(true)
                } else {
                    notes.push(format!("{label} saves .torrent files to {torrent_folder}, but Transmission watches {dir}. They must be the same folder on disk."));
                    Some(false)
                }
            }
            _ => {
                notes.push(format!("{label} saves .torrent files to {torrent_folder}. Run the hook check to compare it with Transmission's watch folder."));
                None
            }
        }
    };
    (torrent_ok, watch_ok, notes)
}

/// Does the Arr app see a file called `name` in `folder` (its own path for it)? `None` when it
/// can't be asked.
async fn arr_sees_file(app: ArrApp, node: &crate::config::ArrNodeConfig, folder: &str, name: &str) -> Option<bool> {
    let res = crate::api::shared_http_client()
        .get(format!("{}/filesystem", api_base(app, node)))
        .query(&[("path", folder), ("includeFiles", "true"), ("allowFoldersWithoutTrailingSlashes", "true")])
        .header("X-Api-Key", &node.api_key)
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let body: Value = res.json().await.ok()?;
    let files = body.get("files")?.as_array()?;
    Some(files.iter().any(|f| f.get("name").and_then(|n| n.as_str()) == Some(name)))
}

async fn blackhole_checks(config: &AppConfig, node_key: &str, node_name: &str, check: Option<&HookCheckReport>) -> Vec<BlackholeCheck> {
    let queue_dirs = queue_dirs_for_node(config, node_key);
    let fetcher_watch = check.and_then(|c| c.watch_dir.as_deref().map(|d| (d, c.watch_dir_enabled)));
    let claims = |z: &crate::config::ZoneConfig| z.fetcher_node_names.iter().any(|n| n.eq_ignore_ascii_case(node_key) || n.eq_ignore_ascii_case(node_name));
    let zoned = config.zones.iter().any(claims);

    let mut targets = Vec::new();
    for app in ArrApp::ALL {
        for inst in config.arr_instances(app) {
            // A fetcher a zone claims feeds that zone's apps; any other fetcher feeds the global ones.
            let relevant = match inst.zone {
                Some(z) => claims(z),
                None => !zoned,
            };
            if !relevant || inst.node.base_url.trim().is_empty() {
                continue;
            }
            targets.push((app, inst));
        }
    }

    let per_instance = futures_util::future::join_all(targets.into_iter().map(|(app, inst)| {
        let queue_dirs = &queue_dirs;
        async move {
            let mut local = Vec::new();
            let zone_name = inst.zone.map(|z| z.name.clone());
            let base = BlackholeCheck {
                app: app.key().to_string(),
                instance: inst.node.name.clone(),
                zone_name: zone_name.clone(),
                client: String::new(),
                torrent_folder: None,
                watch_folder: None,
                torrent_folder_ok: None,
                watch_folder_ok: None,
                notes: Vec::new(),
                error: None,
            };
            let res = crate::api::shared_http_client()
                .get(format!("{}/downloadclient", api_base(app, inst.node)))
                .header("X-Api-Key", &inst.node.api_key)
                .send()
                .await;
            let clients: Vec<Value> = match res {
                Ok(r) if r.status().is_success() => r.json().await.unwrap_or_default(),
                Ok(r) => {
                    local.push(BlackholeCheck { error: Some(format!("{} answered HTTP {}", inst.node.name, r.status())), ..base });
                    return local;
                }
                Err(e) => {
                    local.push(BlackholeCheck { error: Some(crate::api::arr_routes::describe_request_error(&e)), ..base });
                    return local;
                }
            };
            let field = |c: &Value, name: &str| -> String {
                c.get("fields")
                    .and_then(|f| f.as_array())
                    .and_then(|f| f.iter().find(|x| x.get("name").and_then(|n| n.as_str()) == Some(name)))
                    .and_then(|x| x.get("value"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let blackholes: Vec<&Value> = clients
                .iter()
                .filter(|c| c.get("implementation").and_then(|i| i.as_str()) == Some("TorrentBlackhole"))
                .filter(|c| c.get("enable").and_then(|e| e.as_bool()).unwrap_or(true))
                .collect();
            if blackholes.is_empty() {
                let note = if clients.iter().any(|c| c.get("implementation").and_then(|i| i.as_str()) == Some("Transmission")) {
                    format!("{} sends downloads to Transmission directly (no Torrent Blackhole), so it imports by itself and doesn't need the hook.", inst.node.name)
                } else {
                    format!("{} has no Torrent Blackhole download client turned on. Add one under Settings → Download Clients.", inst.node.name)
                };
                local.push(BlackholeCheck { notes: vec![note], ..base });
                return local;
            }
            for c in blackholes {
                let name = c.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                let torrent_folder = field(c, "torrentFolder");
                let watch_folder = field(c, "watchFolder");
                let marker = check.and_then(|c| c.marker.as_deref()).filter(|m| m.starts_with(".conduit-mark-"));
                let seen = match marker {
                    Some(m) => {
                        let t = if torrent_folder.trim().is_empty() { None } else { arr_sees_file(app, inst.node, &torrent_folder, m).await };
                        // Only folders that already existed got a marker.
                        let marked = check.is_some_and(|c| {
                            queue_dirs.iter().filter(|q| q.media_type == media_type_for(app)).any(|q| c.dirs.iter().any(|d| d.dir == q.dir && d.exists && d.writable))
                        });
                        let w = if watch_folder.trim().is_empty() || !marked { None } else { arr_sees_file(app, inst.node, &watch_folder, m).await };
                        (t, w)
                    }
                    None => (None, None),
                };
                let (t_ok, w_ok, notes) = judge_blackhole(app, &name, &torrent_folder, &watch_folder, queue_dirs, fetcher_watch, seen);
                local.push(BlackholeCheck {
                    client: name,
                    torrent_folder: Some(torrent_folder).filter(|s| !s.is_empty()),
                    watch_folder: Some(watch_folder).filter(|s| !s.is_empty()),
                    torrent_folder_ok: t_ok,
                    watch_folder_ok: w_ok,
                    notes,
                    ..base.clone()
                });
            }
            local
        }
    }))
    .await;

    per_instance.into_iter().flatten().collect()
}

// ── GET /api/fetchers/{node}/setup ──────────────────────────────────────────

#[derive(Debug, Serialize, ToSchema)]
pub struct FetcherSetupStatus {
    /// The node's key in Conduit's config (bake this into the hook).
    pub node: String,
    pub name: String,
    pub client_type: String,
    /// Whether Conduit can switch the hook on over RPC (Transmission only for now).
    pub hook_switch_supported: bool,
    pub reachable: bool,
    pub error: Option<String>,
    pub version: Option<String>,
    /// Transmission's config folder, as the fetcher sees it (`/config` in linuxserver images).
    pub config_dir: Option<String>,
    pub download_dir: Option<String>,
    pub hook_enabled: Option<bool>,
    pub hook_filename: Option<String>,
    /// Where the guide installs the script: `<config_dir>/conduit-fetch-hook.sh`.
    pub suggested_script_path: String,
    pub queue_dirs: Vec<QueueDirInfo>,
    pub last_check: Option<HookCheckReport>,
    pub last_run: Option<HookRunInfo>,
    pub blackhole: Vec<BlackholeCheck>,
    /// The command the hook copies with on this fetcher (`cp -alv` means hard links).
    pub copy_cmd: String,
    /// True when some queue folders aren't under the same top folder as Transmission's
    /// downloads (e.g. `/media/queue/…` on a linuxserver container that only has `/downloads`).
    pub queue_outside_downloads: bool,
    /// Where queue folders would go inside the download folder's mount, e.g. `/downloads/queue`.
    pub suggested_queue_root: Option<String>,
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Json(json!({"error": "There's no fetcher with that name"}))).into_response()
}

fn session_str(session: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| session.get(*k).and_then(|v| v.as_str())).map(str::to_string)
}

fn session_bool(session: &Value, keys: &[&str]) -> Option<bool> {
    keys.iter().find_map(|k| session.get(*k).and_then(|v| v.as_bool()))
}

#[utoipa::path(
    get,
    path = "/api/fetchers/{node}/setup",
    tag = "File Staging",
    summary = "Check a fetcher's media-routing setup",
    description = "One report for the setup checklist: can Conduit reach the fetcher, is the done-hook turned on, what the hook's last check and run reported, and whether each Sonarr/Radarr/Lidarr Torrent Blackhole client's folders match Conduit's routing and the fetcher's watch folder.",
    params(("node" = String, Path, description = "Fetcher node key or name")),
    responses(
        (status = 200, description = "Setup status", body = FetcherSetupStatus),
        (status = 404, description = "No such fetcher")
    )
)]
pub async fn get_setup_status(_admin: RequireAdmin, State(state): State<AppState>, Path(node): Path<String>) -> Response {
    let config = state.config.get().await;
    let Some((key, node_cfg)) = find_node(&config, &node) else { return not_found() };
    let key = key.clone();
    let node_cfg = node_cfg.clone();

    let mut status = FetcherSetupStatus {
        node: key.clone(),
        name: node_cfg.name.clone(),
        client_type: format!("{:?}", node_cfg.client_type).to_lowercase(),
        hook_switch_supported: node_cfg.client_type != RetrieverClientType::Synapse,
        reachable: false,
        error: None,
        version: None,
        config_dir: None,
        download_dir: None,
        hook_enabled: None,
        hook_filename: None,
        suggested_script_path: format!("/config/{HOOK_FILE_NAME}"),
        queue_dirs: queue_dirs_for_node(&config, &key),
        last_check: None,
        last_run: None,
        blackhole: Vec::new(),
        copy_cmd: config.queue_routing.node_post_cmd.get(&key).cloned().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| config.queue_routing.post_cmd.clone()),
        queue_outside_downloads: false,
        suggested_queue_root: None,
    };

    match state.fetcher_pool.get_client(&key) {
        None => status.error = Some(format!("{} is turned off or hasn't connected yet.", node_cfg.name)),
        Some(client) => match client.get_session().await {
            Ok(session) => {
                status.reachable = true;
                status.version = session_str(&session, &["version"]);
                status.download_dir = session_str(&session, &["download-dir", "download_dir", "save_path", "download_location"]);
                if node_cfg.client_type == RetrieverClientType::Transmission {
                    status.config_dir = session_str(&session, &["config-dir", "config_dir"]);
                    status.hook_enabled = session_bool(&session, &["script-torrent-done-enabled", "script_torrent_done_enabled"]);
                    status.hook_filename = session_str(&session, &["script-torrent-done-filename", "script_torrent_done_filename"]);
                } else if status.hook_switch_supported {
                    match client.done_script(&status.suggested_script_path).await {
                        Ok(script) => {
                            status.hook_enabled = Some(script.is_some());
                            status.hook_filename = script;
                        }
                        Err(e) => status.error = Some(format!("Couldn't read {}'s settings: {e}", node_cfg.name)),
                    }
                }
            }
            Err(e) => status.error = Some(format!("Can't reach {}: {e}", node_cfg.name)),
        },
    }
    if let Some(dir) = status.config_dir.as_deref().filter(|d| !d.trim().is_empty()) {
        status.suggested_script_path = format!("{}/{HOOK_FILE_NAME}", dir.trim_end_matches('/'));
    }

    if let Some(dl) = status.download_dir.as_deref() {
        let top = top_folder(dl);
        if !top.is_empty() {
            status.queue_outside_downloads = status.queue_dirs.iter().any(|d| top_folder(&d.dir) != top);
            status.suggested_queue_root = Some(format!("{top}/queue"));
        }
    }

    let (check, run) = activity_for(&key, &node_cfg.name);
    status.blackhole = blackhole_checks(&config, &key, &node_cfg.name, check.as_ref()).await;
    status.last_check = check;
    status.last_run = run;
    Json(status).into_response()
}

/// The first folder of a path: `/downloads/complete` → `/downloads`.
pub fn top_folder(path: &str) -> String {
    path.trim().trim_start_matches('/').split('/').next().filter(|s| !s.is_empty()).map(|s| format!("/{s}")).unwrap_or_default()
}

/// Per-fetcher queue folders under `root`, one per media type (and its UHD folder), keeping
/// each folder's own name: `/downloads/queue` + `/media/queue/tvQueue/` → `/downloads/queue/tvQueue/`.
pub fn overrides_under(root: &str, config: &AppConfig) -> HashMap<String, String> {
    let root = root.trim().trim_end_matches('/');
    let name = |dir: &str| dir.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
    let mut out = HashMap::new();
    for m in &config.queue_routing.media_types {
        let n = name(&m.default_queue_dir);
        if !n.is_empty() {
            out.insert(m.id.clone(), format!("{root}/{n}/"));
        }
        if let Some(uhd) = m.uhd_queue_dir.as_deref().map(name).filter(|n| !n.is_empty()) {
            out.insert(format!("{}UHD", m.id), format!("{root}/{uhd}/"));
        }
    }
    out
}

// ── POST /api/fetchers/{node}/queue-folders ─────────────────────────────────

#[derive(Debug, Deserialize, ToSchema)]
pub struct QueueFoldersRequest {
    /// Folder (inside the fetcher) to put this fetcher's queue folders in, e.g. `/downloads/queue`.
    pub root: String,
    /// Hard-link instead of copying (`cp -alv`). Needs the downloads and the queue on one disk;
    /// the hook falls back to a plain copy when a link fails.
    #[serde(default)]
    pub hardlink: bool,
}

#[utoipa::path(
    post,
    path = "/api/fetchers/{node}/queue-folders",
    tag = "File Staging",
    summary = "Put a fetcher's queue folders under one folder",
    description = "Sets this fetcher's folder overrides so every media type's queue folder sits under `root` (keeping the folder names), and chooses hard links or copies for its hook. Other fetchers are not changed.",
    params(("node" = String, Path, description = "Fetcher node key or name")),
    request_body = QueueFoldersRequest,
    responses(
        (status = 200, description = "Saved; returns the new folders"),
        (status = 400, description = "Not a plain absolute folder"),
        (status = 404, description = "No such fetcher")
    )
)]
pub async fn set_queue_folders(
    _admin: RequireAdmin,
    State(config_mgr): State<ConfigManager>,
    Path(node): Path<String>,
    Json(req): Json<QueueFoldersRequest>,
) -> Response {
    let root = req.root.trim().trim_end_matches('/').to_string();
    if !script_path_ok(&root) || root.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "Use a full folder path such as /downloads/queue"}))).into_response();
    }
    let mut config = (*config_mgr.get().await).clone();
    let Some(key) = find_node(&config, &node).map(|(k, _)| k.clone()) else { return not_found() };
    let overrides = overrides_under(&root, &config);
    if let Some(n) = config.nodes.get_mut(&key) {
        n.media_dir_overrides = overrides.clone();
    }
    if req.hardlink {
        config.queue_routing.node_post_cmd.insert(key.clone(), "cp -alv".to_string());
    } else {
        config.queue_routing.node_post_cmd.remove(&key);
    }
    if let Err(e) = config_mgr.update(config).await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": format!("Couldn't save the settings: {e}")}))).into_response();
    }
    let mut folders: Vec<String> = overrides.into_values().collect();
    folders.sort();
    Json(json!({"ok": true, "folders": folders, "hardlink": req.hardlink})).into_response()
}

// ── POST /api/fetchers/{node}/hook ──────────────────────────────────────────

#[derive(Debug, Deserialize, ToSchema)]
pub struct HookSwitchRequest {
    pub enabled: bool,
    /// Full path of the script inside the fetcher. Defaults to `<config_dir>/conduit-fetch-hook.sh`.
    #[serde(default)]
    pub filename: Option<String>,
}

/// A script path must be absolute and plain, since Transmission runs it as-is.
pub fn script_path_ok(path: &str) -> bool {
    path.starts_with('/')
        && path.len() <= 512
        && !path.split('/').any(|p| p == "..")
        && path.chars().all(|c| c.is_ascii_alphanumeric() || "/._- ".contains(c))
}

#[utoipa::path(
    post,
    path = "/api/fetchers/{node}/hook",
    tag = "File Staging",
    summary = "Turn a fetcher's done-hook on or off",
    description = "Transmission: sets `script-torrent-done-enabled` and `script-torrent-done-filename`. qBittorrent: sets its \"run external program on torrent finished\" with the details the script needs. Deluge: turns on its Execute plugin and adds the script. The fetcher keeps the setting itself.",
    params(("node" = String, Path, description = "Fetcher node key or name")),
    request_body = HookSwitchRequest,
    responses(
        (status = 200, description = "Setting applied"),
        (status = 400, description = "Bad path, or the fetcher isn't Transmission"),
        (status = 404, description = "No such fetcher"),
        (status = 502, description = "Transmission refused or couldn't be reached")
    )
)]
pub async fn set_hook(
    _admin: RequireAdmin,
    State(config_mgr): State<ConfigManager>,
    State(pool): State<Arc<FetcherPool>>,
    Path(node): Path<String>,
    Json(req): Json<HookSwitchRequest>,
) -> Response {
    let config = config_mgr.get().await;
    let Some((key, node_cfg)) = find_node(&config, &node) else { return not_found() };
    if node_cfg.client_type == RetrieverClientType::Synapse {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": format!("{} is Synapse, which asks Conduit itself and needs no script. Turn on [lifecycle.instructions] in its config file.", node_cfg.name)}))).into_response();
    }
    let Some(client) = pool.get_client(key) else {
        return (StatusCode::BAD_GATEWAY, Json(json!({"error": format!("{} is turned off or hasn't connected yet.", node_cfg.name)}))).into_response();
    };
    let filename = match req.filename.map(|f| f.trim().to_string()).filter(|f| !f.is_empty()) {
        Some(f) => f,
        None => {
            let session = client.get_session().await.unwrap_or_default();
            let dir = session_str(&session, &["config-dir", "config_dir"]).unwrap_or_else(|| "/config".to_string());
            format!("{}/{HOOK_FILE_NAME}", dir.trim_end_matches('/'))
        }
    };
    if !script_path_ok(&filename) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "The script path must be a full path such as /config/conduit-fetch-hook.sh"}))).into_response();
    }
    let result = if node_cfg.client_type == RetrieverClientType::Transmission {
        let mut args = json!({ "script-torrent-done-enabled": req.enabled });
        if req.enabled {
            args["script-torrent-done-filename"] = json!(filename);
        }
        client.set_session(args).await
    } else {
        client.set_done_script(&filename, req.enabled).await
    };
    match result {
        Ok(()) => Json(json!({"ok": true, "enabled": req.enabled, "filename": filename})).into_response(),
        Err(e) => (StatusCode::BAD_GATEWAY, Json(json!({"error": format!("{} didn't accept the change: {e}", node_cfg.name)}))).into_response(),
    }
}

// ── /api/sync/hook-check (called by the script) ─────────────────────────────

#[derive(Debug, Deserialize, IntoParams)]
pub struct HookCheckQuery {
    /// The node name baked into the script.
    pub node: String,
}

#[utoipa::path(
    get,
    path = "/api/sync/hook-check",
    tag = "File Staging",
    summary = "Folders a fetcher's hook must be able to write to",
    description = "Used by `conduit-fetch-hook.sh --check`. Plain text, one folder per line, as the fetcher sees them.",
    params(HookCheckQuery),
    responses((status = 200, description = "One folder per line", body = String))
)]
pub async fn get_hook_check(_auth: RequireSync, State(config_mgr): State<ConfigManager>, Query(q): Query<HookCheckQuery>) -> Response {
    let config = config_mgr.get().await;
    let key = find_node(&config, &q.node).map(|(k, _)| k.clone()).unwrap_or(q.node);
    let mut body: String = queue_dirs_for_node(&config, &key).into_iter().map(|d| d.dir + "\n").collect();
    if body.is_empty() {
        body.push('\n');
    }
    ([(axum::http::header::CONTENT_TYPE, "text/plain; charset=utf-8")], body).into_response()
}

#[utoipa::path(
    post,
    path = "/api/sync/hook-check",
    tag = "File Staging",
    summary = "Report a fetcher hook's self-check",
    description = "Sent by `conduit-fetch-hook.sh --check` after it tests each queue folder from inside the fetcher. Shown on the fetcher's setup checklist; folders it can't write to also go to the System Log.",
    request_body = HookCheckReport,
    responses((status = 200, description = "Report stored"))
)]
pub async fn post_hook_check(
    _auth: RequireSync,
    State(db): State<crate::db::Database>,
    Json(mut report): Json<HookCheckReport>,
) -> Response {
    if report.node.trim().is_empty() || report.node.len() > 256 || report.dirs.len() > 200 {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "The report needs a node name"}))).into_response();
    }
    report.at = Some(Utc::now());
    let failed: Vec<&str> = report.dirs.iter().filter(|d| !d.writable).map(|d| d.dir.as_str()).collect();
    if !failed.is_empty() {
        let who = report.user.as_deref().unwrap_or("the fetcher's user");
        let _ = db.log_event(
            "fetcher_hook",
            "warning",
            &format!("Fetcher {}: the done-hook can't write to {} (running as {who}). Downloads routed there won't reach Sonarr/Radarr.", report.node, failed.join(", ")),
            None,
        );
    }
    let ok = failed.is_empty();
    let node = report.node.clone();
    if let Some(entry) = ACTIVITY.lock().ok().as_mut().and_then(|m| activity_entry(m, &node)) {
        entry.check = Some(report);
    }
    Json(json!({"ok": ok})).into_response()
}

// ── GET /api/sync/hook-script/install ───────────────────────────────────────

#[derive(Debug, Deserialize, IntoParams)]
pub struct HookInstallQuery {
    /// Node name to bake into the script.
    pub node: String,
    /// Conduit's address as the fetcher reaches it.
    pub url: String,
    /// Skip TLS certificate checks in the script.
    #[serde(default)]
    pub insecure: Option<bool>,
}

/// The key the request was made with, so the script can carry the same one.
fn request_key(headers: &HeaderMap) -> Option<String> {
    let bearer = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
        .map(|v| v.trim().to_string());
    bearer
        .or_else(|| headers.get("x-api-key").and_then(|v| v.to_str().ok()).map(|v| v.trim().to_string()))
        .filter(|k| !k.is_empty())
}

#[utoipa::path(
    get,
    path = "/api/sync/hook-script/install",
    tag = "File Staging",
    summary = "Download the hook script with this request's token baked in",
    description = "For the one-line install on a fetcher: authenticate with a sync-scoped API token (`Authorization: Bearer …`) and the POSIX shell script comes back with that same token, the node name and Conduit's address filled in. The token never goes in the URL.",
    params(HookInstallQuery),
    responses(
        (status = 200, description = "The shell script", body = String),
        (status = 400, description = "No API token on the request, or a value that can't go in a script")
    )
)]
pub async fn install_hook_script(
    auth: RequireSync,
    State(config_mgr): State<ConfigManager>,
    headers: HeaderMap,
    Query(q): Query<HookInstallQuery>,
) -> Response {
    // The script keeps this key on the fetcher's disk: only a limited API token, never a
    // sign-in session or a token that can change Conduit's settings.
    let ctx = &auth.0;
    let limited = ctx.is_api_token && !ctx.is_admin && ctx.scopes.iter().all(|s| ["sync", "sync:write", "fetcher", "torrents:read", "system:read"].contains(&s.as_str()));
    if !limited {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "Use an API token made for the hook (Settings → Node Media Routing → Make a key), not a sign-in or an admin token."}))).into_response();
    }
    let Some(key) = request_key(&headers) else {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "Call this with an API token (Authorization: Bearer …) so the script can use it."}))).into_response();
    };
    let params = crate::api::sync_routes::HookScriptQueryParams {
        format: Some("sh".to_string()),
        url: Some(q.url),
        api_key: Some(key),
        node: Some(q.node),
        insecure: q.insecure,
    };
    crate::api::sync_routes::render_hook_script(params, &config_mgr).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs() -> Vec<QueueDirInfo> {
        vec![
            QueueDirInfo { media_type: "tv".into(), kind: "standard".into(), dir: "/media/queue/tvQueue/".into() },
            QueueDirInfo { media_type: "tv".into(), kind: "uhd".into(), dir: "/media/queue/tvUHDqueue/".into() },
            QueueDirInfo { media_type: "movie".into(), kind: "standard".into(), dir: "/media/queue/movieQueue/".into() },
        ]
    }

    #[test]
    fn folder_names_compare_across_mounts() {
        assert_eq!(folder_name("/queue/tvQueue/"), "tvqueue");
        assert_eq!(folder_name("/media/queue/tvQueue"), "tvqueue");
        assert_eq!(folder_name("D:\\Downloads\\tvQueue\\"), "tvqueue");
    }

    #[test]
    fn matching_blackhole_folders_pass() {
        let (t, w, notes) = judge_blackhole(ArrApp::Sonarr, "Blackhole", "/queue/watch/", "/queue/tvQueue/", &dirs(), Some(("/watch", Some(true))), (None, None));
        assert_eq!((t, w), (Some(true), Some(true)), "{notes:?}");
    }

    #[test]
    fn mismatches_are_explained() {
        let (t, w, notes) = judge_blackhole(ArrApp::Radarr, "bh", "/downloads/torrents", "/downloads/films", &dirs(), Some(("/watch", Some(true))), (None, None));
        assert_eq!((t, w), (Some(false), Some(false)));
        assert!(notes.iter().any(|n| n.contains("/media/queue/movieQueue/")), "{notes:?}");
        assert!(notes.iter().any(|n| n.contains("Transmission watches /watch")), "{notes:?}");

        let (t, _, notes) = judge_blackhole(ArrApp::Sonarr, "bh", "/watch", "/queue/tvQueue", &dirs(), Some(("/watch", Some(false))), (None, None));
        assert_eq!(t, Some(false));
        assert!(notes.iter().any(|n| n.contains("turned off")));

        // Without a hook check Conduit can't see Transmission's watch folder.
        let (t, _, _) = judge_blackhole(ArrApp::Sonarr, "bh", "/watch", "/queue/tvQueue", &dirs(), None, (None, None));
        assert_eq!(t, None);

        // Lidarr with no music queue folder.
        let (_, w, _) = judge_blackhole(ArrApp::Lidarr, "bh", "/watch", "/queue/musicQueue", &dirs(), None, (None, None));
        assert_eq!(w, Some(false));
    }

    #[test]
    fn queue_folders_move_under_a_new_root() {
        assert_eq!(top_folder("/downloads/complete"), "/downloads");
        assert_eq!(top_folder("/media/queue/tvQueue/"), "/media");
        assert_eq!(top_folder(""), "");
        let config = AppConfig::default();
        let o = overrides_under("/downloads/queue/", &config);
        assert_eq!(o.get("tv").map(String::as_str), Some("/downloads/queue/tvQueue/"));
        assert_eq!(o.get("tvUHD").map(String::as_str), Some("/downloads/queue/tvUHDqueue/"));
        assert_eq!(o.get("movie").map(String::as_str), Some("/downloads/queue/movieQueue/"));

        // Once a fetcher has them, its folder list (and the self-check) no longer shows the global ones.
        let mut config = AppConfig::default();
        let mut node: FetcherNodeConfig = serde_json::from_value(json!({"name": "box", "host": "127.0.0.1"})).unwrap();
        node.media_dir_overrides = o;
        config.nodes.insert("box".into(), node);
        let dirs = queue_dirs_for_node(&config, "box");
        assert!(!dirs.is_empty() && dirs.iter().all(|d| d.dir.starts_with("/downloads/queue/")), "{dirs:?}");
        assert!(dirs.iter().any(|d| d.media_type == "tv" && d.dir.ends_with("/tvUHDqueue/")), "{dirs:?}");
        let (_, w, _) = judge_blackhole(ArrApp::Sonarr, "bh", "/watch", "/data/queue/tvUHDqueue/", &dirs, None, (None, None));
        assert_eq!(w, Some(true));
    }

    #[test]
    fn the_marker_decides_when_folder_names_differ() {
        // Radarr's /queue/watchRadarr/ is mounted into Transmission as /watch: the same folder.
        let (t, _, notes) = judge_blackhole(ArrApp::Radarr, "bh", "/queue/watchRadarr/", "/queue/movieQueue/", &dirs(), Some(("/watch", Some(true))), (Some(true), Some(true)));
        assert_eq!(t, Some(true), "{notes:?}");
        // Same last name, but Radarr can't see the marker: different folders.
        let (t, w, _) = judge_blackhole(ArrApp::Radarr, "bh", "/x/watch", "/x/movieQueue", &dirs(), Some(("/watch", Some(true))), (Some(false), Some(false)));
        assert_eq!((t, w), (Some(false), Some(false)));
    }

    #[test]
    fn script_paths_are_plain_and_absolute() {
        assert!(script_path_ok("/config/conduit-fetch-hook.sh"));
        assert!(!script_path_ok("config/hook.sh"));
        assert!(!script_path_ok("/config/../etc/hook.sh"));
        assert!(!script_path_ok("/config/hook.sh; rm -rf /"));
    }

    #[test]
    fn activity_is_found_by_key_or_name() {
        record_classify("Test Node A", "Show.S01E01", "tv", "/q/tv/");
        record_staged("test node a", "Show.S01E01", true);
        let (_, run) = activity_for("testnodea", "Test Node A");
        let run = run.expect("run recorded");
        assert!(run.staged);
        assert_eq!(run.queue, "tv");
    }
}
