//! Verifies finished torrents on a schedule, for clients that don't notice damaged data themselves.
//! Transmission and Synapse test a piece before uploading it and report a bad one; qBittorrent and
//! Deluge send whatever is on the disk. Off until someone turns it on: a check reads every file in
//! full, and a torrent doesn't seed while it runs.
//!
//! One torrent at a time per fetcher, those never checked first. What's damaged is downloaded again
//! by the fetcher, and `repair` takes it from there.

use crate::config::{AppConfig, DataCheckConfig};
use crate::db::{Damage, DataCheck, Database, NewNotice};
use crate::engines::repair;
use crate::fetcher::{FetcherPool, UnifiedTorrent};
use chrono::{DateTime, Duration, Local, Timelike, Utc};
use fetcher_core::config::RetrieverClientType;
use std::collections::HashMap;
use tracing::{info, warn};

pub const PREFIX: &str = "datacheck:";
/// This many damaged torrents on one fetcher in a day points at its disk.
const MAX_DAMAGED: usize = 3;
const GB: i64 = 1_000_000_000;

/// Whether the schedule covers this kind of client.
pub fn needs_schedule(client: RetrieverClientType) -> bool {
    matches!(client, RetrieverClientType::QBittorrent | RetrieverClientType::Deluge)
}

fn in_hours(c: &DataCheckConfig, hour: u32) -> bool {
    match (c.from_hour, c.to_hour) {
        (from, to) if from == to => true,
        (from, to) if from < to => (from..to).contains(&hour),
        // Past midnight.
        (from, to) => hour >= from || hour < to,
    }
}

/// A finished torrent that could be checked.
#[derive(Debug, Clone)]
struct Candidate {
    id: i64,
    hash: String,
    name: String,
    size: i64,
    finished: i64,
}

fn candidate(t: &UnifiedTorrent) -> Option<Candidate> {
    // Paused ones are left alone: some clients start a torrent to check it.
    let seeding = matches!(t.raw_status, 3 | 5 | 6) && t.percent_done >= 1.0 && t.error != 3;
    seeding.then(|| Candidate { id: t.id, hash: t.hash_string.to_ascii_lowercase(), name: t.name.clone(), size: t.total_size, finished: t.done_date })
}

/// The one to check next, if today's limit allows it.
fn next(c: &DataCheckConfig, all: Vec<Candidate>, checks: &HashMap<String, DataCheck>, now: DateTime<Utc>) -> Option<Candidate> {
    let today: i64 = checks.values().filter(|d| now - d.at < Duration::hours(24)).map(|d| d.size).sum();
    let due = |t: &Candidate| checks.get(&t.hash).is_none_or(|d| now - d.at >= Duration::days(i64::from(c.every_days.max(1))));
    let pick = all.into_iter().filter(due).min_by_key(|t| (checks.get(&t.hash).map(|d| d.at), t.finished))?;
    // One that's bigger than the whole limit gets a day to itself.
    (today == 0 || today + pick.size <= i64::from(c.max_gb_per_day) * GB).then_some(pick)
}

pub async fn pass(config: &AppConfig, pool: &FetcherPool, db: &Database) -> Vec<NewNotice> {
    let c = &config.data_check;
    if !c.enabled {
        let _ = db.notices_sync(PREFIX, &[]);
        return vec![];
    }
    let mut notices = Vec::new();
    let now = Utc::now();
    for (node, _) in config.nodes.iter().filter(|(_, n)| n.enabled && needs_schedule(n.client_type)) {
        if pool.is_passive_mode(node) {
            continue;
        }
        let Ok(checks) = db.data_checks(node) else { continue };
        let recent = |what: Damage| checks.values().filter(|d| d.damage == what && now - d.at < Duration::hours(24)).count();
        let (damaged, gone) = (recent(Damage::Some), recent(Damage::All));
        if damaged >= MAX_DAMAGED || gone > 0 {
            let (title, found) = if gone > 0 {
                (format!("A download's files are missing on {node}"), "The scheduled check found none of a finished download's data there. That torrent is stopped, so it isn't downloaded all over again, and the check has paused.".to_string())
            } else {
                (format!("Several downloads on {node} are damaged"), format!("The scheduled check found {damaged} in a day and has paused there."))
            };
            notices.push(NewNotice {
                key: format!("{PREFIX}{node}"),
                kind: "repair".into(),
                title,
                message: format!("{found} Check that fetcher's disk, and the connection to it if it's a network drive."),
                ..Default::default()
            });
            continue;
        }
        if !in_hours(c, Local::now().hour()) {
            continue;
        }
        let (mut busy, mut all) = (false, Vec::new());
        pool.for_each_torrent(|t| {
            if t.node == *node {
                busy |= repair::is_checking(t);
                all.extend(candidate(t));
            }
        });
        let Some(t) = (!busy).then(|| next(c, all, &checks, now)).flatten() else { continue };
        let Some(client) = pool.get_client(node) else { continue };
        repair::note_scheduled(node, &t.hash);
        repair::learn_files(client.as_ref(), t.id).await;
        // Noted first: if the client can't do it, the next pass takes another one.
        let _ = db.data_check_started(node, &t.hash, t.size);
        match client.verify_torrents(&[t.id]).await {
            Ok(()) => {
                info!("Scheduled check: verifying '{}' on {node}", t.name);
                repair::watch(client, t.hash);
            }
            Err(e) => warn!("Scheduled check: couldn't verify '{}' on {node}: {e}", t.name),
        }
    }
    db.notices_sync(PREFIX, &notices).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(hash: &str, gb: i64, finished: i64) -> Candidate {
        Candidate { id: 1, hash: hash.into(), name: hash.into(), size: gb * GB, finished }
    }

    fn checked(now: DateTime<Utc>, days: i64, gb: i64) -> DataCheck {
        DataCheck { at: now - Duration::days(days), size: gb * GB, damage: Damage::None }
    }

    #[test]
    fn hours_can_pass_midnight() {
        let c = |from_hour, to_hour| DataCheckConfig { from_hour, to_hour, ..Default::default() };
        assert!(in_hours(&c(1, 7), 1) && in_hours(&c(1, 7), 6) && !in_hours(&c(1, 7), 7));
        assert!(in_hours(&c(22, 6), 23) && in_hours(&c(22, 6), 5) && !in_hours(&c(22, 6), 12));
        assert!(in_hours(&c(0, 0), 12), "the same hour twice means all day");
    }

    #[test]
    fn never_checked_goes_first_then_the_longest_ago() {
        let now = Utc::now();
        let c = DataCheckConfig { every_days: 30, max_gb_per_day: 100, ..Default::default() };
        let mut checks = HashMap::from([("a".to_string(), checked(now, 40, 5)), ("b".to_string(), checked(now, 60, 5)), ("c".to_string(), checked(now, 10, 5))]);
        let all = || vec![t("a", 5, 1), t("b", 5, 2), t("c", 5, 3), t("new", 5, 9), t("older", 5, 4)];
        assert_eq!(next(&c, all(), &checks, now).unwrap().hash, "older");
        checks.insert("older".into(), checked(now, 2, 5));
        checks.insert("new".into(), checked(now, 2, 5));
        assert_eq!(next(&c, all(), &checks, now).unwrap().hash, "b");
        checks.insert("b".into(), checked(now, 2, 5));
        checks.insert("a".into(), checked(now, 2, 5));
        assert!(next(&c, all(), &checks, now).is_none(), "all done for now");
    }

    #[test]
    fn a_day_has_a_limit_but_nothing_is_too_big_for_ever() {
        let now = Utc::now();
        let c = DataCheckConfig { every_days: 30, max_gb_per_day: 100, ..Default::default() };
        assert_eq!(next(&c, vec![t("huge", 500, 1)], &HashMap::new(), now).unwrap().hash, "huge");
        let today = HashMap::from([("x".to_string(), checked(now, 0, 70))]);
        assert!(next(&c, vec![t("big", 40, 1)], &today, now).is_none());
        assert!(next(&c, vec![t("small", 30, 1)], &today, now).is_some());
    }

    #[test]
    fn only_clients_that_do_not_notice_are_covered() {
        use RetrieverClientType::*;
        assert!(needs_schedule(QBittorrent) && needs_schedule(Deluge) && !needs_schedule(Transmission) && !needs_schedule(Synapse));
    }

    #[test]
    fn checks_are_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::init(dir.path().join("db.sqlite").to_str().unwrap(), None).unwrap();
        db.data_check_started("box", "ab", 7).unwrap();
        db.data_check_damaged("box", "ab", Damage::All).unwrap();
        let c = db.data_checks("box").unwrap();
        assert!(c["ab"].damage == Damage::All && c["ab"].size == 7);
        db.data_check_started("box", "ab", 7).unwrap();
        assert!(db.data_checks("box").unwrap()["ab"].damage == Damage::None, "a new check starts clean");
        assert!(db.data_checks("other").unwrap().is_empty());
    }
}
