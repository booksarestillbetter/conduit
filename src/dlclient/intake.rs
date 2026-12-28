//! Downloads that no Arr app sent: files dropped in a watch folder, and torrents someone added
//! straight on a fetcher. Conduit asks the Arr app whether it knows the release and has it in its
//! library. If so, the download joins that app's queue through the download client, and is
//! tracked by hash from then on. If not, it still downloads, and waits for someone to say what it is.

use super::{add_grab, arr_for, arr_get, releases, route, submit, AddRequest, Added, Instance, Release};
use crate::api::sync_routes::{BUILTIN_MOVIE_RE, BUILTIN_MUSIC_RE, BUILTIN_TV_RE};
use crate::config::{AppConfig, ArrApp, WatchFolder};
use crate::db::{Database, DlItem, NewNotice};
use crate::fetcher::models::UnifiedTorrent;
use crate::fetcher::FetcherPool;
use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock, OnceLock};
use tracing::warn;
use utoipa::ToSchema;

/// A torrent on a fetcher is left alone this long, so one an Arr app is just sending isn't
/// mistaken for one somebody added.
const ADOPT_AFTER_SECS: i64 = 45;
/// A file is read once it has been still this long (it may still be copying).
const SETTLE_SECS: u64 = 3;
const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// A folder problem is reported once it has lasted this long.
const PROBLEM_AFTER_MINS: i64 = 3;

/// What a release is, in an Arr app's own ids.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Match {
    pub title: String,
    pub year: Option<i64>,
    pub movie_id: Option<i64>,
    pub series_id: Option<i64>,
    pub season: Option<i64>,
    pub episode_ids: Vec<i64>,
    pub episode_numbers: Vec<i64>,
    pub artist_id: Option<i64>,
    pub album_id: Option<i64>,
    pub tmdb_id: Option<i64>,
    pub tvdb_id: Option<i64>,
    pub poster_url: Option<String>,
}

/// The app a release name looks like it's for, if it looks like media at all.
pub fn guess_app(name: &str) -> Option<ArrApp> {
    // Movies before music: a remux with FLAC audio is still a movie.
    if BUILTIN_TV_RE.is_match(name) {
        Some(ArrApp::Sonarr)
    } else if BUILTIN_MOVIE_RE.is_match(name) {
        Some(ArrApp::Radarr)
    } else if BUILTIN_MUSIC_RE.is_match(name) {
        Some(ArrApp::Lidarr)
    } else {
        None
    }
}

/// The app's own instance in that zone (never the global one standing in for it), when Conduit is
/// its download client.
fn own_instance(config: &AppConfig, app: ArrApp, zone: Option<&str>) -> Result<Instance, String> {
    let inst = Instance { app, zone: zone.map(str::to_string) };
    let label = inst.label(config);
    if !config.arr_instances(app).iter().any(|i| i.zone_id().as_deref() == zone) {
        return Err(format!("{label} isn't set up in Settings → Arr Stack"));
    }
    if config.download_client(app, zone).is_none_or(|d| d.arr_client_id.is_none()) {
        return Err(format!("{label} doesn't use Conduit as its download client yet. Set it up in Settings → Arr Stack → Download client."));
    }
    Ok(inst)
}

fn without_extension(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    match [".mkv", ".mp4", ".avi", ".m4v", ".ts", ".wmv", ".torrent", ".magnet"].iter().find(|e| lower.ends_with(*e)) {
        Some(e) => &name[..name.len() - e.len()],
        None => name,
    }
}

fn poster(v: &serde_json::Value) -> Option<String> {
    let images = v.get("images")?.as_array()?;
    let p = images.iter().find(|i| i["coverType"].as_str() == Some("poster"))?;
    p["remoteUrl"].as_str().filter(|u| u.starts_with("http")).map(str::to_string)
}

fn parse_match(app: ArrApp, v: &serde_json::Value) -> Option<Match> {
    let id = |v: &serde_json::Value| v["id"].as_i64().filter(|i| *i > 0);
    let title = |v: &serde_json::Value| v["title"].as_str().unwrap_or_default().to_string();
    match app {
        ArrApp::Radarr => {
            let m = v.get("movie")?;
            Some(Match { movie_id: Some(id(m)?), title: title(m), year: m["year"].as_i64(), tmdb_id: m["tmdbId"].as_i64(), poster_url: poster(m), ..Default::default() })
        }
        ArrApp::Sonarr => {
            let s = v.get("series")?;
            let eps: Vec<&serde_json::Value> = v["episodes"].as_array()?.iter().filter(|e| id(e).is_some()).collect();
            let first = eps.first()?;
            Some(Match {
                series_id: Some(id(s)?),
                title: title(s),
                year: s["year"].as_i64(),
                tvdb_id: s["tvdbId"].as_i64(),
                poster_url: poster(s),
                season: first["seasonNumber"].as_i64(),
                episode_ids: eps.iter().filter_map(|e| id(e)).collect(),
                episode_numbers: eps.iter().filter_map(|e| e["episodeNumber"].as_i64()).collect(),
                ..Default::default()
            })
        }
        ArrApp::Lidarr => {
            let a = v.get("artist")?;
            let album = v["albums"].as_array()?.first()?;
            Some(Match { artist_id: Some(id(a)?), album_id: Some(id(album)?), title: title(album), ..Default::default() })
        }
    }
}

/// Asks the Arr app what a release name is. `None`: it can't tell, or it isn't in its library.
async fn look_up(config: &AppConfig, inst: &Instance, name: &str) -> Result<Option<Match>, String> {
    let (base, key) = arr_for(config, inst.app, inst.zone.as_deref()).ok_or("its Arr instance isn't configured")?;
    let path = format!("/parse?title={}", urlencoding::encode(without_extension(name)));
    let v = arr_get(crate::api::shared_http_client(), &base, &key, &path).await.map_err(|e| format!("{} didn't answer: {e}", inst.label(config)))?;
    Ok(parse_match(inst.app, &v))
}

/// Files the match on the download's grab record, as the Arr app's Grab webhook would.
pub fn record_match(db: &Database, inst: &Instance, item: &DlItem, m: &Match) {
    let Some(mut g) = db.find_arr_grab_by_hash_or_name(&item.hash, "").ok().flatten() else { return };
    let list = |v: &[i64]| (!v.is_empty()).then(|| serde_json::to_string(v).unwrap_or_default());
    g.item_type = inst.item_type().into();
    g.zone_id = inst.zone.clone();
    g.movie_id = m.movie_id;
    g.series_id = m.series_id;
    g.season_number = m.season;
    g.episode_ids = list(&m.episode_ids);
    g.episode_numbers = list(&m.episode_numbers);
    g.artist_id = m.artist_id;
    g.album_id = m.album_id;
    if !m.title.is_empty() {
        g.title = Some(m.title.clone());
    }
    g.year = m.year.or(g.year);
    g.tmdb_id = m.tmdb_id.or(g.tmdb_id);
    g.tvdb_id = m.tvdb_id.or(g.tvdb_id);
    g.poster_url = m.poster_url.clone().or(g.poster_url);
    g.updated_at = Utc::now();
    let _ = db.save_arr_grab(&g);
    follow(db, inst, item, m);
}

/// Follows it to the library like something the Arr app grabbed itself.
fn follow(db: &Database, inst: &Instance, item: &DlItem, m: &Match) {
    let episodes: Vec<_> = m.episode_ids.iter().zip(&m.episode_numbers).map(|(id, n)| serde_json::json!({"id": id, "seasonNumber": m.season, "episodeNumber": n})).collect();
    let mut p = serde_json::json!({"downloadId": item.hash, "release": {"releaseTitle": item.name}});
    match inst.app {
        ArrApp::Radarr => p["movie"] = serde_json::json!({"id": m.movie_id, "title": m.title, "year": m.year, "tmdbId": m.tmdb_id}),
        ArrApp::Sonarr => {
            p["series"] = serde_json::json!({"id": m.series_id, "title": m.title, "tvdbId": m.tvdb_id});
            p["episodes"] = episodes.into();
        }
        ArrApp::Lidarr => {
            p["artist"] = serde_json::json!({"id": m.artist_id, "name": ""});
            p["albums"] = serde_json::json!([{"id": m.album_id, "title": m.title}]);
        }
    }
    crate::engines::grab_watch::on_arr_event(db, inst.app, inst.zone.as_deref(), "Grab", &p);
}

// ── Torrents added straight on a fetcher ────────────────────────────────────────────────

struct Staging {
    at: DateTime<Utc>,
    name: String,
    node: String,
    dir: String,
}

fn stagings() -> &'static Mutex<HashMap<String, Staging>> {
    static M: OnceLock<Mutex<HashMap<String, Staging>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

/// Remembers a staged download Conduit doesn't know (yet): a small torrent can finish before
/// it's picked up.
pub fn remember_staging(hash: &str, name: &str, node: &str, dir: &str) {
    let mut m = stagings().lock();
    m.retain(|_, s| Utc::now() - s.at < Duration::hours(1));
    m.insert(hash.to_ascii_lowercase(), Staging { at: Utc::now(), name: name.into(), node: node.into(), dir: dir.into() });
}

/// Torrents already looked at and left alone.
fn ignored() -> &'static Mutex<HashSet<String>> {
    static M: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

/// The instances whose downloads go to this fetcher.
fn instances_on(config: &AppConfig, app: ArrApp, node: &str) -> Vec<Instance> {
    config
        .arr_instances(app)
        .iter()
        .filter_map(|i| own_instance(config, app, i.zone_id().as_deref()).ok())
        .filter(|i| route(config, i).is_ok_and(|(f, _)| f.iter().any(|n| n == node)))
        .collect()
}

fn someone_elses(db: &Database, t: &UnifiedTorrent) -> bool {
    // Sent by an Arr app some other way (Blackhole), whose grab record goes by name. The record the
    // poller makes for any new torrent it can name ("Direct Intake") says nothing about that.
    db.find_arr_grab_by_hash_or_name(&t.hash_string, &t.name).ok().flatten().is_some_and(|g| {
        g.indexer.as_deref() != Some("Direct Intake") && matches!(g.status.as_str(), "fetched" | "staged" | "imported" | "replaced") && (g.created_at.timestamp() - t.added_date).abs() < 2 * 86_400
    })
}

pub async fn adopt_pass(config: &AppConfig, pool: &FetcherPool, db: &Database) {
    if !config.intake.adopt {
        return;
    }
    let now = Utc::now().timestamp();
    let mut fresh = Vec::new();
    {
        let skip = ignored().lock();
        pool.for_each_torrent(|t| {
            if t.added_date >= config.intake.adopt_since && now - t.added_date >= ADOPT_AFTER_SECS && !skip.contains(&t.hash_string.to_ascii_lowercase()) {
                fresh.push(t.clone());
            }
        });
    }
    for t in fresh {
        let hash = t.hash_string.to_ascii_lowercase();
        // A complete torrent that downloaded nothing was moved here or is cross-seeding.
        let not_new = t.percent_done >= 1.0 && t.downloaded_ever == 0;
        let known = db.dl_get(&hash).ok().flatten().is_some();
        let app = match crate::api::sync_routes::torrent_media_type(&config.queue_routing, &t.tracker_stats) {
            Some(kind) => crate::api::sync_routes::app_for_media_type(&kind),
            None => guess_app(&t.name),
        };
        let candidates = app.map(|a| instances_on(config, a, &t.node)).unwrap_or_default();
        if hash.len() != 40 || known || not_new || candidates.is_empty() || someone_elses(db, &t) {
            ignored().lock().insert(hash);
            continue;
        }
        let mut found = None;
        let mut unanswered = false;
        for inst in &candidates {
            match look_up(config, inst, &t.name).await {
                Ok(Some(m)) => {
                    found = Some((inst.clone(), Some(m)));
                    break;
                }
                Ok(None) => {}
                Err(e) => {
                    warn!("Couldn't match '{}': {e}", t.name);
                    unanswered = true;
                }
            }
        }
        if found.is_none() && unanswered {
            continue; // asked again on the next pass
        }
        let (inst, matched) = found.unwrap_or_else(|| (candidates[0].clone(), None));
        let at = Utc::now();
        let item = DlItem {
            hash: hash.clone(),
            app: inst.app.key().into(),
            zone_id: inst.zone.clone(),
            category: category(config, &inst),
            name: t.name.clone(),
            node: Some(t.node.clone()),
            status: "added".into(),
            size: if t.size_when_done > 0 { t.size_when_done } else { t.total_size },
            added_at: at,
            updated_at: at,
            last_seen_at: Some(at),
            origin: Some("added".into()),
            needs_match: matched.is_none(),
            ..Default::default()
        };
        if db.dl_save(&item).is_err() {
            continue;
        }
        add_grab(db, &inst, &item);
        let label = inst.label(config);
        match &matched {
            Some(m) => {
                record_match(db, &inst, &item, m);
                let _ = db.log_event("dlclient", "info", &format!("'{}' was added on {} and matches '{}' in {label}; it's in {label}'s queue now", t.name, t.node, m.title), None);
            }
            None => {
                let _ = db.log_event("dlclient", "warn", &format!("'{}' was added on {}, but {label} doesn't recognise it as something in its library", t.name, t.node), None);
            }
        }
        let staged = stagings().lock().remove(&hash);
        if let Some(s) = staged {
            super::on_staged(db, config, Some(&hash), &s.name, &s.node, &s.dir, true);
        }
    }
}

pub fn category(config: &AppConfig, inst: &Instance) -> String {
    config
        .download_client(inst.app, inst.zone.as_deref())
        .map(|d| d.category.clone())
        .filter(|c| !c.trim().is_empty())
        .unwrap_or_else(|| super::setup::default_category(inst.app).into())
}

// ── Watch folders ───────────────────────────────────────────────────────────────────────

/// Checks the settings before they're saved.
pub fn check_config(c: &crate::config::IntakeConfig, config: &AppConfig) -> Result<(), String> {
    if !c.watch_enabled {
        return Ok(());
    }
    let root = Path::new(c.root.trim());
    if !root.is_absolute() || root.components().filter(|p| matches!(p, Component::Normal(_))).count() < 2 || root.components().any(|p| p == Component::ParentDir) {
        return Err("The main watch folder has to be a full path at least two folders deep, such as /queue/watch".into());
    }
    if c.folders.is_empty() {
        return Err("Add at least one folder to watch".into());
    }
    let mut seen = HashSet::new();
    for f in &c.folders {
        let p = f.path.trim().trim_matches('/');
        let parts: Vec<Component> = Path::new(p).components().collect();
        if p.is_empty() || !parts.iter().all(|c| matches!(c, Component::Normal(n) if !n.to_string_lossy().starts_with('.'))) {
            return Err(format!("'{}' isn't a folder name Conduit can use", f.path));
        }
        if parts.iter().any(|c| matches!(c, Component::Normal(n) if *n == "added" || *n == "failed")) {
            return Err("'added' and 'failed' are used by Conduit for files it's done with".into());
        }
        if !seen.insert(p.to_ascii_lowercase()) {
            return Err(format!("'{p}' is listed twice"));
        }
        if let Some(z) = &f.zone {
            if !config.zones.iter().any(|x| &x.id == z) {
                return Err(format!("'{p}' is for a zone that doesn't exist"));
            }
        }
        if let Some(a) = &f.app {
            ArrApp::from_key(a).ok_or_else(|| format!("'{p}' is for an app Conduit doesn't know"))?;
        }
    }
    Ok(())
}

fn folder_path(root: &str, f: &WatchFolder) -> PathBuf {
    Path::new(root.trim()).join(f.path.trim().trim_matches('/'))
}

/// Makes the watch folders that don't exist yet, and says what's wrong with the others.
pub fn folder_problems(c: &crate::config::IntakeConfig) -> Vec<String> {
    if !c.watch_enabled {
        return vec![];
    }
    let root = Path::new(&c.root);
    if !root.is_dir() {
        // Only the last part is made, so a typo doesn't grow a tree somewhere.
        if let Err(e) = std::fs::create_dir(root) {
            return vec![format!("Conduit can't see or create {}: {e}", root.display())];
        }
    }
    c.folders.iter().filter_map(|f| read_folder(root, &folder_path(&c.root, f)).err()).collect()
}

struct Dropped {
    path: PathBuf,
    file: String,
    bytes: Vec<u8>,
}

/// The settled `.torrent`/`.magnet` files directly in a folder, making the folder if needed.
fn read_folder(root: &Path, dir: &Path) -> Result<Vec<Dropped>, String> {
    if !root.is_dir() {
        return Err(format!("Conduit can't see {}", root.display()));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Conduit can't create {}: {e}", dir.display()))?;
    let entries = std::fs::read_dir(dir).map_err(|e| format!("Conduit can't read {}: {e}", dir.display()))?;
    let mut out = Vec::new();
    for e in entries.flatten().take(500) {
        let file = e.file_name().to_string_lossy().into_owned();
        let lower = file.to_ascii_lowercase();
        if file.starts_with('.') || !(lower.ends_with(".torrent") || lower.ends_with(".magnet")) {
            continue;
        }
        // Not followed, so a link can't point Conduit at another file.
        let Ok(meta) = std::fs::symlink_metadata(e.path()) else { continue };
        let settled = meta.modified().ok().and_then(|m| m.elapsed().ok()).is_none_or(|age| age.as_secs() >= SETTLE_SECS);
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_FILE_BYTES || !settled {
            continue;
        }
        let bytes = std::fs::read(e.path()).map_err(|err| format!("Conduit can't read {}: {err}", e.path().display()))?;
        out.push(Dropped { path: e.path(), file, bytes });
        if out.len() >= 25 {
            break; // the rest on the next pass
        }
    }
    Ok(out)
}

/// Moves a file into `added/` or `failed/` next to it, never over another file.
fn file_away(path: &Path, sub: &str) -> Result<PathBuf, String> {
    let dir = path.parent().ok_or("no parent folder")?.join(sub);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Conduit can't create {}: {e}", dir.display()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut to = dir.join(&name);
    let mut n = 1;
    while to.exists() {
        n += 1;
        to = dir.join(format!("{n}-{name}"));
    }
    std::fs::rename(path, &to).map_err(|e| format!("Conduit can't move {} to {}: {e}", path.display(), dir.display()))?;
    Ok(to)
}

fn read_release(d: &Dropped) -> Result<Release, String> {
    let req = if d.file.to_ascii_lowercase().ends_with(".magnet") {
        AddRequest { torrents: vec![], urls: String::from_utf8_lossy(&d.bytes).lines().take(1).map(str::to_string).collect(), category: String::new(), paused: false }
    } else {
        AddRequest { torrents: vec![d.bytes.clone()], urls: vec![], category: String::new(), paused: false }
    };
    releases(&req)?.into_iter().next().ok_or_else(|| "it's empty".into())
}

/// Which instance a dropped release is for, and what it is there. `Err`: ask again later.
async fn resolve(config: &AppConfig, folder: &WatchFolder, name: &str) -> Result<(Instance, Option<Match>), String> {
    let zone = folder.zone.as_deref();
    let guess = guess_app(name);
    let app = folder.app.as_deref().and_then(ArrApp::from_key).or(guess).unwrap_or(ArrApp::Radarr);
    let inst = own_instance(config, app, zone)?;
    route(config, &inst)?;
    let m = look_up(config, &inst, name).await?;
    Ok((inst, m))
}

fn problem_since() -> &'static Mutex<HashMap<String, DateTime<Utc>>> {
    static M: OnceLock<Mutex<HashMap<String, DateTime<Utc>>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

pub async fn watch_pass(config: &AppConfig, pool: &Arc<FetcherPool>, db: &Database) -> Vec<NewNotice> {
    let mut problems: Vec<NewNotice> = Vec::new();
    let mut opened = Vec::new();
    let intake = &config.intake;
    let folders: &[WatchFolder] = if intake.watch_enabled { &intake.folders } else { &[] };
    for f in folders {
        let dir = folder_path(&intake.root, f);
        let shown = dir.display().to_string();
        let problem = |key: &str, title: String, message: String| NewNotice {
            key: format!("watch:{key}"),
            kind: "watch".into(),
            title,
            message,
            target: Some(shown.clone()),
            app: f.app.clone(),
            zone_id: f.zone.clone(),
        };
        let (root, d) = (PathBuf::from(intake.root.trim()), dir.clone());
        let files = match tokio::task::spawn_blocking(move || read_folder(&root, &d)).await.unwrap_or_else(|e| Err(e.to_string())) {
            Ok(files) => files,
            Err(e) => {
                problems.push(problem(&shown, format!("Watch folder {}", f.path), e));
                continue;
            }
        };
        for d in files {
            let key = d.path.display().to_string();
            let rel = match read_release(&d) {
                Ok(r) => r,
                Err(why) => {
                    let _ = file_away(&d.path, "failed");
                    let _ = db.log_event("dlclient", "warn", &format!("Couldn't read {key}: {why}"), None);
                    // Its own prefix: it stays until someone dismisses it.
                    let n = NewNotice { key: format!("watchfile:{key}:{}", Utc::now().timestamp()), ..problem("", d.file.clone(), format!("{}. It's in the 'failed' folder now.", why.trim_end_matches('.'))) };
                    if let Ok(new) = db.notices_sync(&n.key.clone(), &[n]) {
                        opened.extend(new);
                    }
                    continue;
                }
            };
            let (inst, matched) = match resolve(config, f, &rel.name).await {
                Ok(r) => r,
                Err(why) => {
                    problems.push(problem(&key, d.file.clone(), format!("Waiting in {shown}: {why}")));
                    continue;
                }
            };
            // Moved first: a file that can't be moved would be added again on every pass.
            let moved = match file_away(&d.path, "added") {
                Ok(p) => p,
                Err(why) => {
                    problems.push(problem(&key, d.file.clone(), why));
                    continue;
                }
            };
            let label = inst.label(config);
            let hash = rel.hash.clone();
            let name = rel.name.clone();
            if let Some(msg) = claim(config, db, &inst, &hash, matched.as_ref()) {
                let _ = db.log_event("dlclient", "info", &msg, None);
                continue;
            }
            match submit(db, pool, config, &inst, rel, Added { category: category(config, &inst), paused: false, origin: Some("watch"), needs_match: matched.is_none() }).await {
                Ok(false) => {
                    let _ = db.log_event("dlclient", "info", &format!("'{name}' from {shown} was already being downloaded"), None);
                }
                Ok(true) => {
                    if let (Some(m), Ok(Some(item))) = (&matched, db.dl_get(&hash)) {
                        record_match(db, &inst, &item, m);
                    }
                    let what = matched.as_ref().map(|m| format!("as '{}' for {label}", m.title)).unwrap_or_else(|| format!("for {label}, which doesn't recognise it as something in its library"));
                    let _ = db.log_event("dlclient", "info", &format!("Picked up '{name}' from {shown} {what}"), None);
                }
                Err(why) => {
                    let _ = std::fs::rename(&moved, &d.path);
                    problems.push(problem(&key, d.file.clone(), why));
                }
            }
        }
    }
    // Only what has lasted a little: an Arr app restarting isn't worth a notice.
    let now = Utc::now();
    let mut since = problem_since().lock();
    since.retain(|k, _| problems.iter().any(|p| &p.key == k));
    problems.retain(|p| now - *since.entry(p.key.clone()).or_insert(now) >= Duration::minutes(PROBLEM_AFTER_MINS) || db.notice_active(&p.key));
    drop(since);
    opened.extend(db.notices_sync("watch:", &problems).unwrap_or_default());
    opened
}

// ── Telling Conduit what something is ───────────────────────────────────────────────────

/// Something in an Arr app's library.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all(deserialize = "camelCase"))]
pub struct LibraryItem {
    pub id: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub year: Option<i64>,
    /// Only read, to see which profile and folder most of the library uses.
    #[serde(default, skip_serializing)]
    pub quality_profile_id: Option<i64>,
    #[serde(default, skip_serializing)]
    pub path: Option<String>,
    /// Minutes (per episode, for a show).
    #[serde(default, skip_serializing)]
    pub runtime: Option<i64>,
}

type Library = (DateTime<Utc>, Arc<Vec<LibraryItem>>);

fn library_cache() -> &'static Mutex<HashMap<Instance, Library>> {
    static M: OnceLock<Mutex<HashMap<Instance, Library>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

/// An instance's titles, kept for ten minutes: a big Radarr library is tens of MB of JSON.
pub(crate) async fn library(config: &AppConfig, inst: &Instance) -> Result<Arc<Vec<LibraryItem>>, String> {
    let cached = library_cache().lock().get(inst).filter(|(at, _)| Utc::now() - *at < Duration::minutes(10)).map(|(_, l)| l.clone());
    Ok(match cached {
        Some(l) => l,
        None => {
            let (base, key) = arr_for(config, inst.app, inst.zone.as_deref()).ok_or("That instance isn't configured")?;
            let path = match inst.app {
                ArrApp::Radarr => "/movie",
                ArrApp::Sonarr => "/series",
                ArrApp::Lidarr => return Err("Music has to be matched in Lidarr".into()),
            };
            let res = crate::api::shared_http_client().get(format!("{base}{path}")).header("X-Api-Key", key).send().await.map_err(|e| crate::net::error_text(&e))?;
            if !res.status().is_success() {
                return Err(format!("{} answered HTTP {}", inst.label(config), res.status()));
            }
            let body = res.bytes().await.map_err(|e| crate::net::error_text(&e))?;
            let list: Vec<LibraryItem> = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
            let list = Arc::new(list);
            library_cache().lock().insert(inst.clone(), (Utc::now(), list.clone()));
            list
        }
    })
}

/// Searches an instance's library by title.
pub async fn search_library(config: &AppConfig, inst: &Instance, q: &str) -> Result<Vec<LibraryItem>, String> {
    let library = library(config, inst).await?;
    let words: Vec<String> = simple(q).split_whitespace().map(str::to_string).collect();
    let mut hits: Vec<(bool, LibraryItem)> = library
        .iter()
        .filter_map(|i| {
            let t = simple(&format!("{} {}", i.title, i.year.unwrap_or_default()));
            words.iter().all(|w| t.contains(w.as_str())).then(|| (!t.starts_with(&words.join(" ")), i.clone()))
        })
        .collect();
    hits.sort_by(|a, b| (a.0, a.1.title.len(), &a.1.title).cmp(&(b.0, b.1.title.len(), &b.1.title)));
    Ok(hits.into_iter().take(20).map(|(_, i)| i).collect())
}

fn simple(s: &str) -> String {
    s.to_lowercase().replace(['\'', '’'], "").split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// A title the Arr app can add, from its own catalog search.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CatalogItem {
    /// TMDB id for a movie, TVDB id for a show.
    pub catalog_id: i64,
    pub title: String,
    pub year: Option<i64>,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct QualityProfile {
    pub id: i64,
    pub name: String,
}

/// Titles that could be added, and what to add them with.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Catalog {
    pub items: Vec<CatalogItem>,
    pub profiles: Vec<QualityProfile>,
    pub root_folders: Vec<String>,
    /// What most of the library uses.
    pub default_profile: Option<i64>,
    pub default_root: Option<String>,
}

fn catalog_id(app: ArrApp, v: &serde_json::Value) -> Option<i64> {
    v[if app == ArrApp::Sonarr { "tvdbId" } else { "tmdbId" }].as_i64().filter(|i| *i > 0)
}

pub(crate) fn most_common<T: std::hash::Hash + Eq + Ord>(items: impl Iterator<Item = T>) -> Option<T> {
    let mut counts: HashMap<T, usize> = HashMap::new();
    items.for_each(|i| *counts.entry(i).or_default() += 1);
    counts.into_iter().max_by(|a, b| (a.1, &b.0).cmp(&(b.1, &a.0))).map(|(i, _)| i)
}

/// Searches the Arr app's catalog for titles that aren't in its library.
pub async fn search_catalog(config: &AppConfig, inst: &Instance, q: &str) -> Result<Catalog, String> {
    let (base, key) = arr_for(config, inst.app, inst.zone.as_deref()).ok_or("That instance isn't configured")?;
    let path = match inst.app {
        ArrApp::Radarr => "/movie/lookup",
        ArrApp::Sonarr => "/series/lookup",
        ArrApp::Lidarr => return Err("Music has to be added in Lidarr".into()),
    };
    let client = crate::api::shared_http_client();
    let lookup = format!("{path}?term={}", urlencoding::encode(q.trim()));
    let (found, choices) = tokio::join!(arr_get(client, &base, &key, &lookup), add_choices(config, inst));
    let items = found?
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["id"].as_i64().unwrap_or(0) == 0)
        .filter_map(|v| {
            Some(CatalogItem {
                catalog_id: catalog_id(inst.app, v)?,
                title: v["title"].as_str()?.to_string(),
                year: v["year"].as_i64().filter(|y| *y > 0),
                overview: v["overview"].as_str().filter(|o| !o.is_empty()).map(str::to_string),
                poster_url: poster(v),
            })
        })
        .take(8)
        .collect();
    let AddChoices { profiles, root_folders, default_profile, default_root } = choices?;
    Ok(Catalog { items, profiles, root_folders, default_profile, default_root })
}

/// What a title can be added with.
#[derive(Debug, Default, Clone, Serialize, ToSchema)]
pub struct AddChoices {
    pub profiles: Vec<QualityProfile>,
    pub root_folders: Vec<String>,
    /// What most of the library uses.
    pub default_profile: Option<i64>,
    pub default_root: Option<String>,
}

async fn add_choices(config: &AppConfig, inst: &Instance) -> Result<AddChoices, String> {
    let (base, key) = arr_for(config, inst.app, inst.zone.as_deref()).ok_or("That instance isn't configured")?;
    let client = crate::api::shared_http_client();
    let (profiles, roots, library) =
        tokio::join!(arr_get(client, &base, &key, "/qualityprofile"), arr_get(client, &base, &key, "/rootfolder"), library(config, inst));
    let profiles: Vec<QualityProfile> =
        profiles?.as_array().into_iter().flatten().filter_map(|p| Some(QualityProfile { id: p["id"].as_i64()?, name: p["name"].as_str()?.to_string() })).collect();
    let root_folders: Vec<String> = roots?.as_array().into_iter().flatten().filter_map(|r| r["path"].as_str().map(str::to_string)).collect();
    let library = library.unwrap_or_default();
    let default_profile = most_common(library.iter().filter_map(|i| i.quality_profile_id).filter(|id| profiles.iter().any(|p| p.id == *id))).or(profiles.first().map(|p| p.id));
    let default_root =
        most_common(library.iter().filter_map(|i| i.path.as_deref()).filter_map(|p| root_folders.iter().filter(|r| p.starts_with(r.as_str())).max_by_key(|r| r.len()))).or(root_folders.first()).cloned();
    Ok(AddChoices { profiles, root_folders, default_profile, default_root })
}

/// One Radarr or Sonarr a title could be added to.
#[derive(Debug, Serialize, ToSchema)]
pub struct AddTarget {
    pub zone_id: Option<String>,
    pub instance: String,
    /// It has the title already.
    pub in_library: bool,
    /// Why it can't be used now, when it didn't answer.
    pub problem: Option<String>,
    #[serde(flatten)]
    pub choices: AddChoices,
}

/// Every Radarr or Sonarr, whether it has the title, and what to add it with. The regular library
/// comes first.
pub async fn add_targets(config: &AppConfig, app: ArrApp, id: i64) -> Result<Vec<AddTarget>, String> {
    let path = match app {
        ArrApp::Radarr => format!("/movie?tmdbId={id}"),
        ArrApp::Sonarr => format!("/series?tvdbId={id}"),
        ArrApp::Lidarr => return Err("Music has to be added in Lidarr".into()),
    };
    let asks = config.arr_instances(app).into_iter().map(|i| {
        let (inst, path) = (Instance { app, zone: i.zone_id() }, path.as_str());
        async move {
            let ask = async {
                let (base, key) = arr_for(config, app, inst.zone.as_deref()).ok_or("That instance isn't configured")?;
                let (has, choices) = tokio::join!(arr_get(crate::api::shared_http_client(), &base, &key, path), add_choices(config, &inst));
                let has = has?.as_array().into_iter().flatten().any(|v| catalog_id(app, v) == Some(id));
                Ok::<_, String>((has, choices?))
            };
            let answer = tokio::time::timeout(std::time::Duration::from_secs(20), ask).await.unwrap_or_else(|_| Err("It didn't answer in time".into()));
            let ((in_library, choices), problem) = match answer {
                Ok(a) => (a, None),
                Err(e) => (Default::default(), Some(e)),
            };
            AddTarget { instance: inst.label(config), zone_id: inst.zone, in_library, problem, choices }
        }
    });
    Ok(futures_util::future::join_all(asks).await)
}

/// A title to add to the Arr app's library.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewTitle {
    /// TMDB id for a movie, TVDB id for a show.
    pub catalog_id: i64,
    pub quality_profile_id: i64,
    pub root_folder: String,
}

/// Which episodes of a new show Sonarr should get.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Episodes {
    All,
    FirstSeason,
    LatestSeason,
    #[default]
    Future,
}

/// What to do besides adding it. By default nothing is searched for, and a show gets future
/// episodes only: that's for a download that's already here.
#[derive(Debug, Clone, Copy, Default, Deserialize, ToSchema)]
pub struct AddHow {
    /// Have the Arr app look for it right away.
    #[serde(default)]
    pub search: bool,
    /// Shows only.
    #[serde(default)]
    pub episodes: Episodes,
}

/// A title someone adds from search.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AddTitle {
    /// `radarr` or `sonarr`.
    pub app: String,
    pub zone_id: Option<String>,
    #[serde(flatten)]
    pub title: NewTitle,
    #[serde(flatten)]
    pub how: AddHow,
}

/// Adds what someone picked in search. Returns what happened, in words.
pub async fn add_from_search(config: &AppConfig, req: &AddTitle) -> Result<String, String> {
    let app = ArrApp::from_key(&req.app).ok_or("Unknown app")?;
    let zone = req.zone_id.clone().filter(|z| !z.is_empty());
    // `arr_for` falls back to the regular instance; a zone without its own isn't a place to add to.
    if !config.arr_instances(app).iter().any(|i| i.zone_id() == zone) {
        return Err("That instance isn't set up in Settings → Arr Stack".into());
    }
    let inst = Instance { app, zone };
    let label = inst.label(config);
    let added = add_title(config, &inst, &req.title, req.how).await?;
    if !added.is_new {
        return Err(format!("{} is already in {label}", added.title));
    }
    // Future episodes haven't aired, so there's nothing to look for yet.
    let searching = req.how.search && (app == ArrApp::Radarr || req.how.episodes != Episodes::Future);
    Ok(format!("Added {} to {label}{}", added.title, if searching { ", which is looking for it now" } else { "" }))
}

/// The Arr app's add request.
fn add_body(app: ArrApp, found: serde_json::Value, new: &NewTitle, how: AddHow) -> serde_json::Value {
    let mut body = crate::engines::arr_sync::prepare_item(app, found, &new.root_folder, new.quality_profile_id, None);
    body["monitored"] = true.into();
    if app == ArrApp::Sonarr {
        body["seasonFolder"] = true.into();
        // `latestSeason` is the name Sonarr 3 and 4 both know.
        let (monitor, aired) = match how.episodes {
            Episodes::All => ("all", true),
            Episodes::FirstSeason => ("firstSeason", true),
            Episodes::LatestSeason => ("latestSeason", true),
            Episodes::Future => ("future", false),
        };
        body["addOptions"]["monitor"] = monitor.into();
        body["addOptions"]["searchForMissingEpisodes"] = (how.search && aired).into();
    } else {
        body["minimumAvailability"] = "released".into();
        body["addOptions"]["searchForMovie"] = how.search.into();
    }
    body
}

struct InLibrary {
    id: i64,
    title: String,
    /// False when the library had it already; it's left as it is.
    is_new: bool,
}

/// Adds a title, unless it's there already.
async fn add_title(config: &AppConfig, inst: &Instance, new: &NewTitle, how: AddHow) -> Result<InLibrary, String> {
    let (base, key) = arr_for(config, inst.app, inst.zone.as_deref()).ok_or("That instance isn't configured")?;
    let client = crate::api::shared_http_client();
    let label = inst.label(config);
    let (find, add) = match inst.app {
        ArrApp::Radarr => (format!("/movie/lookup?term=tmdb:{}", new.catalog_id), "/movie"),
        ArrApp::Sonarr => (format!("/series/lookup?term=tvdb:{}", new.catalog_id), "/series"),
        ArrApp::Lidarr => return Err("Music has to be added in Lidarr".into()),
    };
    let found = arr_get(client, &base, &key, &find).await?;
    let found = found.as_array().into_iter().flatten().find(|v| catalog_id(inst.app, v) == Some(new.catalog_id)).cloned().ok_or_else(|| format!("{label} couldn't find that title again"))?;
    let title = found["title"].as_str().unwrap_or("it").to_string();
    if let Some(id) = found["id"].as_i64().filter(|i| *i > 0) {
        return Ok(InLibrary { id, title, is_new: false });
    }
    let res = client.post(format!("{base}{add}")).header("X-Api-Key", &key).json(&add_body(inst.app, found, new, how)).send().await.map_err(|e| crate::net::error_text(&e))?;
    let status = res.status();
    let body = res.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("{label} wouldn't add {title}: {}", crate::engines::arr_sync::refusal_reason(status, &body)));
    }
    library_cache().lock().remove(inst);
    let id = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["id"].as_i64()).ok_or_else(|| format!("{label} added {title} but didn't say where. Pick it again."))?;
    Ok(InLibrary { id, title, is_new: true })
}

/// What someone picked for a download or file.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct Pick {
    /// `radarr` or `sonarr`.
    pub app: String,
    pub zone_id: Option<String>,
    /// The movie's or series' id in that app. Not needed with `add`.
    #[serde(default)]
    pub id: i64,
    /// Add this title to the library first, and use it.
    #[serde(default)]
    pub add: Option<NewTitle>,
    /// For a show, when the name doesn't say.
    pub season: Option<i64>,
    #[serde(default)]
    pub episodes: Vec<i64>,
    /// For a file in a queue folder: import it even though the library has a better copy.
    #[serde(default)]
    pub replace: bool,
}

static SEASON_EPISODE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bS(\d{1,2})((?:[ .]?E\d{1,3})*)").expect("valid"));
static EPISODE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)E(\d{1,3})").expect("valid"));
static QUALITY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(2160p|1080p|1080i|720p|576p|480p|uhd|blu-?ray|remux|web-?dl|webrip|hdtv|dvdrip|hdr|x26[45]|h\.?26[45]|hevc)\b").expect("valid"));

/// Season and episodes in a release name: `S02E03E04` → (2, [3, 4]).
fn season_and_episodes(name: &str) -> Option<(i64, Vec<i64>)> {
    let c = SEASON_EPISODE_RE.captures(name)?;
    let eps = EPISODE_RE.captures_iter(c.get(2).map_or("", |m| m.as_str())).filter_map(|e| e[1].parse().ok()).collect();
    Some((c[1].parse().ok()?, eps))
}

/// A release title the Arr app can read, for something whose own name says too little.
fn readable_title(m: &Match, name: &str) -> String {
    let mut s = m.title.clone();
    match m.season {
        Some(season) => {
            s.push_str(&format!(" S{season:02}"));
            m.episode_numbers.iter().for_each(|e| s.push_str(&format!("E{e:02}")));
        }
        None => s.push_str(&m.year.map(|y| format!(" {y}")).unwrap_or_default()),
    }
    for q in QUALITY_RE.find_iter(name) {
        s.push(' ');
        s.push_str(q.as_str());
    }
    s
}

/// The picked movie or show, with its episodes looked up.
pub async fn picked(config: &AppConfig, pick: &Pick, name: &str) -> Result<(Instance, Match), String> {
    let app = ArrApp::from_key(&pick.app).ok_or("Unknown app")?;
    let inst = own_instance(config, app, pick.zone_id.as_deref())?;
    let (base, key) = arr_for(config, app, inst.zone.as_deref()).ok_or("That instance isn't configured")?;
    let client = crate::api::shared_http_client();
    match app {
        ArrApp::Radarr => {
            let id = match &pick.add {
                Some(new) => add_title(config, &inst, new, AddHow::default()).await?.id,
                None => pick.id,
            };
            let v = arr_get(client, &base, &key, &format!("/movie/{id}")).await?;
            Ok((inst, parse_match(app, &serde_json::json!({ "movie": v })).ok_or("Radarr doesn't have that movie")?))
        }
        ArrApp::Sonarr => {
            let (season, episodes) = match (pick.season, &pick.episodes) {
                (Some(s), e) => (s, e.clone()),
                (None, _) => season_and_episodes(name).ok_or("The name doesn't say which episode it is. Fill in the season and episode.")?,
            };
            let id = match &pick.add {
                Some(new) => add_title(config, &inst, new, AddHow::default()).await?.id,
                None => pick.id,
            };
            let v = arr_get(client, &base, &key, &format!("/series/{id}")).await?;
            let mut all = arr_get(client, &base, &key, &format!("/episode?seriesId={id}&seasonNumber={season}")).await?;
            // Sonarr fetches a new show's episodes after it has added it.
            for _ in 0..15 {
                if pick.add.is_none() || all.as_array().is_some_and(|a| !a.is_empty()) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                all = arr_get(client, &base, &key, &format!("/episode?seriesId={id}&seasonNumber={season}")).await?;
            }
            if pick.add.is_some() && all.as_array().is_none_or(|a| a.is_empty()) {
                return Err(format!("Sonarr has added the show but lists no season {season} for it yet. Check the season, or try again in a minute."));
            }
            let eps: Vec<serde_json::Value> = all
                .as_array()
                .into_iter()
                .flatten()
                .filter(|e| episodes.is_empty() || e["episodeNumber"].as_i64().is_some_and(|n| episodes.contains(&n)))
                .cloned()
                .collect();
            let mut m = parse_match(app, &serde_json::json!({ "series": v, "episodes": eps })).ok_or_else(|| format!("Sonarr has no such episode in season {season}"))?;
            if episodes.is_empty() {
                m.episode_numbers.clear(); // a season pack: named by its season alone
            }
            Ok((inst, m))
        }
        ArrApp::Lidarr => Err("Music has to be matched in Lidarr".into()),
    }
}

/// Files a download as what someone picked, and hands it to that Arr app.
pub async fn match_download(config: &AppConfig, db: &Database, hash: &str, pick: &Pick) -> Result<String, String> {
    let mut item = db.dl_get(hash).map_err(|e| e.to_string())?.ok_or("Conduit doesn't have that download")?;
    if !matches!(item.status.as_str(), "held" | "added" | "staged" | "ready") {
        return Err("That download is already finished with".into());
    }
    let (inst, m) = picked(config, pick, &item.name).await?;
    item.release_title = Some(readable_title(&m, &item.name));
    refile(config, db, &mut item, &inst, Some(&m))?;
    let msg = format!("'{}' is '{}' now, and in {}'s queue", item.name, m.title, inst.label(config));
    let _ = db.log_event("dlclient", "info", &msg, None);
    Ok(msg)
}

/// Puts a download in an instance's queue, and takes it out of the one it was in. Without a
/// match, it waits there for someone to say what it is.
fn refile(config: &AppConfig, db: &Database, item: &mut DlItem, inst: &Instance, m: Option<&Match>) -> Result<(), String> {
    let elsewhere = item.app != inst.app.key() || item.zone_id != inst.zone;
    item.app = inst.app.key().into();
    item.zone_id = inst.zone.clone();
    item.category = category(config, inst);
    item.needs_match = m.is_none();
    item.message = None;
    item.can_replace = false;
    item.import_attempts = 0;
    if let Some(p) = &item.fetcher_path {
        // The new instance may see the folder somewhere else, so it's checked again.
        item.content_path = Some(config.download_client(inst.app, inst.zone.as_deref()).map(|d| d.map_path(p)).unwrap_or_else(|| p.clone()));
        item.status = "staged".into();
        item.staged_at = Some(Utc::now());
        item.ready_at = None;
    }
    db.dl_save(item).map_err(|e| e.to_string())?;
    if elsewhere {
        // The instance it left won't import it, so nobody should wait for that.
        let _ = db.grab_watch_update_open(|w| {
            if w.is_download(&item.hash) && (w.app != item.app || w.zone_id != item.zone_id) {
                w.closed = true;
            }
        });
        db.grab_changes_zone(&item.hash, item.zone_id.as_deref()).map_err(|e| e.to_string())?;
    }
    add_grab(db, inst, item);
    if let Some(m) = m {
        record_match(db, inst, item, m);
    }
    super::engine::wake();
    Ok(())
}

fn uses(config: &AppConfig, inst: &Instance, node: &str) -> bool {
    route(config, inst).is_ok_and(|(f, _)| f.iter().any(|n| n == node))
}

/// Someone moved a torrent to another fetcher. If that fetcher works for another zone's Arr app,
/// the download joins that app's queue. Says what happened, when there's something to say.
pub async fn moved(config: &AppConfig, db: &Database, hash: &str, node: &str) -> Option<String> {
    let mut item = db.dl_get(hash).ok().flatten().filter(|i| i.status == "added")?;
    let app = ArrApp::from_key(&item.app)?;
    let from = Instance { app, zone: item.zone_id.clone() };
    item.node = Some(node.to_string());
    if uses(config, &from, node) {
        let _ = db.dl_save(&item);
        return None;
    }
    let from = from.label(config);
    let Some(inst) = instances_on(config, app, node).into_iter().next() else {
        let _ = db.dl_save(&item);
        let msg = format!("'{}' is still in {from}'s queue: no {} instance sends its downloads to {node}", item.name, app.label());
        let _ = db.log_event("dlclient", "warn", &msg, None);
        return Some(msg);
    };
    let to = inst.label(config);
    // If the app can't answer now, the bell asks what it is instead.
    let m = look_up(config, &inst, &item.name).await.unwrap_or_else(|e| {
        warn!("Couldn't match '{}': {e}", item.name);
        None
    });
    let msg = match refile(config, db, &mut item, &inst, m.as_ref()) {
        Ok(()) if m.is_some() => format!("'{}' moved from {from}'s queue to {to}'s", item.name),
        Ok(()) => format!("'{}' left {from}'s queue, but {to} doesn't recognise it. Pick what it is from the bell.", item.name),
        Err(e) => format!("'{}' is still in {from}'s queue: {e}", item.name),
    };
    let _ = db.log_event("dlclient", "info", &msg, None);
    Some(msg)
}

/// A file dropped in a watch folder is for a download another instance has. If its fetcher works
/// for this folder's instance, the download changes hands instead of being ignored.
fn claim(config: &AppConfig, db: &Database, inst: &Instance, hash: &str, m: Option<&Match>) -> Option<String> {
    let mut item = db.dl_get(hash).ok().flatten()?;
    let active = matches!(item.status.as_str(), "added" | "staged" | "ready");
    let theirs = item.app != inst.app.key() || item.zone_id != inst.zone;
    if !active || !theirs || !item.node.as_deref().is_some_and(|n| uses(config, inst, n)) {
        return None;
    }
    let from = Instance { app: ArrApp::from_key(&item.app)?, zone: item.zone_id.clone() };
    if item.node.as_deref().is_some_and(|n| uses(config, &from, n)) {
        return None; // both use that fetcher: it's where it belongs
    }
    refile(config, db, &mut item, inst, m).ok()?;
    Some(format!("'{}' moved from {}'s queue to {}'s", item.name, from.label(config), inst.label(config)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::IntakeConfig;
    use serde_json::json;

    #[test]
    fn apps_are_guessed_from_names() {
        assert_eq!(guess_app("Good.Boys.S02E03.1080p.WEB-DL"), Some(ArrApp::Sonarr));
        assert_eq!(guess_app("Barkfast.Club.1985.2160p.UHD.BluRay.REMUX.FLAC.2.0"), Some(ArrApp::Radarr));
        assert_eq!(guess_app("The Howlers - Moonlight [FLAC]"), Some(ArrApp::Lidarr));
        assert_eq!(guess_app("some-linux-distro.iso"), None);
    }

    /// A global Radarr on `Kennel` and a 4K one on `Kennel 4K`, which answers `/parse` with `answer`.
    async fn two_radarrs(answer: serde_json::Value) -> (tempfile::TempDir, Database, AppConfig) {
        use axum::{routing::get, Json, Router};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().route("/api/v3/parse", get(move || async move { Json(answer) }));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let node = json!({"name": "Radarr", "base_url": url, "api_key": "k"});
        let mut c = AppConfig::default();
        c.radarr.primary = Some(serde_json::from_value(node.clone()).unwrap());
        c.radarr.enabled = true;
        c.zones.push(crate::config::ZoneConfig {
            id: "4K".into(),
            name: "4K Library".into(),
            radarr: Some(serde_json::from_value(node).unwrap()),
            fetcher_node_names: vec!["Kennel 4K".into()],
            ..Default::default()
        });
        for n in ["Kennel", "Kennel 4K"] {
            let node = json!({"client_type": "transmission", "name": n, "host": "127.0.0.1", "port": 1, "rpc_path": "/", "use_ssl": false, "enabled": true});
            c.nodes.insert(n.into(), serde_json::from_value(node).unwrap());
        }
        for (zone, fetcher, to) in [(None, "Kennel", "/queue"), (Some("4K".to_string()), "Kennel 4K", "/queue4k")] {
            c.download_clients.push(crate::config::DownloadClientConfig {
                app: "radarr".into(),
                zone,
                fetchers: vec![fetcher.into()],
                path_from: "/media/queue".into(),
                path_to: to.into(),
                arr_client_id: Some(1),
                ..Default::default()
            });
        }
        let dir = tempfile::tempdir().unwrap();
        let db = Database::init(dir.path().join("t.db"), Some("secret")).unwrap();
        (dir, db, c)
    }

    /// Barkfast Club, matched in the global Radarr as movie 7 and downloading on `node`.
    fn downloading(db: &Database, c: &AppConfig, node: &str) -> String {
        let hash = "ab".repeat(20);
        let now = Utc::now();
        let mut item = DlItem {
            hash: hash.clone(),
            name: "Barkfast.Club.1985.2160p.WEB-DL.mkv".into(),
            node: Some(node.into()),
            status: "added".into(),
            origin: Some("watch".into()),
            added_at: now,
            updated_at: now,
            ..Default::default()
        };
        let m = Match { title: "Barkfast Club".into(), movie_id: Some(7), ..Default::default() };
        refile(c, db, &mut item, &Instance { app: ArrApp::Radarr, zone: None }, Some(&m)).unwrap();
        hash
    }

    #[tokio::test]
    async fn a_moved_download_changes_queues() {
        let (_dir, db, c) = two_radarrs(json!({"movie": {"id": 70, "title": "Barkfast Club", "year": 1985}})).await;
        let hash = downloading(&db, &c, "Kennel");
        // Still a fetcher of the same Radarr: nothing changes hands.
        assert_eq!(moved(&c, &db, &hash, "Kennel").await, None);
        assert_eq!(db.dl_list_for_instance("radarr", None).unwrap().len(), 1);

        let said = moved(&c, &db, &hash, "Kennel 4K").await.unwrap();
        assert!(said.contains("moved from"), "{said}");
        assert!(db.dl_list_for_instance("radarr", None).unwrap().is_empty());
        let item = db.dl_list_for_instance("radarr", Some("4K")).unwrap().remove(0);
        assert_eq!((item.node.as_deref(), item.needs_match, item.origin.as_deref()), (Some("Kennel 4K"), false, Some("watch")));
        let g = db.find_arr_grab_by_hash_or_name(&hash, "").unwrap().unwrap();
        assert_eq!((g.zone_id.as_deref(), g.movie_id), (Some("4K"), Some(70)));
        // Only the 4K library is waited for now.
        let open = db.grab_watch_open().unwrap();
        assert_eq!(open.iter().map(|w| w.zone_id.as_deref()).collect::<Vec<_>>(), [Some("4K")]);
    }

    #[tokio::test]
    async fn a_moved_download_nobody_knows_waits_for_a_match() {
        let (_dir, db, c) = two_radarrs(json!({"movie": null})).await;
        let hash = downloading(&db, &c, "Kennel");
        let said = moved(&c, &db, &hash, "Kennel 4K").await.unwrap();
        assert!(said.contains("doesn't recognise it"), "{said}");
        let item = db.dl_get(&hash).unwrap().unwrap();
        assert_eq!((item.zone_id.as_deref(), item.needs_match), (Some("4K"), true));
        let g = db.find_arr_grab_by_hash_or_name(&hash, "").unwrap().unwrap();
        assert_eq!((g.zone_id.as_deref(), g.movie_id), (Some("4K"), None));
        assert!(db.grab_watch_open().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_first_library_keeps_its_own_history() {
        let (_dir, db, c) = two_radarrs(json!({"movie": {"id": 70, "title": "Barkfast Club"}})).await;
        // An older copy, imported in the global Radarr, whose record the new grab went into.
        let old = "cd".repeat(20);
        let global = Instance { app: ArrApp::Radarr, zone: None };
        add_grab(&db, &global, &DlItem { hash: old.clone(), name: "Barkfast.Club.1985.1080p".into(), ..Default::default() });
        let mut g = db.find_arr_grab_by_hash_or_name(&old, "").unwrap().unwrap();
        (g.movie_id, g.status) = (Some(7), "imported".into());
        db.save_arr_grab(&g).unwrap();
        let hash = downloading(&db, &c, "Kennel");
        assert_eq!(db.find_arr_grab_by_hash_or_name(&hash, "").unwrap().unwrap().id, old, "one record per movie");

        moved(&c, &db, &hash, "Kennel 4K").await.unwrap();
        let g = db.find_arr_grab_by_hash_or_name(&hash, "").unwrap().unwrap();
        assert_eq!((g.zone_id.as_deref(), g.movie_id, g.status.as_str()), (Some("4K"), Some(70), "fetched"));
        let g = db.find_arr_grab_by_hash_or_name(&old, "").unwrap().unwrap();
        assert_eq!((g.zone_id.as_deref(), g.movie_id, g.status.as_str()), (None, Some(7), "imported"));
    }

    #[tokio::test]
    async fn a_watch_folder_claims_a_download_filed_under_the_wrong_zone() {
        let (_dir, db, c) = two_radarrs(json!({})).await;
        let uhd = Instance { app: ArrApp::Radarr, zone: Some("4K".into()) };
        let m = Match { title: "Barkfast Club".into(), movie_id: Some(70), ..Default::default() };
        // On the global Radarr's own fetcher, it stays where it is.
        let hash = downloading(&db, &c, "Kennel");
        assert_eq!(claim(&c, &db, &uhd, &hash, Some(&m)), None);
        // On the 4K fetcher and already finished: the 4K Radarr looks for it where it sees that folder.
        let mut item = db.dl_get(&hash).unwrap().unwrap();
        item.node = Some("Kennel 4K".into());
        item.status = "staged".into();
        item.fetcher_path = Some("/media/queue/movieUHDqueue/bc".into());
        item.content_path = Some("/queue/movieUHDqueue/bc".into());
        db.dl_save(&item).unwrap();
        assert!(claim(&c, &db, &uhd, &hash, Some(&m)).is_some());
        let item = db.dl_get(&hash).unwrap().unwrap();
        assert_eq!((item.zone_id.as_deref(), item.content_path.as_deref(), item.status.as_str()), (Some("4K"), Some("/queue4k/movieUHDqueue/bc"), "staged"));
        assert_eq!(claim(&c, &db, &uhd, &hash, Some(&m)), None, "already there");
    }

    #[test]
    fn only_library_items_match() {
        assert!(parse_match(ArrApp::Radarr, &json!({"title": "x", "parsedMovieInfo": {}})).is_none());
        assert!(parse_match(ArrApp::Radarr, &json!({"movie": {"id": 0, "title": "X"}})).is_none());
        assert_eq!(parse_match(ArrApp::Radarr, &json!({"movie": {"id": 7, "title": "X", "year": 2001}})).unwrap().movie_id, Some(7));
        assert!(parse_match(ArrApp::Sonarr, &json!({"series": {"id": 3, "title": "S"}, "episodes": []})).is_none());
        let m = parse_match(ArrApp::Sonarr, &json!({"series": {"id": 3, "title": "S"}, "episodes": [{"id": 9, "seasonNumber": 2, "episodeNumber": 4}]})).unwrap();
        assert_eq!((m.series_id, m.season, m.episode_ids, m.episode_numbers), (Some(3), Some(2), vec![9], vec![4]));
    }

    #[test]
    fn picked_names_can_be_read_by_the_arr_app() {
        assert_eq!(season_and_episodes("a.show.s02e03e04.720p"), Some((2, vec![3, 4])));
        assert_eq!(season_and_episodes("A Show S05 1080p"), Some((5, vec![])));
        assert_eq!(season_and_episodes("movie.final.cut"), None);
        let movie = Match { title: "Barkfast Club".into(), year: Some(1985), ..Default::default() };
        assert_eq!(readable_title(&movie, "bc-final.1080p.BluRay.mkv"), "Barkfast Club 1985 1080p BluRay");
        let ep = Match { title: "Good Boys".into(), season: Some(2), episode_numbers: vec![3], ..Default::default() };
        assert_eq!(readable_title(&ep, "gb 720p"), "Good Boys S02E03 720p");
    }

    #[test]
    fn a_picked_download_adds_its_title_without_a_search() {
        let new = NewTitle { catalog_id: 5, quality_profile_id: 4, root_folder: "/movies".into() };
        let b = add_body(ArrApp::Radarr, json!({"id": 0, "title": "Barkfast Club", "tmdbId": 5, "folder": "x"}), &new, AddHow::default());
        assert_eq!((b["addOptions"]["searchForMovie"].as_bool(), b["qualityProfileId"].as_i64(), b["rootFolderPath"].as_str()), (Some(false), Some(4), Some("/movies")));
        assert!(b.get("id").is_none() && b.get("folder").is_none());
        let b = add_body(ArrApp::Sonarr, json!({"title": "Good Boys", "tvdbId": 5}), &new, AddHow::default());
        assert_eq!((b["addOptions"]["searchForMissingEpisodes"].as_bool(), b["addOptions"]["monitor"].as_str()), (Some(false), Some("future")));
    }

    #[test]
    fn a_title_added_from_search_can_be_looked_for() {
        let parse = |v| serde_json::from_value::<AddTitle>(v).unwrap();
        let r = parse(json!({"app": "radarr", "zone_id": null, "catalog_id": 5, "quality_profile_id": 4, "root_folder": "/movies", "search": true}));
        let b = add_body(ArrApp::Radarr, json!({"title": "Barkfast Club", "tmdbId": 5}), &r.title, r.how);
        assert_eq!(b["addOptions"], json!({"searchForMovie": true}));
        let show = |episodes: &str| {
            let r = parse(json!({"app": "sonarr", "catalog_id": 5, "quality_profile_id": 4, "root_folder": "/tv", "search": true, "episodes": episodes}));
            let o = add_body(ArrApp::Sonarr, json!({"title": "Good Boys", "tvdbId": 5}), &r.title, r.how)["addOptions"].clone();
            (o["monitor"].as_str().unwrap().to_string(), o["searchForMissingEpisodes"].as_bool().unwrap())
        };
        assert_eq!(show("latest_season"), ("latestSeason".into(), true));
        assert_eq!(show("first_season"), ("firstSeason".into(), true));
        assert_eq!(show("all"), ("all".into(), true));
        assert_eq!(show("future"), ("future".into(), false), "nothing has aired yet");
    }

    #[test]
    fn the_usual_profile_wins() {
        assert_eq!(most_common([3, 4, 4, 1].into_iter()), Some(4));
        assert_eq!(most_common([2, 1].into_iter()), Some(1), "a tie goes to the first");
        assert_eq!(most_common(std::iter::empty::<i64>()), None);
    }

    #[test]
    fn folder_settings_are_checked() {
        let c = AppConfig::default();
        let ok = IntakeConfig { watch_enabled: true, root: "/queue/watch".into(), folders: vec![WatchFolder { path: "general/movies".into(), ..Default::default() }], ..Default::default() };
        assert!(check_config(&ok, &c).is_ok());
        for (root, path) in [("/", "x"), ("queue/watch", "x"), ("/queue/../etc", "x"), ("/queue/watch", "../x"), ("/queue/watch", ""), ("/queue/watch", "added")] {
            let bad = IntakeConfig { root: root.into(), folders: vec![WatchFolder { path: path.into(), ..Default::default() }], ..ok.clone() };
            assert!(check_config(&bad, &c).is_err(), "{root} {path}");
        }
    }

    #[test]
    fn dropped_files_are_read_once_settled_and_filed_without_overwriting() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("general");
        assert!(read_folder(root.path(), &dir).unwrap().is_empty());
        assert!(dir.is_dir(), "the folder is made");
        for f in ["a.torrent", "b.txt", ".hidden.torrent"] {
            std::fs::write(dir.join(f), b"d4:infod4:name1:xee").unwrap();
        }
        assert!(read_folder(root.path(), &dir).unwrap().is_empty(), "still being written");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::File::options().write(true).open(dir.join("a.torrent")).unwrap().set_modified(old).unwrap();
        let found = read_folder(root.path(), &dir).unwrap();
        assert_eq!(found.len(), 1);
        let first = file_away(&found[0].path, "added").unwrap();
        std::fs::write(dir.join("a.torrent"), b"again").unwrap();
        let second = file_away(&dir.join("a.torrent"), "added").unwrap();
        assert_ne!(first, second);
        assert!(first.exists() && second.exists());
        assert!(read_folder(&root.path().join("missing"), &dir).is_err());
    }
}
