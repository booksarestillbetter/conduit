//! Repairs downloads whose data got damaged on the fetcher's disk. When a fetcher reports a corrupt
//! piece, Conduit has it verify the torrent, which makes it download the bad pieces again. One at a
//! time per fetcher. The library's copy was made from the same data, so the Arr app then replaces that
//! too (`dlclient::reimport`). Other errors aren't touched.

use crate::config::AppConfig;
use crate::db::{Damage, Database, NewNotice};
use crate::dlclient::reimport;
use crate::fetcher::{FetcherPool, UnifiedTorrent};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use tracing::{info, warn};

pub const PREFIX: &str = "repair:";
/// Finished repairs, which stay in the bell until someone has seen them.
pub const DONE_PREFIX: &str = "repaired:";
const DAY: Duration = Duration::from_secs(24 * 3600);
/// Damage that returns this soon after a repair isn't a one-off.
const REMEMBER: Duration = Duration::from_secs(7 * 24 * 3600);
/// More damaged torrents than this in a day on one fetcher points at its disk.
const MAX_A_DAY: usize = 3;
/// A verify that has started may take this long to show.
const GRACE: Duration = Duration::from_secs(10 * 60);

/// Finished torrents that were verified, by hash. If pieces have to be downloaded again, the
/// fetcher's done script runs a second time for something that was already filed.
static VERIFIED: LazyLock<Mutex<HashMap<String, Verified>>> = LazyLock::new(Default::default);

struct Verified {
    at: Instant,
    /// The most that was seen missing after the verify.
    missing: i64,
    /// The sizes of its files, to recognise them in the library.
    sizes: Vec<i64>,
    /// The done script was told to copy it for the Arr app again.
    reimport: bool,
    /// The fetcher the scheduled check sent it to.
    scheduled: Option<String>,
    /// What the check found, until it's written down.
    found: Option<Damage>,
}

pub fn note_verify(hash: &str) {
    note(None, hash);
}

/// Like `note_verify`, for the scheduled check.
pub fn note_scheduled(node: &str, hash: &str) {
    note(Some(node.to_string()), hash);
}

fn note(scheduled: Option<String>, hash: &str) {
    VERIFIED.lock().insert(hash.to_ascii_lowercase(), Verified { at: Instant::now(), missing: 0, sizes: vec![], reimport: false, scheduled, found: None });
}

/// How a verify is going, seen from the outside.
#[derive(Debug, PartialEq)]
enum Verdict {
    Wait,
    Fine,
    /// This many bytes are being downloaded again.
    Damaged(i64),
}

/// `seen`: it was checking before. `same`: how often in a row it looked like this.
fn verdict(t: &fetcher_core::Torrent, seen: bool, same: u32, waited: Duration) -> Verdict {
    if matches!(t.status, 1 | 2) || !(seen || waited > Duration::from_secs(20)) {
        return Verdict::Wait;
    }
    if t.percent_done >= 1.0 {
        return Verdict::Fine;
    }
    // Waiting its turn, a torrent can look half done for a moment.
    if t.status == 4 || same >= 5 {
        return Verdict::Damaged(t.left_until_done.max(1));
    }
    Verdict::Wait
}

/// Follows a verify closely, because a few bad pieces are back before the next pass looks.
pub fn watch(client: std::sync::Arc<dyn crate::downloader::traits::TorrentClientTrait>, hash: String) {
    let hash = hash.to_ascii_lowercase();
    tokio::spawn(async move {
        let (start, mut seen, mut same, mut last) = (Instant::now(), false, 0, (0, 0));
        while start.elapsed() < DAY && is_repair(&hash) {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let Ok(t) = client.get_torrent_details_by_hash(&hash).await else {
                tokio::time::sleep(Duration::from_secs(10)).await;
                continue;
            };
            seen |= matches!(t.status, 1 | 2);
            let now = (t.status, t.left_until_done);
            same = if now == last { same + 1 } else { 0 };
            last = now;
            let missing = match verdict(&t, seen, same, start.elapsed()) {
                Verdict::Wait => continue,
                Verdict::Fine => return,
                Verdict::Damaged(n) => n,
            };
            // Nothing there at all is a disk that's gone, not damage.
            let scheduled = VERIFIED.lock().get(&hash).is_some_and(|v| v.scheduled.is_some());
            let gone = scheduled && missing as f64 >= t.total_size as f64 * 0.98;
            if gone {
                if let Err(e) = client.stop_torrents(&[t.id]).await {
                    warn!("'{}' has none of its data any more, and stopping it failed: {e}", t.name);
                }
            }
            if let Some(v) = VERIFIED.lock().get_mut(&hash) {
                v.at = Instant::now();
                v.missing = v.missing.max(missing);
                v.found = scheduled.then_some(if gone { Damage::All } else { Damage::Some });
            }
            return;
        }
    });
}

/// Writes down what the scheduled check found.
fn record(db: &Database, names: &HashMap<String, String>) {
    let found: Vec<_> = VERIFIED.lock().iter_mut().filter_map(|(hash, v)| Some((hash.clone(), v.scheduled.clone()?, v.found.take()?))).collect();
    for (hash, node, damage) in found {
        let name = names.get(&hash).unwrap_or(&hash);
        let said = match damage {
            Damage::All => format!("'{name}' has none of its data on {node} any more, so the scheduled check stopped it."),
            _ => format!("'{name}' has damaged data on {node}, found by the scheduled check. The bad pieces are being downloaded again."),
        };
        warn!("{said}");
        let _ = db.data_check_damaged(&node, &hash, damage);
        db.log_repair(&hash, if damage == Damage::All { "missing" } else { "damaged" }, "warn", &said);
    }
}

/// Remembers the sizes of a verified torrent's files.
pub async fn learn_files(client: &dyn crate::downloader::traits::TorrentClientTrait, id: i64) {
    let Ok(t) = client.get_torrent_details(id).await else { return };
    if let Some(v) = VERIFIED.lock().get_mut(&t.hash_string.to_ascii_lowercase()) {
        v.sizes = t.files.unwrap_or_default().iter().map(|f| f.length).collect();
    }
}

/// Whether this torrent finishing now is the end of a repair, not a new download.
pub fn is_repair(hash: &str) -> bool {
    !hash.is_empty() && VERIFIED.lock().contains_key(&hash.to_ascii_lowercase())
}

/// Whether the done script should copy this repaired download for the Arr app again, because the
/// library's file came from the damaged data.
pub async fn should_reimport(config: &AppConfig, db: &Database, hash: &str, name: &str) -> bool {
    let (sizes, scheduled) = VERIFIED.lock().get(&hash.to_ascii_lowercase()).map(|v| (v.sizes.clone(), v.scheduled.is_some())).unwrap_or_default();
    // The script waits ten seconds for its answer.
    let wanted = (scheduled || config.rule_pipeline.auto_verify_corrupt)
        && tokio::time::timeout(Duration::from_secs(7), reimport::wanted(config, db, hash, name, &sizes)).await.unwrap_or(false);
    if let Some(v) = VERIFIED.lock().get_mut(&hash.to_ascii_lowercase()) {
        v.reimport = wanted;
    }
    wanted
}

/// The bad pieces are back. Puts the good files in the library too, or says why that's up to a person.
pub fn on_repaired(config: &AppConfig, db: &Database, hash: &str, name: &str, target_dir: &str, copy_ok: bool) {
    let hash = hash.to_ascii_lowercase();
    let (missing, sizes, reimport) = VERIFIED.lock().get(&hash).map(|v| (v.missing, v.sizes.clone(), v.reimport)).unwrap_or_default();
    let how_much = if missing >= 1_000_000 { format!("{} MB of it", missing / 1_000_000) } else { "Part of it".to_string() };
    let repaired = format!("{how_much} was damaged on the fetcher and has been downloaded again.");
    db.log_repair(&hash, "repaired", "info", &format!("'{name}' is repaired. {repaired}"));
    let key = format!("{DONE_PREFIX}{hash}");
    let (title, target) = (name.to_string(), hash.clone());
    let tell = move |db: &Database, more: &str| {
        let notice = NewNotice { key: key.clone(), kind: "repair".into(), title: title.clone(), message: format!("{repaired} {more}"), target: Some(target.clone()), ..Default::default() };
        let _ = db.notices_sync(&key, &[notice]);
    };
    if !reimport {
        return tell(db, "Your library has no file from this download that Conduit recognises, so nothing there was changed. If you filed it somewhere yourself, that copy may be damaged too.");
    }
    if !copy_ok {
        return tell(db, "The copy in your library has the same damage, but the good one couldn't be copied to the queue folder.");
    }
    tell(db, "The copy in your library came from the same data, so it's being replaced with the good one.");
    let (config, db, name, dir) = (config.clone(), db.clone(), name.to_string(), target_dir.to_string());
    tokio::spawn(async move {
        match reimport::run(&config, &db, &hash, &name, &dir, &sizes).await {
            Ok(said) => {
                db.log_repair(&hash, "replaced", "info", &format!("'{name}': {said}"));
                let _ = db.notices_sync(&format!("{DONE_PREFIX}{hash}"), &[]);
                db.notice_info(&name, &format!("It was damaged and is repaired. {said}."), Some(&hash));
            }
            Err(why) => {
                db.log_repair(&hash, "not_replaced", "warn", &format!("'{name}' is repaired, but not in the library: {why}"));
                tell(&db, &format!("The copy in your library has the same damage and couldn't be replaced: {why}."));
            }
        }
    });
}

pub(crate) fn is_checking(t: &UnifiedTorrent) -> bool {
    matches!(t.raw_status, 1 | 2)
}

/// Only a piece that failed its check. A fetcher that can't find the files at all (a disk that isn't
/// mounted) must not start over.
pub(crate) fn is_corrupt(error: i64, message: &str) -> bool {
    let m = message.to_lowercase();
    error == 3 && m.contains("piece") && m.contains("corrupt")
}

/// When each torrent ("node:hash") was last sent to be verified.
#[derive(Default)]
pub struct Memory {
    tried: HashMap<String, Instant>,
}

struct Damaged {
    key: String,
    node: String,
    id: i64,
    hash: String,
    name: String,
}

/// Which to verify now, and what needs a person.
fn decide(damaged: Vec<Damaged>, busy: &[String], tried: &HashMap<String, Instant>, now: Instant) -> (Vec<Damaged>, Vec<NewNotice>) {
    let mut busy = busy.to_vec();
    let (mut verify, mut notices) = (Vec::new(), Vec::new());
    for d in damaged {
        let ago = |at: &Instant| now.saturating_duration_since(*at);
        let mut push = |key: String, title: String, message: String, target: Option<String>| {
            notices.push(NewNotice { key: format!("{PREFIX}{key}"), kind: "repair".into(), title, message, target, ..Default::default() })
        };
        if let Some(at) = tried.get(&d.key) {
            if ago(at) > GRACE && !busy.contains(&d.node) {
                push(d.key.clone(), d.name.clone(), format!("Its data on {} is damaged again after a repair, or the repair didn't start. Check that fetcher's disk, then verify it again from the torrent's page.", d.node), Some(d.hash.clone()));
            }
            continue;
        }
        let prefix = format!("{}:", d.node);
        if tried.iter().filter(|(k, at)| k.starts_with(&prefix) && ago(at) < DAY).count() >= MAX_A_DAY {
            push(format!("node:{}", d.node), format!("Several downloads on {} are damaged", d.node), format!("Conduit repaired {MAX_A_DAY} in a day and has stopped for now. Check that fetcher's disk, and the connection to it if it's a network drive."), None);
            continue;
        }
        if !busy.contains(&d.node) {
            busy.push(d.node.clone());
            verify.push(d);
        }
    }
    (verify, notices)
}

pub async fn pass(config: &AppConfig, pool: &FetcherPool, db: &Database, memory: &mut Memory) -> Vec<NewNotice> {
    let (mut damaged, mut busy, mut done) = (Vec::new(), Vec::new(), HashMap::new());
    let mut names = HashMap::new();
    pool.for_each_torrent(|t| {
        if is_checking(t) {
            busy.push(t.node.clone());
        } else if is_corrupt(t.error, &t.error_string) {
            let key = format!("{}:{}", t.node, t.hash_string.to_ascii_lowercase());
            damaged.push(Damaged { key, node: t.node.clone(), id: t.id, hash: t.hash_string.clone(), name: t.name.clone() });
        }
        if is_repair(&t.hash_string) {
            names.insert(t.hash_string.to_ascii_lowercase(), t.name.clone());
        }
        done.insert(t.hash_string.to_ascii_lowercase(), (t.percent_done >= 1.0 && !is_checking(t), if is_checking(t) { 0 } else { t.left_until_done }));
    });
    record(db, &names);
    // Repaired, or gone. A fetcher that's down for a moment also looks like "gone", so not at once.
    VERIFIED.lock().retain(|hash, v| {
        let (finished, missing) = done.get(hash).copied().unwrap_or((true, 0));
        v.missing = v.missing.max(missing);
        v.at.elapsed() < Duration::from_secs(1800) || !finished
    });

    if !config.rule_pipeline.enabled || !config.rule_pipeline.auto_verify_corrupt {
        let _ = db.notices_sync(PREFIX, &[]);
        return vec![];
    }
    memory.tried.retain(|_, at| at.elapsed() < REMEMBER);
    damaged.retain(|d| !pool.is_passive_mode(&d.node));
    let (verify, notices) = decide(damaged, &busy, &memory.tried, Instant::now());
    for d in verify {
        let Some(client) = pool.get_client(&d.node) else { continue };
        note_verify(&d.hash);
        learn_files(client.as_ref(), d.id).await;
        memory.tried.insert(d.key, Instant::now());
        let verified = client.verify_torrents(&[d.id]).await;
        if verified.is_ok() {
            watch(client, d.hash.clone());
        }
        let (level, said) = match verified {
            Ok(()) => ("info", format!("'{}' has damaged data on {}. The fetcher is checking it and will download the bad pieces again.", d.name, d.node)),
            Err(e) => ("warn", format!("'{}' has damaged data on {}, and verifying it failed: {e}", d.name, d.node)),
        };
        if level == "info" { info!("{said}") } else { warn!("{said}") }
        db.log_repair(&d.hash, if level == "info" { "damaged" } else { "failed" }, level, &said);
    }
    db.notices_sync(PREFIX, &notices).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(node: &str, hash: &str) -> Damaged {
        Damaged { key: format!("{node}:{hash}"), node: node.into(), id: 1, hash: hash.into(), name: format!("Barkfast.{hash}") }
    }

    #[test]
    fn only_a_corrupt_piece_counts() {
        assert!(is_corrupt(3, "Please Verify Local Data! Piece #12 is corrupt."));
        assert!(!is_corrupt(3, "No data found! Ensure your drives are connected or use \"Set Location\"."));
        assert!(!is_corrupt(2, "Unregistered torrent"));
        assert!(!is_corrupt(2, "piece hash corrupt"), "that's a tracker talking");
    }

    #[test]
    fn a_verify_is_judged_only_once_it_ran() {
        let t = |status: i64, done: f64| -> fetcher_core::Torrent {
            serde_json::from_value(serde_json::json!({"id": 1, "name": "Barkfast", "status": status, "percentDone": done, "leftUntilDone": 7, "totalSize": 70})).unwrap()
        };
        let s = Duration::from_secs;
        assert_eq!(verdict(&t(6, 1.0), false, 0, s(3)), Verdict::Wait, "it may not have started");
        assert_eq!(verdict(&t(2, 0.4), true, 9, s(60)), Verdict::Wait);
        assert_eq!(verdict(&t(6, 1.0), true, 0, s(60)), Verdict::Fine);
        assert_eq!(verdict(&t(4, 0.9), true, 0, s(60)), Verdict::Damaged(7));
        assert_eq!(verdict(&t(3, 0.9), true, 1, s(60)), Verdict::Wait);
        assert_eq!(verdict(&t(3, 0.9), true, 5, s(60)), Verdict::Damaged(7));
    }

    #[test]
    fn what_a_scheduled_check_found_is_written_down_once() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::init(dir.path().join("db.sqlite").to_str().unwrap(), None).unwrap();
        db.data_check_started("box", "cd34", 70).unwrap();
        note_scheduled("box", "CD34");
        VERIFIED.lock().get_mut("cd34").unwrap().found = Some(Damage::Some);
        record(&db, &HashMap::new());
        assert_eq!(db.data_checks("box").unwrap()["cd34"].damage, Damage::Some);
        assert!(VERIFIED.lock()["cd34"].found.is_none());
    }

    #[test]
    fn a_repair_the_library_has_nothing_of_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::init(dir.path().join("db.sqlite").to_str().unwrap(), None).unwrap();
        note_verify("AB12");
        VERIFIED.lock().get_mut("ab12").unwrap().missing = 5_000_000;
        on_repaired(&AppConfig::default(), &db, "AB12", "Barkfast", "/media/downloads", true);
        let open = db.notices_open().unwrap();
        assert_eq!(open.len(), 1);
        let steps = db.repair_steps("ab12", "Barkfast").unwrap();
        assert_eq!(steps.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["repaired"]);
        assert!(open[0].message.starts_with("5 MB of it") && open[0].message.contains("nothing there was changed"), "{}", open[0].message);
    }

    #[test]
    fn steps_logged_before_they_had_a_hash_are_found_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::init(dir.path().join("db.sqlite").to_str().unwrap(), None).unwrap();
        for m in ["'Barkfast' has damaged data on box. The fetcher is checking it.", "'Barkfast' is repaired. 5 MB of it.", "'Barkfast': Radarr replaced it", "'Barkfast 2' is repaired."] {
            db.log_event("repair", "info", m, None).unwrap();
        }
        db.log_repair("ff", "damaged", "info", "'Barkfast' has damaged data on another box.");
        let steps = db.repair_steps("AA", "Barkfast").unwrap();
        assert_eq!(steps.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["damaged", "repaired", "replaced"]);
    }

    #[test]
    fn one_at_a_time_per_fetcher() {
        let now = Instant::now();
        let (v, n) = decide(vec![d("a", "1"), d("a", "2"), d("b", "3"), d("c", "4")], &["c".into()], &HashMap::new(), now);
        assert_eq!(v.iter().map(|x| x.hash.as_str()).collect::<Vec<_>>(), ["1", "3"]);
        assert!(n.is_empty());
    }

    #[test]
    fn damage_that_returns_needs_a_person() {
        let start = Instant::now();
        let tried = HashMap::from([("a:1".to_string(), start)]);
        let (v, n) = decide(vec![d("a", "1")], &[], &tried, start + Duration::from_secs(60));
        assert!(v.is_empty() && n.is_empty(), "the verify may not show yet");
        let (v, n) = decide(vec![d("a", "1")], &[], &tried, start + Duration::from_secs(3600));
        assert!(v.is_empty());
        assert_eq!(n[0].key, "repair:a:1");
    }

    #[test]
    fn many_damaged_downloads_stop_it() {
        let start = Instant::now();
        let tried = (1..=3).map(|i| (format!("a:{i}"), start)).collect();
        let (v, n) = decide(vec![d("a", "4"), d("b", "5")], &[], &tried, start + Duration::from_secs(3600));
        assert_eq!(v.iter().map(|x| x.hash.as_str()).collect::<Vec<_>>(), ["5"]);
        assert_eq!(n[0].key, "repair:node:a");
        let (v, _) = decide(vec![d("a", "4")], &[], &tried, start + DAY + Duration::from_secs(1));
        assert_eq!(v.len(), 1);
    }
}
