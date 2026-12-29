//! Finds what needs a person and keeps the bell's list of it current: downloads that are stuck,
//! downloads an Arr app won't import, files left in the queue folders that nothing tracks, and grabs
//! that never made it to the library or Plex (`grab_watch`).
//! Problems close themselves once they're gone. Nothing here changes or deletes anything, except that
//! `repair` has a fetcher verify damaged data.

use crate::config::{AppConfig, ArrApp, ConfigManager};
use crate::db::{Database, NewNotice};
use crate::dlclient::{is_hidden, is_hidden_entry, setup, Instance};
use crate::engines::arr_sync::api_base;
use crate::engines::{data_check, grab_watch, repair};
use crate::engines::registry::{heartbeat_sleep, TaskHandle};
use crate::fetcher::FetcherPool;
use crate::notify::NotificationManager;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tracing::debug;

const INTERVAL: Duration = Duration::from_secs(120);
/// Something in a queue folder that nothing tracks is reported after this long (an import or a
/// copy may still be running).
const LEFTOVER_AFTER_HOURS: i64 = 2;
/// A download waiting for its fetcher is reported after this long.
const HELD_AFTER_MINS: i64 = 10;
const MAX_LEFTOVERS: usize = 50;

/// The download client's own downloads that need someone. Returns the new ones.
pub fn sync_downloads(config: &AppConfig, db: &Database) -> Vec<NewNotice> {
    let Ok(items) = db.dl_list_by_status(&["held", "added", "staged", "ready"]) else { return vec![] };
    let now = Utc::now();
    let mut problems = Vec::new();
    for item in items {
        let app = ArrApp::from_key(&item.app).unwrap_or(ArrApp::Radarr);
        let label = Instance { app, zone: item.zone_id.clone() }.label(config);
        let mut push = |kind: &str, message: String| {
            problems.push(NewNotice {
                key: format!("dl:{}:{kind}", item.hash),
                kind: kind.into(),
                title: item.name.clone(),
                message,
                target: Some(item.hash.clone()),
                app: Some(item.app.clone()),
                zone_id: item.zone_id.clone(),
            })
        };
        if item.needs_match {
            push("match", format!("{label} doesn't recognise this as something in its library. Pick what it is, or dismiss it to leave the torrent alone."));
        }
        let Some(message) = item.message.clone() else { continue };
        match item.status.as_str() {
            "held" if now - item.added_at < ChronoDuration::minutes(HELD_AFTER_MINS) => {}
            "held" => push("held", message),
            // Following the grab already said why it won't be copied.
            "added" if db.grab_reported(&item.hash) => {}
            "added" => push("stage", message),
            "staged" => push("visible", message),
            _ => push("import", message),
        }
    }
    db.notices_sync("dl:", &problems).unwrap_or_default()
}

/// One message for everything that just started needing attention.
pub fn tell(config: &AppConfig, opened: Vec<NewNotice>) {
    if opened.is_empty() {
        return;
    }
    let notifications = config.notifications.clone();
    tokio::spawn(async move {
        let title = match opened.as_slice() {
            [one] => format!("🐕 Conduit Needs Help • {}", one.title),
            many => format!("🐕 Conduit Needs Help • {} things", many.len()),
        };
        let mut lines: Vec<String> = opened.iter().take(10).map(|n| format!("• **{}**: {}", n.title, n.message)).collect();
        if opened.len() > 10 {
            lines.push(format!("…and {} more, behind the bell in Conduit", opened.len() - 10));
        }
        let zone = opened[0].zone_id.clone().filter(|z| opened.iter().all(|n| n.zone_id.as_ref() == Some(z)));
        NotificationManager::dispatch(&notifications, "error.attention", zone.as_deref(), &title, &lines.join("\n"), Some("#F59E0B")).await;
    });
}

async fn get(base: &str, key: &str, path: &str) -> Result<Value, String> {
    let res = crate::api::shared_http_client().get(format!("{base}{path}")).header("X-Api-Key", key).send().await.map_err(|e| crate::net::error_text(&e))?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    res.json().await.map_err(|e| e.to_string())
}

fn folder_query(path: &str) -> String {
    format!("/filesystem?path={}&includeFiles=true&allowFoldersWithoutTrailingSlashes=true", urlencoding::encode(&format!("{path}/")))
}

fn status_messages(r: &Value) -> String {
    let mut out: Vec<String> = Vec::new();
    for m in r["statusMessages"].as_array().into_iter().flatten() {
        for t in m["messages"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !out.iter().any(|o| o == t) {
                out.push(t.to_string());
            }
        }
    }
    if let Some(e) = r["errorMessage"].as_str().filter(|e| !e.is_empty() && out.is_empty()) {
        out.push(e.to_string());
    }
    out.join(" ")
}

fn stuck_in_queue(r: &Value) -> bool {
    let is = |k: &str, v: &str| r[k].as_str().is_some_and(|s| s.eq_ignore_ascii_case(v));
    is("trackedDownloadState", "importBlocked")
        || is("trackedDownloadState", "importFailed")
        || (is("trackedDownloadState", "importPending") && (is("trackedDownloadStatus", "warning") || is("trackedDownloadStatus", "error")))
}

fn base_name(p: &str) -> &str {
    p.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(p)
}

/// Queue entries the Arr app can't import, except Conduit's own downloads (listed already).
fn queue_problems(records: &[Value], inst: &Instance, label: &str, prefix: &str, ours: &HashSet<String>) -> Vec<NewNotice> {
    let mut seen = HashSet::new();
    records
        .iter()
        .filter(|r| stuck_in_queue(r) && !is_hidden_entry(r))
        .filter_map(|r| {
            let id = r["downloadId"].as_str().filter(|d| !d.is_empty())?;
            let title = r["title"].as_str().unwrap_or("A download");
            // A season pack has one entry per episode. A Blackhole entry for one of our downloads
            // goes by its name.
            if ours.contains(&id.to_lowercase()) || ours.contains(&title.to_lowercase()) || !seen.insert(id.to_string()) {
                return None;
            }
            let why = status_messages(r);
            Some(NewNotice {
                key: format!("{prefix}{id}"),
                kind: "queue".into(),
                title: title.into(),
                message: format!("{label} hasn't imported it: {}", if why.is_empty() { "it's waiting for a manual import." } else { &why }),
                target: Some(id.into()),
                app: Some(inst.app.key().into()),
                zone_id: inst.zone.clone(),
            })
        })
        .collect()
}

fn is_media(name: &str) -> bool {
    const EXTENSIONS: [&str; 11] = [".mkv", ".mp4", ".avi", ".m4v", ".ts", ".wmv", ".iso", ".flac", ".mp3", ".m4a", ".rar"];
    let n = name.to_ascii_lowercase();
    EXTENSIONS.iter().any(|e| n.ends_with(e))
}

/// Whether a download's folder still holds something to import. An import takes the media and can
/// leave the folder, or just its text files, behind. Subfolders count, unlisted.
fn holds_media(listing: &Value) -> bool {
    let names = |k: &str| listing[k].as_array().into_iter().flatten().filter_map(|e| e["name"].as_str()).filter(|n| !is_hidden(n)).collect::<Vec<_>>();
    !names("directories").is_empty() || names("files").into_iter().any(is_media)
}

/// Entries in a queue folder that could be downloads: folders and media files, not hidden ones.
/// Each is its path, its name, and whether it's a folder.
fn folder_entries(listing: &Value, dir: &str) -> Vec<(String, String, bool)> {
    let names = |k: &str| listing[k].as_array().cloned().unwrap_or_default();
    let dirs = names("directories").into_iter().filter(|d| d["type"].as_str().is_none_or(|t| t.eq_ignore_ascii_case("folder")));
    let files = names("files").into_iter().filter(|f| f["name"].as_str().is_some_and(is_media));
    dirs.map(|d| (d, true))
        .chain(files.map(|f| (f, false)))
        .filter_map(|(e, folder)| Some((e["name"].as_str()?.to_string(), folder)))
        .filter(|(n, _)| !is_hidden(n) && !n.is_empty())
        .map(|(n, folder)| (format!("{}/{n}", dir.trim_end_matches('/')), n, folder))
        .collect()
}

pub async fn run_attention_loop(config_mgr: ConfigManager, pool: Arc<FetcherPool>, db: Database, handle: TaskHandle) {
    let mut first_seen: HashMap<String, DateTime<Utc>> = HashMap::new();
    let mut grabs = grab_watch::Memory::default();
    let mut repairs = repair::Memory::default();
    let mut passes: u64 = 0;
    loop {
        heartbeat_sleep(&handle, INTERVAL).await;
        let config = config_mgr.get().await;
        pass(&config, &db, &mut first_seen).await;
        tell(&config, repair::pass(&config, &pool, &db, &mut repairs).await);
        tell(&config, data_check::pass(&config, &pool, &db).await);
        // After the others, so nothing is reported twice.
        tell(&config, grab_watch::pass(&config, &pool, &db, &mut grabs).await);
        passes += 1;
        if passes.is_multiple_of(700) {
            let _ = db.notices_prune(60);
            let _ = db.grab_watch_prune(30);
            let _ = db.data_checks_prune(800);
            let _ = db.notices_expire(super::quality_watch::PREFIX, 14);
            let _ = db.notices_expire(repair::DONE_PREFIX, 30);
        }
    }
}

async fn pass(config: &AppConfig, db: &Database, first_seen: &mut HashMap<String, DateTime<Utc>>) {
    let now = Utc::now();
    let items = db.dl_list_by_status(&["held", "added", "staged", "ready"]).unwrap_or_default();
    let mut ours: HashSet<String> = HashSet::new();
    for i in &items {
        ours.extend([Some(&i.hash), Some(&i.name), i.release_title.as_ref()].into_iter().flatten().map(|s| s.to_lowercase()));
        ours.extend(i.content_path.iter().chain(i.fetcher_path.iter()).map(|p| base_name(p).to_lowercase()));
    }
    // Downloads someone chose to leave alone.
    for i in db.dl_list_by_status(&["removed"]).unwrap_or_default().iter().filter(|i| i.needs_match) {
        ours.insert(i.name.to_lowercase());
        ours.extend(i.fetcher_path.iter().map(|p| base_name(p).to_lowercase()));
    }
    let mut opened = Vec::new();
    let mut queue_keys: Vec<String> = Vec::new();
    let mut file_keys: Vec<String> = Vec::new();
    for app in ArrApp::ALL {
        for i in config.arr_instances(app) {
            let inst = Instance { app, zone: i.zone_id() };
            let label = inst.label(config);
            let scope = format!("{}:{}:", app.key(), inst.zone_key());
            let (queue_prefix, file_prefix) = (format!("queue:{scope}"), format!("file:{scope}"));
            queue_keys.push(queue_prefix.clone());
            file_keys.push(file_prefix.clone());
            let base = api_base(app, i.node);
            let extra = match app {
                ArrApp::Sonarr => "&includeUnknownSeriesItems=true",
                ArrApp::Radarr => "&includeUnknownMovieItems=true",
                ArrApp::Lidarr => "&includeUnknownArtistItems=true",
            };
            // An app that can't be reached says nothing about its problems: leave them as they are.
            let queue = match get(&base, &i.node.api_key, &format!("/queue?pageSize=1000{extra}")).await {
                Ok(q) => q["records"].as_array().cloned().unwrap_or_default(),
                Err(e) => {
                    debug!("Couldn't read {label}'s queue: {e}");
                    continue;
                }
            };
            // Not announced: the Arr app's own "manual interaction" webhook already is.
            let _ = db.notices_sync(&queue_prefix, &queue_problems(&queue, &inst, &label, &queue_prefix, &ours));

            // Leftovers are for instances Conduit downloads for: a Blackhole client left on
            // looks after the folder itself.
            let Some(dc) = config.download_client(app, inst.zone.as_deref()).filter(|d| d.arr_client_id.is_some()) else { continue };
            let mut tracked = ours.clone();
            for r in &queue {
                tracked.extend([r["title"].as_str(), r["outputPath"].as_str().map(base_name)].into_iter().flatten().map(str::to_lowercase));
            }
            let mut leftovers = Vec::new();
            let mut unread = false;
            let mut present = HashSet::new();
            for dir in setup::all_queue_dirs(config, &inst) {
                let path = dc.map_path(&dir);
                let path = path.trim_end_matches('/');
                let Ok(l) = get(&base, &i.node.api_key, &folder_query(path)).await else {
                    unread = true;
                    continue;
                };
                // A missing folder comes back as its parent's listing.
                let inside = |k: &str| l[k].as_array().into_iter().flatten().all(|e| e["path"].as_str().is_none_or(|p| p.starts_with(&format!("{path}/"))));
                if !inside("directories") || !inside("files") {
                    continue;
                }
                for (full, name, folder) in folder_entries(&l, path) {
                    if tracked.contains(&name.to_lowercase()) {
                        continue;
                    }
                    let key = format!("{file_prefix}{full}");
                    present.insert(key.clone());
                    let since = *first_seen.entry(key.clone()).or_insert(now);
                    if now - since < ChronoDuration::hours(LEFTOVER_AFTER_HOURS) && !db.notice_active(&key) {
                        continue;
                    }
                    if folder {
                        match get(&base, &i.node.api_key, &folder_query(&full)).await {
                            Ok(l) if !holds_media(&l) => continue,
                            Ok(_) => {}
                            Err(_) => {
                                unread = true;
                                continue;
                            }
                        }
                    }
                    leftovers.push(NewNotice {
                        key,
                        kind: "file".into(),
                        title: name,
                        message: format!("It's in {path}, and nothing in {label}'s queue is tracking it. Import it as a movie or show, or dismiss it."),
                        target: Some(full),
                        app: Some(app.key().into()),
                        zone_id: inst.zone.clone(),
                    });
                }
            }
            leftovers.truncate(MAX_LEFTOVERS);
            if !unread {
                first_seen.retain(|k, _| !k.starts_with(&file_prefix) || present.contains(k));
            }
            if !unread {
                opened.extend(db.notices_sync(&file_prefix, &leftovers).unwrap_or_default());
            }
        }
    }
    // Problems of instances that have been removed go too.
    for n in db.notices_open().unwrap_or_default() {
        let gone = |kind: &str, keys: &[String]| n.kind == kind && !keys.iter().any(|k| n.key.starts_with(k.as_str()));
        if gone("queue", &queue_keys) || gone("file", &file_keys) {
            let _ = db.notices_sync(&n.key, &[]);
        }
    }
    tell(config, opened);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_stuck_downloads_nobody_else_lists_are_reported() {
        let inst = Instance { app: ArrApp::Radarr, zone: None };
        let blocked = |id: &str, title: &str| json!({"downloadId": id, "title": title, "trackedDownloadState": "importBlocked", "statusMessages": [{"title": "x", "messages": ["Movie title mismatch"]}]});
        let records = vec![
            blocked("Hole_1", "Fur.Fighters.2020"),
            blocked("Hole_1", "Fur.Fighters.2020"),
            blocked("ABCDEF", "Ours.2021"),
            blocked("Hole_2", "Ours.2021"),
            json!({"downloadId": "Hole_3", "title": "Fine", "trackedDownloadState": "importPending", "trackedDownloadStatus": "ok"}),
            json!({"downloadId": "Hole_4", "title": "Busy", "trackedDownloadState": "downloading"}),
            json!({"downloadId": "Hole_5", "title": "sync", "outputPath": "/queue/movieQueue/.sync", "trackedDownloadState": "importBlocked"}),
        ];
        let ours = HashSet::from(["abcdef".to_string(), "ours.2021".to_string()]);
        let got = queue_problems(&records, &inst, "Radarr", "queue:radarr:global:", &ours);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].key, "queue:radarr:global:Hole_1");
        assert!(got[0].message.contains("Movie title mismatch"));
    }

    #[test]
    fn queue_folder_entries_skip_hidden_and_other_files() {
        let l = json!({
            "directories": [{"type": "folder", "name": "A.Movie.2020", "path": "/q/A.Movie.2020/"}, {"type": "folder", "name": ".axon"}],
            "files": [{"name": "b.mkv"}, {"name": ".conduit-mark-1"}, {"name": "c.nfo"}],
        });
        let names: Vec<String> = folder_entries(&l, "/q/").into_iter().map(|(p, _, _)| p).collect();
        assert_eq!(names, ["/q/A.Movie.2020", "/q/b.mkv"]);
        assert!(holds_media(&json!({"directories": [], "files": [{"name": "a.mkv"}]})));
        assert!(!holds_media(&json!({"directories": [{"name": ".sync"}], "files": [{"name": "a.nfo"}, {"name": "._a.mkv"}]})));
    }
}
