// src/engines/pipeline.rs
use crate::config::{ArrNodeConfig, ConfigManager};
use crate::db::{ArrGrabRecord, Database};
use crate::engines::registry::{heartbeat_sleep, TaskHandle};
use crate::notify::NotificationManager;
use crate::fetcher::FetcherPool;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{error, info, warn};

/// Transmission's `TR_STAT_LOCAL_ERROR`: a problem on the daemon's own side (permissions, full
/// disk, unmounted drive, missing files, ...). Never grounds for removing anything.
const LOCAL_ERROR: i64 = 3;

/// Above this many unregistered torrents on one node in a single pass (and above
/// `MASS_FAILURE_SHARE` of its library), the tracker is the more likely problem, not the torrents.
const MASS_FAILURE_MIN: usize = 5;
const MASS_FAILURE_SHARE: f64 = 0.02;

/// Most torrents this engine may remove per node within `REMOVAL_WINDOW`. Catches faults that
/// trickle in slowly enough to stay under the mass-failure check.
const MAX_REMOVALS_PER_WINDOW: usize = 10;
const REMOVAL_WINDOW: Duration = Duration::from_secs(3600);

/// The tracker's message if it says it no longer knows this torrent. This is the only thing the
/// pipeline acts on; every other error is left for a human.
fn unregistered_reason<'a>(
    error: i64,
    error_string: &'a str,
    announce_results: impl IntoIterator<Item = &'a str>,
    unregistered: &Regex,
) -> Option<String> {
    if error == LOCAL_ERROR {
        return None;
    }
    std::iter::once(error_string)
        .chain(announce_results)
        // "404 (Not Found)" and friends mean the tracker is broken, not that it dropped the
        // torrent, and saved configs may still carry the old catch-all "not found" pattern.
        .filter(|m| !m.is_empty() && !m.to_lowercase().contains("http response"))
        .find(|m| unregistered.is_match(m))
        .map(str::to_string)
}

fn is_mass_failure(faulty: usize, total: usize) -> bool {
    faulty > MASS_FAILURE_MIN && faulty as f64 > total as f64 * MASS_FAILURE_SHARE
}

/// Records a removal if the node still has budget for one; `false` means hands off.
fn take_removal_slot(recent: &mut Vec<Instant>, now: Instant) -> bool {
    recent.retain(|t| now.duration_since(*t) < REMOVAL_WINDOW);
    if recent.len() >= MAX_REMOVALS_PER_WINDOW {
        return false;
    }
    recent.push(now);
    true
}

/// What the library currently holds for a movie or episode, relative to an unregistered torrent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LibraryFile {
    /// Nothing there, so a replacement is needed.
    Missing,
    /// It came from the unregistered torrent and has now been deleted.
    Purged,
    /// It came from another release (e.g. already upgraded) and was left alone.
    OtherRelease,
    /// Its origin could not be established, or it could not be deleted; it is still there.
    Kept,
}

impl LibraryFile {
    fn needs_search(self) -> bool {
        matches!(self, Self::Missing | Self::Purged)
    }
}

/// Reduces a release or file name to its letters and digits, so "A.B-GRP.mkv" equals "a b-grp".
fn release_key(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    let stem = [".mkv", ".mp4", ".avi", ".m4v", ".ts"]
        .iter()
        .find_map(|ext| lower.strip_suffix(ext))
        .unwrap_or(&lower);
    stem.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The identities under which Sonarr/Radarr may know an unregistered torrent.
struct DeadRelease {
    names: Vec<String>,
    download_ids: Vec<String>,
}

impl DeadRelease {
    /// `None` if the grab record is not for this torrent: the lookup also matches on plain titles,
    /// which can return the record of a different release of the same movie or show.
    fn new(hash: &str, torrent_name: &str, grab: &ArrGrabRecord) -> Option<Self> {
        let name = release_key(torrent_name);
        let grab_names = [release_key(&grab.release_title), release_key(&grab.scene_name)];
        let grab_id = grab.download_id.as_deref().unwrap_or("").to_lowercase();
        let hash = hash.to_lowercase();

        let same_hash = !hash.is_empty() && grab_id == hash;
        let same_name = !name.is_empty() && grab_names.contains(&name);
        if !same_hash && !same_name {
            return None;
        }
        let [title, scene] = grab_names;
        Some(Self {
            names: [name, title, scene].into_iter().filter(|n| !n.is_empty()).collect(),
            download_ids: [hash, grab_id].into_iter().filter(|i| !i.is_empty()).collect(),
        })
    }

    /// Whether a library file came from this release: `None` when nothing recorded says either way.
    /// `history` holds the item's import events, newest first.
    fn produced(&self, file: &Value, history: &[Value]) -> Option<bool> {
        let file_id = file.get("id").and_then(Value::as_i64);
        let path = text(file, "path");
        let size = file.get("size").and_then(Value::as_i64);

        let scene = release_key(text(file, "sceneName"));
        let data = |r: &Value, key: &str| r.get("data").map(|d| text(d, key).to_string()).unwrap_or_default();
        let number = |r: &Value, key: &str| data(r, key).parse::<i64>().ok();

        // A rescan gives the same file a new id, and old events have no id at all, hence the
        // fallbacks. The path alone proves nothing: releases are usually renamed to the same one.
        let import = history
            .iter()
            .find(|r| file_id.is_some() && number(r, "fileId") == file_id)
            .or_else(|| {
                history.iter().find(|r| {
                    !path.is_empty() && data(r, "importedPath") == path && size.is_some() && number(r, "size") == size
                })
            })
            .or_else(|| history.iter().find(|r| !scene.is_empty() && release_key(text(r, "sourceTitle")) == scene));

        let mut origins = vec![text(file, "sceneName")];
        origins.extend(text(file, "originalFilePath").split(['/', '\\']));
        if let Some(record) = import {
            let id = text(record, "downloadId").to_lowercase();
            if self.download_ids.contains(&id) {
                return Some(true);
            }
            origins.push(text(record, "sourceTitle"));
            if let Some(data) = record.get("data") {
                // Season packs are only recognizable by the folder the episode was imported from.
                origins.extend(text(data, "droppedPath").split(['/', '\\']));
            }
        }

        let mut origins = origins.into_iter().map(release_key).filter(|o| !o.is_empty()).peekable();
        origins.peek()?;
        Some(origins.any(|o| self.names.contains(&o)))
    }
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

async fn arr_get(client: &reqwest::Client, node: &ArrNodeConfig, path: &str) -> Option<Value> {
    let url = format!("{}/api/v3/{}", node.base_url.trim_end_matches('/'), path);
    let res = client.get(&url).header("X-Api-Key", &node.api_key).send().await.ok()?;
    res.error_for_status().ok()?.json().await.ok()
}

/// Deletes the library file of a movie (`"movie"`) or episode (`"episode"`) so the quality cutoff
/// allows a new search, but only if that file came from the unregistered release.
async fn purge_own_library_file(
    client: &reqwest::Client,
    node: &ArrNodeConfig,
    kind: &str,
    item_id: i64,
    dead: &DeadRelease,
) -> LibraryFile {
    let Some(item) = arr_get(client, node, &format!("{kind}/{item_id}")).await else {
        warn!("MediaReplacer could not look up {} #{} on '{}'; leaving its library file alone", kind, item_id, node.name);
        return LibraryFile::Kept;
    };
    match item.get("hasFile").and_then(Value::as_bool) {
        Some(false) => return LibraryFile::Missing,
        Some(true) => {}
        None => return LibraryFile::Kept,
    }
    let Some(file_id) = item.get(format!("{kind}FileId")).and_then(Value::as_i64).filter(|id| *id > 0) else {
        return LibraryFile::Kept;
    };
    let Some(file) = arr_get(client, node, &format!("{kind}file/{file_id}")).await else {
        warn!("MediaReplacer could not look up {}File #{} on '{}'; leaving it alone", kind, file_id, node.name);
        return LibraryFile::Kept;
    };

    // 3 = downloadFolderImported, in both apps.
    let history_path = if kind == "movie" {
        format!("history/movie?movieId={item_id}&eventType=3")
    } else {
        format!("history?episodeId={item_id}&eventType=3&pageSize=100&sortKey=date&sortDirection=descending")
    };
    let history = arr_get(client, node, &history_path).await.unwrap_or_default();
    let records = history.get("records").unwrap_or(&history).as_array().cloned().unwrap_or_default();

    match dead.produced(&file, &records) {
        Some(true) => {}
        Some(false) => {
            info!("MediaReplacer kept {}File #{}: it came from a different release", kind, file_id);
            return LibraryFile::OtherRelease;
        }
        None => {
            info!("MediaReplacer kept {}File #{}: no record of which release it came from", kind, file_id);
            return LibraryFile::Kept;
        }
    }

    let url = format!("{}/api/v3/{kind}file/{file_id}", node.base_url.trim_end_matches('/'));
    match client.delete(&url).header("X-Api-Key", &node.api_key).send().await {
        Ok(res) if res.status().is_success() => {
            info!("MediaReplacer purged {}File #{} of the unregistered release to clear quality cutoff lock", kind, file_id);
            LibraryFile::Purged
        }
        Ok(res) => {
            warn!("MediaReplacer could not delete {}File #{}: status {}", kind, file_id, res.status());
            LibraryFile::Kept
        }
        Err(e) => {
            warn!("MediaReplacer could not delete {}File #{}: {}", kind, file_id, e);
            LibraryFile::Kept
        }
    }
}

pub async fn run_pipeline_loop(
    config_mgr: ConfigManager,
    fetcher_pool: Arc<FetcherPool>,
    db: Database,
    handle: TaskHandle,
) {
    info!("Starting Error Pipeline & MediaReplacer Engine");
    let _ = db.log_event("pipeline", "info", "🐕 Error Pipeline & MediaReplacer Engine started", None);

    let mut recent_removals: HashMap<String, Vec<Instant>> = HashMap::new();
    // Nodes already reported as halted, so each incident alerts once rather than every tick.
    let mut halted_nodes: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut checked_enrichment_hashes: std::collections::HashSet<String> = std::collections::HashSet::new();
    // Cache the compiled unregistered-error regex and only rebuild it when the configured
    // pattern actually changes, rather than recompiling on every 30s tick.
    let mut cached_pattern: Option<String> = None;
    let mut cached_regex: Option<Regex> = None;

    // Built once, reused for every MediaReplacer re-search command below — previously this was
    // `reqwest::Client::new()` rebuilt per broken torrent found, with no timeout at all, so a
    // dead Sonarr/Radarr could hang this whole engine loop indefinitely.
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_default();

    loop {
        heartbeat_sleep(&handle, Duration::from_secs(30)).await;

        let config = config_mgr.get().await;
        if !config.rule_pipeline.enabled {
            continue;
        }

        let pattern = &config.rule_pipeline.unregistered_pattern;
        if cached_pattern.as_deref() != Some(pattern.as_str()) {
            match Regex::new(&format!("(?i){}", pattern)) {
                Ok(r) => {
                    cached_regex = Some(r);
                    cached_pattern = Some(pattern.clone());
                }
                Err(e) => {
                    warn!("Invalid pipeline error regex '{}': {}", pattern, e);
                    cached_regex = None;
                    cached_pattern = None;
                    continue;
                }
            }
        }
        let regex = match &cached_regex {
            Some(r) => r,
            None => continue,
        };

        let torrents = fetcher_pool.get_torrents(None, None, None);

        // 0. Auto-enrich ONLY actively downloading or recently added intake torrents (last 15m) that haven't been checked yet
        let now_ts = chrono::Utc::now().timestamp();
        let mut candidates = Vec::new();
        for t in &torrents {
            let is_recent_or_downloading = (now_ts - t.added_date) < 900 || t.percent_done < 1.0;
            if is_recent_or_downloading && !checked_enrichment_hashes.contains(&t.hash_string) {
                checked_enrichment_hashes.insert(t.hash_string.clone());
                candidates.push(t.clone());
                if candidates.len() >= 2 {
                    break;
                }
            }
        }

        if checked_enrichment_hashes.len() > 10000 {
            checked_enrichment_hashes.clear();
        }

        if !candidates.is_empty() {
            let config_clone = config.clone();
            let db_clone = db.clone();
            tokio::spawn(async move {
                for t in candidates {
                    let exists = db_clone.find_arr_grab_by_hash_or_name(&t.hash_string, &t.name).ok().flatten().is_some();
                    if !exists {
                        let _ = crate::api::torrent_routes::perform_enrichment_for_torrent(
                            &config_clone,
                            &db_clone,
                            &t.name,
                            &t.hash_string,
                            &t.node,
                            t.total_size,
                        ).await;
                    }
                }
            });
        }

        let mut totals: HashMap<String, usize> = HashMap::new();
        let mut unregistered: HashMap<String, usize> = HashMap::new();
        let mut matched = Vec::new();
        for t in torrents {
            *totals.entry(t.node.clone()).or_default() += 1;
            let announces = t.tracker_stats.iter().map(|ts| ts.last_announce_result.as_str());
            if let Some(reason) = unregistered_reason(t.error, &t.error_string, announces, regex) {
                *unregistered.entry(t.node.clone()).or_default() += 1;
                matched.push((t, reason));
            }
        }

        let mut halted_now: HashMap<String, String> = HashMap::new();
        for (node, count) in &unregistered {
            let total = totals.get(node).copied().unwrap_or(0);
            if is_mass_failure(*count, total) {
                let sample = matched
                    .iter()
                    .find(|(t, _)| &t.node == node)
                    .map(|(_, reason)| reason.clone())
                    .unwrap_or_default();
                halted_now.insert(node.clone(), format!("{count} of {total} torrents were reported unregistered at once (e.g. _{sample}_)"));
            }
        }

        for (t, error_reason) in matched {
            if halted_now.contains_key(&t.node) {
                continue;
            }
            if !take_removal_slot(recent_removals.entry(t.node.clone()).or_default(), Instant::now()) {
                halted_now.insert(
                    t.node.clone(),
                    format!("{MAX_REMOVALS_PER_WINDOW} torrents were already removed in the last hour"),
                );
                continue;
            }

            warn!(
                "Pipeline resolving unregistered torrent: '{}' on node '{}' (Reason: {})",
                t.name, t.node, error_reason
            );

            // 1. Check if we have a grab record to trigger MediaReplacer in Sonarr / Radarr / Lidarr
            let mut re_searched = false;
            let mut library: Vec<LibraryFile> = Vec::new();
            if config.rule_pipeline.auto_trigger_media_replacer {
                let grab = db.find_arr_grab_by_hash_or_name(&t.hash_string, &t.name).ok().flatten();
                let dead = grab.as_ref().and_then(|g| DeadRelease::new(&t.hash_string, &t.name, g));
                if grab.as_ref().is_none_or(|g| g.item_type != "music" && dead.is_none()) {
                    info!("MediaReplacer has no grab record for '{}'; removing the torrent without searching for a replacement", t.name);
                }
                if let Some(grab) = grab {
                    if let ("series", Some(dead)) = (grab.item_type.as_str(), &dead) {
                        if let Some(ref primary) = config.sonarr.primary {
                            let ep_ids: Vec<i64> = grab.episode_ids
                                .as_deref()
                                .and_then(|s| serde_json::from_str(s).ok())
                                .unwrap_or_default();

                            // Step 1: Find in Sonarr Queue, Blocklist release, and delete queue item
                            let queue_url = format!("{}/api/v3/queue?pageSize=1000&includeUnknownSeriesItems=true", primary.base_url.trim_end_matches('/'));
                            if let Ok(res) = client.get(&queue_url).header("X-Api-Key", &primary.api_key).send().await {
                                if let Ok(queue_json) = res.json::<serde_json::Value>().await {
                                    let records = queue_json.get("records").and_then(|r| r.as_array()).or_else(|| queue_json.as_array());
                                    if let Some(recs) = records {
                                        for item in recs {
                                            let item_id = item.get("id").and_then(|v| v.as_i64());
                                            let download_id = item.get("downloadId").and_then(|v| v.as_str()).unwrap_or("");
                                            let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("");

                                            let matches_hash = !t.hash_string.is_empty() && download_id.to_lowercase().contains(&t.hash_string.to_lowercase());
                                            let matches_grab_dl = grab.download_id.as_deref().map(|d| download_id.eq_ignore_ascii_case(d)).unwrap_or(false);
                                            let matches_name = !t.name.is_empty() && title.eq_ignore_ascii_case(&t.name);
                                            let matches_grab_title = title.eq_ignore_ascii_case(&grab.release_title);

                                            if let (true, Some(q_id)) = (matches_hash || matches_grab_dl || matches_name || matches_grab_title, item_id) {
                                                let del_url = format!("{}/api/v3/queue/{}?removeFromClient=false&blocklist=true&skipRedownload=false", primary.base_url.trim_end_matches('/'), q_id);
                                                if let Ok(del_res) = client.delete(&del_url).header("X-Api-Key", &primary.api_key).send().await {
                                                    if del_res.status().is_success() {
                                                        info!("MediaReplacer blocklisted dead release and purged item #{} from Sonarr queue", q_id);
                                                        re_searched = true;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Step 2: Purge the files this release produced, and search only for episodes left without one
                            let mut search_ids = Vec::new();
                            for ep_id in &ep_ids {
                                let state = purge_own_library_file(&client, primary, "episode", *ep_id, dead).await;
                                if state.needs_search() {
                                    search_ids.push(*ep_id);
                                }
                                library.push(state);
                            }

                            // Step 3: Trigger Explicit Re-Search Command
                            let cmd_url = format!("{}/api/v3/command", primary.base_url.trim_end_matches('/'));
                            let cmd_body = if !search_ids.is_empty() {
                                json!({ "name": "EpisodeSearch", "episodeIds": search_ids })
                            } else if !ep_ids.is_empty() {
                                json!({})
                            } else if let Some(series_id) = grab.series_id {
                                json!({ "name": "SeriesSearch", "seriesId": series_id })
                            } else {
                                json!({})
                            };

                            if cmd_body.get("name").is_some() {
                                match client.post(&cmd_url)
                                    .header("X-Api-Key", &primary.api_key)
                                    .json(&cmd_body)
                                    .send()
                                    .await
                                {
                                    Ok(res) if res.status().is_success() => {
                                        info!("Successfully triggered Sonarr MediaReplacer search for '{}'", grab.release_title);
                                        let _ = db.mark_grab_status(&grab.id, "replaced", true);
                                        re_searched = true;
                                    }
                                    Ok(res) => {
                                        warn!("Sonarr MediaReplacer command returned status {}", res.status());
                                    }
                                    Err(e) => {
                                        error!("Failed to contact Sonarr primary for MediaReplacer: {}", e);
                                    }
                                }
                            }
                        }
                    } else if let ("movie", Some(dead)) = (grab.item_type.as_str(), &dead) {
                        if let Some(ref primary) = config.radarr.primary {
                            if let Some(movie_id) = grab.movie_id {
                                // Step 1: Find in Radarr Queue, Blocklist release, and delete queue item
                                let queue_url = format!("{}/api/v3/queue?pageSize=1000", primary.base_url.trim_end_matches('/'));
                                if let Ok(res) = client.get(&queue_url).header("X-Api-Key", &primary.api_key).send().await {
                                    if let Ok(queue_json) = res.json::<serde_json::Value>().await {
                                        let records = queue_json.get("records").and_then(|r| r.as_array()).or_else(|| queue_json.as_array());
                                        if let Some(recs) = records {
                                            for item in recs {
                                                let item_id = item.get("id").and_then(|v| v.as_i64());
                                                let download_id = item.get("downloadId").and_then(|v| v.as_str()).unwrap_or("");
                                                let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("");

                                                let matches_hash = !t.hash_string.is_empty() && download_id.to_lowercase().contains(&t.hash_string.to_lowercase());
                                                let matches_grab_dl = grab.download_id.as_deref().map(|d| download_id.eq_ignore_ascii_case(d)).unwrap_or(false);
                                                let matches_name = !t.name.is_empty() && title.eq_ignore_ascii_case(&t.name);
                                                let matches_grab_title = title.eq_ignore_ascii_case(&grab.release_title);

                                                if let (true, Some(q_id)) = (matches_hash || matches_grab_dl || matches_name || matches_grab_title, item_id) {
                                                    let del_url = format!("{}/api/v3/queue/{}?removeFromClient=false&blocklist=true&skipRedownload=false", primary.base_url.trim_end_matches('/'), q_id);
                                                    if let Ok(del_res) = client.delete(&del_url).header("X-Api-Key", &primary.api_key).send().await {
                                                        if del_res.status().is_success() {
                                                            info!("MediaReplacer blocklisted dead release and purged item #{} from Radarr queue", q_id);
                                                            re_searched = true;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // Step 2: Purge the library file, if this release produced it
                                let state = purge_own_library_file(&client, primary, "movie", movie_id, dead).await;
                                library.push(state);

                                // Step 3: Trigger Explicit MoviesSearch
                                let cmd_url = format!("{}/api/v3/command", primary.base_url.trim_end_matches('/'));
                                let cmd_body = json!({ "name": "MoviesSearch", "movieIds": [movie_id] });

                                if state.needs_search() {
                                    match client.post(&cmd_url)
                                        .header("X-Api-Key", &primary.api_key)
                                        .json(&cmd_body)
                                        .send()
                                        .await
                                    {
                                        Ok(res) if res.status().is_success() => {
                                            info!("Successfully triggered Radarr MediaReplacer search for '{}'", grab.release_title);
                                            let _ = db.mark_grab_status(&grab.id, "replaced", true);
                                            re_searched = true;
                                        }
                                        Ok(res) => {
                                            warn!("Radarr MediaReplacer command returned status {}", res.status());
                                        }
                                        Err(e) => {
                                            error!("Failed to contact Radarr primary for MediaReplacer: {}", e);
                                        }
                                    }
                                }
                            }
                        }
                    } else if grab.item_type == "music" {
                        if let Some(ref primary) = config.lidarr.primary {
                            // Step 1: Find in Lidarr Queue, Blocklist release, and delete queue item
                            let queue_url = format!("{}/api/v1/queue?pageSize=1000", primary.base_url.trim_end_matches('/'));
                            if let Ok(res) = client.get(&queue_url).header("X-Api-Key", &primary.api_key).send().await {
                                if let Ok(queue_json) = res.json::<serde_json::Value>().await {
                                    let records = queue_json.get("records").and_then(|r| r.as_array()).or_else(|| queue_json.as_array());
                                    if let Some(recs) = records {
                                        for item in recs {
                                            let item_id = item.get("id").and_then(|v| v.as_i64());
                                            let download_id = item.get("downloadId").and_then(|v| v.as_str()).unwrap_or("");
                                            let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("");

                                            let matches_hash = !t.hash_string.is_empty() && download_id.to_lowercase().contains(&t.hash_string.to_lowercase());
                                            let matches_grab_dl = grab.download_id.as_deref().map(|d| download_id.eq_ignore_ascii_case(d)).unwrap_or(false);
                                            let matches_name = !t.name.is_empty() && title.eq_ignore_ascii_case(&t.name);
                                            let matches_grab_title = title.eq_ignore_ascii_case(&grab.release_title);

                                            if let (true, Some(q_id)) = (matches_hash || matches_grab_dl || matches_name || matches_grab_title, item_id) {
                                                let del_url = format!("{}/api/v1/queue/{}?removeFromClient=false&blocklist=true&skipRedownload=false", primary.base_url.trim_end_matches('/'), q_id);
                                                if let Ok(del_res) = client.delete(&del_url).header("X-Api-Key", &primary.api_key).send().await {
                                                    if del_res.status().is_success() {
                                                        info!("MediaReplacer blocklisted dead release and purged item #{} from Lidarr queue", q_id);
                                                        re_searched = true;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Step 2: Trigger Explicit AlbumSearch or ArtistSearch
                            let cmd_url = format!("{}/api/v1/command", primary.base_url.trim_end_matches('/'));
                            let cmd_body = if let Some(album_id) = grab.album_id {
                                json!({ "name": "AlbumSearch", "albumIds": [album_id] })
                            } else if let Some(artist_id) = grab.artist_id {
                                json!({ "name": "ArtistSearch", "artistId": artist_id })
                            } else {
                                json!({})
                            };

                            if cmd_body.get("name").is_some() {
                                match client.post(&cmd_url)
                                    .header("X-Api-Key", &primary.api_key)
                                    .json(&cmd_body)
                                    .send()
                                    .await
                                {
                                    Ok(res) if res.status().is_success() => {
                                        info!("Successfully triggered Lidarr MediaReplacer search for '{}'", grab.release_title);
                                        let _ = db.mark_grab_status(&grab.id, "replaced", true);
                                        re_searched = true;
                                    }
                                    Ok(res) => {
                                        warn!("Lidarr MediaReplacer command returned status {}", res.status());
                                    }
                                    Err(e) => {
                                        error!("Failed to contact Lidarr primary for MediaReplacer: {}", e);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // 2. Auto-delete from the fetcher if enabled
            if config.rule_pipeline.auto_delete_unregistered {
                info!("Auto-removing broken/dead torrent '{}' from node '{}'", t.name, t.node);
                if let Some(client) = fetcher_pool.get_client(&t.node) {
                    let _ = client.remove_torrents(&[t.id], false).await;
                }

                let library_note = if library.contains(&LibraryFile::Kept) {
                    "\nSome library files were kept because Conduit could not confirm they came from this torrent, or could not delete them."
                } else if library.contains(&LibraryFile::OtherRelease) {
                    "\nThe library already has a different release, so that file was kept."
                } else {
                    ""
                };

                let msg = if re_searched {
                    format!(
                        "🔄 **MediaReplacer Activated**: Torrent `{}` on `{}` was trumped/unregistered (_{}_).\nPurged dead torrent and triggered automated re-search in Sonarr/Radarr.{library_note}",
                        t.name, t.node, error_reason
                    )
                } else {
                    format!(
                        "🗑️ **Error Pipeline**: Torrent `{}` on `{}` was unregistered (_{}_) and auto-purged.{library_note}",
                        t.name, t.node, error_reason
                    )
                };

                NotificationManager::dispatch(&config.notifications, "torrent.error_fixed", None, "Conduit Self-Healing Alert", &msg, Some("#e63946")).await;
                let _ = db.log_event(
                    "pipeline_error_fixed",
                    "warn",
                    &format!("Auto-resolved broken torrent '{}' on '{}' (reason: {})", t.name, t.node, error_reason),
                    None,
                );
            }
        }

        for (node, why) in &halted_now {
            if halted_nodes.insert(node.clone()) {
                warn!("Error pipeline halted for node '{}': {}", node, why);
                let msg = format!(
                    "🛑 **Error Pipeline Halted**: node `{node}`: {why}.\nNothing more will be removed there until this clears. Check whether the tracker is having problems."
                );
                NotificationManager::dispatch(&config.notifications, "torrent.error_fixed", None, "Conduit Self-Healing Halted", &msg, Some("#e63946")).await;
                let _ = db.log_event("pipeline_halted", "error", &format!("Error pipeline halted for '{node}': {why}"), None);
            }
        }
        halted_nodes.retain(|n| halted_now.contains_key(n));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(error: i64, msg: &str, announces: &[&str]) -> Option<String> {
        let re = Regex::new(&crate::config::RulePipelineConfig::default().unregistered_pattern).unwrap();
        unregistered_reason(error, msg, announces.iter().copied(), &re)
    }

    #[test]
    fn local_errors_are_never_acted_on() {
        for msg in [
            "Unable to save resume file: Permission denied",
            "No data found! Ensure your drives are connected or use \"Set Location\".",
            "Please verify local data",
            "No space left on device",
            "File not found",
            "",
        ] {
            assert_eq!(reason(3, msg, &[]), None, "{msg}");
            assert_eq!(reason(0, msg, &[]), None, "{msg}");
        }
        // Not even when a tracker complains at the same time.
        assert_eq!(reason(3, "Permission denied", &["Unregistered torrent"]), None);
    }

    #[test]
    fn unregistered_torrents_are_recognized() {
        assert!(reason(2, "Unregistered torrent: Trump: Superior Source", &[]).is_some());
        assert!(reason(0, "", &["Success", "Torrent not registered with this tracker"]).is_some());
        assert_eq!(reason(0, "", &["Success"]), None);
    }

    #[test]
    fn tracker_outages_are_not_unregistered() {
        let outage = "Tracker HTTP response 404 (Not Found)";
        assert_eq!(reason(2, outage, &["Could not connect to tracker"]), None);
        let old_saved_pattern = Regex::new("(?i)unregistered|torrent deleted|not found").unwrap();
        assert_eq!(unregistered_reason(2, outage, [outage], &old_saved_pattern), None);
    }

    #[test]
    fn many_failures_at_once_halt_the_node() {
        assert!(is_mass_failure(957, 957));
        assert!(is_mass_failure(50, 50));
        assert!(is_mass_failure(40, 1349));
        assert!(!is_mass_failure(3, 3), "a tiny library can legitimately lose a few");
        assert!(!is_mass_failure(10, 1349));
    }

    #[test]
    fn removals_are_capped_per_hour() {
        let (mut recent, now) = (Vec::new(), Instant::now());
        for _ in 0..MAX_REMOVALS_PER_WINDOW {
            assert!(take_removal_slot(&mut recent, now));
        }
        assert!(!take_removal_slot(&mut recent, now));
        assert!(take_removal_slot(&mut recent, now + REMOVAL_WINDOW));
    }

    const DEAD: &str = "Some.Movie.2026.720p.WEB-DL.H.264-OLD";
    const NEWER: &str = "Some.Movie.2026.1080p.BluRay.x264-NEW";

    fn grab(release: &str, download_id: Option<&str>) -> ArrGrabRecord {
        serde_json::from_value(json!({
            "id": "g1", "scene_name": release, "release_title": release, "event_type": "Grab",
            "item_type": "movie", "movie_id": 7, "download_id": download_id, "status": "imported",
            "re_searched": false, "re_search_count": 0, "payload_json": "{}",
            "created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T00:00:00Z",
        }))
        .unwrap()
    }

    fn dead() -> DeadRelease {
        DeadRelease::new("abc123", &format!("{DEAD}.mkv"), &grab(DEAD, None)).unwrap()
    }

    fn import(file_id: &str, release: &str) -> Value {
        json!({
            "sourceTitle": release,
            "downloadId": format!("client_{release}.mkv_639"),
            "data": {
                "fileId": file_id, "size": "500", "importedPath": "/movies/Some Movie/Some Movie.mkv",
                "droppedPath": format!("/queue/{release}.mkv"),
            },
        })
    }

    fn file(scene: Option<&str>) -> Value {
        json!({ "id": 10, "size": 500, "path": "/movies/Some Movie/Some Movie.mkv", "sceneName": scene })
    }

    #[test]
    fn library_file_origin_is_recognized() {
        assert_eq!(dead().produced(&file(Some(DEAD)), &[]), Some(true));
        assert_eq!(dead().produced(&file(Some(NEWER)), &[]), Some(false));
        // No name on the file itself: the import event decides.
        assert_eq!(dead().produced(&file(None), &[import("10", NEWER), import("9", DEAD)]), Some(false));
        assert_eq!(dead().produced(&file(None), &[import("10", DEAD)]), Some(true));
        // Rescanned file: new id, same path and size.
        assert_eq!(dead().produced(&file(None), &[import("9", DEAD)]), Some(true));
    }

    #[test]
    fn unknown_library_file_origin_is_not_guessed() {
        assert_eq!(dead().produced(&file(None), &[]), None);
        // Releases share a library path, so a matching path with another size proves nothing.
        let mut other = file(None);
        other["size"] = json!(999);
        assert_eq!(dead().produced(&other, &[import("9", DEAD)]), None);
    }

    #[test]
    fn season_pack_episode_is_recognized_by_its_folder() {
        let pack = "Some.Show.S01.1080p.WEB-DL-GRP";
        let dead = DeadRelease::new("abc123", pack, &grab(pack, None)).unwrap();
        let mut record = import("10", "Some.Show.S01E02.1080p.WEB-DL-GRP");
        record["data"]["droppedPath"] = json!(format!("/queue/{pack}/Some.Show.S01E02.1080p.WEB-DL-GRP.mkv"));
        let episode = file(Some("Some.Show.S01E02.1080p.WEB-DL-GRP"));
        assert_eq!(dead.produced(&episode, &[record.clone()]), Some(true));
        // Events from older Sonarr versions carry neither file id nor size.
        record["data"].as_object_mut().unwrap().retain(|k, _| k == "droppedPath");
        assert_eq!(dead.produced(&episode, &[record]), Some(true));
    }

    #[test]
    fn grab_record_of_another_release_is_rejected() {
        assert!(DeadRelease::new("abc123", "Some Movie", &grab(NEWER, None)).is_none());
        assert!(DeadRelease::new("abc123", DEAD, &grab(NEWER, Some("def456"))).is_none());
        assert!(DeadRelease::new("ABC123", "renamed", &grab(DEAD, Some("abc123"))).is_some());
    }

    /// Runs the purge against a stand-in Radarr; returns the outcome and whether it was asked to delete.
    async fn purge_against(movie: Value, movie_file: Option<Value>) -> (LibraryFile, bool) {
        use axum::{http::StatusCode, routing::get, Json, Router};
        use std::sync::atomic::{AtomicBool, Ordering};
        let deleted = Arc::new(AtomicBool::new(false));
        let flag = deleted.clone();
        let app = Router::new()
            .route("/api/v3/movie/7", get(move || async move { Json(movie) }))
            .route("/api/v3/history/movie", get(|| async { Json(json!([])) }))
            .route(
                "/api/v3/moviefile/10",
                get(move || async move { movie_file.map(Json).ok_or(StatusCode::INTERNAL_SERVER_ERROR) })
                    .delete(move || async move { flag.store(true, Ordering::SeqCst) }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let node: ArrNodeConfig = serde_json::from_value(json!({
            "name": "radarr", "base_url": format!("http://{}/", listener.local_addr().unwrap()), "api_key": "k",
        }))
        .unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = purge_own_library_file(&reqwest::Client::new(), &node, "movie", 7, &dead()).await;
        (state, deleted.load(Ordering::SeqCst))
    }

    #[tokio::test]
    async fn only_the_unregistered_release_is_deleted_from_the_library() {
        let with_file = json!({ "hasFile": true, "movieFileId": 10 });
        assert_eq!(purge_against(with_file.clone(), Some(file(Some(DEAD)))).await, (LibraryFile::Purged, true));
        assert_eq!(purge_against(with_file.clone(), Some(file(Some(NEWER)))).await, (LibraryFile::OtherRelease, false));
        assert_eq!(purge_against(with_file.clone(), Some(file(None))).await, (LibraryFile::Kept, false));
        assert_eq!(purge_against(with_file, None).await, (LibraryFile::Kept, false), "lookup failed");
        assert_eq!(purge_against(json!({ "hasFile": false }), None).await, (LibraryFile::Missing, false));
    }
}
