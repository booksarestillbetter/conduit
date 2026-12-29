//! Downloads that Sonarr/Radarr/Lidarr sent to Conduit's qBittorrent-compatible download client.

use super::Database;
use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

/// One download handed to Conduit by an Arr app, keyed by its infohash.
///
/// `status` moves `held` (waiting for its fetcher) → `added` (on a fetcher) → `staged` (the done-hook
/// copied it to a queue folder) → `ready` (the Arr app can see the files) → `imported`. It ends at
/// `removed` (the Arr app deleted it) or `gone` (it left the fetcher before finishing).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct DlItem {
    pub hash: String,
    pub app: String,
    pub zone_id: Option<String>,
    pub category: String,
    pub name: String,
    pub node: Option<String>,
    pub status: String,
    pub size: i64,
    /// Where the done-hook staged it, as the fetcher sees it.
    pub fetcher_path: Option<String>,
    /// The same, as the Arr instance sees it (after its path mapping).
    pub content_path: Option<String>,
    pub content_is_dir: bool,
    /// The .torrent file, kept only while the download is held.
    #[serde(skip)]
    pub torrent_b64: Option<String>,
    #[serde(skip)]
    pub magnet: Option<String>,
    pub paused: bool,
    /// The latest problem, in plain words.
    pub message: Option<String>,
    pub import_attempts: i64,
    pub added_at: DateTime<Utc>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub staged_at: Option<DateTime<Utc>>,
    pub ready_at: Option<DateTime<Utc>>,
    pub imported_at: Option<DateTime<Utc>>,
    pub removed_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
    /// The release title the Arr app grabbed (from its Grab webhook). Reported as the download's
    /// name, so the Arr app can tell what it is even when the torrent's own name is unhelpful.
    pub release_title: Option<String>,
    /// Who sent it: none for the Arr app, `watch` for a watch folder, `added` for a torrent someone
    /// added on the fetcher. Conduit never takes the last two off the fetcher for an Arr app.
    pub origin: Option<String>,
    /// Nobody knows which movie or show it is yet, so the Arr app isn't told about it.
    pub needs_match: bool,
    /// The Arr app refused it only because it prefers the copy its library has, so a person can
    /// choose to replace that copy.
    pub can_replace: bool,
}

const COLUMNS: &str = "hash, app, zone_id, category, name, node, status, size, fetcher_path, content_path, \
    content_is_dir, torrent_b64, magnet, paused, message, import_attempts, added_at, last_seen_at, completed_at, \
    staged_at, ready_at, imported_at, removed_at, updated_at, release_title, origin, needs_match, can_replace";

fn ts(row: &Row, idx: usize) -> rusqlite::Result<Option<DateTime<Utc>>> {
    let raw: Option<String> = row.get(idx)?;
    Ok(raw.and_then(|s| DateTime::parse_from_rfc3339(&s).ok()).map(|d| d.with_timezone(&Utc)))
}

fn map_row(row: &Row) -> rusqlite::Result<DlItem> {
    Ok(DlItem {
        hash: row.get(0)?,
        app: row.get(1)?,
        zone_id: row.get(2)?,
        category: row.get(3)?,
        name: row.get(4)?,
        node: row.get(5)?,
        status: row.get(6)?,
        size: row.get(7)?,
        fetcher_path: row.get(8)?,
        content_path: row.get(9)?,
        content_is_dir: row.get::<_, i64>(10)? != 0,
        torrent_b64: row.get(11)?,
        magnet: row.get(12)?,
        paused: row.get::<_, i64>(13)? != 0,
        message: row.get(14)?,
        import_attempts: row.get(15)?,
        added_at: ts(row, 16)?.unwrap_or_else(Utc::now),
        last_seen_at: ts(row, 17)?,
        completed_at: ts(row, 18)?,
        staged_at: ts(row, 19)?,
        ready_at: ts(row, 20)?,
        imported_at: ts(row, 21)?,
        removed_at: ts(row, 22)?,
        updated_at: ts(row, 23)?.unwrap_or_else(Utc::now),
        release_title: row.get(24)?,
        origin: row.get(25)?,
        needs_match: row.get::<_, i64>(26)? != 0,
        can_replace: row.get::<_, i64>(27)? != 0,
    })
}

fn rfc(t: &Option<DateTime<Utc>>) -> Option<String> {
    t.map(|t| t.to_rfc3339())
}

impl Database {
    /// Inserts or replaces the item (the hash is the key).
    pub fn dl_save(&self, item: &DlItem) -> anyhow::Result<()> {
        self.with_write(|conn| {
            conn.execute(
                &format!("INSERT OR REPLACE INTO dlclient_items ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28)"),
                params![
                    item.hash.to_ascii_lowercase(),
                    item.app,
                    item.zone_id,
                    item.category,
                    item.name,
                    item.node,
                    item.status,
                    item.size,
                    item.fetcher_path,
                    item.content_path,
                    item.content_is_dir as i64,
                    item.torrent_b64,
                    item.magnet,
                    item.paused as i64,
                    item.message,
                    item.import_attempts,
                    item.added_at.to_rfc3339(),
                    rfc(&item.last_seen_at),
                    rfc(&item.completed_at),
                    rfc(&item.staged_at),
                    rfc(&item.ready_at),
                    rfc(&item.imported_at),
                    rfc(&item.removed_at),
                    Utc::now().to_rfc3339(),
                    item.release_title,
                    item.origin,
                    item.needs_match as i64,
                    item.can_replace as i64,
                ],
            )?;
            Ok(())
        })
    }

    pub fn dl_get(&self, hash: &str) -> anyhow::Result<Option<DlItem>> {
        self.with_read(|conn| {
            Ok(conn
                .query_row(&format!("SELECT {COLUMNS} FROM dlclient_items WHERE hash = ?1"), params![hash.to_ascii_lowercase()], map_row)
                .optional()?)
        })
    }

    /// Items one Arr instance still sees, newest first. Imported items stay listed for a day so
    /// an Arr app with "Remove Completed" off still finds them.
    pub fn dl_list_for_instance(&self, app: &str, zone_id: Option<&str>) -> anyhow::Result<Vec<DlItem>> {
        let cutoff = (Utc::now() - chrono::Duration::days(1)).to_rfc3339();
        self.with_read(|conn| {
            let mut stmt = conn.prepare_cached(&format!(
                "SELECT {COLUMNS} FROM dlclient_items WHERE app = ?1 AND zone_id IS ?2 AND needs_match = 0 \
                 AND status IN ('held','added','staged','ready','imported') \
                 AND (status != 'imported' OR imported_at > ?3) ORDER BY added_at DESC"
            ))?;
            let rows = stmt.query_map(params![app, zone_id, cutoff], map_row)?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
    }

    pub fn dl_list_by_status(&self, statuses: &[&str]) -> anyhow::Result<Vec<DlItem>> {
        let marks = (1..=statuses.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(",");
        self.with_read(|conn| {
            let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM dlclient_items WHERE status IN ({marks}) ORDER BY added_at"))?;
            let rows = stmt.query_map(rusqlite::params_from_iter(statuses.iter()), map_row)?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
    }

    /// Counts per status for one instance (for the settings panel).
    pub fn dl_counts(&self, app: &str, zone_id: Option<&str>) -> anyhow::Result<Vec<(String, i64)>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare_cached("SELECT status, COUNT(*) FROM dlclient_items WHERE app = ?1 AND zone_id IS ?2 GROUP BY status")?;
            let rows = stmt.query_map(params![app, zone_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
    }

    /// Grabs the Arr app sent to another download client (by name) that haven't been imported yet,
    /// from the last `days`. Used to wait before turning a Blackhole client off.
    pub fn dl_pending_other_grabs(&self, item_type: &str, zone_id: Option<&str>, client: &str, days: i64) -> anyhow::Result<i64> {
        let cutoff = (Utc::now() - chrono::Duration::days(days)).to_rfc3339();
        self.with_read(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM arr_grabs WHERE status = 'fetched' AND (item_type = ?1 OR (?1 = 'series' AND item_type = 'tv')) AND zone_id IS ?2
                   AND LOWER(COALESCE(download_client, '')) = LOWER(?3) AND created_at >= ?4",
                params![item_type, zone_id, client, cutoff],
                |r| r.get(0),
            )?)
        })
    }

    /// A download leaves one Arr instance for another: its grab record goes to `zone` without the
    /// first instance's ids. A record that also tells of other downloads stays with that instance,
    /// as it was before this one.
    pub fn grab_changes_zone(&self, hash: &str, zone: Option<&str>) -> anyhow::Result<()> {
        let hash = hash.to_ascii_lowercase();
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            let ids = tx
                .prepare("SELECT id FROM arr_grabs WHERE LOWER(download_id) = ?1")?
                .query_map(params![hash], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            for id in ids {
                let before: Option<(String, Option<String>)> = tx
                    .query_row(
                        "SELECT status, download_id FROM arr_grab_history WHERE grab_id = ?1 AND LOWER(COALESCE(download_id, '')) != ?2 \
                         ORDER BY created_at DESC, id DESC LIMIT 1",
                        params![id, hash],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                match before.filter(|_| id != hash) {
                    Some((status, download)) => {
                        tx.execute("UPDATE arr_grabs SET status = ?2, download_id = ?3 WHERE id = ?1", params![id, status, download])?;
                    }
                    None => {
                        tx.execute(
                            "UPDATE arr_grabs SET id = ?2, zone_id = ?3, movie_id = NULL, series_id = NULL, artist_id = NULL, album_id = NULL, \
                             season_number = NULL, episode_numbers = NULL, episode_ids = NULL WHERE id = ?1",
                            params![id, hash, zone],
                        )?;
                        tx.execute("UPDATE arr_grab_history SET grab_id = ?2 WHERE grab_id = ?1", params![id, hash])?;
                    }
                }
            }
            tx.commit()?;
            Ok::<_, anyhow::Error>(())
        })?;
        self.invalidate_grab_cache();
        Ok(())
    }

    /// Forgets finished items after `days`, except those whose torrent is still on a fetcher
    /// (`present`, lower-case hashes): it would look like a new one. A download someone chose to
    /// leave alone (`removed` while it still needed a match) is never forgotten, because its files
    /// can stay in a queue folder for any length of time.
    pub fn dl_prune(&self, days: i64, present: &std::collections::HashSet<String>) -> anyhow::Result<usize> {
        let cutoff = (Utc::now() - chrono::Duration::days(days)).to_rfc3339();
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            let old: Vec<String> = tx
                .prepare("SELECT hash FROM dlclient_items WHERE status IN ('removed','gone','imported') AND NOT (status = 'removed' AND needs_match = 1) AND updated_at < ?1")?
                .query_map(params![cutoff], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            let mut n = 0;
            for hash in old.iter().filter(|h| !present.contains(*h)) {
                n += tx.execute("DELETE FROM dlclient_items WHERE hash = ?1", params![hash])?;
            }
            tx.commit()?;
            Ok(n)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_round_trip_and_list_per_instance() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        let db = Database::init(temp.path(), Some("k")).unwrap();
        let now = Utc::now();
        let mut item = DlItem {
            hash: "ABCDEF0123456789ABCDEF0123456789ABCDEF01".into(),
            app: "radarr".into(),
            zone_id: Some("4K".into()),
            category: "radarr".into(),
            name: "Some.Movie.2020.2160p".into(),
            status: "added".into(),
            size: 42,
            can_replace: true,
            added_at: now,
            updated_at: now,
            ..Default::default()
        };
        db.dl_save(&item).unwrap();
        let got = db.dl_get("abcdef0123456789abcdef0123456789abcdef01").unwrap().unwrap();
        assert_eq!(got.name, item.name);
        assert!(got.can_replace);
        assert_eq!(got.hash, item.hash.to_ascii_lowercase());
        assert_eq!(db.dl_list_for_instance("radarr", Some("4K")).unwrap().len(), 1);
        assert!(db.dl_list_for_instance("radarr", None).unwrap().is_empty());
        assert!(db.dl_list_for_instance("sonarr", Some("4K")).unwrap().is_empty());

        item.status = "removed".into();
        db.dl_save(&item).unwrap();
        assert!(db.dl_list_for_instance("radarr", Some("4K")).unwrap().is_empty());
        assert_eq!(db.dl_list_by_status(&["removed"]).unwrap().len(), 1);
    }

    #[test]
    fn a_download_is_remembered_while_its_torrent_exists() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let db = Database::init(tmp.path(), None).unwrap();
        let old = Utc::now() - chrono::Duration::days(40);
        let save = |c: char, status: &str, needs_match: bool, updated_at| {
            let hash = c.to_string().repeat(40);
            db.dl_save(&DlItem { hash, app: "radarr".into(), status: status.into(), needs_match, added_at: old, updated_at, ..Default::default() }).unwrap();
        };
        save('a', "imported", false, old);
        save('b', "imported", false, old); // still seeding
        save('c', "removed", true, old); // left alone on purpose
        save('d', "removed", false, old);
        save('e', "imported", false, Utc::now());
        save('f', "added", false, old);
        // Saving stamps the time, so set it back.
        db.with_write(|c| c.execute("UPDATE dlclient_items SET updated_at = ?1 WHERE hash NOT LIKE 'e%'", params![old.to_rfc3339()])).unwrap();
        assert_eq!(db.dl_prune(30, &["b".repeat(40)].into()).unwrap(), 2);
        let left: Vec<bool> = "abcdef".chars().map(|c| db.dl_get(&c.to_string().repeat(40)).unwrap().is_some()).collect();
        assert_eq!(left, [false, true, true, false, true, true]);
    }
}
