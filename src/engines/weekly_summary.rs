//! How the last days went, in one message: what was added, what went wrong, which indexers gave
//! trouble, how much moved, and which fetcher's disk is filling up.

use crate::config::{AppConfig, ArrApp, ConfigManager};
use crate::db::Database;
use crate::dlclient::{self, HistoryRecord, Instance};
use crate::engines::registry::{heartbeat_sleep, TaskHandle};
use crate::fetcher::FetcherPool;
use crate::notify::NotificationManager;
use chrono::{DateTime, Datelike, Duration, Local, TimeZone, Utc};
use futures_util::future::join_all;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use utoipa::ToSchema;

/// When the last one went out (or, at first, when Conduit started watching the clock).
const LAST_KEY: &str = "weekly_summary_last";
/// A summary that's later than this (Conduit was off) waits for the next week.
const LATE_HOURS: i64 = 48;
/// A disk that takes longer than this to fill isn't worth a line.
const FULL_WITHIN_DAYS: f64 = 60.0;

/// One Arr instance's share.
#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct AddedSummary {
    pub instance: String,
    /// `movies`, `episodes` or `tracks`.
    pub what: String,
    pub count: usize,
    /// The movies, shows or artists they belong to, with the most added first.
    pub titles: Vec<String>,
    pub failed: usize,
    /// The app didn't answer, so its numbers are missing.
    pub no_answer: bool,
}

#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct IndexerSummary {
    pub name: String,
    pub grabbed: usize,
    /// Failed downloads, and torrents the tracker dropped.
    pub failed: usize,
}

#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct DiskSummary {
    pub node: String,
    pub free_bytes: i64,
    /// How much less is free than at the start (negative: more is free).
    pub used_more_bytes: Option<i64>,
    pub full_in_days: Option<i64>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Summary {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub added: Vec<AddedSummary>,
    /// Torrents Conduit took off because the tracker dropped them.
    pub replaced: usize,
    /// Things that needed someone, and how many of them still do.
    pub problems: usize,
    pub still_open: usize,
    pub indexers: Vec<IndexerSummary>,
    pub downloaded_bytes: i64,
    pub uploaded_bytes: i64,
    /// The same number of days before that.
    pub downloaded_before: i64,
    pub uploaded_before: i64,
    pub disks: Vec<DiskSummary>,
}

/// The last seven days, at most ten minutes old: it asks every Arr app, and a page that shows it
/// may be opened often.
pub async fn recent(config: &AppConfig, pool: &FetcherPool, db: &Database) -> Summary {
    static LAST: tokio::sync::Mutex<Option<Summary>> = tokio::sync::Mutex::const_new(None);
    // Held while asking, so two pages opening at once ask once.
    let mut last = LAST.lock().await;
    if let Some(s) = last.as_ref().filter(|s| Utc::now() - s.to < Duration::minutes(10)) {
        return s.clone();
    }
    last.insert(build(config, pool, db, 7).await).clone()
}

#[derive(Default)]
struct Tally {
    items: HashSet<i64>,
    titles: BTreeMap<String, usize>,
    failed: HashSet<String>,
    indexers: BTreeMap<String, (HashSet<String>, HashSet<String>)>,
}

/// Counts an Arr app's history: each movie, episode or track once, however often it was upgraded.
fn tally(app: ArrApp, records: &[HistoryRecord]) -> Tally {
    let mut t = Tally::default();
    // A failed download's own record doesn't always name the indexer; its grab does.
    let mut indexer_of: BTreeMap<&str, String> = BTreeMap::new();
    let indexer = |r: &HistoryRecord| r.data.indexer.as_deref().map(|i| i.trim_end_matches(" (Prowlarr)").to_string()).filter(|i| !i.is_empty());
    for r in records.iter().filter(|r| r.event_type == "grabbed") {
        if let (Some(d), Some(i)) = (r.download_id.as_deref(), indexer(r)) {
            indexer_of.insert(d, i.clone());
            t.indexers.entry(i).or_default().0.insert(d.to_string());
        }
    }
    for r in records {
        match r.event_type.as_str() {
            "downloadFolderImported" | "trackFileImported" => {
                let (id, owner) = match app {
                    ArrApp::Radarr => (r.movie_id, &r.movie),
                    ArrApp::Sonarr => (r.episode_id, &r.series),
                    ArrApp::Lidarr => (r.track_id, &r.artist),
                };
                if id.is_some_and(|id| t.items.insert(id)) {
                    if let Some(o) = owner.as_ref().filter(|o| !o.title.is_empty()) {
                        *t.titles.entry(o.title.clone()).or_default() += 1;
                    }
                }
            }
            "downloadFailed" => {
                let d = r.download_id.clone().unwrap_or_default();
                if let Some(i) = indexer(r).or_else(|| indexer_of.get(d.as_str()).cloned()) {
                    t.indexers.entry(i).or_default().1.insert(d.clone());
                }
                t.failed.insert(d);
            }
            _ => {}
        }
    }
    t
}

fn by_count(map: BTreeMap<String, usize>) -> Vec<String> {
    let mut v: Vec<_> = map.into_iter().collect();
    v.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    v.into_iter().map(|(t, _)| t).collect()
}

/// Days until a disk is full, going on as it did between the first and last look.
fn full_in(first: (i64, i64), last: (i64, i64)) -> Option<i64> {
    let days = (last.0 - first.0) as f64 / 86_400_000.0;
    let per_day = (first.1 - last.1) as f64 / days;
    // Less than two days says too little.
    (days >= 2.0 && per_day > 0.0).then(|| last.1 as f64 / per_day).filter(|d| *d <= FULL_WITHIN_DAYS).map(|d| d as i64)
}

pub async fn build(config: &AppConfig, pool: &FetcherPool, db: &Database, days: i64) -> Summary {
    let to = Utc::now();
    let from = to - Duration::days(days);
    let instances: Vec<Instance> =
        ArrApp::ALL.iter().flat_map(|app| config.arr_instances(*app).into_iter().map(|i| Instance { app: *app, zone: i.zone.map(|z| z.id.clone()) })).collect();
    let histories = join_all(instances.iter().map(|i| dlclient::history_since(config, i, from))).await;

    let mut added = Vec::new();
    let mut indexers: BTreeMap<String, (HashSet<String>, HashSet<String>)> = BTreeMap::new();
    for (inst, records) in instances.iter().zip(histories) {
        let what = match inst.app {
            ArrApp::Radarr => "movies",
            ArrApp::Sonarr => "episodes",
            ArrApp::Lidarr => "tracks",
        };
        let t = tally(inst.app, records.as_deref().unwrap_or_default());
        for (name, (grabbed, failed)) in t.indexers {
            let e = indexers.entry(name).or_default();
            e.0.extend(grabbed);
            e.1.extend(failed);
        }
        added.push(AddedSummary {
            instance: inst.label(config),
            what: what.into(),
            count: t.items.len(),
            titles: by_count(t.titles),
            failed: t.failed.len(),
            no_answer: records.is_none(),
        });
    }

    let replaced = db.replaced_since(from).unwrap_or_default();
    for (download, indexer) in &replaced {
        if let Some(i) = indexer {
            indexers.entry(i.trim_end_matches(" (Prowlarr)").to_string()).or_default().1.insert(download.to_uppercase());
        }
    }
    let mut indexers: Vec<IndexerSummary> = indexers.into_iter().map(|(name, (g, f))| IndexerSummary { name, grabbed: g.len(), failed: f.len() }).collect();
    indexers.sort_by_key(|i| std::cmp::Reverse((i.failed, i.grabbed)));

    let first = db.free_space_at(from.timestamp_millis()).unwrap_or_default();
    let mut disks = Vec::new();
    for n in pool.get_aggregate_stats().nodes.iter().filter(|n| n.connected && n.free_space_bytes > 0) {
        let then = first.iter().find(|(node, _, _)| *node == n.node).map(|(_, at, free)| (*at, *free));
        disks.push(DiskSummary {
            node: n.node.clone(),
            free_bytes: n.free_space_bytes,
            used_more_bytes: then.map(|t| t.1 - n.free_space_bytes),
            full_in_days: then.and_then(|t| full_in(t, (to.timestamp_millis(), n.free_space_bytes))),
        });
    }
    disks.sort_by(|a, b| a.node.cmp(&b.node));

    let (downloaded_bytes, uploaded_bytes) = db.transferred(from, to).unwrap_or_default();
    let (downloaded_before, uploaded_before) = db.transferred(from - Duration::days(days), from).unwrap_or_default();
    let (problems, still_open) = db.notices_since(from).unwrap_or_default();
    Summary { from, to, added, replaced: replaced.len(), problems, still_open, indexers, downloaded_bytes, uploaded_bytes, downloaded_before, uploaded_before, disks }
}

fn size(bytes: i64) -> String {
    let b = bytes as f64;
    if b >= 1e12 { format!("{:.1} TB", b / 1e12) } else { format!("{:.0} GB", b / 1e9) }
}

/// "12% more", for amounts that can be compared.
fn change(now: i64, before: i64) -> String {
    if now <= 0 || before <= 0 {
        return String::new();
    }
    match ((now - before) as f64 / before as f64 * 100.0).round() as i64 {
        0 => ", the same as before that".into(),
        p => format!(", {}% {} than before that", p.abs(), if p > 0 { "more" } else { "less" }),
    }
}

impl Summary {
    pub fn text(&self) -> String {
        let mut lines = Vec::new();
        for a in &self.added {
            if a.no_answer {
                lines.push(format!("• **{}** didn't answer, so its numbers are missing.", a.instance));
            } else if a.count > 0 || a.failed > 0 {
                let what = if a.count == 1 { a.what.trim_end_matches('s') } else { &a.what };
                let mut names = a.titles.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
                if a.titles.len() > 5 {
                    names += &format!(" and {} more", a.titles.len() - 5);
                }
                let failed = if a.failed > 0 { format!(" {} failed.", a.failed) } else { String::new() };
                let names = if names.is_empty() { ".".into() } else { format!(": {names}.") };
                lines.push(format!("• **{}** added {} {what}{names}{failed}", a.instance, a.count));
            }
        }
        if lines.is_empty() {
            lines.push("• Nothing new was added.".into());
        }
        if self.replaced > 0 {
            lines.push(format!("• Trackers dropped {} {}; Conduit took {} off and searched again.", self.replaced, if self.replaced == 1 { "torrent" } else { "torrents" }, if self.replaced == 1 { "it" } else { "them" }));
        }
        lines.push(match (self.problems, self.still_open) {
            (0, 0) => "• Nothing needed you.".into(),
            (p, 0) => format!("• {p} {} needed someone, and all of it is dealt with.", if p == 1 { "thing" } else { "things" }),
            (p, o) => format!("• {p} {} needed someone. {o} still open, behind the bell.", if p == 1 { "thing" } else { "things" }),
        });
        let trouble: Vec<String> = self.indexers.iter().filter(|i| i.failed > 0).take(3).map(|i| format!("{} ({} failed, {} grabbed)", i.name, i.failed, i.grabbed)).collect();
        if !trouble.is_empty() {
            lines.push(format!("• Most trouble: {}.", trouble.join(", ")));
        }
        lines.push(format!("• Downloaded {}{}. Uploaded {}{}.", size(self.downloaded_bytes), change(self.downloaded_bytes, self.downloaded_before), size(self.uploaded_bytes), change(self.uploaded_bytes, self.uploaded_before)));
        for d in &self.disks {
            let full = match d.full_in_days {
                Some(n) => format!(", full in about {n} {} at this rate", if n == 1 { "day" } else { "days" }),
                None => String::new(),
            };
            lines.push(format!("• **{}** has {} free{full}.", d.node, size(d.free_bytes)));
        }
        lines.join("\n")
    }
}

/// Sends it to the notification channels, and keeps it in the bell's history.
pub async fn send(config: &AppConfig, pool: &FetcherPool, db: &Database) -> Summary {
    let s = build(config, pool, db, 7).await;
    let text = s.text();
    db.notice_info("Your week in Conduit", &text.replace("**", ""), None);
    NotificationManager::dispatch(&config.notifications, "summary.weekly", None, "🐕 Your week in Conduit", &text, Some("#0EA5E9")).await;
    s
}

/// The latest moment, up to `now`, that a summary was due.
fn last_due<Z: TimeZone>(now: DateTime<Z>, weekday: u32, hour: u32) -> Option<DateTime<Z>> {
    let back = (now.weekday().num_days_from_monday() + 7 - weekday.min(6)) % 7;
    [back, back + 7].into_iter().find_map(|d| {
        let day = now.date_naive() - Duration::days(d as i64);
        // An hour the clocks skip is due an hour later.
        let at = [hour, hour + 1].iter().find_map(|h| now.timezone().from_local_datetime(&day.and_hms_opt(*h % 24, 0, 0)?).earliest())?;
        (at <= now).then_some(at)
    })
}

pub async fn run_loop(config_mgr: ConfigManager, pool: Arc<FetcherPool>, db: Database, handle: TaskHandle) {
    loop {
        // After the wait: just after a start, the fetchers and apps haven't answered yet.
        heartbeat_sleep(&handle, std::time::Duration::from_secs(300)).await;
        let config = config_mgr.get().await;
        let now = Utc::now();
        let last = db.get_sync_state(LAST_KEY).ok().flatten().and_then(|s| DateTime::parse_from_rfc3339(&s).ok());
        let Some(last) = last else {
            let _ = db.set_sync_state(LAST_KEY, &now.to_rfc3339());
            continue;
        };
        let c = &config.weekly_summary;
        let Some(due) = last_due(now.with_timezone(&Local), c.weekday, c.hour) else { continue };
        if last >= due {
            continue;
        }
        // Noted before sending, so a restart halfway doesn't send it twice.
        let _ = db.set_sync_state(LAST_KEY, &now.to_rfc3339());
        if c.enabled && now.signed_duration_since(due) < Duration::hours(LATE_HOURS) {
            send(&config, &pool, &db).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn it_is_due_once_a_week_at_the_chosen_hour() {
        // 2026-12-21 is a Monday.
        let at = |d: u32, h: u32| Utc.with_ymd_and_hms(2026, 12, d, h, 30, 0).unwrap();
        let due = |d, h| last_due(at(d, h), 0, 9).unwrap().to_rfc3339();
        assert_eq!(due(21, 9), "2026-12-21T09:00:00+00:00");
        assert_eq!(due(21, 8), "2026-12-14T09:00:00+00:00", "not yet today");
        assert_eq!(due(27, 23), "2026-12-21T09:00:00+00:00");
        assert_eq!(last_due(at(21, 9), 6, 23).unwrap().to_rfc3339(), "2026-12-20T23:00:00+00:00");
    }

    #[test]
    fn upgrades_count_once_and_failures_go_to_their_indexer() {
        let records: Vec<HistoryRecord> = serde_json::from_value(json!([
            {"eventType": "grabbed", "movieId": 1, "downloadId": "A", "data": {"indexer": "Bones (Prowlarr)"}},
            {"eventType": "downloadFolderImported", "movieId": 1, "downloadId": "A", "movie": {"title": "Some Movie"}},
            {"eventType": "downloadFolderImported", "movieId": 1, "downloadId": "B", "movie": {"title": "Some Movie"}},
            {"eventType": "grabbed", "movieId": 2, "downloadId": "C", "data": {"indexer": "Bones (Prowlarr)"}},
            {"eventType": "downloadFailed", "movieId": 2, "downloadId": "C", "data": {}},
        ])).unwrap();
        let t = tally(ArrApp::Radarr, &records);
        assert_eq!((t.items.len(), t.failed.len()), (1, 1));
        let bones = &t.indexers["Bones"];
        assert_eq!((bones.0.len(), bones.1.len()), (2, 1));
    }

    #[test]
    fn disks_are_forecast_only_when_they_fill_up() {
        let day = 86_400_000;
        assert_eq!(full_in((0, 800), (7 * day, 100)), Some(1));
        assert_eq!(full_in((0, 100), (7 * day, 800)), None, "it's emptying");
        assert_eq!(full_in((0, 1000), (day, 100)), None, "too short to say");
        assert_eq!(full_in((0, 1000), (7 * day, 999)), None, "years away");
    }

    #[test]
    fn the_message_reads_well() {
        let s = Summary {
            from: Utc::now(),
            to: Utc::now(),
            added: vec![
                AddedSummary { instance: "Radarr".into(), what: "movies".into(), count: 1, titles: vec!["Some Movie".into()], ..Default::default() },
                AddedSummary { instance: "Lidarr".into(), what: "tracks".into(), no_answer: true, ..Default::default() },
            ],
            replaced: 1,
            problems: 3,
            still_open: 1,
            indexers: vec![IndexerSummary { name: "Bones".into(), grabbed: 4, failed: 2 }],
            downloaded_bytes: 200_000_000_000,
            uploaded_bytes: 1_500_000_000_000,
            downloaded_before: 100_000_000_000,
            uploaded_before: 0,
            disks: vec![DiskSummary { node: "Kennel".into(), free_bytes: 900_000_000_000, used_more_bytes: Some(1), full_in_days: Some(9) }],
        };
        assert_eq!(
            s.text(),
            "• **Radarr** added 1 movie: Some Movie.\n\
             • **Lidarr** didn't answer, so its numbers are missing.\n\
             • Trackers dropped 1 torrent; Conduit took it off and searched again.\n\
             • 3 things needed someone. 1 still open, behind the bell.\n\
             • Most trouble: Bones (2 failed, 4 grabbed).\n\
             • Downloaded 200 GB, 100% more than before that. Uploaded 1.5 TB.\n\
             • **Kennel** has 900 GB free, full in about 9 days at this rate."
        );
    }
}
