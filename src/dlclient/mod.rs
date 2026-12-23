//! Conduit as a download client for Sonarr, Radarr and Lidarr.
//!
//! The Arr apps talk to Conduit as if it were qBittorrent (see `qbit.rs`, served under
//! `/api/dlclient/<zone>/api/v2/...`). Conduit hands each torrent to the fetcher chosen for that
//! Arr instance, reports progress from the fetcher, and reports a download as finished only once
//! the fetcher's done-hook has staged it in a queue folder the Arr app can see. Because the Arr
//! app stores the infohash as the download id, everything after the grab is matched by hash,
//! never by name.
//!
//! Rules kept here: library files are never touched. Removing a download that's already staged
//! only stops listing it; the torrent keeps seeding until the purge logic removes it.

pub mod engine;
pub mod intake;
pub mod qbit;
pub mod setup;
pub mod torrent_meta;

use crate::auth::AppState;
use crate::config::{zone_key, AppConfig, ArrApp};
use crate::db::{ArrGrabRecord, Database, DlItem};
use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde_json::json;
use std::collections::HashMap;
use std::sync::OnceLock;

const SCOPE_PREFIX: &str = "dlclient:";

/// The token scope that lets one Arr instance use the download client, and nothing else.
pub fn token_scope(app: ArrApp, zone: Option<&str>) -> String {
    format!("{SCOPE_PREFIX}{}:{}", app.key(), zone_key(zone))
}

/// A token that only works for the download client. The rest of the API refuses it.
pub fn is_download_client_token(scopes: &[String]) -> bool {
    !scopes.is_empty() && scopes.iter().all(|s| s.starts_with(SCOPE_PREFIX))
}

/// One Arr instance: an app in the global stack or in a zone.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Instance {
    pub app: ArrApp,
    pub zone: Option<String>,
}

impl Instance {
    pub fn from_scope(scope: &str) -> Option<Self> {
        let rest = scope.strip_prefix(SCOPE_PREFIX)?;
        let (app, zone) = rest.split_once(':')?;
        let app = ArrApp::from_key(app)?;
        let zone = (zone != "global").then(|| zone.to_string());
        Some(Self { app, zone })
    }

    pub fn zone_key(&self) -> String {
        zone_key(self.zone.as_deref())
    }

    /// "Radarr" or "Radarr (4K Library)".
    pub fn label(&self, config: &AppConfig) -> String {
        match &self.zone {
            None => self.app.label().to_string(),
            Some(z) => {
                let name = config.zones.iter().find(|x| &x.id == z).map(|x| x.name.clone()).unwrap_or_else(|| z.clone());
                format!("{} ({name})", self.app.label())
            }
        }
    }

    /// The grab record kind for this app.
    pub fn item_type(&self) -> &'static str {
        match self.app {
            ArrApp::Sonarr => "series",
            ArrApp::Radarr => "movie",
            ArrApp::Lidarr => "music",
        }
    }
}

fn last_calls() -> &'static Mutex<HashMap<Instance, DateTime<Utc>>> {
    static M: OnceLock<Mutex<HashMap<Instance, DateTime<Utc>>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Records that an instance just called (shown in Settings; memory only).
pub fn touch(inst: &Instance) {
    last_calls().lock().insert(inst.clone(), Utc::now());
}

pub fn last_call(inst: &Instance) -> Option<DateTime<Utc>> {
    last_calls().lock().get(inst).copied()
}

/// Fetchers an instance's downloads go to, in order, and whether to fall back to the next one
/// when the first is offline. Never guesses: with several possible fetchers and none chosen,
/// it's an error the owner has to settle in Settings.
pub fn route(config: &AppConfig, inst: &Instance) -> Result<(Vec<String>, bool), String> {
    let dc = config.download_client(inst.app, inst.zone.as_deref());
    let chosen: Vec<String> = dc
        .map(|d| d.fetchers.iter().filter(|f| config.nodes.contains_key(*f)).cloned().collect())
        .unwrap_or_default();
    if !chosen.is_empty() {
        return Ok((chosen, dc.is_some_and(|d| d.fallback)));
    }
    let candidates = candidate_fetchers(config, inst.zone.as_deref());
    match candidates.as_slice() {
        [only] => Ok((vec![only.clone()], false)),
        [] => Err(format!("{} has no fetcher to send downloads to. Add one in Settings → Retrievers.", inst.label(config))),
        _ => Err(format!("Choose which fetcher {} downloads go to in Settings → Arr Stack → Download client.", inst.label(config))),
    }
}

/// Fetchers an instance could use: its zone's, or for the global stack those no zone claims.
pub fn candidate_fetchers(config: &AppConfig, zone: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = match zone {
        Some(z) => config.zones.iter().find(|x| x.id == z).map(|x| x.fetcher_node_names.clone()).unwrap_or_default(),
        None => {
            let claimed: Vec<&String> = config.zones.iter().flat_map(|z| z.fetcher_node_names.iter()).collect();
            config.nodes.keys().filter(|n| !claimed.contains(n)).cloned().collect()
        }
    };
    out.retain(|n| config.nodes.get(n).is_some_and(|c| c.enabled));
    out.sort();
    out
}

/// What an Arr app asked to download.
pub struct AddRequest {
    pub torrents: Vec<Vec<u8>>,
    pub urls: Vec<String>,
    pub category: String,
    pub paused: bool,
}

pub(crate) struct Release {
    hash: String,
    name: String,
    size: i64,
    torrent_b64: Option<String>,
    magnet: Option<String>,
}

fn releases(req: &AddRequest) -> Result<Vec<Release>, String> {
    use base64::Engine;
    let mut out = Vec::new();
    for t in &req.torrents {
        let meta = torrent_meta::parse_torrent(t).map_err(|e| format!("That isn't a torrent file Conduit can read ({e})"))?;
        out.push(Release {
            hash: meta.info_hash,
            name: meta.name,
            size: meta.total_size,
            torrent_b64: Some(base64::engine::general_purpose::STANDARD.encode(t)),
            magnet: None,
        });
    }
    for u in req.urls.iter().map(|u| u.trim()).filter(|u| !u.is_empty()) {
        let (hash, name) = torrent_meta::parse_magnet(u).ok_or("Only magnet links can be sent by URL. Sonarr/Radarr download .torrent links themselves.")?;
        out.push(Release { name: name.unwrap_or_else(|| hash.clone()), hash, size: 0, torrent_b64: None, magnet: Some(u.to_string()) });
    }
    if out.is_empty() {
        return Err("Nothing to add: no torrent file or magnet link was sent".into());
    }
    Ok(out)
}

/// Sends the item to the first allowed fetcher that takes it (with fallback off, only the first
/// one is allowed). Returns that fetcher, or why none would.
pub(crate) async fn place(pool: &crate::fetcher::FetcherPool, fetchers: &[String], fallback: bool, item: &DlItem) -> Result<String, String> {
    let tries = if fallback { fetchers } else { &fetchers[..1.min(fetchers.len())] };
    let mut why = Vec::new();
    for node in tries {
        if !pool.is_node_connected(node) {
            why.push(format!("{node} is offline"));
            continue;
        }
        match send_to_fetcher(pool, node, item).await {
            Ok(()) => return Ok(node.clone()),
            Err(e) => why.push(format!("{node} wouldn't take it: {e}")),
        }
    }
    Err(if why.is_empty() { "no fetcher is set for it".into() } else { why.join("; ") })
}

async fn send_to_fetcher(pool: &crate::fetcher::FetcherPool, node: &str, item: &DlItem) -> Result<(), String> {
    let client = pool.get_client(node).ok_or_else(|| format!("fetcher '{node}' isn't configured"))?;
    client
        .add_torrent(item.magnet.as_deref(), item.torrent_b64.as_deref(), None, item.paused)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// How a release was sent to Conduit.
pub(crate) struct Added {
    pub category: String,
    pub paused: bool,
    /// See `DlItem::origin`.
    pub origin: Option<&'static str>,
    pub needs_match: bool,
}

/// Takes releases from an Arr app.
pub async fn add_release(state: &AppState, inst: &Instance, req: AddRequest) -> Result<(), String> {
    let config = state.config.get().await;
    let releases = releases(&req)?;
    route(&config, inst)?;
    for rel in releases {
        let how = Added { category: req.category.clone(), paused: req.paused, origin: None, needs_match: false };
        submit(&state.db, &state.fetcher_pool, &config, inst, rel, how).await?;
    }
    Ok(())
}

/// Sends a release to the instance's fetcher (or holds it), records it, and starts a grab record
/// keyed by the infohash so later events match exactly. `false`: it's already being downloaded.
pub(crate) async fn submit(db: &Database, pool: &crate::fetcher::FetcherPool, config: &AppConfig, inst: &Instance, rel: Release, how: Added) -> Result<bool, String> {
    let label = inst.label(config);
    let (fetchers, fallback) = route(config, inst)?;
    let by = if how.origin.is_some() { format!("Conduit sent '{}' for {label}", rel.name) } else { format!("{label} sent '{}'", rel.name) };
    if let Ok(Some(mut existing)) = db.dl_get(&rel.hash) {
        if matches!(existing.status.as_str(), "held" | "added" | "staged" | "ready") {
            // The Arr app now asks for something that was waiting for a match: that's the match.
            if how.origin.is_none() && existing.needs_match {
                existing.needs_match = false;
                existing.app = inst.app.key().into();
                existing.zone_id = inst.zone.clone();
                existing.category = how.category;
                db.dl_save(&existing).map_err(|e| e.to_string())?;
            }
            return Ok(false);
        }
    }
    let now = Utc::now();
    let mut item = DlItem {
        hash: rel.hash.clone(),
        app: inst.app.key().to_string(),
        zone_id: inst.zone.clone(),
        category: how.category,
        name: rel.name.clone(),
        status: "held".into(),
        size: rel.size,
        torrent_b64: rel.torrent_b64,
        magnet: rel.magnet,
        paused: how.paused,
        origin: how.origin.map(str::to_string),
        needs_match: how.needs_match,
        added_at: now,
        updated_at: now,
        ..Default::default()
    };
    // A fetcher that can't take it right now holds the download rather than failing the Arr
    // app's grab: Conduit adds it when the fetcher is back.
    match place(pool, &fetchers, fallback, &item).await {
        Ok(node) => {
            item.status = "added".into();
            item.node = Some(node.clone());
            item.torrent_b64 = None;
            item.last_seen_at = Some(now);
            let _ = db.log_event("dlclient", "info", &format!("{by} to {node}"), None);
        }
        Err(why) => {
            item.message = Some(format!("Waiting to add it: {why}"));
            let _ = db.log_event("dlclient", "warn", &format!("{by}, but it couldn't be added yet ({why}). Conduit will keep trying."), None);
        }
    }
    db.dl_save(&item).map_err(|e| e.to_string())?;
    add_grab(db, inst, &item);
    Ok(true)
}

/// A grab record keyed by the infohash, so the Arr Grab webhook (which carries the same id)
/// merges into it and copy2queue classifies the download by hash.
pub(crate) fn add_grab(db: &Database, inst: &Instance, item: &DlItem) {
    let existing = db.find_arr_grab_by_hash_or_name(&item.hash, "").ok().flatten();
    if let Some(mut g) = existing.filter(|g| g.download_id.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(&item.hash))) {
        if let Some(node) = &item.node {
            g.download_client = Some(node.clone());
            let _ = db.save_arr_grab(&g);
        }
        return;
    }
    let now = Utc::now();
    let record = ArrGrabRecord {
        id: item.hash.clone(),
        scene_name: item.name.clone(),
        release_title: item.name.clone(),
        event_type: "Grab".into(),
        item_type: inst.item_type().into(),
        series_id: None,
        movie_id: None,
        season_number: None,
        episode_numbers: None,
        episode_ids: None,
        indexer: None,
        download_client: item.node.clone(),
        download_id: Some(item.hash.clone()),
        status: "fetched".into(),
        re_searched: false,
        re_search_count: 0,
        title: Some(item.name.clone()),
        year: None,
        overview: None,
        poster_url: None,
        genres: None,
        quality: None,
        size_bytes: (item.size > 0).then_some(item.size),
        imdb_id: None,
        tmdb_id: None,
        tvdb_id: None,
        runtime_mins: None,
        rating: None,
        mattermost_post_id: None,
        payload_json: "{}".into(),
        created_at: now,
        updated_at: now,
        artist_id: None,
        album_id: None,
        zone_id: inst.zone.clone(),
    };
    let _ = db.save_arr_grab(&record);
}

fn join_path(dir: &str, name: &str) -> String {
    format!("{}/{}", dir.trim_end_matches('/'), name.trim_start_matches('/'))
}

/// The fetcher's done-hook staged a download (`/api/sync/notify-download`). If it's one of ours,
/// remember where, in the Arr app's terms; the engine then checks the Arr app can see it.
pub fn on_staged(db: &Database, config: &AppConfig, hash: Option<&str>, name: &str, node: &str, target_dir: &str, copy_ok: bool) {
    let item = hash
        .filter(|h| !h.trim().is_empty() && *h != "none")
        .and_then(|h| db.dl_get(h).ok().flatten())
        .or_else(|| {
            db.dl_list_by_status(&["added"]).ok()?.into_iter().find(|i| i.name == name && i.node.as_deref().is_none_or(|n| n == node))
        });
    let Some(mut item) = item else {
        if let Some(h) = hash.filter(|h| h.len() == 40 && copy_ok) {
            intake::remember_staging(h, name, node, target_dir);
        }
        return;
    };
    if !matches!(item.status.as_str(), "added" | "staged") {
        return;
    }
    let now = Utc::now();
    if !copy_ok {
        item.message = Some(format!("{node}'s done-hook couldn't copy it to {target_dir}"));
        let _ = db.dl_save(&item);
        return;
    }
    let fetcher_path = join_path(target_dir, name);
    let content = config
        .download_client(ArrApp::from_key(&item.app).unwrap_or(ArrApp::Radarr), item.zone_id.as_deref())
        .map(|d| d.map_path(&fetcher_path))
        .unwrap_or_else(|| fetcher_path.clone());
    item.status = "staged".into();
    item.fetcher_path = Some(fetcher_path);
    item.content_path = Some(content);
    item.completed_at.get_or_insert(now);
    item.staged_at = Some(now);
    item.message = None;
    let _ = db.dl_save(&item);
    engine::wake();
}

/// The Arr app imported a download (its Download webhook carries the infohash).
pub fn on_imported(db: &Database, download_id: &str) {
    if let Ok(Some(mut item)) = db.dl_get(download_id) {
        if item.status != "imported" {
            item.status = "imported".into();
            item.imported_at = Some(Utc::now());
            item.message = None;
            item.needs_match = false;
            let _ = db.dl_save(&item);
            db.notice_info("Imported", item.release_title.as_deref().unwrap_or(&item.name), Some(&item.hash));
        }
    }
}

/// The Arr app said a download needs manual interaction. If it's ours, import it as the item
/// it was grabbed for.
pub fn on_manual_interaction(state: &AppState, download_id: &str) {
    let Ok(Some(item)) = state.db.dl_get(download_id) else { return };
    let (config_mgr, db) = (state.config.clone(), state.db.clone());
    tokio::spawn(async move {
        let config = config_mgr.get().await;
        let label = Instance { app: ArrApp::from_key(&item.app).unwrap_or(ArrApp::Radarr), zone: item.zone_id.clone() }.label(&config);
        match manual_import(&config, &db, &item.hash).await {
            Ok(msg) => {
                let _ = db.log_event("dlclient", "info", &format!("{label}: {msg}"), None);
            }
            Err(why) => {
                let _ = db.log_event("dlclient", "warn", &format!("{label} needs a hand importing '{}': {why}", item.name), None);
                if let Ok(Some(mut it)) = db.dl_get(&item.hash) {
                    if matches!(it.status.as_str(), "staged" | "ready") {
                        it.message = Some(format!("{label} won't import it: {why}"));
                        let _ = db.dl_save(&it);
                    }
                }
            }
        }
    });
}

/// Every Arr webhook passes through here: an import or a "needs manual interaction" for one
/// of Conduit's downloads (matched by the infohash the Arr app uses as its download id).
pub fn on_arr_event(state: &AppState, event_type: &str, payload: &serde_json::Value) {
    let Some(id) = payload.get("downloadId").and_then(|v| v.as_str()).filter(|d| d.len() == 40) else { return };
    if event_type.eq_ignore_ascii_case("Grab") {
        let title = payload.pointer("/release/releaseTitle").and_then(|v| v.as_str()).filter(|t| !t.trim().is_empty());
        if let (Some(title), Ok(Some(mut item))) = (title, state.db.dl_get(id)) {
            if item.release_title.as_deref() != Some(title) {
                item.release_title = Some(title.to_string());
                let _ = state.db.dl_save(&item);
            }
        }
    } else if event_type.eq_ignore_ascii_case("Download") || event_type.eq_ignore_ascii_case("AlbumDownload") {
        on_imported(&state.db, id);
    } else if event_type.eq_ignore_ascii_case("ManualInteractionRequired") {
        on_manual_interaction(state, id);
    }
}

/// The Arr instance for an item, and its API base.
pub(crate) fn arr_for(config: &AppConfig, app: ArrApp, zone: Option<&str>) -> Option<(String, String)> {
    let node = config.arr_for_zone(app, zone)?;
    Some((crate::engines::arr_sync::api_base(app, node), node.api_key.clone()))
}

pub(crate) async fn arr_get(client: &reqwest::Client, base: &str, key: &str, path: &str) -> Result<serde_json::Value, String> {
    let res = client.get(format!("{base}{path}")).header("X-Api-Key", key).send().await.map_err(|e| crate::net::error_text(&e))?;
    let status = res.status();
    if !status.is_success() {
        return Err(format!("HTTP {status} from {path}"));
    }
    res.json().await.map_err(|e| e.to_string())
}

/// Whether the Arr app's history shows it imported this download. Arr apps remove a finished
/// download from the client right after importing it, which can be the first Conduit hears of the
/// import when the instance doesn't send its webhooks here.
pub async fn imported_per_history(config: &AppConfig, app: ArrApp, zone: Option<&str>, hash: &str) -> bool {
    history_of(config, app, zone, hash).await.is_some_and(|records| {
        records.iter().any(|r| {
            let event = r.get("eventType").and_then(|e| e.as_str()).unwrap_or("").to_ascii_lowercase();
            event.contains("imported") && !event.contains("failed")
        })
    })
}

/// What the Arr app's history says about one download. `None`: it didn't answer.
pub async fn history_of(config: &AppConfig, app: ArrApp, zone: Option<&str>, download_id: &str) -> Option<Vec<serde_json::Value>> {
    let (base, key) = arr_for(config, app, zone)?;
    // Arr apps keep an infohash in capitals, and compare it as it is.
    let id = if download_id.bytes().all(|b| b.is_ascii_hexdigit()) { download_id.to_ascii_uppercase() } else { download_id.to_string() };
    let path = format!("/history?page=1&pageSize=500&downloadId={}", urlencoding::encode(&id));
    let v = arr_get(crate::api::shared_http_client(), &base, &key, &path).await.ok()?;
    let records = v.get("records")?.as_array()?;
    Some(records.iter().filter(|r| r.get("downloadId").and_then(|d| d.as_str()).is_some_and(|d| d.eq_ignore_ascii_case(download_id))).cloned().collect())
}

/// What's used of an Arr history record. A week of Lidarr's can be 90 MB, nearly all of it things
/// like retagged files, so only the wanted events are asked for and the rest of each is dropped.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistoryRecord {
    pub event_type: String,
    pub download_id: Option<String>,
    pub movie_id: Option<i64>,
    pub episode_id: Option<i64>,
    pub track_id: Option<i64>,
    pub data: HistoryData,
    pub movie: Option<HistoryOwner>,
    pub series: Option<HistoryOwner>,
    pub artist: Option<HistoryOwner>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
pub struct HistoryData {
    pub indexer: Option<String>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
pub struct HistoryOwner {
    #[serde(alias = "artistName")]
    pub title: String,
}

/// An Arr app's grabs, imports and failed downloads since then. `None`: it didn't answer.
pub async fn history_since(config: &AppConfig, inst: &Instance, from: DateTime<Utc>) -> Option<Vec<HistoryRecord>> {
    let (base, key) = arr_for(config, inst.app, inst.zone.as_deref())?;
    let include = match inst.app {
        ArrApp::Radarr => "includeMovie",
        ArrApp::Sonarr => "includeSeries",
        ArrApp::Lidarr => "includeArtist",
    };
    let get = |event: u8, include: String| {
        let url = format!("{base}/history/since?date={}&eventType={event}{include}", from.format("%Y-%m-%dT%H:%M:%SZ"));
        let request = crate::api::shared_http_client().get(url).header("X-Api-Key", &key);
        async move {
            let res = request.send().await.ok()?.error_for_status().ok()?;
            serde_json::from_slice::<Vec<HistoryRecord>>(&res.bytes().await.ok()?).ok()
        }
    };
    // The same numbers in all three apps: 1 grabbed, 3 imported, 4 failed.
    let (grabbed, imported, failed) = tokio::join!(get(1, String::new()), get(3, format!("&{include}=true")), get(4, String::new()));
    let mut all = grabbed?;
    all.extend(imported?);
    all.extend(failed?);
    Some(all)
}

/// One movie or series, as the Arr app has it now.
pub(crate) async fn library_entry(config: &AppConfig, inst: &Instance, id: i64) -> Option<intake::LibraryItem> {
    let (base, key) = arr_for(config, inst.app, inst.zone.as_deref())?;
    let kind = if inst.app == ArrApp::Sonarr { "series" } else { "movie" };
    let v = arr_get(crate::api::shared_http_client(), &base, &key, &format!("/{kind}/{id}")).await.ok()?;
    serde_json::from_value(v).ok()
}

pub(crate) async fn quality_profiles(config: &AppConfig, inst: &Instance) -> Option<Vec<intake::QualityProfile>> {
    let (base, key) = arr_for(config, inst.app, inst.zone.as_deref())?;
    let v = arr_get(crate::api::shared_http_client(), &base, &key, "/qualityprofile").await.ok()?;
    Some(v.as_array()?.iter().filter_map(|p| Some(intake::QualityProfile { id: p["id"].as_i64()?, name: p["name"].as_str()?.to_string() })).collect())
}

fn rejections(file: &serde_json::Value) -> Vec<String> {
    file.get("rejections")
        .and_then(|r| r.as_array())
        .map(|a| a.iter().filter_map(|x| x.get("reason").and_then(|r| r.as_str()).map(str::to_string)).collect())
        .unwrap_or_default()
}

/// Whether a path is, or is inside, a hidden file or folder. Sync tools keep their state in one
/// inside the folders they sync, and Macs write `._name` files; none of it is ever a download.
pub fn is_hidden(path: &str) -> bool {
    path.split(['/', '\\']).any(|part| part.starts_with('.') && part != "." && part != "..")
}

/// Whether an Arr queue entry is a hidden folder its Blackhole client took for a download. The title
/// doesn't show it (`.sync` is listed as "sync"), only the path does.
pub fn is_hidden_entry(record: &serde_json::Value) -> bool {
    record["outputPath"].as_str().is_some_and(is_hidden)
}

/// Is this listed file one of the video files (not a sample, .nfo, subtitle or hidden file)?
fn is_video(f: &serde_json::Value) -> bool {
    let path = f.get("path").and_then(|p| p.as_str()).unwrap_or("").to_ascii_lowercase();
    let video = [".mkv", ".mp4", ".avi", ".m4v", ".ts", ".wmv", ".mov", ".mpg", ".mpeg", ".webm"].iter().any(|e| path.ends_with(e));
    video && !is_hidden(&path) && !path.contains("/sample") && !path.contains(".sample.") && !path.contains("-sample.")
}

/// Imports a download the Arr app couldn't match by itself, as the item Conduit recorded for its
/// infohash: what a person does in the Arr app's Manual Import screen. It lists the download's
/// files, fills in the movie (or the series and episodes) from the grab, has the Arr app check them
/// again with that, and imports only the files that then pass every check. Nothing is forced
/// past a real rejection such as "not an upgrade" or "sample".
pub async fn manual_import(config: &AppConfig, db: &Database, hash: &str) -> Result<String, String> {
    let item = db.dl_get(hash).map_err(|e| e.to_string())?.ok_or("Conduit didn't download this one")?;
    let app = ArrApp::from_key(&item.app).ok_or("unknown app")?;
    if app == ArrApp::Lidarr {
        return Err("Lidarr imports have to be finished in Lidarr's Activity → Queue".into());
    }
    let grab = db
        .find_arr_grab_by_hash_or_name(hash, "")
        .ok()
        .flatten()
        .filter(|g| g.download_id.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(hash)))
        .ok_or("there's no grab recorded for this download, so Conduit doesn't know what it's for")?;
    let (base, key) = arr_for(config, app, item.zone_id.as_deref()).ok_or("its Arr instance isn't configured")?;
    let what = grab.title.clone().unwrap_or_else(|| item.name.clone());
    let target = ImportTarget {
        movie_id: grab.movie_id,
        series_id: grab.series_id,
        season: grab.season_number,
        episode_ids: grab.episode_ids.as_deref().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default(),
        episode_numbers: grab.episode_numbers.as_deref().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default(),
    };
    import_files(&base, &key, app, &Source::Download(hash.to_ascii_uppercase()), &target, &item.name, &what).await
}

/// Which files to import: a download the Arr app tracks, or a file or folder as it sees it.
pub(crate) enum Source {
    Download(String),
    Path(String),
}

/// What to import them as.
#[derive(Default)]
pub(crate) struct ImportTarget {
    pub movie_id: Option<i64>,
    pub series_id: Option<i64>,
    pub season: Option<i64>,
    pub episode_ids: Vec<i64>,
    pub episode_numbers: Vec<i64>,
}

/// Imports something left in a queue folder as the item someone picked.
pub async fn import_path(config: &AppConfig, inst: &Instance, path: &str, m: &intake::Match) -> Result<String, String> {
    let (base, key) = arr_for(config, inst.app, inst.zone.as_deref()).ok_or("its Arr instance isn't configured")?;
    let target = ImportTarget { movie_id: m.movie_id, series_id: m.series_id, season: m.season, episode_ids: m.episode_ids.clone(), episode_numbers: m.episode_numbers.clone() };
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path);
    import_files(&base, &key, inst.app, &Source::Path(path.to_string()), &target, name, &m.title).await
}

/// What the Arr app has against a file apart from not knowing what it is.
fn other_rejections(f: &serde_json::Value) -> Vec<serde_json::Value> {
    let not_known = |r: &serde_json::Value| {
        let t = r["reason"].as_str().unwrap_or_default().to_lowercase();
        t.starts_with("unknown movie") || t.starts_with("unknown series") || t.starts_with("unable to parse") || t.starts_with("invalid season or episode")
    };
    f["rejections"].as_array().into_iter().flatten().filter(|r| !not_known(r)).cloned().collect()
}

/// Whether the movie or any of the episodes in a manual import entry already has a file.
async fn library_has_file(client: &reqwest::Client, base: &str, key: &str, entry: &serde_json::Value) -> Result<bool, String> {
    let mut paths: Vec<String> = entry["movieId"].as_i64().map(|id| format!("/movie/{id}")).into_iter().collect();
    paths.extend(entry["episodeIds"].as_array().into_iter().flatten().filter_map(|i| i.as_i64()).map(|id| format!("/episode/{id}")));
    for p in &paths {
        // Anything but a clear "no" counts as a yes.
        if arr_get(client, base, key, p).await?["hasFile"].as_bool() != Some(false) {
            return Ok(true);
        }
    }
    Ok(paths.is_empty())
}

async fn import_files(base: &str, key: &str, app: ArrApp, source: &Source, target: &ImportTarget, from: &str, what: &str) -> Result<String, String> {
    let label = app.label();
    let client = crate::api::shared_http_client();

    // Asked by download id alone: with a movie or series id as well, the Arr apps list nothing.
    let list = match source {
        Source::Download(hash) => format!("/manualimport?downloadId={hash}&filterExistingFiles=false"),
        Source::Path(path) => format!("/manualimport?folder={}&filterExistingFiles=false", urlencoding::encode(path)),
    };
    let files = arr_get(client, base, key, &list).await?;
    let files: Vec<serde_json::Value> = files.as_array().cloned().unwrap_or_default().into_iter().filter(is_video).collect();
    if files.is_empty() {
        return Err(format!("{label} can't see any video files for it"));
    }

    let common = |f: &serde_json::Value| {
        let mut e = json!({
            "path": f.get("path").cloned().unwrap_or_default(),
            // An unparsable file comes back without these. "Unknown" has the Arr app work them out
            // from the path again; null makes Sonarr fail.
            "quality": f.get("quality").filter(|q| !q.is_null()).cloned()
                .unwrap_or(json!({"quality": {"id": 0, "name": "Unknown"}, "revision": {"version": 1, "real": 0, "isRepack": false}})),
            "languages": f.get("languages").filter(|l| l.as_array().is_some_and(|a| !a.is_empty())).cloned()
                .unwrap_or(json!([{"id": 0, "name": "Unknown"}])),
            "releaseGroup": f.get("releaseGroup").cloned().unwrap_or(json!("")),
            "indexerFlags": f.get("indexerFlags").cloned().unwrap_or(json!(0)),
        });
        if let Source::Download(hash) = source {
            e["downloadId"] = json!(hash);
        }
        e
    };
    let mut problems = Vec::new();
    let mut entries = Vec::new();
    match app {
        ArrApp::Radarr => {
            let movie_id = target.movie_id.ok_or("the grab has no Radarr movie id yet (its Grab webhook hasn't arrived)")?;
            // A movie is one file; with several, the biggest is the movie and the rest are extras.
            let main = files.iter().max_by_key(|f| f.get("size").and_then(|s| s.as_i64()).unwrap_or(0)).cloned();
            if let Some(f) = main {
                let mut e = common(&f);
                e["movieId"] = json!(movie_id);
                entries.push(e);
            }
        }
        ArrApp::Sonarr => {
            let series_id = target.series_id.ok_or("the grab has no Sonarr series id yet (its Grab webhook hasn't arrived)")?;
            let mut grab_episodes = target.episode_ids.clone();
            if grab_episodes.is_empty() {
                if let Some(season) = target.season {
                    let numbers = &target.episode_numbers;
                    if !numbers.is_empty() {
                        let eps = arr_get(client, base, key, &format!("/episode?seriesId={series_id}&seasonNumber={season}")).await.unwrap_or_default();
                        grab_episodes = eps
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|e| e.get("episodeNumber").and_then(|n| n.as_i64()).is_some_and(|n| numbers.contains(&n)))
                            .filter_map(|e| e.get("id").and_then(|i| i.as_i64()))
                            .collect();
                    }
                }
            }
            let single = files.len() == 1;
            for f in &files {
                let name = f.get("relativePath").or_else(|| f.get("name")).and_then(|v| v.as_str()).unwrap_or("a file");
                // The file's own episodes when Sonarr could read them (and they're this series),
                // else the grab's when the download is a single file.
                let same_series = f.get("series").and_then(|s| s.get("id")).and_then(|i| i.as_i64()).is_none_or(|i| i == series_id);
                let parsed: Vec<i64> = f
                    .get("episodes")
                    .and_then(|e| e.as_array())
                    .map(|a| a.iter().filter_map(|e| e.get("id").and_then(|i| i.as_i64())).collect())
                    .unwrap_or_default();
                let episodes = if !parsed.is_empty() && same_series {
                    parsed
                } else if single && !grab_episodes.is_empty() {
                    grab_episodes.clone()
                } else {
                    problems.push(format!("{name}: couldn't work out which episode it is"));
                    continue;
                };
                let season = f.get("seasonNumber").and_then(|s| s.as_i64()).or(target.season);
                let mut e = common(f);
                e["seriesId"] = json!(series_id);
                e["seasonNumber"] = json!(season);
                e["episodeIds"] = json!(episodes);
                e["releaseType"] = f.get("releaseType").cloned().unwrap_or(json!("unknown"));
                entries.push(e);
            }
        }
        ArrApp::Lidarr => return Err("Lidarr imports have to be finished in Lidarr".into()),
    }
    if entries.is_empty() {
        return Err(if problems.is_empty() { "nothing to import".into() } else { problems.join("; ") });
    }

    // Let the Arr app check each file again now that it knows what it is.
    let res = client.post(format!("{base}/manualimport")).header("X-Api-Key", key).json(&entries).send().await.map_err(|e| crate::net::error_text(&e))?;
    let checked: Vec<serde_json::Value> = if res.status().is_success() {
        res.json().await.map_err(|e| e.to_string())?
    } else if res.status() == reqwest::StatusCode::INTERNAL_SERVER_ERROR && matches!(source, Source::Path(_)) {
        // Radarr and Sonarr fail here when the file's name tells them nothing, which is why someone
        // picked it by hand. Without the check, only go ahead where no library file could be replaced.
        for e in &entries {
            if library_has_file(client, base, key, e).await? {
                return Err(format!("{label} can't read that name, and its library already has a file for {what}, so Conduit won't risk replacing it. Rename it to something like 'Title.Year.1080p' (or 'Title.S01E02.1080p') and try again."));
            }
        }
        entries.iter().map(|e| files.iter().find(|f| f["path"] == e["path"]).map(|f| json!({ "rejections": other_rejections(f) })).unwrap_or_default()).collect()
    } else {
        return Err(format!("{label} couldn't check the files (HTTP {})", res.status()));
    };
    let mut to_import = Vec::new();
    for (entry, c) in entries.into_iter().zip(checked.iter()) {
        let name = entry["path"].as_str().unwrap_or("a file").rsplit('/').next().unwrap_or("a file").to_string();
        let why = rejections(c);
        if !why.is_empty() {
            problems.push(format!("{name}: {}", why.join(", ")));
            continue;
        }
        let mut e = entry;
        // Use what the Arr app worked out on the second look (quality, languages, …) when it said.
        for k in ["quality", "languages", "releaseGroup", "indexerFlags", "releaseType", "seasonNumber"] {
            if let Some(v) = c.get(k).filter(|v| !v.is_null()) {
                e[k] = v.clone();
            }
        }
        to_import.push(e);
    }
    if to_import.is_empty() {
        return Err(problems.join("; "));
    }
    let n = to_import.len();
    let body = json!({ "name": "ManualImport", "importMode": "auto", "files": to_import });
    let res = client.post(format!("{base}/command")).header("X-Api-Key", key).json(&body).send().await.map_err(|e| crate::net::error_text(&e))?;
    if !res.status().is_success() {
        return Err(format!("{label} refused the import (HTTP {})", res.status()));
    }
    let mut msg = format!("{label} is importing {n} file{} of '{from}' as {what}", if n == 1 { "" } else { "s" });
    if !problems.is_empty() {
        msg.push_str(&format!(" (skipped: {})", problems.join("; ")));
    }
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DownloadClientConfig, ZoneConfig};

    fn config_with_nodes(nodes: &[&str]) -> AppConfig {
        let mut c = AppConfig::default();
        for n in nodes {
            let node = fetcher_core::config::FetcherNodeConfig {
                client_type: fetcher_core::config::RetrieverClientType::Transmission,
                name: n.to_string(),
                host: "127.0.0.1".into(),
                port: 1,
                rpc_path: "/".into(),
                username: None,
                password: None,
                use_ssl: false,
                verify_tls: true,
                enabled: true,
                fetcher_only: false,
                tv_pre: None,
                movie_pre: None,
                music_pre: None,
                auto_purge_min_space_gb: None,
                auto_purge_ratio: None,
                auto_purge_age_days: None,
                auto_purge_enabled: false,
                media_dir_overrides: HashMap::new(),
            };
            c.nodes.insert(n.to_string(), node);
        }
        c
    }

    #[test]
    fn hidden_things_are_never_downloads() {
        assert!(is_hidden("/queue/movieQueue/.sync"));
        assert!(is_hidden("/queue/movieQueue/.sync/part.mkv"));
        assert!(is_hidden("/queue/A.Movie.2020/._A.Movie.2020.mkv"));
        assert!(!is_hidden("/queue/movieQueue/A.Movie.2020.1080p/a.mkv"));
        assert!(is_hidden_entry(&json!({"title": "sync", "outputPath": "/queue/musicQueue/.sync"})));
        assert!(!is_hidden_entry(&json!({"title": "sync", "outputPath": "/queue/musicQueue/sync"})));
        assert!(!is_hidden_entry(&json!({"title": "no path yet"})));
        assert!(!is_video(&json!({"path": "/queue/A.Movie.2020/._A.Movie.2020.mkv"})));
        assert!(is_video(&json!({"path": "/queue/A.Movie.2020/A.Movie.2020.mkv"})));
    }

    #[test]
    fn only_not_knowing_the_title_is_overlooked() {
        let f = json!({"rejections": [{"reason": "Unknown Movie"}, {"reason": "Sample"}, {"reason": "Unable to parse file"}]});
        let left = other_rejections(&f);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0]["reason"], "Sample");
        assert!(other_rejections(&json!({})).is_empty());
    }

    #[test]
    fn scopes_round_trip() {
        let s = token_scope(ArrApp::Radarr, Some("4K"));
        assert_eq!(s, "dlclient:radarr:4K");
        assert_eq!(Instance::from_scope(&s), Some(Instance { app: ArrApp::Radarr, zone: Some("4K".into()) }));
        assert_eq!(Instance::from_scope("dlclient:sonarr:global"), Some(Instance { app: ArrApp::Sonarr, zone: None }));
        assert!(is_download_client_token(&[s]));
        assert!(!is_download_client_token(&["torrents:read".into(), "dlclient:radarr:global".into()]));
        assert!(!is_download_client_token(&[]));
    }

    #[test]
    fn routing_never_guesses() {
        let mut c = config_with_nodes(&["Kennel", "synapse", "Kennel 4K"]);
        c.zones.push(ZoneConfig { id: "4K".into(), name: "4K Library".into(), fetcher_node_names: vec!["Kennel 4K".into()], ..Default::default() });
        let uhd = Instance { app: ArrApp::Radarr, zone: Some("4K".into()) };
        let global = Instance { app: ArrApp::Radarr, zone: None };
        // The zone has one fetcher: it's used without asking.
        assert_eq!(route(&c, &uhd).unwrap(), (vec!["Kennel 4K".to_string()], false));
        // The global stack could use two: the owner must choose.
        assert!(route(&c, &global).unwrap_err().contains("Choose which fetcher"));
        c.download_clients.push(DownloadClientConfig { app: "radarr".into(), fetchers: vec!["Kennel".into(), "gone".into()], ..Default::default() });
        assert_eq!(route(&c, &global).unwrap(), (vec!["Kennel".to_string()], false));
    }

    #[test]
    fn staged_paths_map_to_what_the_arr_app_sees() {
        let dc = DownloadClientConfig { path_from: "/media/queue/".into(), path_to: "/queue".into(), ..Default::default() };
        assert_eq!(dc.map_path("/media/queue/movieQueue/Some.Movie"), "/queue/movieQueue/Some.Movie");
        assert_eq!(dc.map_path("/media/queuey/x"), "/media/queuey/x");
        assert_eq!(DownloadClientConfig::default().map_path("/media/queue/x"), "/media/queue/x");
        assert_eq!(join_path("/media/queue/movieQueue/", "A.mkv"), "/media/queue/movieQueue/A.mkv");
    }
}
