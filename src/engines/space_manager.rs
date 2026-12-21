// src/engines/space_manager.rs
//! Frees disk space by removing finished torrents, most-seeded first.
//!
//! Nodes that sit on the same storage are handled as one pool, so a single shortfall leads to
//! one purge rather than one per daemon.
use crate::config::{AppConfig, ConfigManager};
use crate::db::Database;
use crate::engines::registry::{heartbeat_sleep, TaskHandle};
use crate::fetcher::{DiskSpace, FetcherPool, TorrentStatus, UnifiedTorrent};
use crate::notify::NotificationManager;
use chrono::Utc;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tracing::{info, warn};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const DAY_SECS: i64 = 86_400;
/// How far apart two free-space readings may be and still count as the same storage. The
/// readings are taken at the same moment, so they only differ by whatever was written between.
const SAME_STORAGE_DRIFT: i64 = 1024 * 1024 * 1024;
/// Stricter limit for when a daemon does not report the drive's total size as well.
const SAME_STORAGE_DRIFT_NO_TOTAL: i64 = 64 * 1024 * 1024;

struct NodeSpace {
    node: String,
    path: String,
    space: DiskSpace,
}

fn same_storage(a: DiskSpace, b: DiskSpace) -> bool {
    let drift = (a.free - b.free).abs();
    match (a.total, b.total) {
        (Some(x), Some(y)) => x == y && drift <= SAME_STORAGE_DRIFT,
        _ => drift <= SAME_STORAGE_DRIFT_NO_TOTAL,
    }
}

fn group_by_storage(spaces: Vec<NodeSpace>) -> Vec<Vec<NodeSpace>> {
    let mut groups: Vec<Vec<NodeSpace>> = Vec::new();
    for s in spaces {
        match groups.iter_mut().find(|g| g.iter().all(|m| same_storage(m.space, s.space))) {
            Some(g) => g.push(s),
            None => groups.push(vec![s]),
        }
    }
    groups
}

#[derive(Debug, Clone, PartialEq)]
struct Candidate {
    node: String,
    id: i64,
    name: String,
    size: i64,
    seed_secs: i64,
    ratio: f64,
}

/// Minimum seeding a torrent must have done before it may be purged.
#[derive(Debug, Clone, Copy)]
struct SeedFloor {
    days: u64,
    ratio: f64,
}

/// Time spent seeding. Daemons that do not report it fall back to the time since the download
/// finished or, failing that, since it was added. `None` means there is nothing to go on.
fn seed_secs(t: &UnifiedTorrent, now_ts: i64) -> Option<i64> {
    if let Some(s) = t.seconds_seeding {
        return Some(s.max(0));
    }
    [t.done_date, t.added_date]
        .into_iter()
        .find(|ts| *ts > 0)
        .map(|ts| (now_ts - ts).max(0))
}

/// Transmission reports a negative ratio when nothing was downloaded (a cross-seed), so also
/// compare the upload against the torrent's size.
fn effective_ratio(t: &UnifiedTorrent) -> f64 {
    let by_size = if t.total_size > 0 { t.uploaded_ever as f64 / t.total_size as f64 } else { 0.0 };
    if t.upload_ratio.is_finite() { t.upload_ratio.max(by_size) } else { by_size }
}

fn to_candidate(t: &UnifiedTorrent, floor: SeedFloor, now_ts: i64) -> Option<Candidate> {
    if t.percent_done < 1.0 || !matches!(t.status, TorrentStatus::Seeding | TorrentStatus::Stopped) {
        return None;
    }
    let seed_secs = seed_secs(t, now_ts)?;
    let ratio = effective_ratio(t);
    if (seed_secs / DAY_SECS) as u64 >= floor.days && ratio >= floor.ratio {
        Some(Candidate { node: t.node.clone(), id: t.id, name: t.name.clone(), size: t.total_size, seed_secs, ratio })
    } else {
        None
    }
}

/// Where each value falls within the whole set, from 0 (lowest) to 1 (highest).
fn standings(values: &[f64]) -> Vec<f64> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    values
        .iter()
        .map(|v| {
            let below = sorted.partition_point(|x| x < v);
            let up_to = sorted.partition_point(|x| x <= v);
            (below + up_to) as f64 / (2 * sorted.len()) as f64
        })
        .collect()
}

/// Picks what to remove to free `needed` bytes.
///
/// Torrents are ordered by their seed-time standing multiplied by their ratio standing, so only
/// one that is high on both comes first. A long-seeded torrent that never uploaded, or a popular
/// one that just finished, stays near the back.
fn plan_purge(candidates: Vec<Candidate>, needed: i64, max_purges: usize) -> Vec<Candidate> {
    let time = standings(&candidates.iter().map(|c| c.seed_secs as f64).collect::<Vec<_>>());
    let ratio = standings(&candidates.iter().map(|c| c.ratio).collect::<Vec<_>>());
    let mut ranked: Vec<(f64, Candidate)> = candidates
        .into_iter()
        .enumerate()
        .map(|(i, c)| (time[i] * ratio[i], c))
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut picked: Vec<Candidate> = Vec::new();
    let mut freed = 0i64;
    for (_, c) in ranked {
        if freed >= needed || picked.len() >= max_purges {
            break;
        }
        freed += c.size;
        picked.push(c);
    }

    // A large pick near the end can make earlier small ones unnecessary. Put those back,
    // least-seeded first, so they keep seeding.
    for i in (0..picked.len()).rev() {
        if freed - picked[i].size >= needed {
            freed -= picked[i].size;
            picked.remove(i);
        }
    }
    picked
}

async fn measure_nodes(config: &AppConfig, pool: &FetcherPool) -> Vec<NodeSpace> {
    let checks = config.nodes.iter().filter(|(_, cfg)| cfg.enabled).filter_map(|(node, _)| {
        let client = pool.get_client(node)?;
        // Measure the download mount itself. A node with no torrents has nothing to purge.
        let path = pool.get_first_download_dir(node)?;
        Some(async move {
            let space = client.get_disk_space(&path).await.ok()?;
            // Some daemons report 0 when the value is missing, which must not look like a full disk.
            if space.free < 0 || (space.free == 0 && space.total.is_none()) {
                warn!("Node {} did not report usable free space for {}; skipping it", node, path);
                return None;
            }
            Some(NodeSpace { node: node.to_string(), path, space })
        })
    });
    let mut spaces: Vec<NodeSpace> = futures_util::future::join_all(checks).await.into_iter().flatten().collect();
    spaces.sort_by(|a, b| a.node.cmp(&b.node));
    spaces
}

async fn check_storage(group: &[NodeSpace], config: &AppConfig, pool: &FetcherPool, db: &Database) {
    let settings = &config.space_manager;
    let purgeable: Vec<_> = group
        .iter()
        .filter_map(|s| config.nodes.get(&s.node).filter(|c| c.auto_purge_enabled).map(|c| (s, c)))
        .collect();
    let Some(min_space_gb) = purgeable
        .iter()
        .map(|(_, c)| c.auto_purge_min_space_gb.unwrap_or(settings.global_min_space_gb))
        .max()
    else {
        return;
    };
    let Some(free) = group.iter().map(|s| s.space.free).min() else { return };
    let needed = (min_space_gb as f64 * GIB) as i64 - free;
    if needed <= 0 {
        return;
    }

    let label = group.iter().map(|s| s.node.as_str()).collect::<Vec<_>>().join(" + ");
    let path = &group[0].path;
    info!(
        "Free space on {} is {:.1} GB at {}, below the {} GB minimum; looking for the most-seeded torrents to remove",
        label, free as f64 / GIB, path, min_space_gb
    );

    // Two torrents with the same name on one storage may share files (cross-seeds): removing
    // one would break the other, so neither is purged.
    let mut name_counts: HashMap<String, usize> = HashMap::new();
    for s in group {
        for t in pool.get_torrents(Some(&s.node), None, None) {
            *name_counts.entry(t.name).or_default() += 1;
        }
    }

    let now_ts = Utc::now().timestamp();
    let mut candidates: Vec<Candidate> = Vec::new();
    for (s, cfg) in &purgeable {
        let floor = SeedFloor {
            days: cfg.auto_purge_age_days.unwrap_or(settings.min_seed_days),
            ratio: cfg.auto_purge_ratio.unwrap_or(settings.min_seed_ratio),
        };
        candidates.extend(
            pool.get_torrents(Some(&s.node), None, None)
                .iter()
                .filter(|t| name_counts.get(&t.name) == Some(&1))
                .filter_map(|t| to_candidate(t, floor, now_ts)),
        );
    }

    let plan = plan_purge(candidates, needed, settings.max_purges_per_cycle);
    if plan.is_empty() {
        warn!(
            "{} needs {:.1} GB more free space, but no torrent has seeded enough to be removed",
            label, needed as f64 / GIB
        );
        return;
    }

    // The plan already covers the shortfall by size. Free space is not re-read between removals
    // because daemons can delete files in the background, which would look like nothing was freed.
    let mut purged: Vec<String> = Vec::new();
    let mut freed = 0i64;
    for c in &plan {
        let Some(client) = pool.get_client(&c.node) else { continue };
        match client.remove_torrents(&[c.id], true).await {
            Ok(()) => {
                freed += c.size;
                purged.push(format!(
                    "{} ({}: seeded {} days, ratio {:.2}, {:.1} GB)",
                    c.name, c.node, c.seed_secs / DAY_SECS, c.ratio, c.size as f64 / GIB
                ));
            }
            Err(e) => warn!("Could not remove '{}' from {}: {}", c.name, c.node, e),
        }
    }
    if purged.is_empty() {
        return;
    }

    info!("Auto-purged {} torrents on {} (most seeded first): {:?}", purged.len(), label, purged);
    let _ = db.log_event(
        "space_manager",
        "info",
        &format!("Auto-purged {} torrents on {}", purged.len(), label),
        Some(&serde_json::to_string(&purged).unwrap_or_default()),
    );
    db.notice_info(
        &format!("Made room on {label}"),
        &format!("Removed the {} most-seeded torrents to free {:.1} GB.", purged.len(), freed as f64 / GIB),
        None,
    );
    let summary = format!(
        "Free space was {:.1} GB, below the {} GB minimum. Removed the {} most-seeded torrents to free {:.1} GB:\n- {}",
        free as f64 / GIB, min_space_gb, purged.len(), freed as f64 / GIB, purged.join("\n- ")
    );
    NotificationManager::dispatch(
        &config.notifications,
        "space.autopurge",
        None,
        &format!("Space Manager: Purged {} on {}", purged.len(), label),
        &summary,
        Some("#F59E0B"), // Amber
    )
    .await;
}

pub async fn run_space_manager_loop(
    config_mgr: ConfigManager,
    pool: Arc<FetcherPool>,
    db: Database,
    handle: TaskHandle,
) {
    info!("Starting Space Management & Auto-Purge Engine");
    let _ = db.log_event("space_manager", "info", "🐕 Space Management & Storage Guard Engine started", None);

    loop {
        let config = config_mgr.get().await;
        if config.space_manager.enabled {
            for group in group_by_storage(measure_nodes(&config, &pool).await) {
                check_storage(&group, &config, &pool, &db).await;
            }
        }

        let interval = config.space_manager.check_interval_secs.max(30);
        heartbeat_sleep(&handle, Duration::from_secs(interval)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: i64 = 1024 * 1024 * 1024;
    const NOW: i64 = 1_800_000_000;

    fn cand(name: &str, days: i64, ratio: f64, gb: i64) -> Candidate {
        Candidate { node: "a".into(), id: 1, name: name.into(), size: gb * GB, seed_secs: days * DAY_SECS, ratio }
    }

    fn names(plan: &[Candidate]) -> Vec<&str> {
        plan.iter().map(|c| c.name.as_str()).collect()
    }

    fn torrent(extra: serde_json::Value) -> UnifiedTorrent {
        let mut raw = serde_json::json!({
            "id": 1, "name": "t", "hashString": "h", "status": 6, "percentDone": 1.0,
            "totalSize": 10 * GB, "uploadRatio": 1.0, "secondsSeeding": 30 * DAY_SECS,
        });
        raw.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        UnifiedTorrent::from_torrent("a", serde_json::from_value(raw).unwrap())
    }

    fn space(node: &str, free: i64, total: Option<i64>) -> NodeSpace {
        NodeSpace { node: node.into(), path: "/d".into(), space: DiskSpace { free, total } }
    }

    fn grouped(spaces: Vec<NodeSpace>) -> Vec<Vec<String>> {
        group_by_storage(spaces).into_iter().map(|g| g.into_iter().map(|s| s.node).collect()).collect()
    }

    #[test]
    fn the_torrent_high_on_both_time_and_ratio_goes_first() {
        let plan = plan_purge(
            vec![
                cand("long but never uploaded", 600, 0.0, 90),
                cand("popular but recent", 15, 5.0, 90),
                cand("long and well seeded", 500, 4.0, 5),
                cand("middling", 100, 0.5, 50),
            ],
            GB,
            5,
        );
        assert_eq!(names(&plan), ["long and well seeded"]);
    }

    #[test]
    fn size_does_not_move_a_torrent_up_the_list() {
        let plan = plan_purge(vec![cand("huge", 20, 0.1, 500), cand("small", 400, 3.0, 12)], 10 * GB, 5);
        assert_eq!(names(&plan), ["small"]);
    }

    #[test]
    fn stops_once_enough_is_freed_and_spares_what_is_not_needed() {
        let all = vec![cand("first", 400, 4.0, 2), cand("second", 300, 3.0, 3), cand("third", 200, 2.0, 40), cand("fourth", 100, 1.0, 40)];
        // "third" alone covers 20 GB, so the two smaller picks ahead of it keep seeding.
        assert_eq!(names(&plan_purge(all.clone(), 20 * GB, 5)), ["third"]);
        assert_eq!(names(&plan_purge(all.clone(), 44 * GB, 5)), ["first", "second", "third"]);
        assert_eq!(names(&plan_purge(all, 500 * GB, 2)), ["first", "second"]);
        assert!(plan_purge(Vec::new(), GB, 5).is_empty());
    }

    #[test]
    fn torrents_below_the_seeding_floor_are_protected() {
        let floor = SeedFloor { days: 14, ratio: 0.5 };
        let ok = |v| to_candidate(&torrent(v), floor, NOW).is_some();
        assert!(ok(serde_json::json!({})));
        assert!(!ok(serde_json::json!({ "secondsSeeding": 13 * DAY_SECS })));
        assert!(!ok(serde_json::json!({ "uploadRatio": 0.4 })));
        assert!(!ok(serde_json::json!({ "percentDone": 0.9 })));
        assert!(!ok(serde_json::json!({ "status": 4 })));
        // Finished long ago but barely seeded: real seed time wins over the date.
        assert!(!ok(serde_json::json!({ "secondsSeeding": DAY_SECS, "doneDate": NOW - 400 * DAY_SECS })));
    }

    #[test]
    fn seed_time_falls_back_to_dates_and_unknown_is_protected() {
        let floor = SeedFloor { days: 14, ratio: 0.0 };
        let secs = |v| to_candidate(&torrent(v), floor, NOW).map(|c| c.seed_secs / DAY_SECS);
        let none = serde_json::Value::Null;
        assert_eq!(secs(serde_json::json!({ "secondsSeeding": none, "doneDate": NOW - 20 * DAY_SECS, "addedDate": NOW - 90 * DAY_SECS })), Some(20));
        assert_eq!(secs(serde_json::json!({ "secondsSeeding": none, "addedDate": NOW - 90 * DAY_SECS })), Some(90));
        assert_eq!(secs(serde_json::json!({ "secondsSeeding": none })), None);
    }

    #[test]
    fn cross_seed_ratio_is_taken_from_its_size() {
        let t = torrent(serde_json::json!({ "uploadRatio": -1.0, "uploadedEver": 25 * GB }));
        assert_eq!(effective_ratio(&t), 2.5);
    }

    #[test]
    fn nodes_on_the_same_storage_are_grouped() {
        let (total, free) = (Some(17_000 * GB), 45 * GB);
        assert_eq!(
            grouped(vec![
                space("hd", free, total),
                space("uhd", free - 5_000_000, total),
                space("no-total", free, None),
                space("other", 900 * GB, Some(4_000 * GB)),
            ]),
            [vec!["hd", "uhd", "no-total"], vec!["other"]]
        );
    }

    #[test]
    fn separate_drives_are_not_grouped() {
        // Same model of drive, different usage; and different drives with similar free space.
        assert_eq!(grouped(vec![space("a", 45 * GB, Some(4_000 * GB)), space("b", 80 * GB, Some(4_000 * GB))]).len(), 2);
        assert_eq!(grouped(vec![space("a", 45 * GB, Some(4_000 * GB)), space("b", 45 * GB, Some(8_000 * GB))]).len(), 2);
        assert_eq!(grouped(vec![space("a", 45 * GB, None), space("b", 46 * GB, None)]).len(), 2);
    }
}
