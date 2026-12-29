//! Background work for the download client: adds held downloads once their fetcher is back,
//! follows downloads on the fetchers, checks that staged downloads are visible to the Arr app
//! before calling them finished, and imports downloads the Arr app couldn't match on its own.

use super::{arr_for, arr_get, intake, manual_import, Instance};
use crate::config::{AppConfig, ArrApp, ConfigManager};
use crate::db::{Database, DlItem};
use crate::engines::registry::TaskHandle;
use crate::fetcher::models::UnifiedTorrent;
use crate::fetcher::FetcherPool;
use chrono::{Duration as ChronoDuration, Utc};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::Notify;
use tracing::{info, warn};

const INTERVAL: Duration = Duration::from_secs(30);
/// A torrent missing from every fetcher this long, before it finished, is gone.
const GONE_AFTER_MINS: i64 = 15;
/// Finished on the fetcher but never reported staged: tell someone after this long.
const STAGE_WARN_MINS: i64 = 30;
/// Staged but the Arr app still can't see all of it (a remote copy still syncing): tell someone.
const VISIBLE_WARN_HOURS: i64 = 6;
/// Ready, but the Arr app hasn't imported it: look at its queue after this long.
const IMPORT_CHECK_MINS: i64 = 20;
const MAX_IMPORT_ATTEMPTS: i64 = 3;

fn notify() -> &'static Notify {
    static N: OnceLock<Notify> = OnceLock::new();
    N.get_or_init(Notify::new)
}

/// Runs a pass soon (e.g. right after something was staged).
pub fn wake() {
    notify().notify_one();
}

pub async fn run_loop(config_mgr: ConfigManager, pool: Arc<FetcherPool>, db: Database, handle: TaskHandle) {
    info!("Starting download client engine");
    let mut passes: u64 = 0;
    loop {
        let config = config_mgr.get().await;
        let mut opened = intake::watch_pass(&config, &pool, &db).await;
        intake::adopt_pass(&config, &pool, &db).await;
        tick(&config, &pool, &db).await;
        opened.extend(crate::engines::attention::sync_downloads(&config, &db));
        crate::engines::attention::tell(&config, opened);
        passes += 1;
        if passes.is_multiple_of(120) {
            prune(&pool, &db);
        }
        if passes.is_multiple_of(10) {
            super::setup::handover_pass(&config_mgr, &db).await;
        }
        handle.tick();
        tokio::select! {
            _ = tokio::time::sleep(INTERVAL) => {}
            _ = notify().notified() => {}
        }
    }
}

/// Forgets downloads finished a month ago. Not while a fetcher is out of reach: its torrents would
/// look gone.
fn prune(pool: &FetcherPool, db: &Database) {
    if !pool.list_clients().iter().all(|c| pool.is_node_connected(c.node_name())) {
        return;
    }
    let mut present = std::collections::HashSet::new();
    pool.for_each_torrent(|t| {
        present.insert(t.hash_string.to_ascii_lowercase());
    });
    let _ = db.dl_prune(30, &present);
}

fn instance(item: &DlItem) -> Instance {
    Instance { app: ArrApp::from_key(&item.app).unwrap_or(ArrApp::Radarr), zone: item.zone_id.clone() }
}

fn live_map(pool: &FetcherPool, items: &[DlItem]) -> HashMap<String, UnifiedTorrent> {
    let want: std::collections::HashSet<&str> = items.iter().map(|i| i.hash.as_str()).collect();
    let mut out = HashMap::new();
    pool.for_each_torrent(|t| {
        let h = t.hash_string.to_ascii_lowercase();
        if want.contains(h.as_str()) {
            out.insert(h, t.clone());
        }
    });
    out
}

/// The release title on the Arr app's grab record for this download, when it says more than the
/// torrent's own name.
fn grabbed_title(db: &Database, item: &DlItem) -> Option<String> {
    let g = db.find_arr_grab_by_hash_or_name(&item.hash, "").ok().flatten()?;
    if !g.download_id.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(&item.hash)) {
        return None;
    }
    let t = g.release_title.trim();
    let torrent = item.name.trim_end_matches(".mkv").trim_end_matches(".mp4");
    (!t.is_empty() && !t.eq_ignore_ascii_case(&item.name) && !t.eq_ignore_ascii_case(torrent)).then(|| t.to_string())
}

async fn tick(config: &AppConfig, pool: &FetcherPool, db: &Database) {
    let Ok(items) = db.dl_list_by_status(&["held", "added", "staged", "ready"]) else { return };
    if items.is_empty() {
        return;
    }
    let live = live_map(pool, &items);
    let now = Utc::now();
    for listed in items {
        // As it is now: it may have changed hands while the ones before it were being checked.
        let Ok(Some(mut item)) = db.dl_get(&listed.hash) else { continue };
        let before = item.clone();
        let label = instance(&item).label(config);
        if item.release_title.is_none() {
            item.release_title = grabbed_title(db, &item);
        }
        match item.status.as_str() {
            "held" => retry_held(config, pool, db, &mut item, &label).await,
            "added" => {
                let t = live.get(&item.hash).cloned();
                follow(&mut item, t.as_ref(), now, db, &label)
            }
            "staged" => check_visible(config, db, &mut item, &label).await,
            "ready" => check_import(config, db, &mut item, &label).await,
            _ => {}
        }
        if item != before {
            let _ = db.dl_save(&item);
        }
    }
}

async fn retry_held(config: &AppConfig, pool: &FetcherPool, db: &Database, item: &mut DlItem, label: &str) {
    let Ok((fetchers, fallback)) = super::route(config, &instance(item)) else { return };
    match super::place(pool, &fetchers, fallback, item).await {
        Ok(node) => {
            item.status = "added".into();
            item.node = Some(node.clone());
            item.torrent_b64 = None;
            item.message = None;
            item.last_seen_at = Some(Utc::now());
            let _ = db.log_event("dlclient", "info", &format!("Added '{}' to {node} for {label}", item.name), None);
        }
        Err(why) => {
            let msg = format!("Waiting to add it: {why}");
            if item.message.as_deref() != Some(msg.as_str()) {
                item.message = Some(msg);
            }
        }
    }
}

fn follow(item: &mut DlItem, live: Option<&UnifiedTorrent>, now: chrono::DateTime<Utc>, db: &Database, label: &str) {
    match live {
        Some(t) => {
            // Saved at most once a minute or so: only when something meaningful changes.
            if item.last_seen_at.is_none_or(|s| now - s > ChronoDuration::minutes(5)) {
                item.last_seen_at = Some(now);
            }
            if item.node.as_deref() != Some(t.node.as_str()) {
                item.node = Some(t.node.clone());
            }
            let size = if t.size_when_done > 0 { t.size_when_done } else { t.total_size };
            if size > 0 && item.size != size {
                item.size = size;
            }
            if t.percent_done >= 1.0 {
                let done_at = *item.completed_at.get_or_insert(now);
                if now - done_at > ChronoDuration::minutes(STAGE_WARN_MINS) && item.message.is_none() {
                    let msg = format!(
                        "Finished on {} {} minutes ago, but its done-hook hasn't reported it staged. Check the fetcher's done-hook in Settings → Node Media Routing.",
                        t.node, STAGE_WARN_MINS
                    );
                    let _ = db.log_event("dlclient", "warn", &format!("{label}: '{}': {msg}", item.name), None);
                    item.message = Some(msg);
                }
            }
        }
        None => {
            let seen = item.last_seen_at.unwrap_or(item.added_at);
            if now - seen > ChronoDuration::minutes(GONE_AFTER_MINS) {
                item.status = "gone".into();
                item.message = Some("It left the fetcher before it finished".into());
                let _ = db.log_event(
                    "dlclient",
                    "info",
                    &format!("'{}' ({label}) is no longer on {} and never finished; it's off {label}'s queue now", item.name, item.node.as_deref().unwrap_or("its fetcher")),
                    None,
                );
            }
        }
    }
}

/// Size of a file or folder as the Arr app sees it, through its file-system API. `None` when the
/// Arr app can't see it (yet).
async fn visible_size(client: &reqwest::Client, base: &str, key: &str, path: &str, name: &str) -> Result<Option<(i64, bool)>, String> {
    let parent = super::qbit::parent_dir(path);
    let listing = arr_get(client, base, key, &format!("/filesystem?path={}&includeFiles=true&allowFoldersWithoutTrailingSlashes=true", urlencoding::encode(&format!("{}/", parent.trim_end_matches('/'))))).await?;
    if let Some(f) = listing.get("files").and_then(|f| f.as_array()).and_then(|a| a.iter().find(|f| f.get("name").and_then(|n| n.as_str()) == Some(name))) {
        return Ok(Some((f.get("size").and_then(|s| s.as_i64()).unwrap_or(0), false)));
    }
    let is_dir = listing.get("directories").and_then(|d| d.as_array()).is_some_and(|a| a.iter().any(|d| d.get("name").and_then(|n| n.as_str()) == Some(name)));
    if !is_dir {
        return Ok(None);
    }
    // Add up the folder (and up to three levels of subfolders, e.g. Sample/ or Subs/).
    let mut total = 0;
    let mut stack = vec![(format!("{}/", path.trim_end_matches('/')), 0)];
    let mut visited = 0;
    while let Some((dir, depth)) = stack.pop() {
        visited += 1;
        if visited > 200 {
            break;
        }
        let l = arr_get(client, base, key, &format!("/filesystem?path={}&includeFiles=true&allowFoldersWithoutTrailingSlashes=true", urlencoding::encode(&dir))).await?;
        total += l.get("files").and_then(|f| f.as_array()).map(|a| a.iter().filter_map(|f| f.get("size").and_then(|s| s.as_i64())).sum::<i64>()).unwrap_or(0);
        if depth < 3 {
            for d in l.get("directories").and_then(|d| d.as_array()).into_iter().flatten() {
                if let Some(p) = d.get("path").and_then(|p| p.as_str()) {
                    stack.push((format!("{}/", p.trim_end_matches('/')), depth + 1));
                }
            }
        }
    }
    Ok(Some((total, true)))
}

async fn check_visible(config: &AppConfig, db: &Database, item: &mut DlItem, label: &str) {
    let inst = instance(item);
    let Some((base, key)) = arr_for(config, inst.app, inst.zone.as_deref()) else { return };
    let Some(path) = item.content_path.clone() else { return };
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or(&item.name).to_string();
    let client = crate::api::shared_http_client();
    let now = Utc::now();
    let staged_at = item.staged_at.unwrap_or(now);
    match visible_size(client, &base, &key, &path, &name).await {
        // Within 2%: a deselected sample or an .nfo the copy skipped shouldn't hold it up.
        Ok(Some((size, is_dir))) if item.size <= 0 || size as f64 >= item.size as f64 * 0.98 => {
            item.status = "ready".into();
            item.content_is_dir = is_dir;
            item.ready_at = Some(now);
            item.message = None;
            let _ = db.log_event("dlclient", "info", &format!("'{}' is ready for {label} to import from {path}", item.name), None);
        }
        Ok(found) => {
            if now - staged_at > ChronoDuration::hours(VISIBLE_WARN_HOURS) && item.message.is_none() {
                let what = match found {
                    None => format!("{label} can't see {path}. Check the path mapping in Settings → Arr Stack → Download client."),
                    Some((size, _)) => format!("{label} sees only {}% of {path} after {VISIBLE_WARN_HOURS} hours", size * 100 / item.size.max(1)),
                };
                let _ = db.log_event("dlclient", "warn", &format!("'{}': {what}", item.name), None);
                item.message = Some(what);
            }
        }
        Err(e) => {
            let msg = format!("Couldn't ask {label} about {path}: {e}");
            if item.message.as_deref() != Some(msg.as_str()) {
                warn!("{msg}");
                item.message = Some(msg);
            }
        }
    }
}

/// The Arr app's queue entry for this download, if it still has one.
async fn queue_entry(client: &reqwest::Client, base: &str, key: &str, app: ArrApp, hash: &str) -> Result<Option<serde_json::Value>, String> {
    let extra = match app {
        ArrApp::Sonarr => "&includeUnknownSeriesItems=true",
        ArrApp::Radarr => "&includeUnknownMovieItems=true",
        ArrApp::Lidarr => "&includeUnknownArtistItems=true",
    };
    let q = arr_get(client, base, key, &format!("/queue?pageSize=1000{extra}")).await?;
    let recs = q.get("records").and_then(|r| r.as_array()).cloned().unwrap_or_default();
    Ok(recs.into_iter().find(|r| r.get("downloadId").and_then(|d| d.as_str()).is_some_and(|d| d.eq_ignore_ascii_case(hash))))
}

async fn check_import(config: &AppConfig, db: &Database, item: &mut DlItem, label: &str) {
    let now = Utc::now();
    let Some(ready_at) = item.ready_at.filter(|_| !item.needs_match) else { return };
    if now - ready_at < ChronoDuration::minutes(IMPORT_CHECK_MINS) || item.import_attempts >= MAX_IMPORT_ATTEMPTS {
        return;
    }
    // Check at most every IMPORT_CHECK_MINS.
    if item.updated_at > now - ChronoDuration::minutes(IMPORT_CHECK_MINS) && item.import_attempts > 0 {
        return;
    }
    let inst = instance(item);
    let Some((base, key)) = arr_for(config, inst.app, inst.zone.as_deref()) else { return };
    let client = crate::api::shared_http_client();
    match queue_entry(client, &base, &key, inst.app, &item.hash).await {
        Ok(None) => {
            // No longer in its queue: imported (and the Download webhook didn't reach us).
            item.status = "imported".into();
            item.imported_at = Some(now);
            item.message = None;
            db.notice_info("Imported", item.release_title.as_deref().unwrap_or(&item.name), Some(&item.hash));
        }
        Ok(Some(entry)) => {
            let state = entry.get("trackedDownloadState").and_then(|s| s.as_str()).unwrap_or("");
            if state.eq_ignore_ascii_case("importBlocked") || state.eq_ignore_ascii_case("importPending") || state.eq_ignore_ascii_case("failedPending") {
                item.import_attempts += 1;
                match manual_import(config, db, &item.hash, false).await {
                    Ok(msg) => {
                        item.message = None;
                        item.can_replace = false;
                        let _ = db.log_event("dlclient", "info", &format!("{label}: {msg}"), None);
                    }
                    Err(refused) => {
                        let _ = db.log_event("dlclient", "warn", &format!("{label} won't import '{}': {}", item.name, refused.why), None);
                        item.message = Some(refused.message(label));
                        item.can_replace = refused.can_replace;
                        // Asking again won't change its mind; a person decides.
                        if refused.can_replace {
                            item.import_attempts = MAX_IMPORT_ATTEMPTS;
                        }
                    }
                }
            }
        }
        Err(e) => warn!("Couldn't read {label}'s queue: {e}"),
    }
}
