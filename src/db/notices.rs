//! Notices behind the bell in the web app: problems that need someone (kept at the top until
//! they're fixed or dismissed) and a history of what happened.

use super::Database;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// `status` is `open` (needs attention), `resolved` (the problem went away), `dismissed`, or
/// `info` (something that happened and needs nothing).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ToSchema)]
pub struct Notice {
    pub id: i64,
    /// Identifies the problem, so the same one is never listed twice.
    pub key: String,
    /// `match`, `import`, `stage`, `visible`, `held`, `queue`, `file`, `watch`, `service`,
    /// `incomplete` (a grab that didn't make it to the library or Plex),
    /// `quality` (a grab in a quality nobody expects),
    /// `removals` (unregistered torrents left in place, or removed slowly) or `info`.
    pub kind: String,
    pub status: String,
    pub title: String,
    pub message: String,
    /// The torrent hash or file path it's about.
    pub target: Option<String>,
    pub app: Option<String>,
    pub zone_id: Option<String>,
    pub opened_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    pub read: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NewNotice {
    pub key: String,
    pub kind: String,
    pub title: String,
    pub message: String,
    pub target: Option<String>,
    pub app: Option<String>,
    pub zone_id: Option<String>,
}

const COLUMNS: &str = "id, key, kind, status, title, message, target, app, zone_id, opened_at, closed_at, read";

fn when(raw: Option<String>) -> Option<DateTime<Utc>> {
    raw.and_then(|s| DateTime::parse_from_rfc3339(&s).ok()).map(|d| d.with_timezone(&Utc))
}

fn map_row(r: &Row) -> rusqlite::Result<Notice> {
    Ok(Notice {
        id: r.get(0)?,
        key: r.get(1)?,
        kind: r.get(2)?,
        status: r.get(3)?,
        title: r.get(4)?,
        message: r.get(5)?,
        target: r.get(6)?,
        app: r.get(7)?,
        zone_id: r.get(8)?,
        opened_at: when(r.get(9)?).unwrap_or_else(Utc::now),
        closed_at: when(r.get(10)?),
        read: r.get::<_, i64>(11)? != 0,
    })
}

fn insert(conn: &rusqlite::Connection, n: &NewNotice, status: &str, active: bool) -> rusqlite::Result<i64> {
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO notices (key, kind, status, active, title, message, target, app, zone_id, opened_at, closed_at, read) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0)",
        params![n.key, n.kind, status, active as i64, n.title, n.message, n.target, n.app, n.zone_id, now, (!active).then_some(&now)],
    )?;
    Ok(conn.last_insert_rowid())
}

impl Database {
    /// Tells open pages to fetch the list again.
    fn notices_changed(&self) {
        self.publish_event(crate::events::TOPIC_NOTICES, &serde_json::json!({ "changed": true }));
    }

    /// Makes the problems whose key starts with `prefix` exactly `current`: opens new ones, updates
    /// the wording of known ones, and resolves those that are gone. A dismissed problem stays
    /// dismissed while it lasts, and opens again only if it goes away and comes back. Returns the
    /// ones just opened.
    pub fn notices_sync(&self, prefix: &str, current: &[NewNotice]) -> anyhow::Result<Vec<NewNotice>> {
        let (opened, changed) = self.with_write(|conn| -> anyhow::Result<(Vec<NewNotice>, bool)> {
            let tx = conn.unchecked_transaction()?;
            let known: Vec<(i64, String, String, String)> = {
                let mut stmt = tx.prepare_cached("SELECT id, key, status, message FROM notices WHERE active = 1 AND substr(key, 1, ?2) = ?1")?;
                let rows = stmt.query_map(params![prefix, prefix.chars().count() as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
                rows.collect::<Result<_, _>>()?
            };
            let mut opened = Vec::new();
            let mut changed = false;
            let mut seen = std::collections::HashSet::new();
            for n in current {
                if !seen.insert(n.key.as_str()) {
                    continue;
                }
                match known.iter().find(|k| k.1 == n.key) {
                    Some((id, _, _, message)) => {
                        if *message != n.message {
                            tx.execute("UPDATE notices SET title = ?2, message = ?3 WHERE id = ?1", params![id, n.title, n.message])?;
                            changed = true;
                        }
                    }
                    None => {
                        insert(&tx, n, "open", true)?;
                        opened.push(n.clone());
                        changed = true;
                    }
                }
            }
            for (id, _, status, _) in known.iter().filter(|k| !seen.contains(k.1.as_str())) {
                tx.execute(
                    "UPDATE notices SET active = 0, status = CASE status WHEN 'open' THEN 'resolved' ELSE status END, \
                     closed_at = COALESCE(closed_at, ?2), read = 1 WHERE id = ?1",
                    params![id, Utc::now().to_rfc3339()],
                )?;
                changed |= status == "open";
            }
            tx.commit()?;
            Ok((opened, changed))
        })?;
        if changed {
            self.notices_changed();
        }
        Ok(opened)
    }

    /// Whether this problem is known and still going on (dismissed ones included).
    pub fn notice_active(&self, key: &str) -> bool {
        self.with_read(|conn| -> anyhow::Result<bool> {
            Ok(conn.query_row("SELECT 1 FROM notices WHERE key = ?1 AND active = 1 LIMIT 1", params![key], |_| Ok(true)).optional()?.unwrap_or(false))
        })
        .unwrap_or(false)
    }

    /// Whether a person ever dismissed this problem.
    pub fn notice_dismissed(&self, key: &str) -> bool {
        self.with_read(|conn| -> anyhow::Result<bool> {
            Ok(conn.query_row("SELECT 1 FROM notices WHERE key = ?1 AND status = 'dismissed' LIMIT 1", params![key], |_| Ok(true)).optional()?.unwrap_or(false))
        })
        .unwrap_or(false)
    }

    /// Adds something that happened to the history.
    pub fn notice_info(&self, title: &str, message: &str, target: Option<&str>) {
        let n = NewNotice { key: "info".into(), kind: "info".into(), title: title.into(), message: message.into(), target: target.map(str::to_string), ..Default::default() };
        if self.with_write(|conn| -> anyhow::Result<i64> { Ok(insert(conn, &n, "info", false)?) }).is_ok() {
            self.notices_changed();
        }
    }

    pub fn notice_get(&self, id: i64) -> anyhow::Result<Option<Notice>> {
        self.with_read(|conn| Ok(conn.query_row(&format!("SELECT {COLUMNS} FROM notices WHERE id = ?1"), params![id], map_row).optional()?))
    }

    pub fn notices_open(&self) -> anyhow::Result<Vec<Notice>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare_cached(&format!("SELECT {COLUMNS} FROM notices WHERE status = 'open' ORDER BY id DESC"))?;
            let rows = stmt.query_map([], map_row)?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// Everything that no longer needs anyone, newest first.
    pub fn notices_history(&self, limit: usize) -> anyhow::Result<Vec<Notice>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare_cached(&format!("SELECT {COLUMNS} FROM notices WHERE status != 'open' ORDER BY COALESCE(closed_at, opened_at) DESC, id DESC LIMIT ?1"))?;
            let rows = stmt.query_map(params![limit as i64], map_row)?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    pub fn notice_dismiss(&self, id: i64) -> anyhow::Result<bool> {
        let n = self.with_write(|conn| -> anyhow::Result<usize> {
            Ok(conn.execute("UPDATE notices SET status = 'dismissed', closed_at = ?2, read = 1 WHERE id = ?1 AND status = 'open'", params![id, Utc::now().to_rfc3339()])?)
        })?;
        if n > 0 {
            self.notices_changed();
        }
        Ok(n > 0)
    }

    pub fn notices_mark_read(&self) -> anyhow::Result<()> {
        let n = self.with_write(|conn| -> anyhow::Result<usize> { Ok(conn.execute("UPDATE notices SET read = 1 WHERE read = 0", [])?) })?;
        if n > 0 {
            self.notices_changed();
        }
        Ok(())
    }

    /// Forgets finished notices after `days`. Problems still going on are kept.
    pub fn notices_prune(&self, days: i64) -> anyhow::Result<usize> {
        let cutoff = (Utc::now() - Duration::days(days)).to_rfc3339();
        self.with_write(|conn| Ok(conn.execute("DELETE FROM notices WHERE active = 0 AND status != 'open' AND opened_at < ?1", params![cutoff])?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(key: &str, message: &str) -> NewNotice {
        NewNotice { key: key.into(), kind: "import".into(), title: "T".into(), message: message.into(), ..Default::default() }
    }

    #[test]
    fn problems_open_once_resolve_themselves_and_stay_dismissed_while_they_last() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        let db = Database::init(temp.path(), Some("k")).unwrap();
        assert_eq!(db.notices_sync("dl:", &[n("dl:a", "one"), n("dl:b", "two")]).unwrap().len(), 2);
        // The same problem again isn't new, but its wording follows.
        assert!(db.notices_sync("dl:", &[n("dl:a", "changed"), n("dl:b", "two")]).unwrap().is_empty());
        let open = db.notices_open().unwrap();
        assert_eq!(open.len(), 2);
        let a = open.iter().find(|x| x.key == "dl:a").unwrap();
        assert_eq!(a.message, "changed");

        assert!(db.notice_dismiss(a.id).unwrap());
        assert!(db.notices_sync("dl:", &[n("dl:a", "still")]).unwrap().is_empty());
        assert!(db.notices_open().unwrap().is_empty(), "a is dismissed, b is resolved");
        assert!(db.notice_active("dl:a"));
        // Another source's problems are left alone.
        db.notices_sync("queue:", &[n("queue:x", "q")]).unwrap();
        db.notices_sync("dl:", &[]).unwrap();
        assert_eq!(db.notices_open().unwrap().len(), 1);
        // Gone and back: it opens again.
        assert_eq!(db.notices_sync("dl:", &[n("dl:a", "back")]).unwrap().len(), 1);

        db.notice_info("Imported", "x", None);
        let history = db.notices_history(10).unwrap();
        let statuses: Vec<&str> = history.iter().map(|h| h.status.as_str()).collect();
        assert!(statuses.contains(&"info") && statuses.contains(&"resolved") && statuses.contains(&"dismissed"));
    }
}
