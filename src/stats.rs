// src/stats.rs
//! Aggregated cluster statistics for the Stats page: totals and breakdowns by fetcher node,
//! tracker, and media type, plus a separate, far-less-frequent breakdown by remote peer
//! client. `compute_stats_snapshot` is cheap -- it only reuses data the regular poll cycle
//! already pulled in (see `engines::poller`) -- so it's used both for the live
//! `/api/stats/current` endpoint and, on a timer, by `engines::stats_history` to persist a
//! point into `Database::stats_history`. `sample_peer_clients` is the one expensive path
//! here: the regular poll never requests peer lists (see
//! `fetcher_transmission::TransmissionClient::list_fields`), so a full breakdown would mean
//! one extra RPC per torrent. It's bounded to the most active torrents per node and run on a
//! much slower cadence.

use crate::db::Database;
use crate::fetcher::{FetcherPool, UnifiedTorrent};
use fetcher_core::RetrieverClientType;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use utoipa::ToSchema;

/// How many of a node's most active (by connected-peer count) torrents `sample_peer_clients`
/// fetches full peer lists for. Bounds the cost at `max_per_node * connected_nodes` detail
/// RPCs per call regardless of library size.
pub const DEFAULT_PEER_CLIENT_SAMPLE_SIZE: usize = 15;
const PEER_CLIENT_SAMPLE_CONCURRENCY: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct NodeBreakdown {
    pub node: String,
    pub client_type: RetrieverClientType,
    pub connected: bool,
    pub torrents: usize,
    pub size_bytes: i64,
    pub rate_download: i64,
    pub rate_upload: i64,
    /// Free space where it downloads to (0: not known).
    #[serde(default)]
    pub free_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TrackerBreakdown {
    pub host: String,
    pub torrents: usize,
    pub seeders: i64,
    pub leechers: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MediaTypeBreakdown {
    /// `"tv"` | `"movie"` | `"music"` | `"unknown"` -- see `normalize_media_type`.
    pub media_type: String,
    pub torrents: usize,
    pub size_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PeerClientBreakdown {
    pub client_name: String,
    pub peer_count: usize,
    pub torrents_seen_on: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StatsSnapshot {
    pub time: i64,
    pub total_torrents: usize,
    pub total_size_bytes: i64,
    /// Sum, across torrents, of each torrent's *best* non-backup tracker's seeder count --
    /// not a sum across all of a torrent's trackers, which would multiply-count the same
    /// swarm for every tracker it's announced to. See `by_tracker` for the per-host view.
    pub total_seeders: i64,
    pub total_leechers: i64,
    pub total_download_speed: i64,
    pub total_upload_speed: i64,
    pub by_node: Vec<NodeBreakdown>,
    pub by_tracker: Vec<TrackerBreakdown>,
    pub by_media_type: Vec<MediaTypeBreakdown>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PeerClientSnapshot {
    pub time: i64,
    pub by_client: Vec<PeerClientBreakdown>,
}

/// `arr_grabs.item_type` has accumulated a few spellings over time ("series", "tv", "movie",
/// "music", and blank -- see the healing `UPDATE` statements in `Database::init`). Collapses
/// them to the four buckets the Stats page shows; anything unmatched (including torrents with
/// no `arr_grab` at all, e.g. added outside Sonarr/Radarr/Lidarr) is "unknown" rather than
/// silently dropped, since those torrents still count toward totals.
fn normalize_media_type(item_type: Option<&str>) -> &'static str {
    match item_type.unwrap_or("").to_lowercase().as_str() {
        "series" | "tv" => "tv",
        "movie" => "movie",
        "music" => "music",
        _ => "unknown",
    }
}

/// Builds one aggregate snapshot from whatever the pool already has cached -- no network
/// calls, same cost class as `engines::telemetry::compute_snapshot`, which this mirrors
/// (including the hash/name join against `arr_grabs` for media-type classification).
pub fn compute_stats_snapshot(pool: &FetcherPool, db: &Database) -> StatsSnapshot {
    let torrents = pool.get_torrents(None, None, None);
    let grab_map = db.get_arr_grabs_lookup_map();
    let agg = pool.get_aggregate_stats();

    let mut by_node: HashMap<String, NodeBreakdown> = HashMap::new();
    for n in &agg.nodes {
        by_node.insert(n.node.clone(), NodeBreakdown {
            node: n.node.clone(),
            client_type: n.client_type,
            connected: n.connected,
            torrents: 0,
            size_bytes: 0,
            rate_download: n.rate_download,
            rate_upload: n.rate_upload,
            free_bytes: if n.connected { n.free_space_bytes } else { 0 },
        });
    }

    let mut by_tracker: HashMap<String, TrackerBreakdown> = HashMap::new();
    let mut by_media: HashMap<&'static str, MediaTypeBreakdown> = HashMap::new();
    let mut total_seeders = 0i64;
    let mut total_leechers = 0i64;

    for t in &torrents {
        let node_entry = by_node.entry(t.node.clone()).or_insert_with(|| NodeBreakdown {
            node: t.node.clone(),
            client_type: RetrieverClientType::default(),
            connected: false,
            torrents: 0,
            size_bytes: 0,
            rate_download: 0,
            rate_upload: 0,
            free_bytes: 0,
        });
        node_entry.torrents += 1;
        node_entry.size_bytes += t.total_size;

        // Backup trackers (`is_backup`) aren't actively announced to -- their counts would be
        // stale/irrelevant for both the per-host breakdown and the global totals below.
        let active_trackers: Vec<_> = t.tracker_stats.iter().filter(|ts| !ts.is_backup).collect();

        let mut seen_hosts: HashSet<&str> = HashSet::new();
        for ts in &active_trackers {
            let tracker_entry = by_tracker.entry(ts.host.clone()).or_insert_with(|| TrackerBreakdown {
                host: ts.host.clone(),
                torrents: 0,
                seeders: 0,
                leechers: 0,
            });
            tracker_entry.seeders += ts.seeder_count.max(0);
            tracker_entry.leechers += ts.leecher_count.max(0);
            if seen_hosts.insert(ts.host.as_str()) {
                tracker_entry.torrents += 1;
            }
        }
        // For the global totals, take this torrent's single best-reporting tracker rather than
        // summing across all of them -- a torrent announced to 3 trackers isn't 3x the seeders.
        if let Some(best) = active_trackers.iter().max_by_key(|ts| ts.seeder_count) {
            total_seeders += best.seeder_count.max(0);
            total_leechers += best.leecher_count.max(0);
        }

        let grab = Database::match_grab_in_map(&grab_map, &t.hash_string, &t.name);
        let media_type = normalize_media_type(grab.map(|g| g.item_type.as_str()));
        let media_entry = by_media.entry(media_type).or_insert_with(|| MediaTypeBreakdown {
            media_type: media_type.to_string(),
            torrents: 0,
            size_bytes: 0,
        });
        media_entry.torrents += 1;
        media_entry.size_bytes += t.total_size;
    }

    let mut by_node: Vec<NodeBreakdown> = by_node.into_values().collect();
    by_node.sort_by(|a, b| a.node.cmp(&b.node));
    let mut by_tracker: Vec<TrackerBreakdown> = by_tracker.into_values().collect();
    by_tracker.sort_by(|a, b| b.torrents.cmp(&a.torrents).then_with(|| a.host.cmp(&b.host)));
    let mut by_media_type: Vec<MediaTypeBreakdown> = by_media.into_values().collect();
    by_media_type.sort_by(|a, b| b.torrents.cmp(&a.torrents).then_with(|| a.media_type.cmp(&b.media_type)));

    StatsSnapshot {
        time: chrono::Utc::now().timestamp_millis(),
        total_torrents: agg.total_torrents,
        total_size_bytes: agg.total_size_bytes,
        total_seeders,
        total_leechers,
        total_download_speed: agg.total_download_speed,
        total_upload_speed: agg.total_upload_speed,
        by_node,
        by_tracker,
        by_media_type,
    }
}

/// Transmission/qBittorrent/Deluge/Synapse all report a free-form peer `client_name` like
/// `"qBittorrent/4.6.0"` or `"Transmission 4.0.5 (abcdef)"` -- strips the version/build suffix
/// so the breakdown groups by client family instead of fragmenting across every point release.
fn normalize_client_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Unknown".to_string();
    }
    // Drop the version: everything after "/" and from the first word that is a version
    // ("3.5", "v2.0", "4.6.2.0"). Digits inside a name stay ("aria2", "rTorrent" → as is).
    let head = trimmed.split('/').next().unwrap_or(trimmed);
    let is_version = |w: &str| {
        let w = w.strip_prefix(['v', 'V']).unwrap_or(w);
        w.starts_with(|c: char| c.is_ascii_digit()) && w.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c.is_ascii_alphabetic())
            && w.chars().filter(|c| c.is_ascii_digit()).count() >= 1
            && (w.contains('.') || w.chars().all(|c| c.is_ascii_digit()))
    };
    let words: Vec<&str> = head.split_whitespace().take_while(|w| !is_version(w)).collect();
    let name = words.join(" ");
    if name.is_empty() { trimmed.to_string() } else { name }
}

#[cfg(test)]
mod client_name_tests {
    #[test]
    fn versions_go_names_stay() {
        assert_eq!(super::normalize_client_name("aria2/1.36.0"), "aria2");
        assert_eq!(super::normalize_client_name("qBittorrent 4.6.2"), "qBittorrent");
        assert_eq!(super::normalize_client_name("µTorrent 3.5.5"), "µTorrent");
        assert_eq!(super::normalize_client_name("Transmission 4.1.5"), "Transmission");
        assert_eq!(super::normalize_client_name("Deluge v2.1.1"), "Deluge");
        assert_eq!(super::normalize_client_name("libtorrent (Rasterbar) 2.0.10"), "libtorrent (Rasterbar)");
    }
}

/// Samples remote peer client names across the most active torrents on each connected node.
/// Bounded to `max_per_node` torrents per node (by `peers_connected` descending) -- see the
/// module doc comment for why this can't just be folded into `compute_stats_snapshot`.
pub async fn sample_peer_clients(pool: &FetcherPool, max_per_node: usize) -> PeerClientSnapshot {
    let torrents = pool.get_torrents(None, None, None);
    let mut by_node: HashMap<String, Vec<&UnifiedTorrent>> = HashMap::new();
    for t in &torrents {
        by_node.entry(t.node.clone()).or_default().push(t);
    }

    let mut targets: Vec<(String, i64)> = Vec::new();
    for (node, mut node_torrents) in by_node {
        node_torrents.sort_by_key(|t| std::cmp::Reverse(t.peers_connected));
        for t in node_torrents.into_iter().take(max_per_node) {
            if t.peers_connected > 0 {
                targets.push((node.clone(), t.id));
            }
        }
    }

    let per_torrent_names: Vec<Vec<String>> = futures_util::stream::iter(targets)
        .map(|(node, id)| {
            let client = pool.get_client(&node);
            async move {
                let Some(client) = client else {
                    return Vec::new();
                };
                match client.get_torrent_details(id).await {
                    Ok(t) => t
                        .peers
                        .unwrap_or_default()
                        .into_iter()
                        .map(|p| normalize_client_name(&p.client_name))
                        .collect(),
                    Err(_) => Vec::new(),
                }
            }
        })
        .buffer_unordered(PEER_CLIENT_SAMPLE_CONCURRENCY)
        .collect()
        .await;

    let mut peer_counts: HashMap<String, usize> = HashMap::new();
    let mut torrents_seen: HashMap<String, usize> = HashMap::new();
    for names in per_torrent_names {
        let mut unique_this_torrent: HashSet<String> = HashSet::new();
        for name in names {
            *peer_counts.entry(name.clone()).or_insert(0) += 1;
            unique_this_torrent.insert(name);
        }
        for name in unique_this_torrent {
            *torrents_seen.entry(name).or_insert(0) += 1;
        }
    }

    let mut by_client: Vec<PeerClientBreakdown> = peer_counts
        .into_iter()
        .map(|(client_name, peer_count)| {
            let torrents_seen_on = *torrents_seen.get(&client_name).unwrap_or(&0);
            PeerClientBreakdown { client_name, peer_count, torrents_seen_on }
        })
        .collect();
    by_client.sort_by(|a, b| b.peer_count.cmp(&a.peer_count).then_with(|| a.client_name.cmp(&b.client_name)));

    PeerClientSnapshot { time: chrono::Utc::now().timestamp_millis(), by_client }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TopTorrentsPeriod {
    Day,
    Week,
    Month,
    All,
}

impl TopTorrentsPeriod {
    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s.unwrap_or("day").to_lowercase().as_str() {
            "week" | "7d" => Self::Week,
            "month" | "30d" => Self::Month,
            "all" | "all_time" | "alltime" => Self::All,
            _ => Self::Day,
        }
    }

    pub fn window_hours(&self) -> Option<i64> {
        match self {
            Self::Day => Some(24),
            Self::Week => Some(24 * 7),
            Self::Month => Some(24 * 30),
            Self::All => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TopTorrentsSort {
    Uploaded,
    Downloaded,
    Ratio,
}

impl TopTorrentsSort {
    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s.unwrap_or("uploaded").to_lowercase().as_str() {
            "downloaded" => Self::Downloaded,
            "ratio" => Self::Ratio,
            _ => Self::Uploaded,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TopTorrentEntry {
    pub hash_string: String,
    pub node: String,
    pub name: String,
    pub total_size: i64,
    pub uploaded_bytes: i64,
    pub downloaded_bytes: i64,
    pub all_time_uploaded: i64,
    pub all_time_downloaded: i64,
    pub upload_ratio: f64,
    pub added_date: i64,
    pub last_seen_ms: i64,
    pub active: bool,
    pub compound_id: Option<String>,
    pub rate_upload: i64,
    pub rate_download: i64,
    /// `"tv"` | `"movie"` | `"music"` | `"unknown"` -- see `normalize_media_type`.
    pub media_type: String,
}

/// Queries top torrents from SQLite for `period` and enriches them with live `FetcherPool`
/// status (active flag, compound_id, live transfer speeds) and `arr_grabs` media type.
/// If the transfer tracking table is empty (e.g. first run right after startup), seeds it
/// once from the pool's current torrents before querying.
pub async fn compute_top_torrents(
    pool: &FetcherPool,
    db: &Database,
    period: TopTorrentsPeriod,
    sort: TopTorrentsSort,
    limit: usize,
) -> anyhow::Result<Vec<TopTorrentEntry>> {
    let torrents = pool.get_torrents(None, None, None);
    let mut rows = db.query_top_torrents_async(period, sort, limit).await?;
    if rows.is_empty() && !torrents.is_empty() {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let db_clone = db.clone();
        let torrents_clone = torrents.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if !db_clone.has_torrent_transfer_totals().unwrap_or(true) {
                let _ = db_clone.record_torrent_transfer_samples(now_ms, &torrents_clone);
            }
        })
        .await;
        rows = db.query_top_torrents_async(period, sort, limit).await?;
    }

    let grab_map = db.get_arr_grabs_lookup_map();
    let mut live_map: HashMap<(String, String), &UnifiedTorrent> = HashMap::with_capacity(torrents.len());
    for t in &torrents {
        live_map.insert((t.hash_string.to_lowercase(), t.node.clone()), t);
    }

    Ok(rows
        .into_iter()
        .map(|mut entry| {
            let key = (entry.hash_string.to_lowercase(), entry.node.clone());
            if let Some(live) = live_map.get(&key) {
                entry.active = true;
                entry.compound_id = Some(live.compound_id.clone());
                entry.rate_upload = live.rate_upload;
                entry.rate_download = live.rate_download;
            }
            let grab = grab_map
                .get(&key.0)
                .or_else(|| grab_map.get(&entry.name.to_lowercase()));
            entry.media_type = normalize_media_type(grab.map(|g| g.item_type.as_str())).to_string();
            entry
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fetcher_core::models::Torrent;

    fn make_torrent(
        node: &str,
        hash: &str,
        name: &str,
        uploaded_ever: i64,
        downloaded_ever: i64,
        added_date: i64,
    ) -> UnifiedTorrent {
        let upload_ratio = uploaded_ever as f64 / downloaded_ever.max(1) as f64;
        let raw: Torrent = serde_json::from_value(serde_json::json!({
            "id": 1i64,
            "name": name,
            "hashString": hash,
            "uploadedEver": uploaded_ever,
            "downloadedEver": downloaded_ever,
            "uploadRatio": upload_ratio,
            "totalSize": 1_000_000_000i64,
            "addedDate": added_date,
        }))
        .unwrap();
        UnifiedTorrent::from_torrent(node, raw)
    }

    #[test]
    fn top_torrents_tracks_day_week_month_and_all_time() {
        let db = Database::init(":memory:", None).unwrap();
        let now_ms = chrono::Utc::now().timestamp_millis();
        let now_secs = now_ms / 1000;

        // 1. Old torrent added 60 days ago with 500 GB all-time upload, but 0 new upload today.
        // 2. Weekly torrent added 4 days ago with 50 GB upload.
        // 3. Daily torrent added 2 hours ago with 10 GB upload.
        let t_old = make_torrent("node-a", "aaaa", "Old Archive", 500_000, 100_000, now_secs - 60 * 86400);
        let t_week = make_torrent("node-a", "bbbb", "Weekly Release", 50_000, 25_000, now_secs - 4 * 86400);
        let t_day = make_torrent("node-b", "cccc", "Daily Hot", 10_000, 5_000, now_secs - 2 * 3600);

        db.record_torrent_transfer_samples(now_ms, &[t_old.clone(), t_week.clone(), t_day.clone()])
            .unwrap();

        // Day window should only show Daily Hot
        let day = db.query_top_torrents(TopTorrentsPeriod::Day, TopTorrentsSort::Uploaded, 10).unwrap();
        assert_eq!(day.len(), 1);
        assert_eq!(day[0].hash_string, "cccc");
        assert_eq!(day[0].uploaded_bytes, 10_000);

        // Week window should show Weekly Release then Daily Hot
        let week = db.query_top_torrents(TopTorrentsPeriod::Week, TopTorrentsSort::Uploaded, 10).unwrap();
        assert_eq!(week.len(), 2);
        assert_eq!(week[0].hash_string, "bbbb");
        assert_eq!(week[1].hash_string, "cccc");

        // All time should show Old Archive first
        let all = db.query_top_torrents(TopTorrentsPeriod::All, TopTorrentsSort::Uploaded, 10).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].hash_string, "aaaa");
        assert_eq!(all[0].uploaded_bytes, 500_000);

        // Now Old Archive uploads +20,000 bytes in the current tick: it enters Day with 20,000
        // (only today's delta, not 520,000), while All Time reflects 520,000.
        let t_old_updated = make_torrent("node-a", "aaaa", "Old Archive", 520_000, 100_000, now_secs - 60 * 86400);
        db.record_torrent_transfer_samples(now_ms + 60_000, &[t_old_updated, t_week, t_day])
            .unwrap();

        let day_after = db.query_top_torrents(TopTorrentsPeriod::Day, TopTorrentsSort::Uploaded, 10).unwrap();
        assert_eq!(day_after[0].hash_string, "aaaa");
        assert_eq!(day_after[0].uploaded_bytes, 20_000);
        assert_eq!(day_after[0].all_time_uploaded, 520_000);

        let all_after = db.query_top_torrents(TopTorrentsPeriod::All, TopTorrentsSort::Uploaded, 10).unwrap();
        assert_eq!(all_after[0].hash_string, "aaaa");
        assert_eq!(all_after[0].uploaded_bytes, 520_000);
    }

    #[test]
    fn top_torrents_handles_client_counter_reset() {
        let db = Database::init(":memory:", None).unwrap();
        let now_ms = chrono::Utc::now().timestamp_millis();
        let now_secs = now_ms / 1000;

        let t1 = make_torrent("node-a", "dddd", "Reset Test", 10_000, 5_000, now_secs - 3600);
        db.record_torrent_transfer_samples(now_ms, &[t1]).unwrap();

        // Client restarted/re-added torrent with counter reset to 3,000
        let t1_reset = make_torrent("node-a", "dddd", "Reset Test", 3_000, 1_000, now_secs - 3600);
        db.record_torrent_transfer_samples(now_ms + 60_000, &[t1_reset]).unwrap();

        let all = db.query_top_torrents(TopTorrentsPeriod::All, TopTorrentsSort::Uploaded, 10).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].uploaded_bytes, 13_000);
    }

    #[test]
    fn upload_totals_that_appear_late_or_slip_back_are_not_new_traffic() {
        let db = Database::init(":memory:", None).unwrap();
        let now_ms = chrono::Utc::now().timestamp_millis();
        let added = now_ms / 1000 - 60 * 86400;
        let sample = |minute: i64, up: i64, down: i64, ratio: f64| {
            let mut t = make_torrent("synapse", "eeee", "Seeder", up, down, added);
            t.upload_ratio = ratio;
            db.record_torrent_transfer_samples(now_ms + minute * 60_000, &[t]).unwrap();
        };
        let up = |period| db.query_top_torrents(period, TopTorrentsSort::Uploaded, 10).unwrap().first().map_or(0, |t| t.uploaded_bytes);
        // The fetcher gives a ratio but no total, then an update makes it send the total.
        sample(0, 0, 1_000, 150.0);
        sample(1, 150_000, 1_000, 150.0);
        assert_eq!(up(TopTorrentsPeriod::Day), 0, "history isn't today's upload");
        assert_eq!(up(TopTorrentsPeriod::All), 150_000);
        sample(2, 150_500, 1_000, 150.5);
        // It crashed and lost its last few minutes.
        sample(3, 150_400, 1_000, 150.4);
        assert_eq!(up(TopTorrentsPeriod::Day), 500);
        assert_eq!(up(TopTorrentsPeriod::All), 150_500);
    }
}
