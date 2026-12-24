//! Settings → Arr Stack → Download client: choose the fetcher for each Arr instance, and set
//! Conduit up as that instance's download client through its own API (it already holds the
//! instance's API key). The Arr app tests the client before it saves it, which calls Conduit back
//! with the new key, so a saved client is known to work.

use super::{candidate_fetchers, last_call, route, token_scope, Instance};
use crate::api::arr_callback_routes::{arr_error_text, bad_request, field, find_instance, has_field, set_field, ActionError};
use crate::auth::{hash_api_token, AppState, RequireAdmin};
use crate::config::{AppConfig, ArrApp, ArrNodeConfig, DownloadClientConfig};
use crate::engines::arr_sync::api_base;
use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::ToSchema;

/// The default category each app uses with qBittorrent.
pub fn default_category(app: ArrApp) -> &'static str {
    match app {
        ArrApp::Sonarr => "tv-sonarr",
        ArrApp::Radarr => "radarr",
        ArrApp::Lidarr => "lidarr",
    }
}

fn category_field(app: ArrApp) -> &'static str {
    match app {
        ArrApp::Sonarr => "tvCategory",
        ArrApp::Radarr => "movieCategory",
        ArrApp::Lidarr => "musicCategory",
    }
}

fn media_type(app: ArrApp) -> &'static str {
    match app {
        ArrApp::Sonarr => "tv",
        ArrApp::Radarr => "movie",
        ArrApp::Lidarr => "music",
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InstanceView {
    pub app: String,
    pub zone_id: Option<String>,
    pub zone_name: Option<String>,
    /// The instance's name in Conduit.
    pub name: String,
    /// What goes in the Arr app's "URL Base" (after Conduit's own path, if it has one).
    pub url_base: String,
    pub config: DownloadClientConfig,
    /// Fetchers this instance may use.
    pub fetcher_options: Vec<String>,
    /// Where downloads go now, or why that isn't settled.
    pub routes_to: Vec<String>,
    pub route_problem: Option<String>,
    /// Conduit has set up its download client in the Arr app.
    pub connected: bool,
    pub last_call: Option<DateTime<Utc>>,
    pub counts: std::collections::HashMap<String, i64>,
}

fn view(config: &AppConfig, db: &crate::db::Database, app: ArrApp, zone: Option<&crate::config::ZoneConfig>, node: &ArrNodeConfig) -> InstanceView {
    let zone_id = zone.map(|z| z.id.clone());
    let inst = Instance { app, zone: zone_id.clone() };
    let config_entry = config.download_client(app, zone_id.as_deref()).cloned().unwrap_or_else(|| DownloadClientConfig {
        app: app.key().into(),
        zone: zone_id.clone(),
        category: default_category(app).into(),
        ..Default::default()
    });
    let (routes_to, route_problem) = match route(config, &inst) {
        Ok((f, _)) => (f, None),
        Err(e) => (vec![], Some(e)),
    };
    InstanceView {
        app: app.key().into(),
        zone_name: zone.map(|z| z.name.clone()),
        name: node.name.clone(),
        url_base: format!("/api/dlclient/{}", inst.zone_key()),
        connected: config_entry.arr_client_id.is_some() && config_entry.token_id.is_some(),
        fetcher_options: candidate_fetchers(config, zone_id.as_deref()),
        routes_to,
        route_problem,
        last_call: last_call(&inst),
        counts: db.dl_counts(app.key(), zone_id.as_deref()).unwrap_or_default().into_iter().collect(),
        config: config_entry,
        zone_id,
    }
}

#[utoipa::path(
    get,
    path = "/api/dlclient/instances",
    tag = "Download client",
    summary = "Download client status for every Arr instance",
    responses((status = 200, description = "One entry per Sonarr/Radarr/Lidarr instance", body = Vec<InstanceView>))
)]
pub async fn list_instances(_auth: RequireAdmin, State(state): State<AppState>) -> Json<Vec<InstanceView>> {
    let config = state.config.get().await;
    let mut out = Vec::new();
    for app in ArrApp::ALL {
        for inst in config.arr_instances(app) {
            out.push(view(&config, &state.db, app, inst.zone, inst.node));
        }
    }
    Json(out)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct InstanceTarget {
    pub app: String,
    #[serde(default)]
    pub zone_id: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ArrDownloadClient {
    pub id: i64,
    pub name: String,
    pub implementation: String,
    pub enable: bool,
    pub priority: i64,
    pub watch_folder: Option<String>,
    pub url_base: Option<String>,
    /// This is Conduit's own client.
    pub is_conduit: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InspectResult {
    pub clients: Vec<ArrDownloadClient>,
    /// Off means the Arr app never imports finished downloads from any client.
    pub completed_download_handling: Option<bool>,
    /// A path mapping worked out from the Arr app's Blackhole folders, if there is one.
    pub suggested_path_from: Option<String>,
    pub suggested_path_to: Option<String>,
    /// Queue folders, as the Arr app would see them, and whether it can.
    pub folder_checks: Vec<FolderCheck>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FolderCheck {
    pub path: String,
    pub visible: bool,
}

async fn arr_json(node: &ArrNodeConfig, app: ArrApp, path: &str) -> Result<Value, String> {
    let res = crate::api::shared_http_client()
        .get(format!("{}{path}", api_base(app, node)))
        .header("X-Api-Key", &node.api_key)
        .send()
        .await
        .map_err(|e| crate::api::arr_routes::describe_request_error(&e))?;
    if !res.status().is_success() {
        return Err(format!("{} answered HTTP {} to {path}", node.name, res.status()));
    }
    res.json().await.map_err(|e| format!("{} sent an unexpected answer: {e}", node.name))
}

fn is_conduit_client(c: &Value) -> bool {
    c["implementation"].as_str() == Some("QBittorrent") && field(c, "urlBase").and_then(Value::as_str).is_some_and(|u| u.contains("/api/dlclient/"))
}

/// Every queue folder Conduit's routing knows, as the fetchers see them.
fn queue_dirs(config: &AppConfig, kind: Option<&str>) -> Vec<String> {
    queue_dirs_with(config, kind, true)
}

/// The queue folders one instance's downloads can land in, from the fetchers it uses and their
/// folder overrides. A global instance skips the 4K folders when a zone has its own instance of
/// the app (that one imports them).
fn instance_queue_dirs(config: &AppConfig, app: ArrApp, zone: Option<&str>) -> Vec<String> {
    let zone_has_own = config.zones.iter().any(|z| z.arr(app).is_some());
    fetcher_queue_dirs(config, app, zone, zone.is_some() || !zone_has_own)
}

/// The queue folders an instance imports from, for the leftover check. Like the folder check,
/// a global instance leaves the 4K folders to the zone that has its own instance.
pub fn all_queue_dirs(config: &AppConfig, inst: &Instance) -> Vec<String> {
    instance_queue_dirs(config, inst.app, inst.zone.as_deref())
}

fn fetcher_queue_dirs(config: &AppConfig, app: ArrApp, zone: Option<&str>, uhd: bool) -> Vec<String> {
    let kind = media_type(app);
    let inst = super::Instance { app, zone: zone.map(str::to_string) };
    let fetchers = super::route(config, &inst).map(|(f, _)| f).unwrap_or_else(|_| super::candidate_fetchers(config, zone));
    let nodes: Vec<_> = fetchers.iter().filter_map(|f| config.nodes.get(f)).collect();
    if nodes.is_empty() {
        return queue_dirs_with(config, Some(kind), uhd);
    }
    let mut dirs = Vec::new();
    for m in config.queue_routing.media_types.iter().filter(|m| m.id == kind) {
        for node in &nodes {
            // Same order as the classifier: the override for "<type>UHD", then for the type,
            // then the type's own folder.
            let own = |key: &str| node.media_dir_overrides.get(key);
            let set = |d: Option<&String>| d.filter(|d| !d.is_empty()).cloned();
            dirs.push(set(own(&m.id)).unwrap_or_else(|| m.default_queue_dir.clone()));
            if uhd {
                let default = || set(m.uhd_queue_dir.as_ref()).unwrap_or_else(|| m.default_queue_dir.clone());
                dirs.push(set(own(&format!("{}UHD", m.id)).or_else(|| own(&m.id))).unwrap_or_else(default));
            }
        }
    }
    dirs.retain(|d| !d.trim().is_empty());
    dirs.sort();
    dirs.dedup();
    dirs
}

fn queue_dirs_with(config: &AppConfig, kind: Option<&str>, uhd: bool) -> Vec<String> {
    let mut dirs = Vec::new();
    for m in &config.queue_routing.media_types {
        if kind.is_none_or(|k| m.id == k) {
            dirs.push(m.default_queue_dir.clone());
            if uhd {
                dirs.extend(m.uhd_queue_dir.clone());
            }
        }
    }
    if kind.is_none() {
        dirs.extend(config.queue_routing.queues.values().map(|q| q.directory.clone()));
        dirs.extend(config.nodes.values().flat_map(|n| n.media_dir_overrides.values().cloned()));
    }
    dirs.retain(|d| !d.trim().is_empty());
    dirs.sort();
    dirs.dedup();
    dirs
}

fn last_segment(p: &str) -> &str {
    p.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

/// From a Blackhole watch folder (`/queue/movieQueue/`) and Conduit's queue folders
/// (`/media/queue/movieQueue/`), the mapping between the two sides (`/media/queue` → `/queue`).
pub fn suggest_mapping(arr_folders: &[String], queue_dirs: &[String]) -> Option<(String, String)> {
    for w in arr_folders {
        for d in queue_dirs {
            let (lw, ld) = (last_segment(w), last_segment(d));
            if !lw.is_empty() && lw.eq_ignore_ascii_case(ld) {
                let from = super::qbit::parent_dir(d);
                let to = super::qbit::parent_dir(w);
                return Some((from, to));
            }
        }
    }
    None
}

/// Whether the Arr app can see the folder. Its filesystem API answers a missing folder with the
/// parent's listing, so this lists the parent and looks for the folder in it.
async fn folder_visible(node: &ArrNodeConfig, app: ArrApp, path: &str) -> bool {
    let want = path.trim_end_matches('/');
    if want.is_empty() {
        return true;
    }
    let parent = super::qbit::parent_dir(want);
    let q = format!("/filesystem?path={}&allowFoldersWithoutTrailingSlashes=true", urlencoding::encode(&format!("{}/", parent.trim_end_matches('/'))));
    let Ok(v) = arr_json(node, app, &q).await else { return false };
    v["directories"].as_array().is_some_and(|dirs| dirs.iter().any(|d| d["path"].as_str().is_some_and(|p| p.trim_end_matches('/') == want)))
}

#[utoipa::path(
    post,
    path = "/api/dlclient/instances/inspect",
    tag = "Download client",
    summary = "Look at an Arr instance's download clients",
    description = "Reads the instance's download clients and Completed Download Handling setting, suggests a path mapping from its Blackhole folders, and checks it can see the queue folders.",
    request_body = InstanceTarget,
    responses((status = 200, body = InspectResult))
)]
pub async fn inspect(_auth: RequireAdmin, State(state): State<AppState>, Json(req): Json<InstanceTarget>) -> Result<Json<InspectResult>, ActionError> {
    let config = state.config.get().await;
    let zone = req.zone_id.as_deref().filter(|z| !z.is_empty());
    let (app, _, node) = find_instance(&config, &req.app, zone)?;
    let raw = arr_json(&node, app, "/downloadclient").await.map_err(bad_request)?;
    let list = raw.as_array().cloned().unwrap_or_default();
    let clients: Vec<ArrDownloadClient> = list
        .iter()
        .map(|c| ArrDownloadClient {
            id: c["id"].as_i64().unwrap_or(0),
            name: c["name"].as_str().unwrap_or("").into(),
            implementation: c["implementation"].as_str().unwrap_or("").into(),
            enable: c["enable"].as_bool().unwrap_or(false),
            priority: c["priority"].as_i64().unwrap_or(1),
            watch_folder: field(c, "watchFolder").and_then(Value::as_str).map(str::to_string),
            url_base: field(c, "urlBase").and_then(Value::as_str).map(str::to_string),
            is_conduit: is_conduit_client(c),
        })
        .collect();
    let completed = arr_json(&node, app, "/config/downloadclient").await.ok().and_then(|v| v["enableCompletedDownloadHandling"].as_bool());
    let watch: Vec<String> = clients.iter().filter_map(|c| c.watch_folder.clone()).collect();
    let suggestion = suggest_mapping(&watch, &queue_dirs(&config, Some(media_type(app)))).or_else(|| suggest_mapping(&watch, &queue_dirs(&config, None)));
    let dc = config.download_client(app, zone).cloned().unwrap_or_default();
    let mapper = if dc.path_from.is_empty() {
        suggestion.as_ref().map(|(f, t)| DownloadClientConfig { path_from: f.clone(), path_to: t.clone(), ..Default::default() }).unwrap_or_default()
    } else {
        dc.clone()
    };
    let mut folder_checks = Vec::new();
    for d in instance_queue_dirs(&config, app, zone) {
        let path = mapper.map_path(&d);
        let visible = folder_visible(&node, app, &path).await;
        folder_checks.push(FolderCheck { path, visible });
    }
    Ok(Json(InspectResult {
        clients,
        completed_download_handling: completed,
        suggested_path_from: suggestion.as_ref().map(|s| s.0.clone()),
        suggested_path_to: suggestion.map(|s| s.1),
        folder_checks,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RoutingRequest {
    pub app: String,
    #[serde(default)]
    pub zone_id: Option<String>,
    #[serde(default)]
    pub fetchers: Vec<String>,
    #[serde(default)]
    pub fallback: bool,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub path_from: String,
    #[serde(default)]
    pub path_to: String,
}

#[utoipa::path(
    put,
    path = "/api/dlclient/instances/routing",
    tag = "Download client",
    summary = "Choose an Arr instance's fetcher and path mapping",
    request_body = RoutingRequest,
    responses((status = 200, body = InstanceView))
)]
pub async fn save_routing(_auth: RequireAdmin, State(state): State<AppState>, Json(req): Json<RoutingRequest>) -> Result<Json<InstanceView>, ActionError> {
    let config = state.config.get().await;
    let zone = req.zone_id.clone().filter(|z| !z.is_empty());
    let (app, _, _) = find_instance(&config, &req.app, zone.as_deref())?;
    for f in &req.fetchers {
        if !config.nodes.contains_key(f) {
            return Err(bad_request(format!("There's no fetcher called '{f}'")));
        }
    }
    for (label, p) in [("Fetcher path", &req.path_from), ("Arr path", &req.path_to)] {
        if !p.trim().is_empty() && !p.trim().starts_with('/') && !p.contains(":\\") {
            return Err(bad_request(format!("{label} must be a full path, like /media/queue")));
        }
    }
    let mut fetchers = req.fetchers.clone();
    fetchers.dedup();
    state
        .config
        .modify(|c| {
            let entry = upsert(c, app, zone.as_deref());
            entry.fetchers = fetchers;
            entry.fallback = req.fallback;
            entry.category = if req.category.trim().is_empty() { default_category(app).into() } else { req.category.trim().into() };
            entry.path_from = req.path_from.trim().into();
            entry.path_to = req.path_to.trim().into();
        })
        .await
        .map_err(|e| bad_request(e.to_string()))?;
    let config = state.config.get().await;
    let inst = config.arr_instances(app).into_iter().find(|i| i.zone.map(|z| z.id.as_str()) == zone.as_deref()).ok_or_else(|| bad_request("instance vanished"))?;
    Ok(Json(view(&config, &state.db, app, inst.zone, inst.node)))
}

fn upsert<'a>(c: &'a mut AppConfig, app: ArrApp, zone: Option<&str>) -> &'a mut DownloadClientConfig {
    let pos = c.download_clients.iter().position(|d| d.app == app.key() && d.zone.as_deref() == zone);
    match pos {
        Some(i) => &mut c.download_clients[i],
        None => {
            c.download_clients.push(DownloadClientConfig {
                app: app.key().into(),
                zone: zone.map(str::to_string),
                category: default_category(app).into(),
                ..Default::default()
            });
            c.download_clients.last_mut().expect("just pushed")
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ConnectRequest {
    pub app: String,
    #[serde(default)]
    pub zone_id: Option<String>,
    /// Conduit's address as the Arr app reaches it, such as `https://conduit.example.com`.
    pub conduit_url: String,
    /// What to do with the instance's Torrent Blackhole clients: `handover` (lowest priority now,
    /// turned off once the downloads they started are imported), `keep` (lowest priority, stays
    /// on), `disable` (turned off now, not deleted) or `leave`.
    #[serde(default = "default_blackhole")]
    pub blackhole: String,
}

fn default_blackhole() -> String {
    "handover".into()
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActionResult {
    pub success: bool,
    pub message: String,
    /// What was done, in order.
    pub steps: Vec<String>,
    /// Things to look at that didn't stop it.
    pub warnings: Vec<String>,
}

/// Host, port, SSL and the path in front of `/api` from Conduit's address.
fn split_url(url: &str) -> Result<(String, u16, bool, String), String> {
    let u = reqwest::Url::parse(url.trim()).map_err(|_| "Enter Conduit's address as http(s)://host[:port]".to_string())?;
    let ssl = match u.scheme() {
        "https" => true,
        "http" => false,
        _ => return Err("Conduit's address must start with http:// or https://".into()),
    };
    let host = u.host_str().ok_or("Conduit's address has no host")?.to_string();
    let port = u.port_or_known_default().unwrap_or(if ssl { 443 } else { 80 });
    let prefix = u.path().trim_end_matches('/').to_string();
    Ok((host, port, ssl, prefix))
}

fn new_raw_token() -> String {
    use base64::Engine;
    let mut raw = [0u8; 32];
    rand::rng().fill_bytes(&mut raw);
    format!("cnd_{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw))
}

#[utoipa::path(
    post,
    path = "/api/dlclient/instances/connect",
    tag = "Download client",
    summary = "Set Conduit up as an Arr instance's download client",
    description = "Creates a key that only works for this instance's download client, then adds (or updates) a qBittorrent client named Conduit in the Arr app pointing at this Conduit. The Arr app tests it before saving. Blackhole clients are kept at a lower priority, disabled, or left alone.",
    request_body = ConnectRequest,
    responses((status = 200, body = ActionResult))
)]
pub async fn connect(_auth: RequireAdmin, State(state): State<AppState>, Json(req): Json<ConnectRequest>) -> Result<Json<ActionResult>, ActionError> {
    let config = state.config.get().await;
    let zone = req.zone_id.clone().filter(|z| !z.is_empty());
    let (app, _, node) = find_instance(&config, &req.app, zone.as_deref())?;
    let inst = Instance { app, zone: zone.clone() };
    let label = inst.label(&config);
    let (host, port, ssl, prefix) = split_url(&req.conduit_url).map_err(bad_request)?;
    if let Err(problem) = route(&config, &inst) {
        return Err(bad_request(problem));
    }
    let dc = config.download_client(app, zone.as_deref()).cloned().unwrap_or_default();
    let category = if dc.category.is_empty() { default_category(app).to_string() } else { dc.category.clone() };
    let base = api_base(app, &node);
    let http = crate::api::shared_http_client();
    let mut steps = Vec::new();
    let mut warnings = Vec::new();

    let current = arr_json(&node, app, "/downloadclient").await.map_err(bad_request)?;
    let current = current.as_array().cloned().unwrap_or_default();
    let existing = current.iter().find(|c| dc.arr_client_id.is_some_and(|id| c["id"].as_i64() == Some(id)) || is_conduit_client(c)).cloned();

    // A fresh key for this instance only.
    let raw = new_raw_token();
    let token = state
        .db
        .create_api_token(&format!("Download client: {label}"), &hash_api_token(&raw), &[token_scope(app, zone.as_deref())], None)
        .map_err(|e| bad_request(e.to_string()))?;
    super::qbit::forget_tokens();
    steps.push("Made a key that only works for this download client".into());

    let mut client = match existing.clone() {
        Some(c) => c,
        None => {
            let schema = arr_json(&node, app, "/downloadclient/schema").await.map_err(bad_request)?;
            let mut t = schema
                .as_array()
                .and_then(|a| a.iter().find(|s| s["implementation"].as_str() == Some("QBittorrent")).cloned())
                .ok_or_else(|| bad_request(format!("{} doesn't offer a qBittorrent download client", node.name)))?;
            t["name"] = json!("Conduit");
            t
        }
    };
    client["enable"] = json!(true);
    client["priority"] = json!(1);
    if client.get("removeCompletedDownloads").is_some() {
        client["removeCompletedDownloads"] = json!(true);
        client["removeFailedDownloads"] = json!(true);
    }
    set_field(&mut client, "host", json!(host));
    set_field(&mut client, "port", json!(port));
    set_field(&mut client, "useSsl", json!(ssl));
    set_field(&mut client, "urlBase", json!(format!("{prefix}/api/dlclient/{}", inst.zone_key())));
    set_field(&mut client, "username", json!(""));
    set_field(&mut client, "password", json!(""));
    if !has_field(&client, "apiKey") {
        let _ = state.db.delete_api_token(&token.id);
        return Err(bad_request(format!("{} is too old: its qBittorrent client has no API Key field. Update it first.", node.name)));
    }
    set_field(&mut client, "apiKey", json!(raw));
    set_field(&mut client, category_field(app), json!(category));

    let id = client["id"].as_i64().filter(|_| existing.is_some());
    let request = match id {
        Some(id) => http.put(format!("{base}/downloadclient/{id}")),
        None => http.post(format!("{base}/downloadclient")),
    };
    let res = request.header("X-Api-Key", &node.api_key).json(&client).send().await;
    let res = match res {
        Ok(r) => r,
        Err(e) => {
            let _ = state.db.delete_api_token(&token.id);
            return Err(bad_request(crate::api::arr_routes::describe_request_error(&e)));
        }
    };
    if !res.status().is_success() {
        let _ = state.db.delete_api_token(&token.id);
        super::qbit::forget_tokens();
        let message = arr_error_text(&node, res).await;
        return Ok(Json(ActionResult {
            success: false,
            message: format!("{message}. Nothing was changed. Check that {} can reach {} (address, port, certificate).", node.name, req.conduit_url.trim()),
            steps: vec![],
            warnings,
        }));
    }
    let saved: Value = res.json().await.unwrap_or_default();
    let arr_id = saved["id"].as_i64().or(id);
    steps.push(format!("{} tested and saved the 'Conduit' download client", node.name));

    // The old key stops working now that the new one is in place.
    if let Some(old) = dc.token_id.as_deref().filter(|o| *o != token.id) {
        let _ = state.db.delete_api_token(old);
        super::qbit::forget_tokens();
    }

    let mut handover = Vec::new();
    for bh in current.iter().filter(|c| c["implementation"].as_str() == Some("TorrentBlackhole")) {
        let name = bh["name"].as_str().unwrap_or("Blackhole");
        let Some(bid) = bh["id"].as_i64() else { continue };
        let mut changed = bh.clone();
        match req.blackhole.as_str() {
            "disable" if bh["enable"].as_bool() == Some(true) => changed["enable"] = json!(false),
            "keep" | "handover" if bh["enable"].as_bool() == Some(true) => {
                if req.blackhole == "handover" {
                    handover.push(bid);
                }
                if bh["priority"].as_i64().unwrap_or(1) >= 50 {
                    if req.blackhole == "handover" {
                        steps.push(format!("'{name}' stays on until the downloads it started are imported, then Conduit turns it off"));
                    }
                    continue;
                }
                changed["priority"] = json!(50);
            }
            _ => continue,
        }
        let ok = http
            .put(format!("{base}/downloadclient/{bid}?forceSave=true"))
            .header("X-Api-Key", &node.api_key)
            .json(&changed)
            .send()
            .await
            .is_ok_and(|r| r.status().is_success());
        match (ok, req.blackhole.as_str()) {
            (true, "disable") => steps.push(format!("Turned off '{name}' (it's kept, so you can turn it back on)")),
            (true, "handover") => steps.push(format!("Moved '{name}' to the lowest priority. It stays on until the downloads it started are imported, then Conduit turns it off")),
            (true, _) => {
                steps.push(format!("Moved '{name}' to the lowest priority, as a fallback"));
                warnings.push(format!("'{name}' reads the same queue folder, so {} will list each finished download twice while it is on.", node.name));
            }
            (false, _) => warnings.push(format!("Couldn't change '{name}'. Change it in {} yourself.", node.name)),
        }
    }

    let token_id = token.id.clone();
    let category_saved = category.clone();
    state
        .config
        .modify(|c| {
            let entry = upsert(c, app, zone.as_deref());
            entry.token_id = Some(token_id);
            entry.arr_client_id = arr_id;
            entry.category = category_saved;
            entry.blackhole_handover = handover;
        })
        .await
        .map_err(|e| bad_request(e.to_string()))?;

    if arr_json(&node, app, "/config/downloadclient").await.ok().and_then(|v| v["enableCompletedDownloadHandling"].as_bool()) == Some(false) {
        warnings.push(format!("Completed Download Handling is off in {}, so it won't import anything. Turn it on in Settings → Download Clients.", node.name));
    }
    let config = state.config.get().await;
    let mapper = config.download_client(app, zone.as_deref()).cloned().unwrap_or_default();
    for d in instance_queue_dirs(&config, app, zone.as_deref()) {
        let path = mapper.map_path(&d);
        if !folder_visible(&node, app, &path).await {
            warnings.push(format!("{} can't see {path}. Set the path mapping so finished downloads can be imported.", node.name));
        }
    }
    let _ = state.db.log_event("dlclient", "info", &format!("Conduit is now {label}'s download client"), None);
    Ok(Json(ActionResult { success: true, message: format!("{} now sends its downloads to Conduit", node.name), steps, warnings }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DisconnectRequest {
    pub app: String,
    #[serde(default)]
    pub zone_id: Option<String>,
    /// Turn the instance's Torrent Blackhole clients back on (priority 1).
    #[serde(default)]
    pub restore_blackhole: bool,
}

#[utoipa::path(
    post,
    path = "/api/dlclient/instances/disconnect",
    tag = "Download client",
    summary = "Stop using Conduit as an Arr instance's download client",
    description = "Removes the Conduit download client from the Arr app, optionally turns its Blackhole clients back on, and revokes the key. Downloads already on the fetchers carry on.",
    request_body = DisconnectRequest,
    responses((status = 200, body = ActionResult))
)]
pub async fn disconnect(_auth: RequireAdmin, State(state): State<AppState>, Json(req): Json<DisconnectRequest>) -> Result<Json<ActionResult>, ActionError> {
    let config = state.config.get().await;
    let zone = req.zone_id.clone().filter(|z| !z.is_empty());
    let (app, _, node) = find_instance(&config, &req.app, zone.as_deref())?;
    let inst = Instance { app, zone: zone.clone() };
    let dc = config.download_client(app, zone.as_deref()).cloned().unwrap_or_default();
    let base = api_base(app, &node);
    let http = crate::api::shared_http_client();
    let mut steps = Vec::new();
    let mut warnings = Vec::new();
    let current = arr_json(&node, app, "/downloadclient").await.map_err(bad_request)?;
    let current = current.as_array().cloned().unwrap_or_default();
    for c in current.iter().filter(|c| dc.arr_client_id.is_some_and(|id| c["id"].as_i64() == Some(id)) || is_conduit_client(c)) {
        let Some(id) = c["id"].as_i64() else { continue };
        let ok = http.delete(format!("{base}/downloadclient/{id}")).header("X-Api-Key", &node.api_key).send().await.is_ok_and(|r| r.status().is_success());
        if ok {
            steps.push(format!("Removed the '{}' download client from {}", c["name"].as_str().unwrap_or("Conduit"), node.name));
        } else {
            warnings.push(format!("Couldn't remove '{}' from {}. Remove it there yourself.", c["name"].as_str().unwrap_or("Conduit"), node.name));
        }
    }
    if req.restore_blackhole {
        for bh in current.iter().filter(|c| c["implementation"].as_str() == Some("TorrentBlackhole")) {
            let Some(bid) = bh["id"].as_i64() else { continue };
            let mut changed = bh.clone();
            changed["enable"] = json!(true);
            changed["priority"] = json!(1);
            let ok = http
                .put(format!("{base}/downloadclient/{bid}?forceSave=true"))
                .header("X-Api-Key", &node.api_key)
                .json(&changed)
                .send()
                .await
                .is_ok_and(|r| r.status().is_success());
            let name = bh["name"].as_str().unwrap_or("Blackhole");
            if ok {
                steps.push(format!("Turned '{name}' back on"));
            } else {
                warnings.push(format!("Couldn't turn '{name}' back on"));
            }
        }
    }
    if let Some(t) = dc.token_id.as_deref() {
        let _ = state.db.delete_api_token(t);
        steps.push("Revoked its key".into());
    }
    super::qbit::forget_tokens();
    state
        .config
        .modify(|c| {
            let entry = upsert(c, app, zone.as_deref());
            entry.token_id = None;
            entry.arr_client_id = None;
            entry.blackhole_handover.clear();
        })
        .await
        .map_err(|e| bad_request(e.to_string()))?;
    let _ = state.db.log_event("dlclient", "info", &format!("Conduit is no longer {}'s download client", inst.label(&config)), None);
    Ok(Json(ActionResult { success: true, message: format!("{} no longer uses Conduit as a download client", node.name), steps, warnings }))
}

#[utoipa::path(
    post,
    path = "/api/arr/pipeline/{id}/import",
    tag = "Arr",
    summary = "Import a download as the item it was grabbed for",
    description = "For a download Conduit's download client handled: has the Arr app import its files as the movie or episodes recorded for that infohash. Files the Arr app objects to for other reasons (not an upgrade, a sample) are skipped.",
    params(("id" = String, Path, description = "Grab id")),
    responses((status = 200, body = ActionResult))
)]
pub async fn import_grab(_auth: RequireAdmin, State(state): State<AppState>, Path(id): Path<String>) -> Result<Json<ActionResult>, ActionError> {
    let grab = state.db.get_arr_grab_by_id(&id).map_err(|e| bad_request(e.to_string()))?.ok_or_else(|| bad_request("No such grab"))?;
    let hash = grab.download_id.clone().filter(|d| d.len() == 40).ok_or_else(|| bad_request("This grab has no torrent hash, so Conduit can't tell the Arr app which download it is"))?;
    let config = state.config.get().await;
    Ok(Json(match super::manual_import(&config, &state.db, &hash, false).await {
        Ok(msg) => {
            let _ = state.db.log_event("dlclient", "info", &msg, None);
            ActionResult { success: true, message: msg, steps: vec![], warnings: vec![] }
        }
        Err(refused) => {
            let label = match state.db.dl_get(&hash) {
                Ok(Some(i)) => Instance { app: ArrApp::from_key(&i.app).unwrap_or(ArrApp::Radarr), zone: i.zone_id }.label(&config),
                _ => "The Arr app".into(),
            };
            super::note_refusal(&state.db, &hash, &label, &refused);
            // Replacing is offered behind the bell, where it shows both files first.
            let hint = if refused.can_replace { " To replace the library's copy with this one, open its notice behind the bell." } else { "" };
            ActionResult { success: false, message: format!("{label} won't import it: {}{hint}", refused.why), steps: vec![], warnings: vec![] }
        }
    }))
}

/// Turns off the Blackhole clients a handover is waiting on once nothing they started is still in
/// the Arr app's queue. Downloads Conduit handled show up there too (same folder), so those are
/// not counted. Run by the download client engine every few minutes.
pub async fn handover_pass(config_mgr: &crate::config::ConfigManager, db: &crate::db::Database) {
    let config = config_mgr.get().await;
    for dc in config.download_clients.iter().filter(|d| !d.blackhole_handover.is_empty()) {
        let Some(app) = ArrApp::from_key(&dc.app) else { continue };
        let Some(node) = config.arr_for_zone(app, dc.zone.as_deref()).cloned() else { continue };
        let Ok(clients) = arr_json(&node, app, "/downloadclient").await else { continue };
        let clients = clients.as_array().cloned().unwrap_or_default();
        let Ok(queue) = arr_json(&node, app, "/queue?page=1&pageSize=2000&includeUnknownMovieItems=true&includeUnknownSeriesItems=true&includeUnknownArtistItems=true").await else { continue };
        let records = queue["records"].as_array().cloned().unwrap_or_default();
        let ours: std::collections::HashSet<String> = db
            .dl_list_by_status(&["added", "staged", "ready", "imported"])
            .unwrap_or_default()
            .into_iter()
            .map(|i| i.name.to_lowercase())
            .collect();
        let mut done = Vec::new();
        for id in &dc.blackhole_handover {
            let Some(bh) = clients.iter().find(|c| c["id"].as_i64() == Some(*id)) else {
                done.push(*id); // deleted in the Arr app
                continue;
            };
            let name = bh["name"].as_str().unwrap_or("Blackhole");
            if bh["enable"].as_bool() != Some(true) {
                done.push(*id);
                continue;
            }
            let waiting = records
                .iter()
                .filter(|r| r["downloadClient"].as_str() == Some(name) && !super::is_hidden_entry(r))
                .filter(|r| !ours.contains(&r["title"].as_str().unwrap_or("").to_lowercase()))
                .count();
            // Still on a fetcher: not in the Arr app's queue until the done-hook copies it.
            let downloading = db.dl_pending_other_grabs(Instance { app, zone: dc.zone.clone() }.item_type(), dc.zone.as_deref(), name, 14).unwrap_or(1);
            if waiting > 0 || downloading > 0 {
                continue;
            }
            let mut changed = bh.clone();
            changed["enable"] = json!(false);
            let ok = crate::api::shared_http_client()
                .put(format!("{}/downloadclient/{id}?forceSave=true", api_base(app, &node)))
                .header("X-Api-Key", &node.api_key)
                .json(&changed)
                .send()
                .await
                .is_ok_and(|r| r.status().is_success());
            if ok {
                done.push(*id);
                let _ = db.log_event(
                    "dlclient",
                    "info",
                    &format!("Turned off '{name}' in {}: everything it started has been imported, and Conduit handles new downloads", node.name),
                    None,
                );
            }
        }
        if !done.is_empty() {
            let (app_key, zone) = (dc.app.clone(), dc.zone.clone());
            let _ = config_mgr
                .modify(move |c| {
                    if let Some(e) = c.download_clients.iter_mut().find(|d| d.app == app_key && d.zone == zone) {
                        e.blackhole_handover.retain(|i| !done.contains(i));
                    }
                })
                .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_from_blackhole_folders() {
        let watch = vec!["/queue/movieQueue/".to_string()];
        let dirs = vec!["/media/queue/tvQueue/".to_string(), "/media/queue/movieQueue/".to_string()];
        assert_eq!(suggest_mapping(&watch, &dirs), Some(("/media/queue".into(), "/queue".into())));
        assert_eq!(suggest_mapping(&["/elsewhere/x/".to_string()], &dirs), None);
    }

    #[test]
    fn folder_check_follows_the_fetchers_overrides() {
        let mut c = AppConfig::default();
        c.nodes.clear();
        c.nodes.insert("Kennel 4K".into(), serde_json::from_value(json!({"name": "Kennel 4K", "host": "127.0.0.1", "port": 9091, "enabled": true})).unwrap());
        c.zones.push(crate::config::ZoneConfig { id: "4K".into(), name: "4K".into(), fetcher_node_names: vec!["Kennel 4K".into()], ..Default::default() });
        let (normal, uhd) = ("/media/queue/movieQueue/".to_string(), "/media/queue/movieUHDqueue/".to_string());
        assert_eq!(instance_queue_dirs(&c, ArrApp::Radarr, Some("4K")), vec![normal.clone(), uhd.clone()]);

        let node = c.nodes.get_mut("Kennel 4K").unwrap();
        node.media_dir_overrides.insert("movie".into(), uhd.clone());
        assert_eq!(instance_queue_dirs(&c, ArrApp::Radarr, Some("4K")), vec![uhd]);
        // Other media types on the same fetcher keep their folders.
        assert_eq!(instance_queue_dirs(&c, ArrApp::Sonarr, Some("4K")), vec!["/media/queue/tvQueue/".to_string(), "/media/queue/tvUHDqueue/".to_string()]);
    }

    #[test]
    fn main_instances_leave_the_4k_folders_to_the_zone() {
        let mut c = AppConfig::default();
        let only_main = all_queue_dirs(&c, &Instance { app: ArrApp::Radarr, zone: None });
        assert!(only_main.iter().any(|d| d.contains("UHD")), "with no 4K Radarr, the main one imports 4K too");
        c.zones.push(crate::config::ZoneConfig { id: "4K".into(), name: "4K".into(), radarr: Some(Default::default()), ..Default::default() });
        let main = all_queue_dirs(&c, &Instance { app: ArrApp::Radarr, zone: None });
        assert!(!main.is_empty() && main.iter().all(|d| !d.contains("UHD")), "{main:?}");
        assert!(all_queue_dirs(&c, &Instance { app: ArrApp::Sonarr, zone: None }).iter().any(|d| d.contains("UHD")), "the zone has no Sonarr of its own");
    }

    #[test]
    fn conduit_address_splits() {
        assert_eq!(split_url("https://conduit.example.com").unwrap(), ("conduit.example.com".into(), 443, true, String::new()));
        assert_eq!(split_url("http://192.168.1.5:4242/conduit/").unwrap(), ("192.168.1.5".into(), 4242, false, "/conduit".into()));
        assert!(split_url("ftp://x").is_err());
    }
}
