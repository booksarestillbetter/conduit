// src/engines/pipeline.rs
use crate::config::{ArrApp, ConfigManager};
use crate::db::{ArrGrabRecord, Database};
use crate::engines::registry::{heartbeat_sleep, TaskHandle};
use crate::notify::NotificationManager;
use crate::fetcher::FetcherPool;
use regex::Regex;
use serde_json::json;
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

/// Reduces a release or file name to its letters and digits, so "A.B-GRP.mkv" equals "a b-grp".
fn release_key(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    let stem = [".mkv", ".mp4", ".avi", ".m4v", ".ts"]
        .iter()
        .find_map(|ext| lower.strip_suffix(ext))
        .unwrap_or(&lower);
    stem.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Whether a grab record is for this torrent. The lookup also matches on plain titles, which can
/// return the record of a different release of the same movie or show.
fn is_grab_for(hash: &str, torrent_name: &str, grab: &ArrGrabRecord) -> bool {
    let same_hash = !hash.is_empty() && grab.download_id.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(hash));
    let name = release_key(torrent_name);
    same_hash || (!name.is_empty() && [&grab.release_title, &grab.scene_name].into_iter().any(|n| release_key(n) == name))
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
        let mut name_counts: HashMap<String, usize> = HashMap::new();
        for t in torrents {
            *totals.entry(t.node.clone()).or_default() += 1;
            *name_counts.entry(t.name.clone()).or_default() += 1;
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
            if config.rule_pipeline.auto_trigger_media_replacer {
                let grab = db.find_arr_grab_by_hash_or_name(&t.hash_string, &t.name).ok().flatten();
                let grab = grab.filter(|g| g.item_type == "music" || is_grab_for(&t.hash_string, &t.name, g));
                if grab.is_none() {
                    info!("MediaReplacer has no grab record for '{}'; not searching for a replacement", t.name);
                }
                // Library files are never touched here: Sonarr/Radarr replace them on their own when
                // they import something better.
                if let Some(grab) = grab {
                    if grab.item_type == "series" {
                        if let Some(primary) = config.arr_for_zone(ArrApp::Sonarr, grab.zone_id.as_deref()) {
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

                            // Step 2: Trigger Explicit Re-Search Command
                            let cmd_url = format!("{}/api/v3/command", primary.base_url.trim_end_matches('/'));
                            let cmd_body = if !ep_ids.is_empty() {
                                json!({ "name": "EpisodeSearch", "episodeIds": ep_ids })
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
                    } else if grab.item_type == "movie" {
                        if let Some(primary) = config.arr_for_zone(ArrApp::Radarr, grab.zone_id.as_deref()) {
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

                                // Step 2: Trigger Explicit MoviesSearch
                                let cmd_url = format!("{}/api/v3/command", primary.base_url.trim_end_matches('/'));
                                let cmd_body = json!({ "name": "MoviesSearch", "movieIds": [movie_id] });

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
                    } else if grab.item_type == "music" {
                        if let Some(primary) = config.arr_for_zone(ArrApp::Lidarr, grab.zone_id.as_deref()) {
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
                // A cross-seed of the same release usually shares its files, so those must stay.
                let delete_data = name_counts.get(&t.name).copied().unwrap_or(0) <= 1;
                info!(
                    "Auto-removing broken/dead torrent '{}' from node '{}' ({})",
                    t.name,
                    t.node,
                    if delete_data { "with its downloaded data" } else { "keeping data another torrent may share" }
                );
                let Some(fetcher) = fetcher_pool.get_client(&t.node) else { continue };
                if let Err(e) = fetcher.remove_torrents(&[t.id], delete_data).await {
                    warn!("Could not remove torrent '{}' from node '{}': {}", t.name, t.node, e);
                    continue;
                }

                let msg = if re_searched {
                    format!(
                        "🔄 **MediaReplacer Activated**: Torrent `{}` on `{}` was trumped/unregistered (_{}_).\nRemoved it from the fetcher and asked Sonarr/Radarr to search for a replacement. Your library was not changed.",
                        t.name, t.node, error_reason
                    )
                } else {
                    format!(
                        "🗑️ **Error Pipeline**: Torrent `{}` on `{}` was unregistered (_{}_) and auto-purged.",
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

    #[test]
    fn grab_record_must_be_for_this_torrent() {
        let grab = |release: &str, download_id: Option<&str>| -> ArrGrabRecord {
            serde_json::from_value(json!({
                "id": "g1", "scene_name": release, "release_title": release, "event_type": "Grab",
                "item_type": "movie", "movie_id": 7, "download_id": download_id, "status": "imported",
                "re_searched": false, "re_search_count": 0, "payload_json": "{}",
                "created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T00:00:00Z",
            }))
            .unwrap()
        };
        const OLD: &str = "Some.Movie.2026.720p.WEB-DL.H.264-OLD";
        const NEW: &str = "Some.Movie.2026.1080p.BluRay.x264-NEW";
        assert!(is_grab_for("abc123", &format!("{OLD}.mkv"), &grab(OLD, None)));
        assert!(is_grab_for("ABC123", "renamed", &grab(OLD, Some("abc123"))));
        assert!(!is_grab_for("abc123", "Some Movie", &grab(NEW, None)));
        assert!(!is_grab_for("abc123", OLD, &grab(NEW, Some("def456"))));
        assert!(!is_grab_for("", "", &grab(NEW, Some(""))));
    }

    /// Conduit must never delete media from the Sonarr/Radarr library.
    #[test]
    fn no_code_path_deletes_library_files() {
        fn scan(dir: &std::path::Path, hits: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    scan(&path, hits);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let source = std::fs::read_to_string(&path).unwrap().to_lowercase();
                    for endpoint in ["movie", "episode", "track"].map(|kind| format!("/{kind}file")) {
                        if source.contains(&endpoint) {
                            hits.push(format!("{} uses {endpoint}", path.display()));
                        }
                    }
                }
            }
        }
        let mut hits = Vec::new();
        scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut hits);
        assert!(hits.is_empty(), "{hits:?}");
    }
}
