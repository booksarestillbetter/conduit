//! Follows every grab from the Arr app to Plex, and says where it stopped when it doesn't get there:
//! never reached a fetcher, stuck, vanished, not copied to the queue folder, not imported (or only
//! partly), or not in Plex. It only tells: what to do about it is up to a person, because the files
//! can be anywhere (a seedbox, or on their way through a sync tool).

use crate::config::{AppConfig, ArrApp, GrabWatchConfig};
use crate::db::{Database, GrabWatch, NewNotice, WatchItem};
use crate::dlclient::Instance;
use crate::fetcher::{FetcherPool, TorrentStatus};
use crate::plex_client;
use chrono::{DateTime, Duration, Local, Utc};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const PREFIX: &str = "grab:";
/// How often the Arr app or Plex is asked about the same grab.
const ASK_EVERY_MINS: i64 = 10;
/// How often all of a Plex server's titles are read to find one by its id.
const INDEX_EVERY_HOURS: i64 = 6;
/// A grab nobody acted on is forgotten after this long.
const GIVE_UP_DAYS: i64 = 30;

fn id_of(v: &Value) -> Option<i64> {
    v["id"].as_i64()
}

/// The movie, episodes or albums a webhook is about.
fn items_in(app: ArrApp, p: &Value) -> Vec<WatchItem> {
    let list = |many: &str, one: &str| -> Vec<Value> {
        p[many].as_array().cloned().filter(|a| !a.is_empty()).unwrap_or_else(|| p.get(one).filter(|v| v.is_object()).cloned().into_iter().collect())
    };
    match app {
        ArrApp::Radarr => id_of(&p["movie"]).map(|id| WatchItem { id, ..Default::default() }).into_iter().collect(),
        ArrApp::Sonarr => p["episodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| {
                let (season, episode) = (e["seasonNumber"].as_i64(), e["episodeNumber"].as_i64());
                Some(WatchItem { id: id_of(e)?, label: format!("S{:02}E{:02}", season.unwrap_or(0), episode.unwrap_or(0)), season, episode, ..Default::default() })
            })
            .collect(),
        ArrApp::Lidarr => list("albums", "album")
            .iter()
            .filter_map(|a| Some(WatchItem { id: id_of(a)?, label: a["title"].as_str().unwrap_or("an album").to_string(), ..Default::default() }))
            .collect(),
    }
}

pub(super) fn from_grab(app: ArrApp, zone: Option<&str>, p: &Value, now: DateTime<Utc>) -> Option<GrabWatch> {
    let items = items_in(app, p);
    if items.is_empty() {
        return None;
    }
    let owner = match app {
        ArrApp::Radarr => &p["movie"],
        ArrApp::Sonarr => &p["series"],
        ArrApp::Lidarr => &p["artist"],
    };
    let name = owner["title"].as_str().or(owner["name"].as_str()).unwrap_or("Something").to_string();
    let title = match (app, items.as_slice()) {
        (ArrApp::Radarr, _) => owner["year"].as_i64().filter(|y| *y > 0).map_or(name.clone(), |y| format!("{name} ({y})")),
        (_, [one]) => format!("{name} {}", one.label),
        (ArrApp::Sonarr, [first, ..]) if items.iter().all(|i| i.season == first.season) => format!("{name} season {} ({} episodes)", first.season.unwrap_or(0), items.len()),
        (_, many) => format!("{name} ({} {})", many.len(), if app == ArrApp::Lidarr { "albums" } else { "episodes" }),
    };
    let mut guids = Vec::new();
    for (key, scheme) in [("tmdbId", "tmdb"), ("tvdbId", "tvdb")] {
        guids.extend(owner[key].as_i64().filter(|i| *i > 0).map(|i| format!("{scheme}://{i}")));
    }
    guids.extend(owner["imdbId"].as_str().filter(|i| !i.is_empty()).map(|i| format!("imdb://{i}")));
    Some(GrabWatch {
        app: app.key().into(),
        zone_id: zone.map(str::to_string),
        download_id: p["downloadId"].as_str().filter(|d| !d.is_empty()).map(str::to_string),
        title,
        release: p["release"]["releaseTitle"].as_str().unwrap_or_default().to_string(),
        parent_id: (app != ArrApp::Radarr).then(|| id_of(owner)).flatten(),
        items,
        guids,
        plex_title: name,
        grabbed_at: now,
        ..Default::default()
    })
}

/// Called for every Sonarr/Radarr/Lidarr webhook.
pub fn on_arr_event(db: &Database, app: ArrApp, zone: Option<&str>, event: &str, p: &Value) {
    let now = Utc::now();
    let mine = |w: &GrabWatch| w.app == app.key() && w.zone_id.as_deref() == zone;
    let is = |e: &str| event.eq_ignore_ascii_case(e);
    let result = if is("Grab") {
        let Some(mut new) = from_grab(app, zone, p, now) else { return };
        // A small one can be done before the Arr app says it grabbed it.
        if let Some(d) = new.download_id.as_deref().and_then(|d| db.dl_get(d).ok().flatten()).filter(|d| d.staged_at.is_some()) {
            (new.node, new.seen_at, new.finished_at, new.staged_at) = (d.node, d.staged_at, d.staged_at, d.staged_at);
        }
        // A newer grab of the same thing takes over: only that one still has to arrive.
        let ids: HashSet<i64> = new.items.iter().map(|i| i.id).collect();
        db.grab_watch_update_open(|w| {
            let same = new.download_id.as_deref().is_some_and(|d| w.is_download(d));
            if mine(w) && (same || w.items.iter().filter(|i| !i.imported).all(|i| ids.contains(&i.id))) {
                w.closed = true;
            }
        })
        .and_then(|_| db.grab_watch_add(&new).map(|_| ()))
    } else if is("Download") || is("AlbumDownload") {
        let ids: HashSet<i64> = items_in(app, p).iter().map(|i| i.id).collect();
        let download = p["downloadId"].as_str().unwrap_or_default();
        db.grab_watch_update_open(|w| {
            if !mine(w) {
                return;
            }
            let known = w.items.iter().any(|i| ids.contains(&i.id));
            // Imported as something else than it was grabbed for: someone matched it by hand.
            let by_hand = !known && w.is_download(download);
            if known || by_hand {
                w.items.iter_mut().filter(|i| by_hand || ids.contains(&i.id)).for_each(|i| i.imported = true);
                w.imported_at = Some(now);
            }
        })
    } else if is("MovieDelete") || is("AlbumDelete") {
        let ids: HashSet<i64> = items_in(app, p).iter().map(|i| i.id).collect();
        drop_items(db, mine, &ids)
    } else if is("SeriesDelete") || is("ArtistDelete") {
        let parent = id_of(&p[if app == ArrApp::Sonarr { "series" } else { "artist" }]);
        db.grab_watch_update_open(|w| w.closed |= mine(w) && parent.is_some() && w.parent_id == parent)
    } else if (is("MovieFileDelete") || is("EpisodeFileDelete")) && !p["deleteReason"].as_str().is_some_and(|r| r.eq_ignore_ascii_case("upgrade")) {
        // Deleted again after it was imported: it isn't meant to be in Plex any more.
        let ids: HashSet<i64> = items_in(app, p).iter().map(|i| i.id).collect();
        drop_items(db, |w| mine(w) && w.all_imported(), &ids)
    } else {
        return;
    };
    if let Err(e) = result {
        tracing::warn!("Couldn't record a {} {event} for following: {e}", app.key());
    }
}

fn drop_items(db: &Database, mine: impl Fn(&GrabWatch) -> bool, ids: &HashSet<i64>) -> anyhow::Result<()> {
    db.grab_watch_update_open(|w| {
        if mine(w) {
            w.items.retain(|i| !ids.contains(&i.id));
            w.closed = w.items.is_empty();
        }
    })
}

/// A name as words, so a release title and a torrent or file name can be compared.
fn plain(name: &str) -> String {
    let lower = name.to_lowercase();
    let stem = [".mkv", ".mp4", ".avi", ".m4v", ".ts"].iter().find_map(|e| lower.strip_suffix(e)).unwrap_or(&lower);
    stem.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Called when a fetcher's done-hook reports that it copied a download (or couldn't).
pub fn on_staged(db: &Database, hash: Option<&str>, name: &str, node: &str, copy_ok: bool) {
    let now = Utc::now();
    let name = plain(name);
    let _ = db.grab_watch_update_open(|w| {
        if hash.is_some_and(|h| w.is_download(h)) || (!w.release.is_empty() && plain(&w.release) == name) {
            w.node.get_or_insert_with(|| node.to_string());
            w.seen_at.get_or_insert(now);
            w.finished_at.get_or_insert(now);
            w.copy_failed = !copy_ok;
            w.staged_at = copy_ok.then_some(now);
        }
    });
}

/// What a fetcher says about one torrent.
#[derive(Debug, Clone)]
struct Live {
    node: String,
    percent: f64,
    /// When it finished, or was added (Unix time).
    finished: i64,
    paused: bool,
}

/// What the checks remember between passes. Kept in memory: after a restart the clocks start
/// again, so a torrent list that's still loading is never mistaken for one with things missing.
#[derive(Default)]
pub struct Memory {
    missing_since: HashMap<i64, DateTime<Utc>>,
    asked_arr: HashMap<i64, DateTime<Utc>>,
    asked_plex: HashMap<i64, (DateTime<Utc>, PlexAnswer)>,
    indexed: HashMap<i64, DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PlexAnswer {
    /// It has all of it.
    Yes,
    /// It doesn't have the movie or show.
    No,
    /// It has the show, but not every episode.
    Partly,
    /// A server didn't answer.
    Unknown,
    /// No server has a library for this kind of thing.
    NotKept,
}

fn when(t: DateTime<Utc>) -> String {
    t.with_timezone(&Local).format("%b %-d, %H:%M").to_string()
}

fn missing(items: &[WatchItem], done: impl Fn(&WatchItem) -> bool) -> String {
    let left: Vec<&str> = items.iter().filter(|i| !done(i)).map(|i| i.label.as_str()).collect();
    if left.len() > 12 {
        format!("{} and {} more", left[..12].join(", "), left.len() - 12)
    } else {
        left.join(", ")
    }
}

fn percent(p: f64) -> i64 {
    ((p * 100.0) as i64).clamp(0, 100)
}

/// The facts about one grab that aren't in its record.
struct Facts<'a> {
    now: DateTime<Utc>,
    live: Option<&'a Live>,
    missing_since: Option<DateTime<Utc>>,
    /// Whether this fetcher's done-hook has reported a copy before. One without the hook hands its
    /// files over some other way, so a missing report means nothing.
    hook: bool,
    /// Conduit took it off as unregistered, and asked for a replacement.
    replaced: bool,
    label: &'a str,
}

/// Where a grab that hasn't been imported stopped, if it's been there too long: a short name for
/// the place and what to tell. The wording holds still, so the notice isn't rewritten every pass.
fn stopped_at(w: &GrabWatch, c: &GrabWatchConfig, f: &Facts) -> Option<(&'static str, String)> {
    let (now, label) = (f.now, f.label);
    let over = |since: DateTime<Utc>, limit: Duration| now - since >= limit;
    let import_limit = Duration::hours(c.import_hours.max(1));
    let node = w.node.as_deref().unwrap_or("its fetcher");

    if let Some(at) = w.imported_at {
        return over(at, import_limit).then(|| {
            let (n, all) = (w.items.iter().filter(|i| i.imported).count(), w.items.len());
            let left = missing(&w.items, |i| i.imported);
            ("partial", format!("{label} imported {n} of {all} from this grab, the last on {}. Still missing: {left}.", when(at)))
        });
    }
    if let Some(at) = w.staged_at {
        return over(at, import_limit).then(|| {
            ("import", format!("{node} finished it and copied it to its queue folder on {}, but {label} hasn't imported it. If that folder is synced to another machine, check that the sync finished; otherwise look for it in {label}'s queue.", when(at)))
        });
    }
    if w.copy_failed {
        return Some(("copy", format!("{node} finished it, but its done-hook couldn't copy it to the queue folder, so {label} can't import it. Check that the folder exists and has room, then copy the files there yourself.")));
    }
    if let Some(since) = f.missing_since.filter(|_| w.seen_at.is_some()) {
        let limit = if f.replaced { Duration::hours(c.replace_hours.max(1)) } else { Duration::minutes(c.gone_mins.max(5)) };
        return over(since, limit).then(|| {
            let far = if w.finished_at.is_some() { "had finished".to_string() } else { format!("was at {}%", percent(w.progress)) };
            let message = if f.replaced {
                format!("The tracker dropped this torrent, so Conduit took it off {node} and searched for another one. {label} hasn't grabbed one since.")
            } else {
                format!("It vanished: the torrent {far} on {node}, and now it isn't on any fetcher. {label} never imported it. Search for it again if you still want it.")
            };
            ("gone", message)
        });
    }
    if let Some(at) = w.finished_at {
        if w.had_it && over(at, Duration::minutes(c.had_mins.max(5))) {
            return Some(("had", format!("{node} already had this torrent, finished before {label} grabbed it on {}. A done-hook runs only when a download finishes, so nothing will copy it to the queue folder this time. Copy the files there, or run the fetcher's done-hook for this torrent.", when(w.grabbed_at))));
        }
        if f.hook && over(at, Duration::minutes(c.copy_mins.max(5))) {
            return Some(("copy", format!("It finished on {node} on {}, but the done-hook hasn't reported copying it to the queue folder, so {label} can't import it.", when(at))));
        }
        return over(at, import_limit).then(|| {
            ("import", format!("It finished on {node} on {}, but {label} hasn't imported it. If a sync tool brings {node}'s files over, check that it finished.", when(at)))
        });
    }
    if let Some(t) = f.live {
        let since = w.progress_at.or(w.seen_at).unwrap_or(w.grabbed_at);
        return over(since, Duration::hours(c.stalled_hours.max(1))).then(|| {
            let how = if t.paused { "It's paused" } else { "It's stuck" };
            ("stalled", format!("{how} at {}% on {} and hasn't moved since {}.", percent(w.progress), t.node, when(since)))
        });
    }
    // Never seen on a fetcher.
    let torrent = w.download_id.as_deref().is_some_and(|d| matches!(d.len(), 40 | 64) && d.bytes().all(|b| b.is_ascii_hexdigit()));
    if torrent {
        let limit = Duration::minutes(c.start_mins.max(5));
        let missing_long = f.missing_since.is_some_and(|s| over(s, limit.min(Duration::minutes(c.gone_mins.max(5)))));
        (over(w.grabbed_at, limit) && missing_long).then(|| ("start", format!("{label} grabbed it on {}, but it never showed up on any fetcher.", when(w.grabbed_at))))
    } else {
        // Usenet, or a client Conduit can't see: only the end result says anything.
        let limit = Duration::hours(c.stalled_hours.max(1)) + import_limit;
        over(w.grabbed_at, limit).then(|| ("import", format!("{label} grabbed it on {} and hasn't imported it. Conduit can't see this download on any of its fetchers.", when(w.grabbed_at))))
    }
}

/// Asks the Arr app what became of this download, in case its webhook didn't reach Conduit.
/// `removed`: the Arr app took it off its queue, which it also does after an import or a failure.
/// `false` when it couldn't be asked.
async fn check_history(config: &AppConfig, db: &Database, w: &mut GrabWatch, app: ArrApp, removed: bool) -> bool {
    let Some(id) = w.download_id.clone() else { return true };
    let Some(records) = crate::dlclient::history_of(config, app, w.zone_id.as_deref(), &id).await else { return false };
    let item_key = match app {
        ArrApp::Radarr => "movieId",
        ArrApp::Sonarr => "episodeId",
        ArrApp::Lidarr => "albumId",
    };
    let mut imported = HashSet::new();
    let mut last: Option<DateTime<Utc>> = None;
    let (mut ignored, mut failed) = (false, false);
    for r in records.iter().filter(|r| r["date"].as_str().and_then(|d| DateTime::parse_from_rfc3339(d).ok()).is_none_or(|d| d >= w.grabbed_at - Duration::minutes(5))) {
        let event = r["eventType"].as_str().unwrap_or_default().to_ascii_lowercase();
        if event.contains("imported") {
            imported.extend(r[item_key].as_i64());
            last = last.max(r["date"].as_str().and_then(|d| DateTime::parse_from_rfc3339(d).ok()).map(|d| d.with_timezone(&Utc)));
        }
        ignored |= event == "downloadignored";
        failed |= event == "downloadfailed";
    }
    // Neither imported nor failed: a person removed it from the queue.
    ignored |= removed && !failed && imported.is_empty() && w.imported_at.is_none();
    let change = |w: &mut GrabWatch| {
        for i in w.items.iter_mut().filter(|i| !i.imported && imported.contains(&i.id)) {
            i.imported = true;
            w.imported_at = w.imported_at.max(last).or_else(|| Some(Utc::now()));
        }
        // Someone told the Arr app to stop following it.
        w.closed |= ignored;
    };
    change(w);
    let _ = db.grab_watch_update(w.id, change);
    true
}

/// Asks the Plex servers this instance belongs to, and marks what they have. `thorough` reads
/// whole libraries, to find something Plex lists under another title.
pub(crate) async fn ask_plex(config: &AppConfig, w: &mut GrabWatch, app: ArrApp, thorough: bool) -> PlexAnswer {
    let nodes = crate::api::arr_routes::zone_scoped_plex_nodes(config, w.zone_id.as_deref(), &config.plex);
    let kind = match app {
        ArrApp::Radarr => "movie",
        ArrApp::Sonarr => "show",
        ArrApp::Lidarr => return PlexAnswer::NotKept,
    };
    if !config.plex.enabled || nodes.is_empty() {
        return PlexAnswer::NotKept;
    }
    let client_id = &config.plex.client_identifier;
    let (mut kept, mut unknown, mut found) = (false, false, false);
    for n in &nodes {
        let token = n.token_override.as_deref().filter(|t| !t.is_empty()).unwrap_or(&config.plex.token);
        let copies = match plex_client::find_title(&n.url, token, client_id, kind, &w.plex_title, &w.guids).await {
            Ok(None) => continue,
            Ok(Some(c)) if c.is_empty() && thorough => plex_client::index_library(&n.url, token, client_id, kind).await.map(|i| i.find(&w.guids)),
            Ok(Some(c)) => Ok(c),
            Err(e) => Err(e),
        };
        kept = true;
        let Ok(copies) = copies else {
            unknown = true;
            continue;
        };
        for copy in copies {
            found = true;
            if app == ArrApp::Radarr {
                w.items.iter_mut().for_each(|i| i.in_plex = true);
                continue;
            }
            match plex_client::fetch_episodes(&n.url, token, client_id, &copy.rating_key).await {
                Ok(eps) => w.items.iter_mut().for_each(|i| i.in_plex |= matches!((i.season, i.episode), (Some(s), Some(e)) if eps.contains_key(&(s, e)))),
                Err(_) => unknown = true,
            }
        }
    }
    match (w.items.iter().all(|i| i.in_plex), kept) {
        (_, false) => PlexAnswer::NotKept,
        (true, _) => PlexAnswer::Yes,
        _ if unknown => PlexAnswer::Unknown,
        _ if found => PlexAnswer::Partly,
        _ => PlexAnswer::No,
    }
}

/// Notes what the fetchers say about a grab now.
fn note_progress(w: &mut GrabWatch, t: &Live, now: DateTime<Utc>) {
    if w.seen_at.is_none() {
        w.seen_at = Some(now);
        w.had_it = t.percent >= 1.0 && t.finished > 0 && t.finished < w.grabbed_at.timestamp() - 300;
    }
    if w.node.as_deref() != Some(t.node.as_str()) {
        w.node = Some(t.node.clone());
    }
    if t.percent > w.progress + 0.0001 || w.progress_at.is_none() {
        w.progress = t.percent;
        w.progress_at = Some(now);
    }
    if t.percent >= 1.0 {
        w.finished_at.get_or_insert(now);
    }
}

/// One look at everything being followed. Returns the problems that just started.
pub async fn pass(config: &AppConfig, pool: &FetcherPool, db: &Database, mem: &mut Memory) -> Vec<NewNotice> {
    pass_at(config, pool, db, mem, Utc::now()).await
}

async fn pass_at(config: &AppConfig, pool: &FetcherPool, db: &Database, mem: &mut Memory, now: DateTime<Utc>) -> Vec<NewNotice> {
    let c = &config.grab_watch;
    if !c.enabled {
        let _ = db.grab_watch_update_open(|w| w.closed = true);
        let _ = db.notices_sync(PREFIX, &[]);
        return vec![];
    }
    let Ok(open) = db.grab_watch_open() else { return vec![] };
    let ids: HashSet<i64> = open.iter().map(|w| w.id).collect();
    mem.missing_since.retain(|k, _| ids.contains(k));
    mem.asked_arr.retain(|k, _| ids.contains(k));
    mem.asked_plex.retain(|k, _| ids.contains(k));
    mem.indexed.retain(|k, _| ids.contains(k));
    if open.is_empty() {
        let _ = db.notices_sync(PREFIX, &[]);
        return vec![];
    }

    let (mut by_hash, mut by_name) = (HashMap::new(), HashMap::new());
    {
        let hashes: HashSet<String> = open.iter().filter_map(|w| w.download_id.as_ref().map(|d| d.to_ascii_lowercase())).collect();
        let names: HashSet<String> = open.iter().map(|w| plain(&w.release)).filter(|n| !n.is_empty()).collect();
        pool.for_each_torrent(|t| {
            let live = || Live { node: t.node.clone(), percent: t.percent_done, finished: if t.done_date > 0 { t.done_date } else { t.added_date }, paused: t.status == TorrentStatus::Stopped };
            let hash = t.hash_string.to_ascii_lowercase();
            if hashes.contains(&hash) {
                by_hash.insert(hash, live());
            }
            let name = plain(&t.name);
            if names.contains(&name) {
                by_name.insert(name, live());
            }
        });
    }
    // Something is only missing when every fetcher it could be on has answered.
    let nodes: Vec<String> = pool.list_clients().iter().map(|c| c.node_name().to_string()).collect();
    let all_up = !nodes.is_empty() && nodes.iter().all(|n| pool.is_node_connected(n));
    let elsewhere = db.notices_active_elsewhere(PREFIX).unwrap_or_default();
    let mut problems = Vec::new();

    for mut w in open {
        let Some(app) = ArrApp::from_key(&w.app) else { continue };
        let inst = Instance { app, zone: w.zone_id.clone() };
        if now - w.grabbed_at > Duration::days(GIVE_UP_DAYS) || config.arr_for_zone(app, w.zone_id.as_deref()).is_none() {
            let _ = db.grab_watch_update(w.id, |w| w.closed = true);
            continue;
        }
        let label = inst.label(config);
        let live = w.download_id.as_ref().and_then(|d| by_hash.get(&d.to_ascii_lowercase())).or_else(|| by_name.get(&plain(&w.release)));
        match live {
            Some(t) => {
                mem.missing_since.remove(&w.id);
                note_progress(&mut w, t, now);
                let _ = db.grab_watch_update(w.id, |w| note_progress(w, t, now));
            }
            None if w.node.as_deref().filter(|_| w.seen_at.is_some()).map_or(all_up, |n| pool.is_node_connected(n)) => {
                mem.missing_since.entry(w.id).or_insert(now);
            }
            None => {
                mem.missing_since.remove(&w.id);
            }
        }

        let notice = |w: &GrabWatch, stage: &str, message: String| NewNotice {
            key: format!("{PREFIX}{}:{stage}", w.id),
            kind: "incomplete".into(),
            title: w.title.clone(),
            message,
            target: w.download_id.clone(),
            app: Some(w.app.clone()),
            zone_id: w.zone_id.clone(),
        };

        if !w.all_imported() {
            let facts = Facts {
                now,
                live,
                missing_since: mem.missing_since.get(&w.id).copied(),
                hook: w.node.as_deref().is_some_and(|n| db.fetcher_hook_reports(n)),
                replaced: w.download_id.as_deref().is_some_and(|d| db.grab_was_replaced(d)),
                label: &label,
            };
            let Some((stage, _)) = stopped_at(&w, c, &facts) else { continue };
            let known = db.notice_active(&format!("{PREFIX}{}:{stage}", w.id));
            let removed_at = w.download_id.as_deref().and_then(|d| db.dl_get(d).ok().flatten())
                .filter(|i| i.status == "removed" && i.app == w.app && i.zone_id == w.zone_id)
                .and_then(|i| i.removed_at)
                .filter(|at| *at >= w.grabbed_at);
            let ask = mem.asked_arr.get(&w.id).is_none_or(|t| now - *t >= Duration::minutes(ASK_EVERY_MINS) || removed_at.is_some_and(|at| at > *t));
            if ask && (stage != "stalled" || removed_at.is_some()) {
                if check_history(config, db, &mut w, app, removed_at.is_some()).await {
                    mem.asked_arr.insert(w.id, now);
                } else if !known {
                    // Not sure, so not said. The app being down is reported by itself.
                    continue;
                }
                if w.closed || w.all_imported() {
                    continue;
                }
            }
            // The import that check found may have changed the story.
            let Some((stage, message)) = stopped_at(&w, c, &facts) else { continue };
            let covered = elsewhere.iter().any(|(key, title, target)| {
                target.as_deref().is_some_and(|t| w.is_download(t)) || (key.starts_with("file:") && !w.release.is_empty() && plain(title) == plain(&w.release))
            });
            // Dismissed before: a restart, which forgets how long things took, doesn't bring it back.
            let key = format!("{PREFIX}{}:{stage}", w.id);
            let dismissed = stage != "stalled" && !db.notice_active(&key) && db.notice_dismissed(&key);
            if !covered && !dismissed {
                problems.push(notice(&w, stage, message));
            }
            continue;
        }

        let since = w.imported_at.unwrap_or(now);
        let due = now - since >= Duration::hours(c.plex_hours.max(1));
        let answer = match mem.asked_plex.get(&w.id) {
            Some((at, a)) if now - *at < Duration::minutes(ASK_EVERY_MINS) => *a,
            _ => {
                let thorough = due && mem.indexed.get(&w.id).is_none_or(|t| now - *t >= Duration::hours(INDEX_EVERY_HOURS));
                let a = ask_plex(config, &mut w, app, thorough).await;
                if thorough && a != PlexAnswer::Unknown {
                    mem.indexed.insert(w.id, now);
                }
                let has: HashSet<i64> = w.items.iter().filter(|i| i.in_plex).map(|i| i.id).collect();
                let _ = db.grab_watch_update(w.id, |w| {
                    w.items.iter_mut().filter(|i| has.contains(&i.id)).for_each(|i| i.in_plex = true);
                    if a == PlexAnswer::Yes {
                        w.plex_at.get_or_insert(now);
                    }
                    w.closed |= matches!(a, PlexAnswer::Yes | PlexAnswer::NotKept);
                });
                mem.asked_plex.insert(w.id, (now, a));
                a
            }
        };
        let known = db.notice_active(&format!("{PREFIX}{}:plex", w.id));
        match answer {
            PlexAnswer::Yes | PlexAnswer::NotKept => {}
            PlexAnswer::Unknown if !known => {}
            PlexAnswer::Partly if due => problems.push(notice(&w, "plex", format!("{label} imported it on {}, and Plex has the show but not {}. Scan the library in Plex, and check that Plex can see the files.", when(since), missing(&w.items, |i| i.in_plex)))),
            _ if due => problems.push(notice(&w, "plex", format!("{label} imported it on {}, but it isn't in Plex. Scan the library in Plex, and check that Plex can see the file and matched it to the right title.", when(since)))),
            _ => {}
        }
    }
    db.notices_sync(PREFIX, &problems).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ArrNodeConfig, FetcherNodeConfig, PlexNodeConfig};
    use crate::fetcher::Torrent;
    use axum::{extract::{Query, State}, routing::get, Json, Router};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    /// Radarr's and Sonarr's history, and one Plex server with a movie and a show library.
    #[derive(Clone, Default)]
    struct Fake {
        history: Arc<Mutex<Vec<Value>>>,
        movies: Arc<Mutex<Vec<Value>>>,
        shows: Arc<Mutex<Vec<Value>>>,
        episodes: Arc<Mutex<Vec<Value>>>,
        plex_down: Arc<Mutex<bool>>,
    }

    struct Setup {
        fake: Fake,
        config: AppConfig,
        pool: FetcherPool,
        db: Database,
        mem: Memory,
        start: DateTime<Utc>,
        _dir: tempfile::TempDir,
    }

    async fn setup() -> Setup {
        let fake = Fake::default();
        let list = |items: Vec<Value>, q: HashMap<String, String>| {
            let want = q.get("title").map(|t| t.to_lowercase());
            let hits: Vec<Value> = items.into_iter().filter(|i| want.as_ref().is_none_or(|w| i["title"].as_str().unwrap().to_lowercase().contains(w))).collect();
            Json(json!({"MediaContainer": {"size": hits.len(), "totalSize": hits.len(), "Metadata": hits}}))
        };
        let app = Router::new()
            .route("/api/v3/history", get(|State(f): State<Fake>| async move { Json(json!({"records": *f.history.lock().unwrap()})) }))
            .route("/library/sections", get(|State(f): State<Fake>| async move {
                if *f.plex_down.lock().unwrap() {
                    return Err(axum::http::StatusCode::SERVICE_UNAVAILABLE);
                }
                Ok(Json(json!({"MediaContainer": {"Directory": [{"key": "1", "type": "movie", "title": "Movies"}, {"key": "2", "type": "show", "title": "TV"}]}})))
            }))
            .route("/library/sections/1/all", get(move |State(f): State<Fake>, Query(q): Query<HashMap<String, String>>| async move { list(f.movies.lock().unwrap().clone(), q) }))
            .route("/library/sections/2/all", get(move |State(f): State<Fake>, Query(q): Query<HashMap<String, String>>| async move { list(f.shows.lock().unwrap().clone(), q) }))
            .route("/library/metadata/{key}/allLeaves", get(|State(f): State<Fake>| async move {
                let eps = f.episodes.lock().unwrap().clone();
                Json(json!({"MediaContainer": {"size": eps.len(), "totalSize": eps.len(), "Metadata": eps}}))
            }))
            .with_state(fake.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let mut config = AppConfig::default();
        let node = ArrNodeConfig { name: "Main".into(), base_url: url.clone(), api_key: "k".into(), ..Default::default() };
        config.radarr.enabled = true;
        config.radarr.primary = Some(node.clone());
        config.sonarr.enabled = true;
        config.sonarr.primary = Some(node);
        config.plex.enabled = true;
        config.plex.token = "t".into();
        config.plex.nodes = vec![serde_json::from_value::<PlexNodeConfig>(json!({"name": "Plex", "url": url, "enabled": true})).unwrap()];
        config.nodes.insert("box".into(), serde_json::from_value::<FetcherNodeConfig>(json!({"name": "box", "host": "127.0.0.1", "port": 9, "enabled": true})).unwrap());
        let pool = FetcherPool::new();
        pool.sync_nodes_from_config(&config);
        let dir = tempfile::TempDir::new().unwrap();
        let db = Database::init(dir.path().join("t.db"), Some("secret")).unwrap();
        Setup { fake, config, pool, db, mem: Memory::default(), start: Utc::now(), _dir: dir }
    }

    impl Setup {
        fn hook(&self, app: ArrApp, event: &str, p: Value) {
            on_arr_event(&self.db, app, None, event, &p);
        }

        fn torrents(&self, percent: Option<f64>) {
            let list = percent.map(|p| {
                serde_json::from_value::<Torrent>(json!({"id": 1, "name": "Some.Movie.2020.1080p", "hashString": HASH, "status": 4, "percentDone": p, "addedDate": self.start.timestamp()})).unwrap()
            });
            self.pool.update_node_cache("box", list.into_iter().collect(), 0, 1);
        }

        /// The open problems, as (stage, message), when it's `mins` after the start.
        async fn after(&mut self, mins: i64) -> Vec<(String, String)> {
            pass_at(&self.config, &self.pool, &self.db, &mut self.mem, self.start + Duration::minutes(mins)).await;
            let open = self.db.grab_watch_open().unwrap();
            let stages = ["start", "stalled", "gone", "had", "copy", "import", "partial", "plex"];
            let elsewhere = self.db.notices_active_elsewhere("none:").unwrap();
            elsewhere
                .into_iter()
                .filter_map(|(key, _, _)| {
                    let stage = stages.iter().find(|s| key.ends_with(&format!(":{s}")))?;
                    Some((stage.to_string(), format!("{} followed", open.len())))
                })
                .collect()
        }

        async fn stages(&mut self, mins: i64) -> Vec<String> {
            self.after(mins).await.into_iter().map(|(s, _)| s).collect()
        }
    }

    fn movie(id: i64) -> Value {
        json!({
            "movie": {"id": id, "title": "Some Movie", "year": 2020, "tmdbId": 5},
            "release": {"releaseTitle": "Some.Movie.2020.1080p"}, "downloadId": HASH.to_uppercase()
        })
    }

    fn pack(episodes: &[i64]) -> Value {
        json!({
            "series": {"id": 3, "title": "Good Boys", "tvdbId": 9},
            "episodes": episodes.iter().map(|e| json!({"id": 100 + e, "seasonNumber": 1, "episodeNumber": e})).collect::<Vec<_>>(),
            "release": {"releaseTitle": "Good.Boys.S01.1080p"}, "downloadId": HASH
        })
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_grab_that_makes_it_says_nothing() {
        let mut s = setup().await;
        s.hook(ArrApp::Radarr, "Grab", movie(1));
        s.torrents(Some(0.5));
        assert!(s.stages(1).await.is_empty());
        s.torrents(Some(1.0));
        assert!(s.stages(20).await.is_empty());
        on_staged(&s.db, Some(HASH), "Some.Movie.2020.1080p", "box", true);
        s.hook(ArrApp::Radarr, "Download", movie(1));
        s.fake.movies.lock().unwrap().push(json!({"ratingKey": "7", "title": "Some Movie", "Guid": [{"id": "tmdb://5"}]}));
        assert!(s.stages(300).await.is_empty());
        assert!(s.db.grab_watch_open().unwrap().is_empty(), "it's in Plex, so there's nothing left to follow");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn never_reaching_a_fetcher_is_told_only_when_the_fetcher_answers() {
        let mut s = setup().await;
        s.hook(ArrApp::Radarr, "Grab", movie(1));
        assert!(s.stages(60).await.is_empty(), "the fetcher hasn't answered yet");
        s.torrents(None);
        assert!(s.stages(61).await.is_empty(), "only just found missing");
        assert_eq!(s.stages(80).await, ["start"]);
        s.torrents(Some(0.1));
        assert!(s.stages(81).await.is_empty(), "it turned up");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stalled_and_vanished_downloads_are_told() {
        let mut s = setup().await;
        s.hook(ArrApp::Radarr, "Grab", movie(1));
        s.torrents(Some(0.4));
        assert!(s.stages(1).await.is_empty());
        assert!(s.stages(23 * 60).await.is_empty());
        assert_eq!(s.stages(25 * 60).await, ["stalled"]);
        s.torrents(Some(0.6));
        assert!(s.stages(25 * 60 + 2).await.is_empty(), "it moved again");
        s.torrents(None);
        assert!(s.stages(25 * 60 + 4).await.is_empty());
        s.config.grab_watch.gone_mins = 60;
        assert!(s.stages(25 * 60 + 30).await.is_empty(), "the limit is a setting");
        s.config.grab_watch.gone_mins = 15;
        assert_eq!(s.stages(25 * 60 + 30).await, ["gone"]);
        s.hook(ArrApp::Radarr, "MovieDelete", movie(1));
        assert!(s.stages(25 * 60 + 32).await.is_empty(), "nobody wants it any more");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn finished_but_not_imported_depends_on_the_done_hook() {
        let mut s = setup().await;
        s.hook(ArrApp::Radarr, "Grab", movie(1));
        s.torrents(Some(1.0));
        assert!(s.stages(1).await.is_empty());
        assert!(s.stages(120).await.is_empty(), "this fetcher has never reported a copy, so that proves nothing");
        assert_eq!(s.stages(6 * 60 + 5).await, ["import"]);

        // The Arr app says it did import it: its webhook never arrived.
        s.fake.history.lock().unwrap().push(json!({"eventType": "downloadFolderImported", "downloadId": HASH.to_uppercase(), "movieId": 1, "date": s.start.to_rfc3339()}));
        assert!(s.stages(6 * 60 + 20).await.iter().all(|x| x != "import"));

        // With a done-hook that reports, a missing copy is told sooner.
        let mut s = setup().await;
        let mut old = pack(&[1]);
        old["downloadId"] = json!("b".repeat(40));
        s.hook(ArrApp::Sonarr, "Grab", old);
        on_staged(&s.db, Some(&"b".repeat(40)), "x", "box", true);
        s.hook(ArrApp::Radarr, "Grab", movie(1));
        s.torrents(Some(1.0));
        assert!(s.stages(1).await.is_empty());
        assert_eq!(s.stages(70).await, ["copy"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_torrent_the_fetcher_already_had_is_told_soon() {
        let mut s = setup().await;
        s.hook(ArrApp::Radarr, "Grab", movie(1));
        let old = json!({"id": 1, "name": "x", "hashString": HASH, "status": 6, "percentDone": 1.0, "doneDate": s.start.timestamp() - 86_400});
        s.pool.update_node_cache("box", vec![serde_json::from_value(old).unwrap()], 0, 1);
        assert!(s.stages(1).await.is_empty());
        s.config.grab_watch.had_mins = 60;
        assert!(s.stages(17).await.is_empty(), "the limit is a setting");
        s.config.grab_watch.had_mins = 15;
        assert_eq!(s.stages(17).await, ["had"]);
        on_staged(&s.db, Some(HASH), "x", "box", true);
        assert!(s.stages(18).await.is_empty(), "someone copied it");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_pack_that_imports_only_partly_names_what_is_missing() {
        let mut s = setup().await;
        s.hook(ArrApp::Sonarr, "Grab", pack(&[1, 2, 3]));
        s.torrents(Some(1.0));
        s.stages(1).await;
        s.hook(ArrApp::Sonarr, "Download", pack(&[1, 3]));
        assert_eq!(s.stages(7 * 60).await, ["partial"]);
        let w = &s.db.grab_watch_open().unwrap()[0];
        assert_eq!(missing(&w.items, |i| i.imported), "S01E02");
        // Another release covers the missing one: the first grab has nothing left to bring.
        let mut again = pack(&[2]);
        again["downloadId"] = json!("c".repeat(40));
        s.hook(ArrApp::Sonarr, "Grab", again);
        assert!(s.stages(7 * 60 + 2).await.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn imported_but_not_in_plex_is_told() {
        let mut s = setup().await;
        s.hook(ArrApp::Sonarr, "Grab", pack(&[1, 2]));
        s.hook(ArrApp::Sonarr, "Download", pack(&[1, 2]));
        assert!(s.stages(10).await.is_empty());
        *s.fake.plex_down.lock().unwrap() = true;
        assert!(s.stages(180).await.is_empty(), "Plex didn't answer, so nobody knows");
        *s.fake.plex_down.lock().unwrap() = false;
        assert_eq!(s.stages(200).await, ["plex"]);
        // Plex lists it under another title: only its ids match.
        s.fake.shows.lock().unwrap().push(json!({"ratingKey": "8", "title": "Les Bons", "Guid": [{"id": "tvdb://9"}]}));
        s.fake.episodes.lock().unwrap().push(json!({"ratingKey": "81", "parentIndex": 1, "index": 1}));
        assert_eq!(s.stages(200 + 7 * 60).await, ["plex"], "one episode is still missing");
        s.fake.episodes.lock().unwrap().push(json!({"ratingKey": "82", "parentIndex": 1, "index": 2}));
        assert!(s.stages(200 + 14 * 60).await.is_empty());
        assert!(s.db.grab_watch_open().unwrap().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn another_notice_about_the_same_download_is_enough_and_off_means_off() {
        let mut s = setup().await;
        s.hook(ArrApp::Radarr, "Grab", movie(1));
        s.torrents(Some(1.0));
        s.stages(1).await;
        let other = NewNotice { key: format!("dl:{HASH}:import"), kind: "import".into(), title: "x".into(), message: "y".into(), target: Some(HASH.into()), app: None, zone_id: None };
        s.db.notices_sync("dl:", &[other]).unwrap();
        assert!(!s.db.notice_active("grab:1:import"));
        s.after(7 * 60).await;
        assert!(!s.db.notice_active("grab:1:import"));
        s.db.notices_sync("dl:", &[]).unwrap();
        assert_eq!(s.stages(7 * 60 + 2).await, ["import"]);
        s.config.grab_watch.enabled = false;
        assert!(s.stages(7 * 60 + 4).await.is_empty());
        assert!(s.db.grab_watch_open().unwrap().is_empty());
    }

    /// What the Arr app sent to Conduit's download client, now taken off its queue.
    fn removed_item(s: &Setup) {
        let now = s.start + Duration::minutes(1);
        let item = json!({"hash": HASH, "app": "radarr", "zone_id": null, "category": "radarr", "name": "x", "node": "box", "status": "removed", "size": 1,
            "fetcher_path": null, "content_path": null, "content_is_dir": false, "paused": false, "message": null, "import_attempts": 0,
            "added_at": s.start, "last_seen_at": null, "completed_at": null, "staged_at": null, "ready_at": null, "imported_at": null,
            "removed_at": now, "updated_at": now, "release_title": null, "origin": "watch", "needs_match": false, "can_replace": false});
        s.db.dl_save(&serde_json::from_value(item).unwrap()).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn removing_it_from_the_arr_queue_ends_the_following() {
        let mut s = setup().await;
        s.hook(ArrApp::Radarr, "Grab", movie(1));
        s.torrents(Some(1.0));
        s.stages(1).await;
        assert_eq!(s.stages(7 * 60).await, ["import"]);
        removed_item(&s);
        assert!(s.stages(7 * 60 + 11).await.is_empty());
        assert!(s.db.grab_watch_open().unwrap().is_empty());

        // Radarr also removes a download that failed. Nobody decided anything then.
        let mut s = setup().await;
        s.hook(ArrApp::Radarr, "Grab", movie(1));
        s.torrents(Some(1.0));
        s.stages(1).await;
        removed_item(&s);
        s.fake.history.lock().unwrap().push(json!({"eventType": "downloadFailed", "downloadId": HASH.to_uppercase(), "movieId": 1, "date": s.start.to_rfc3339()}));
        assert_eq!(s.stages(7 * 60).await, ["import"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_dismissed_notice_stays_dismissed_after_a_restart() {
        let mut s = setup().await;
        s.hook(ArrApp::Radarr, "Grab", movie(1));
        s.torrents(None);
        s.stages(60).await;
        assert_eq!(s.stages(80).await, ["start"]);
        s.db.notice_dismiss(s.db.notices_open().unwrap()[0].id).unwrap();
        s.mem = Memory::default();
        s.after(82).await;
        s.after(140).await;
        assert!(s.db.notices_open().unwrap().is_empty());
    }
}
