//! One record per grab, followed until what was grabbed is in the library and in Plex.
//! See `engines::grab_watch` for what's done with them.

use super::Database;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

/// A movie, episode or album the grab should end up as.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WatchItem {
    /// Its id in the Arr app.
    pub id: i64,
    /// `S01E02`, or the album's name. Empty for a movie.
    pub label: String,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    #[serde(default)]
    pub imported: bool,
    #[serde(default)]
    pub in_plex: bool,
}

/// How far a grab has come. A time that isn't set means that step hasn't been seen.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GrabWatch {
    #[serde(skip)]
    pub id: i64,
    pub app: String,
    pub zone_id: Option<String>,
    /// The infohash, for clients that say it.
    pub download_id: Option<String>,
    pub title: String,
    pub release: String,
    /// The show or artist the items belong to.
    pub parent_id: Option<i64>,
    pub items: Vec<WatchItem>,
    /// `tmdb://1`, `tvdb://2`, `imdb://tt3`: how Plex knows it.
    pub guids: Vec<String>,
    /// The movie's or show's own title, to look it up in Plex.
    pub plex_title: String,
    pub grabbed_at: DateTime<Utc>,
    pub node: Option<String>,
    pub seen_at: Option<DateTime<Utc>>,
    pub progress: f64,
    pub progress_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    /// The fetcher had already finished this torrent before it was grabbed.
    pub had_it: bool,
    pub staged_at: Option<DateTime<Utc>>,
    /// The done-hook said its copy failed.
    pub copy_failed: bool,
    /// The latest import.
    pub imported_at: Option<DateTime<Utc>>,
    /// When all of it was first seen in Plex.
    pub plex_at: Option<DateTime<Utc>>,
    #[serde(skip)]
    pub closed: bool,
}

impl GrabWatch {
    pub fn all_imported(&self) -> bool {
        self.items.iter().all(|i| i.imported)
    }

    pub fn is_download(&self, id: &str) -> bool {
        !id.is_empty() && self.download_id.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(id))
    }
}

fn map_row(r: &Row) -> rusqlite::Result<Option<GrabWatch>> {
    let id = r.get(0)?;
    let data: String = r.get(1)?;
    let closed = r.get::<_, Option<String>>(2)?.is_some();
    // A record this version can't read is skipped, not an error for all the others.
    Ok(serde_json::from_str::<GrabWatch>(&data).ok().map(|w| GrabWatch { id, closed, ..w }))
}

fn open_rows(conn: &Connection) -> anyhow::Result<Vec<GrabWatch>> {
    let mut stmt = conn.prepare_cached("SELECT id, data, closed_at FROM grab_watch WHERE closed_at IS NULL ORDER BY id")?;
    let rows = stmt.query_map([], map_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows.into_iter().flatten().collect())
}

fn save(conn: &Connection, w: &GrabWatch) -> anyhow::Result<()> {
    conn.execute(
        "UPDATE grab_watch SET data = ?2, closed_at = CASE WHEN ?3 THEN COALESCE(closed_at, ?4) END WHERE id = ?1",
        params![w.id, serde_json::to_string(w)?, w.closed, Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

impl Database {
    pub fn grab_watch_add(&self, w: &GrabWatch) -> anyhow::Result<i64> {
        self.with_write(|conn| {
            conn.execute("INSERT INTO grab_watch (grabbed_at, data) VALUES (?1, ?2)", params![w.grabbed_at.to_rfc3339(), serde_json::to_string(w)?])?;
            Ok(conn.last_insert_rowid())
        })
    }

    pub fn grab_watch_open(&self) -> anyhow::Result<Vec<GrabWatch>> {
        self.with_read(open_rows)
    }

    /// Open and closed ones.
    pub fn grab_watch_all(&self) -> anyhow::Result<Vec<GrabWatch>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare_cached("SELECT id, data, closed_at FROM grab_watch ORDER BY id")?;
            let rows = stmt.query_map([], map_row)?.collect::<Result<Vec<_>, _>>()?;
            Ok(rows.into_iter().flatten().collect())
        })
    }

    /// Changes one record as it is now, so a webhook and the checks can't undo each other's work.
    pub fn grab_watch_update(&self, id: i64, change: impl FnOnce(&mut GrabWatch)) -> anyhow::Result<()> {
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            let row = tx.query_row("SELECT id, data, closed_at FROM grab_watch WHERE id = ?1", params![id], map_row).optional()?.flatten();
            if let Some(mut w) = row {
                let before = (w.clone(), w.closed);
                change(&mut w);
                if (w.clone(), w.closed) != before {
                    save(&tx, &w)?;
                }
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// The same for every open record.
    pub fn grab_watch_update_open(&self, mut change: impl FnMut(&mut GrabWatch)) -> anyhow::Result<()> {
        self.with_write(|conn| {
            let tx = conn.transaction()?;
            for mut w in open_rows(&tx)? {
                let before = w.clone();
                change(&mut w);
                if w != before {
                    save(&tx, &w)?;
                }
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// Whether this fetcher's done-hook has ever reported a copy.
    pub fn fetcher_hook_reports(&self, node: &str) -> bool {
        self.with_read(|conn| -> anyhow::Result<bool> {
            Ok(conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM dlclient_items WHERE staged_at IS NOT NULL AND LOWER(node) = LOWER(?1)) \
                 OR EXISTS (SELECT 1 FROM grab_watch WHERE json_extract(data, '$.staged_at') IS NOT NULL AND LOWER(json_extract(data, '$.node')) = LOWER(?1))",
                params![node],
                |r| r.get(0),
            )?)
        })
        .unwrap_or(false)
    }

    /// Whether Conduit took this torrent off its fetcher and searched for a replacement.
    pub fn grab_was_replaced(&self, download_id: &str) -> bool {
        self.with_read(|conn| -> anyhow::Result<bool> {
            Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM arr_grabs WHERE download_id = ?1 COLLATE NOCASE AND status = 'replaced')", params![download_id], |r| r.get(0))?)
        })
        .unwrap_or(false)
    }

    pub fn grab_watch_prune(&self, days: i64) -> anyhow::Result<usize> {
        let cutoff = (Utc::now() - Duration::days(days)).to_rfc3339();
        self.with_write(|conn| Ok(conn.execute("DELETE FROM grab_watch WHERE closed_at < ?1", params![cutoff])?))
    }

    /// Whether following this download's grab already has something to say about it.
    pub fn grab_reported(&self, hash: &str) -> bool {
        self.with_read(|conn| -> anyhow::Result<bool> {
            Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM notices WHERE active = 1 AND kind = 'incomplete' AND target = ?1 COLLATE NOCASE)", params![hash], |r| r.get(0))?)
        })
        .unwrap_or(false)
    }

    /// What every other check is already reporting, dismissed or not: (key, title, target).
    pub fn notices_active_elsewhere(&self, prefix: &str) -> anyhow::Result<Vec<(String, String, Option<String>)>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare_cached("SELECT key, title, target FROM notices WHERE active = 1 AND substr(key, 1, ?2) != ?1")?;
            let rows = stmt.query_map(params![prefix, prefix.chars().count() as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }
}
