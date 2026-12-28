// src/engines/pipeline.rs
use crate::config::{ArrApp, ConfigManager};
use crate::db::notices::NewNotice;
use crate::db::{ArrGrabRecord, Database};
use crate::engines::registry::{heartbeat_sleep, TaskHandle};
use crate::engines::sonarr_search::{self, Replacement, SeasonGap};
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

/// Above this many unregistered torrents at once, and above `MASS_FAILURE_SHARE` of a node's library
/// or `TRACKER_FAILURE_SHARE` of what one tracker has there, something else is the more likely
/// problem, not the torrents.
const MASS_FAILURE_MIN: usize = 5;
const MASS_FAILURE_SHARE: f64 = 0.05;
const TRACKER_FAILURE_SHARE: f64 = 0.5;

/// Start of the keys of this engine's notices in the bell.
const NOTICE_PREFIX: &str = "pipeline:";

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

/// Most of what a tracker has on a node is unregistered at once: the tracker is having problems. A
/// tracker that dropped some torrents while serving the rest really dropped them.
fn is_tracker_failure(faulty: usize, total: usize) -> bool {
    faulty > MASS_FAILURE_MIN && faulty as f64 > total as f64 * TRACKER_FAILURE_SHARE
}

/// Each tracker of a torrent once, by host.
fn tracker_hosts(trackers: &[fetcher_core::TrackerStat]) -> Vec<String> {
    let mut hosts: Vec<String> = trackers.iter().map(|t| t.host.to_lowercase()).filter(|h| !h.is_empty()).collect();
    hosts.sort_unstable();
    hosts.dedup();
    hosts
}

/// Nodes, and trackers on a node, where nothing may be removed right now, each with the reason.
#[derive(Default)]
struct Paused {
    nodes: HashMap<String, String>,
    trackers: HashMap<(String, String), String>,
}

impl Paused {
    /// `faulty` lists the unregistered torrents as (node, tracker hosts).
    fn assess<'a>(
        faulty: impl IntoIterator<Item = (&'a str, &'a [String])>,
        node_totals: &HashMap<String, usize>,
        tracker_totals: &HashMap<(String, String), usize>,
    ) -> Self {
        let mut nodes: HashMap<&str, usize> = HashMap::new();
        let mut trackers: HashMap<(String, String), usize> = HashMap::new();
        for (node, hosts) in faulty {
            *nodes.entry(node).or_default() += 1;
            for host in hosts {
                *trackers.entry((node.to_string(), host.clone())).or_default() += 1;
            }
        }
        let mut paused = Self::default();
        for (node, count) in nodes {
            let total = node_totals.get(node).copied().unwrap_or(0);
            if is_mass_failure(count, total) {
                paused.nodes.insert(node.to_string(), format!("{count} of its {total} torrents were reported unregistered at once"));
            }
        }
        for (key, count) in trackers {
            let total = tracker_totals.get(&key).copied().unwrap_or(0);
            if is_tracker_failure(count, total) {
                paused.trackers.insert(key, format!("{count} of its {total} torrents were reported unregistered at once"));
            }
        }
        paused
    }

    fn covers(&self, node: &str, hosts: &[String]) -> bool {
        self.nodes.contains_key(node) || hosts.iter().any(|h| self.trackers.contains_key(&(node.to_string(), h.clone())))
    }

    /// What the bell says. `waiting` counts the torrents per node that are over the hourly limit.
    fn notices(&self, waiting: &HashMap<String, usize>) -> Vec<NewNotice> {
        let notice = |key: String, title: String, message: String| NewNotice { key, kind: "removals".into(), title, message, ..Default::default() };
        let check = "Conduit won't remove any of them until this clears. Check whether the tracker is having problems; if it really dropped them, remove them on the Fetchers page under Errors.";
        let mut out: Vec<NewNotice> = Vec::new();
        for (node, why) in &self.nodes {
            out.push(notice(format!("{NOTICE_PREFIX}node:{node}"), format!("Unregistered torrents aren't being removed from {node}"), format!("{why}. {check}")));
        }
        for ((node, host), why) in self.trackers.iter().filter(|((node, _), _)| !self.nodes.contains_key(node)) {
            out.push(notice(
                format!("{NOTICE_PREFIX}tracker:{node}:{host}"),
                format!("{host} says most of its torrents on {node} are unregistered"),
                format!("{why}. {check}"),
            ));
        }
        for (node, count) in waiting {
            let left = if *count == 1 { "1 more is waiting".to_string() } else { format!("{count} more are waiting") };
            out.push(notice(
                format!("{NOTICE_PREFIX}slow:{node}"),
                format!("Removing unregistered torrents from {node} slowly"),
                format!("Conduit removes at most {MAX_REMOVALS_PER_WINDOW} an hour, in case the tracker is wrong. {left}, and will be handled on its own as the hour passes."),
            ));
        }
        out.sort_by(|a, b| a.key.cmp(&b.key));
        out
    }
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

/// True when some tracker announced fine and doesn't itself say "unregistered".
fn another_tracker_works(trackers: &[fetcher_core::TrackerStat], unregistered: &Regex) -> bool {
    trackers.len() > 1
        && trackers.iter().any(|t| t.last_announce_succeeded && !unregistered.is_match(&t.last_announce_result))
}

/// What came of looking for a replacement.
enum Searched {
    No,
    Yes,
    /// Not needed: the library has the whole finished season.
    HaveSeason(i64),
    /// A finished season with episodes missing: a season pack is looked for.
    Gap(SeasonGap),
}

/// Seasons a pack was looked for lately, so ten dropped episodes don't ask for the same one ten times.
fn season_asked(base: &str, gap: &SeasonGap) -> bool {
    type Asked = HashMap<(String, i64, i64), Instant>;
    static ASKED: std::sync::LazyLock<parking_lot::Mutex<Asked>> = std::sync::LazyLock::new(Default::default);
    let mut asked = ASKED.lock();
    asked.retain(|_, at| at.elapsed() < Duration::from_secs(24 * 3600));
    asked.insert((base.to_string(), gap.series_id, gap.season), Instant::now()).is_some()
}

/// Asking every indexer takes a while, so it doesn't hold up the pipeline.
fn fill_season(db: &Database, base: String, api_key: String, gap: SeasonGap, name: String, hash: String) {
    let db = db.clone();
    tokio::spawn(async move {
        let client = crate::net::pooled(Duration::from_secs(180));
        let (level, said) = match sonarr_search::complete_season(&client, &base, &api_key, &gap).await {
            Ok(said) => ("info", said),
            Err(why) => ("warn", format!("Couldn't look for a season pack: {why}")),
        };
        info!("After '{name}' was dropped: {said}");
        let _ = db.log_event("season_pack", level, &format!("After '{name}' was dropped: {said}"), None);
        db.notice_info(&format!("Season {}: {name}", gap.season), &format!("{said}."), Some(&hash));
    });
}

/// The Arr instance a grab belongs to, with what's needed to blocklist and re-search it.
struct ArrTarget<'a> {
    app_name: &'static str,
    base: String,
    api_key: &'a str,
    /// `/api/v3` for Sonarr/Radarr, `/api/v1` for Lidarr.
    api: &'static str,
    command: Option<serde_json::Value>,
}

impl<'a> ArrTarget<'a> {
    fn for_grab(config: &'a crate::config::AppConfig, grab: &ArrGrabRecord) -> Option<Self> {
        let (app, app_name, api) = match grab.item_type.as_str() {
            "series" => (ArrApp::Sonarr, "Sonarr", "/api/v3"),
            "movie" => (ArrApp::Radarr, "Radarr", "/api/v3"),
            "music" => (ArrApp::Lidarr, "Lidarr", "/api/v1"),
            _ => return None,
        };
        let inst = config.arr_for_zone(app, grab.zone_id.as_deref())?;
        // Never a whole-series or whole-discography search: a replacement covers only what the
        // dead release covered. Sonarr's command is worked out in `search` (it may need the API).
        let command = match app {
            ArrApp::Sonarr => None,
            ArrApp::Radarr => grab.movie_id.map(|id| json!({ "name": "MoviesSearch", "movieIds": [id] })),
            ArrApp::Lidarr => grab.album_id.map(|id| json!({ "name": "AlbumSearch", "albumIds": [id] })),
        };
        Some(Self { app_name, base: inst.base_url.trim_end_matches('/').to_string(), api_key: &inst.api_key, api, command })
    }

    /// Blocklists the release and drops its queue entry. `skipRedownload=true`: the search
    /// comes later, once, after the torrent is off the fetcher.
    async fn blocklist_queue_item(&self, client: &reqwest::Client, hash: &str, name: &str, grab: &ArrGrabRecord) {
        let extra = if self.app_name == "Sonarr" { "&includeUnknownSeriesItems=true" } else { "" };
        let queue_url = format!("{}{}/queue?pageSize=1000{extra}", self.base, self.api);
        let Ok(res) = client.get(&queue_url).header("X-Api-Key", self.api_key).send().await else { return };
        let Ok(queue_json) = res.json::<serde_json::Value>().await else { return };
        let Some(recs) = queue_json.get("records").and_then(|r| r.as_array()).or_else(|| queue_json.as_array()) else { return };
        for item in recs {
            let Some(q_id) = item.get("id").and_then(|v| v.as_i64()) else { continue };
            let download_id = item.get("downloadId").and_then(|v| v.as_str()).unwrap_or("");
            let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let matches = (!hash.is_empty() && download_id.eq_ignore_ascii_case(hash))
                || grab.download_id.as_deref().is_some_and(|d| !d.is_empty() && download_id.eq_ignore_ascii_case(d))
                || (!name.is_empty() && title.eq_ignore_ascii_case(name))
                || (!grab.release_title.is_empty() && title.eq_ignore_ascii_case(&grab.release_title));
            if !matches {
                continue;
            }
            let del_url = format!("{}{}/queue/{q_id}?removeFromClient=false&blocklist=true&skipRedownload=true", self.base, self.api);
            if let Ok(r) = client.delete(&del_url).header("X-Api-Key", self.api_key).send().await {
                if r.status().is_success() {
                    info!("MediaReplacer blocklisted the dead release and removed item #{q_id} from the {} queue", self.app_name);
                }
            }
        }
    }

    async fn search(&self, client: &reqwest::Client, grab: &ArrGrabRecord, torrent_name: &str) -> Searched {
        let body = if self.app_name == "Sonarr" {
            match sonarr_search::replacement_for(client, &self.base, self.api_key, grab, torrent_name).await {
                Ok(Replacement::Search(cmd)) => cmd,
                Ok(Replacement::HaveSeason(season)) => return Searched::HaveSeason(season),
                Ok(Replacement::CompleteSeason(gap)) => return Searched::Gap(gap),
                Err(why) => {
                    info!("Not asking Sonarr to search for a replacement for '{}': {why}", grab.release_title);
                    return Searched::No;
                }
            }
        } else {
            match &self.command {
                Some(cmd) => cmd.clone(),
                None => {
                    info!("Not asking {} to search for a replacement for '{}': no album or movie is recorded", self.app_name, grab.release_title);
                    return Searched::No;
                }
            }
        };
        let url = format!("{}{}/command", self.base, self.api);
        match client.post(&url).header("X-Api-Key", self.api_key).json(&body).send().await {
            Ok(res) if res.status().is_success() => {
                info!("Asked {} to search for a replacement for '{torrent_name}'", self.app_name);
                Searched::Yes
            }
            Ok(res) => {
                warn!("{} search command returned status {}", self.app_name, res.status());
                Searched::No
            }
            Err(e) => {
                error!("Failed to contact {} for MediaReplacer: {}", self.app_name, crate::net::error_text(&e));
                Searched::No
            }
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
    let mut checked_enrichment_hashes: std::collections::HashSet<String> = std::collections::HashSet::new();
    // Torrents already dealt with ("node:hash"), so one that stays in place (auto-remove off)
    // isn't re-searched every 30 s. Entries go once the torrent is gone.
    let mut handled: std::collections::HashSet<String> = std::collections::HashSet::new();
    // Cache the compiled unregistered-error regex and only rebuild it when the configured
    // pattern actually changes, rather than recompiling on every 30s tick.
    let mut cached_pattern: Option<String> = None;
    let mut cached_regex: Option<Regex> = None;

    // Built once, reused for every MediaReplacer re-search command below — previously this was
    // `reqwest::Client::new()` rebuilt per broken torrent found, with no timeout at all, so a
    // dead Sonarr/Radarr could hang this whole engine loop indefinitely.
    let client = crate::net::pooled(Duration::from_secs(10));

    loop {
        heartbeat_sleep(&handle, Duration::from_secs(30)).await;

        let config = config_mgr.get().await;
        if !config.rule_pipeline.enabled {
            let _ = db.notices_sync(NOTICE_PREFIX, &[]);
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

        // 0. Auto-enrich ONLY actively downloading or recently added intake torrents (last 15m)
        // that haven't been checked yet, and scan for unregistered torrents in one pass without
        // cloning the entire torrent pool.
        let now_ts = chrono::Utc::now().timestamp();
        let mut candidates = Vec::new();
        let mut totals: HashMap<String, usize> = HashMap::new();
        let mut matched = Vec::new();
        let mut name_counts: HashMap<String, usize> = HashMap::new();

        fetcher_pool.for_each_torrent(|t| {
            let is_recent_or_downloading = (now_ts - t.added_date) < 900 || t.percent_done < 1.0;
            if is_recent_or_downloading && !checked_enrichment_hashes.contains(&t.hash_string) {
                candidates.push((t.added_date, t.name.clone(), t.hash_string.clone(), t.node.clone(), t.total_size, t.tracker_stats.clone()));
            }

            *totals.entry(t.node.clone()).or_default() += 1;
            *name_counts.entry(t.name.clone()).or_default() += 1;
            let announces = t.tracker_stats.iter().map(|ts| ts.last_announce_result.as_str());
            // Another tracker still serving the torrent means it isn't dead.
            if another_tracker_works(&t.tracker_stats, regex) {
                return;
            }
            if let Some(reason) = unregistered_reason(t.error, &t.error_string, announces, regex) {
                matched.push((t.clone(), reason, tracker_hosts(&t.tracker_stats)));
            }
        });

        // Two at a time, the newest first.
        candidates.sort_by_key(|c| std::cmp::Reverse(c.0));
        candidates.truncate(2);
        checked_enrichment_hashes.extend(candidates.iter().map(|c| c.2.clone()));

        if checked_enrichment_hashes.len() > 10000 {
            checked_enrichment_hashes.clear();
        }

        if !candidates.is_empty() {
            let config_clone = config.clone();
            let db_clone = db.clone();
            tokio::spawn(async move {
                for (_, name, hash_string, node, total_size, trackers) in candidates {
                    let exists = db_clone.find_arr_grab_by_hash_or_name(&hash_string, &name).ok().flatten().is_some();
                    if !exists {
                        let _ = crate::api::torrent_routes::perform_enrichment_for_torrent(
                            &config_clone,
                            &db_clone,
                            &name,
                            &hash_string,
                            &node,
                            total_size,
                            crate::api::sync_routes::torrent_media_type(&config_clone.queue_routing, &trackers).as_deref(),
                        ).await;
                    }
                }
            });
        }

        let mut tracker_totals: HashMap<(String, String), usize> = HashMap::new();
        if !matched.is_empty() {
            fetcher_pool.for_each_torrent(|t| {
                for host in tracker_hosts(&t.tracker_stats) {
                    *tracker_totals.entry((t.node.clone(), host)).or_default() += 1;
                }
            });
        }
        let paused = Paused::assess(matched.iter().map(|(t, _, hosts)| (t.node.as_str(), hosts.as_slice())), &totals, &tracker_totals);
        // Torrents left for later because the node's hourly limit is used up.
        let mut waiting: HashMap<String, usize> = HashMap::new();

        let present: std::collections::HashSet<String> = matched.iter().map(|(t, _, _)| format!("{}:{}", t.node, t.hash_string)).collect();
        handled.retain(|k| present.contains(k));
        for (t, error_reason, hosts) in matched {
            if paused.covers(&t.node, &hosts) {
                continue;
            }
            let key = format!("{}:{}", t.node, t.hash_string);
            if handled.contains(&key) {
                continue;
            }
            if !take_removal_slot(recent_removals.entry(t.node.clone()).or_default(), Instant::now()) {
                *waiting.entry(t.node.clone()).or_default() += 1;
                continue;
            }

            handled.insert(key.clone());
            warn!(
                "Pipeline resolving unregistered torrent: '{}' on node '{}' (Reason: {})",
                t.name, t.node, error_reason
            );

            // 1. Find the grab record so Sonarr/Radarr/Lidarr can replace the release.
            let grab = if config.rule_pipeline.auto_trigger_media_replacer {
                let grab = db.find_arr_grab_by_hash_or_name(&t.hash_string, &t.name).ok().flatten();
                // Music too: a loose title match may be another release.
                let grab = grab.filter(|g| is_grab_for(&t.hash_string, &t.name, g));
                if grab.is_none() {
                    info!("MediaReplacer has no grab record for '{}'; not searching for a replacement", t.name);
                }
                grab
            } else {
                None
            };
            let arr = grab.as_ref().and_then(|g| ArrTarget::for_grab(&config, g));

            // 2. Blocklist the dead release in the Arr app (without letting it search yet).
            if let (Some(arr), Some(grab)) = (&arr, &grab) {
                arr.blocklist_queue_item(&client, &t.hash_string, &t.name, grab).await;
            }

            // 3. Remove it from the fetcher. Library files are never touched: Sonarr/Radarr
            //    replace them on their own when they import something better.
            let mut removed = false;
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
                    // Not removed: don't search either, and try again on a later pass.
                    handled.remove(&key);
                    warn!("Could not remove torrent '{}' from node '{}': {}", t.name, t.node, e);
                    continue;
                }
                removed = true;
            }

            // 4. Then search for a replacement, once.
            let mut re_searched = false;
            let mut note = String::new();
            if let (Some(arr), Some(grab)) = (&arr, &grab) {
                match arr.search(&client, grab, &t.name).await {
                    Searched::No => {}
                    Searched::Yes => re_searched = true,
                    Searched::HaveSeason(season) => note = format!(" Your library has all of season {season}, so nothing was searched."),
                    Searched::Gap(gap) => {
                        re_searched = true;
                        note = format!(" Season {} is over and your library lacks some of it, so it's looking for those episodes or a season pack.", gap.season);
                        if !season_asked(&arr.base, &gap) {
                            fill_season(&db, arr.base.clone(), arr.api_key.to_string(), gap, t.name.clone(), t.hash_string.clone());
                        }
                    }
                }
                // A record that is about another episode isn't this one's to change.
                if re_searched && !(arr.app_name == "Sonarr" && sonarr_search::is_about_another(grab, &t.name)) {
                    let _ = db.mark_grab_status(&grab.id, "replaced", true);
                }
            }

            if removed || re_searched {
                let msg = match (removed, re_searched) {
                    (true, true) => format!(
                        "🔄 **MediaReplacer Activated**: Torrent `{}` on `{}` was trumped/unregistered (_{}_).\nRemoved it from the fetcher and asked {} to search for a replacement. Your library was not changed.",
                        t.name, t.node, error_reason, arr.as_ref().map(|a| a.app_name).unwrap_or("the Arr app")
                    ),
                    (true, false) => format!(
                        "🗑️ **Error Pipeline**: Torrent `{}` on `{}` was unregistered (_{}_) and removed from the fetcher.",
                        t.name, t.node, error_reason
                    ),
                    _ => format!(
                        "🔎 **MediaReplacer**: Torrent `{}` on `{}` is unregistered (_{}_). Asked {} to search for a replacement; the torrent was left in place (auto-remove is off).",
                        t.name, t.node, error_reason, arr.as_ref().map(|a| a.app_name).unwrap_or("the Arr app")
                    ),
                } + &note;

                NotificationManager::dispatch(&config.notifications, "torrent.error_fixed", None, "Conduit Self-Healing Alert", &msg, Some("#e63946")).await;
                let _ = db.log_event(
                    "pipeline_error_fixed",
                    "warn",
                    &format!("Handled unregistered torrent '{}' on '{}' (reason: {}; removed: {removed}; searched: {re_searched})", t.name, t.node, error_reason),
                    None,
                );
                let what = match (removed, re_searched) {
                    (true, true) => "Its tracker no longer has it. Removed it from the fetcher and searched for a replacement.",
                    (true, false) => "Its tracker no longer has it. Removed it from the fetcher.",
                    _ => "Its tracker no longer has it. Searched for a replacement.",
                };
                db.notice_info(&format!("Unregistered: {}", t.name), &format!("{what}{note}"), Some(&t.hash_string));
            }
        }

        // Nothing listed yet (just started): a pause that is still going on isn't over.
        if totals.is_empty() {
            continue;
        }
        // Each one alerts once, when it opens in the bell.
        for n in db.notices_sync(NOTICE_PREFIX, &paused.notices(&waiting)).unwrap_or_default() {
            let slow = n.key.starts_with("pipeline:slow:");
            warn!("{}: {}", n.title, n.message);
            let (title, icon) = if slow { ("Conduit Self-Healing Slowed", "⏳") } else { ("Conduit Self-Healing Paused", "🛑") };
            NotificationManager::dispatch(&config.notifications, "torrent.error_fixed", None, title, &format!("{icon} **{}**: {}", n.title, n.message), Some("#e63946")).await;
            let _ = db.log_event("pipeline_halted", if slow { "warn" } else { "error" }, &format!("{}: {}", n.title, n.message), None);
        }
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
    fn a_working_second_tracker_keeps_the_torrent() {
        let re = Regex::new(&crate::config::RulePipelineConfig::default().unregistered_pattern).unwrap();
        let tr = |ok: bool, msg: &str| fetcher_core::TrackerStat {
            announce: String::new(), host: String::new(), seeder_count: 0, leecher_count: 0, download_count: 0,
            last_announce_succeeded: ok, last_announce_result: msg.into(), is_backup: false,
            last_announce_time: None, next_announce_time: None,
        };
        assert!(another_tracker_works(&[tr(false, "Unregistered torrent"), tr(true, "Success")], &re));
        assert!(!another_tracker_works(&[tr(false, "Unregistered torrent"), tr(false, "Connection failed")], &re));
        assert!(!another_tracker_works(&[tr(true, "Success")], &re), "one tracker: decided by its own message");
    }

    #[test]
    fn many_failures_at_once_halt_the_node() {
        assert!(is_mass_failure(957, 957));
        assert!(is_mass_failure(50, 50));
        assert!(is_mass_failure(80, 1349));
        assert!(!is_mass_failure(40, 1349), "3% can be one season replaced by a pack");
        assert!(!is_mass_failure(3, 3), "a tiny library can legitimately lose a few");
        assert!(!is_mass_failure(10, 1349));
    }

    fn assess(faulty: &[(&str, &[&str], usize)], nodes: &[(&str, usize)], trackers: &[(&str, &str, usize)]) -> Paused {
        let rows: Vec<(&str, Vec<String>)> = faulty
            .iter()
            .flat_map(|(node, hosts, n)| std::iter::repeat_n((*node, hosts.iter().map(|h| h.to_string()).collect()), *n))
            .collect();
        Paused::assess(
            rows.iter().map(|(n, h)| (*n, h.as_slice())),
            &nodes.iter().map(|(n, c)| (n.to_string(), *c)).collect(),
            &trackers.iter().map(|(n, h, c)| ((n.to_string(), h.to_string()), *c)).collect(),
        )
    }

    #[test]
    fn a_working_tracker_that_dropped_some_torrents_isnt_paused() {
        let p = assess(&[("main", &["tv.example"], 35)], &[("main", 1505)], &[("main", "tv.example", 676)]);
        assert!(!p.covers("main", &["tv.example".into()]));
        assert!(p.notices(&HashMap::new()).is_empty());
    }

    #[test]
    fn a_failing_tracker_pauses_only_its_own_torrents() {
        let p = assess(
            &[("main", &["broken.example"], 30), ("main", &["tv.example"], 2)],
            &[("main", 1505)],
            &[("main", "broken.example", 40), ("main", "tv.example", 676)],
        );
        assert!(p.covers("main", &["broken.example".into()]));
        assert!(!p.covers("main", &["tv.example".into()]));
        assert!(!p.covers("other", &["broken.example".into()]), "another fetcher is judged by itself");
        let n = p.notices(&HashMap::new());
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].key, "pipeline:tracker:main:broken.example");
        assert!(n[0].message.starts_with("30 of its 40 torrents"));
    }

    #[test]
    fn above_the_limit_the_whole_fetcher_is_paused_and_says_so_once() {
        let p = assess(&[("main", &["tv.example"], 60)], &[("main", 1000)], &[("main", "tv.example", 100)]);
        assert!(p.covers("main", &["anything.example".into()]));
        let keys: Vec<_> = p.notices(&HashMap::new()).into_iter().map(|n| n.key).collect();
        assert_eq!(keys, ["pipeline:node:main"]);
    }

    #[test]
    fn torrents_over_the_hourly_limit_are_announced() {
        let n = Paused::default().notices(&HashMap::from([("main".to_string(), 25)]));
        assert_eq!(n.len(), 1);
        assert!(n[0].key.starts_with("pipeline:slow:"));
        assert!(n[0].message.contains("25 more are waiting"));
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
