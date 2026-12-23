//! Questions the quality check and the weekly summary ask about the past.

use super::grab_watch::GrabWatch;
use super::{ArrGrabRecord, Database, OmbiRequestRecord};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, OptionalExtension};

/// A stored time.
pub fn time(t: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(t).ok().map(|t| t.with_timezone(&Utc))
}

/// An earlier grab, to compare sizes with.
#[derive(Debug, Clone)]
pub struct PastGrab {
    /// The movie's or series' id in its Arr app.
    pub item: i64,
    pub episodes: i64,
    pub size: i64,
    /// Its quality and release name.
    pub release: String,
}

impl Database {
    /// Every grab record of one title in one instance, newest first. `item` is its id there, `ext`
    /// its TMDB id (movies) or TVDB id (shows).
    pub fn title_grabs(&self, movie: bool, zone: Option<&str>, item: Option<i64>, ext: Option<i64>) -> anyhow::Result<Vec<ArrGrabRecord>> {
        let (types, item_col, ext_col) = if movie { ("'movie'", "movie_id", "tmdb_id") } else { ("'series', 'tv'", "series_id", "tvdb_id") };
        let ids: Vec<String> = self.with_read(|conn| -> anyhow::Result<_> {
            let mut stmt = conn.prepare_cached(&format!(
                "SELECT id FROM arr_grabs WHERE item_type IN ({types}) AND zone_id IS ?1 AND ({item_col} = ?2 OR {ext_col} = ?3) ORDER BY created_at DESC LIMIT 200"
            ))?;
            let rows = stmt.query_map(params![zone, item, ext], |r| r.get(0))?;
            Ok(rows.collect::<Result<_, _>>()?)
        })?;
        let mut out = Vec::new();
        for id in ids {
            out.extend(self.get_arr_grab_by_id(&id)?);
        }
        Ok(out)
    }

    /// The grab record a download belongs to now, or did when it was grabbed.
    pub fn grab_of_download(&self, hash: &str) -> anyhow::Result<Option<ArrGrabRecord>> {
        let id: Option<String> = self.with_read(|conn| -> anyhow::Result<_> {
            Ok(conn
                .query_row(
                    "SELECT id FROM (SELECT id, created_at, 1 AS now FROM arr_grabs WHERE download_id = ?1 COLLATE NOCASE \
                     UNION ALL SELECT g.id, h.created_at, 0 FROM arr_grab_history h JOIN arr_grabs g ON g.id = h.grab_id WHERE h.download_id = ?1 COLLATE NOCASE) \
                     ORDER BY now DESC, created_at DESC LIMIT 1",
                    params![hash],
                    |r| r.get(0),
                )
                .optional()?)
        })?;
        id.map_or(Ok(None), |id| self.get_arr_grab_by_id(&id))
    }

    /// Followed grabs of one instance (kept for 30 days after they're done).
    pub fn watches_of(&self, app: &str, zone: Option<&str>, item: i64) -> anyhow::Result<Vec<GrabWatch>> {
        let all = self.grab_watch_all()?;
        Ok(all.into_iter().filter(|w| w.app == app && w.zone_id.as_deref() == zone && if app == "radarr" { w.items.iter().any(|i| i.id == item) } else { w.parent_id == Some(item) }).collect())
    }

    /// When a download handled by Conduit's download client was added, finished, copied and imported.
    pub fn download_times(&self, hash: &str) -> anyhow::Result<Option<[Option<DateTime<Utc>>; 4]>> {
        self.with_read(|conn| {
            Ok(conn
                .query_row("SELECT added_at, completed_at, staged_at, imported_at FROM dlclient_items WHERE hash = ?1 COLLATE NOCASE", params![hash], |r| {
                    let at = |i| -> rusqlite::Result<Option<DateTime<Utc>>> { Ok(r.get::<_, Option<String>>(i)?.and_then(|t| time(&t))) };
                    Ok([at(0)?, at(1)?, at(2)?, at(3)?])
                })
                .optional()?)
        })
    }

    /// Requests for a title, newest first.
    pub fn title_requests(&self, movie: bool, ext: Option<i64>, title: &str, year: Option<i64>) -> anyhow::Result<Vec<OmbiRequestRecord>> {
        let (kinds, col) = if movie { ("'movie'", "tmdb_id") } else { ("'tv', 'series', 'show'", "tvdb_id") };
        self.with_read(|conn| {
            let mut stmt = conn.prepare_cached(&format!(
                "SELECT id, event_type, requested_by, media_type, title, year, overview, poster_url, imdb_id, tmdb_id, tvdb_id, status, raw_json, created_at, updated_at, mattermost_post_id \
                 FROM ombi_requests WHERE LOWER(media_type) IN ({kinds}) AND ({col} = ?1 OR (title = ?2 COLLATE NOCASE AND (year IS NULL OR ?3 IS NULL OR year = ?3))) \
                 ORDER BY created_at DESC LIMIT 50"
            ))?;
            let rows = stmt.query_map(params![ext, title, year], Self::map_ombi_request_row)?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// The latest grabs of one instance with a known size, except `download`.
    pub fn past_grabs(&self, item_type: &str, zone: Option<&str>, download: &str, limit: usize) -> anyhow::Result<Vec<PastGrab>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT COALESCE(movie_id, series_id), episode_ids, size_bytes, COALESCE(quality, '') || ' ' || release_title FROM arr_grabs \
                 WHERE item_type = ?1 AND zone_id IS ?2 AND size_bytes > 0 AND COALESCE(movie_id, series_id) IS NOT NULL \
                 AND COALESCE(download_id, '') != ?3 COLLATE NOCASE ORDER BY created_at DESC LIMIT ?4",
            )?;
            let rows = stmt.query_map(params![item_type, zone, download, limit as i64], |r| {
                let episodes: Option<String> = r.get(1)?;
                let episodes = episodes.and_then(|e| serde_json::from_str::<Vec<i64>>(&e).ok()).map_or(1, |e| e.len().max(1) as i64);
                Ok(PastGrab { item: r.get(0)?, episodes, size: r.get(2)?, release: r.get(3)? })
            })?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// Release names grabbed for this movie or series before `download`.
    pub fn releases_before(&self, item_type: &str, zone: Option<&str>, item: i64, download: &str) -> anyhow::Result<Vec<String>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT DISTINCT COALESCE(h.quality, '') || ' ' || COALESCE(h.release_title, '') FROM arr_grab_history h JOIN arr_grabs g ON g.id = h.grab_id \
                 WHERE g.item_type = ?1 AND g.zone_id IS ?2 AND COALESCE(g.movie_id, g.series_id) = ?3 AND h.download_id != ?4 COLLATE NOCASE",
            )?;
            let rows = stmt.query_map(params![item_type, zone, item, download], |r| r.get(0))?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// Torrents Conduit took off as unregistered since then: (download id, indexer).
    pub fn replaced_since(&self, from: DateTime<Utc>) -> anyhow::Result<Vec<(String, Option<String>)>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT COALESCE(download_id, grab_id), MAX(indexer) FROM arr_grab_history WHERE status = 'replaced' AND created_at >= ?1 GROUP BY 1",
            )?;
            let rows = stmt.query_map(params![from.to_rfc3339()], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    /// Bytes downloaded and uploaded in that time (kept for 31 days).
    pub fn transferred(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> anyhow::Result<(i64, i64)> {
        self.with_read(|conn| {
            Ok(conn.query_row(
                "SELECT COALESCE(SUM(downloaded_delta), 0), COALESCE(SUM(uploaded_delta), 0) FROM torrent_transfer_hourly WHERE hour_ms >= ?1 AND hour_ms < ?2",
                params![from.timestamp_millis(), to.timestamp_millis()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        })
    }

    /// Each fetcher's free space at its first look after then: (node, time, bytes).
    pub fn free_space_at(&self, from_ms: i64) -> anyhow::Result<Vec<(String, i64, i64)>> {
        self.with_read(|conn| {
            // One look an hour is plenty to find the first one with an answer.
            let mut stmt = conn.prepare_cached("SELECT time, by_node FROM stats_history WHERE time >= ?1 GROUP BY time / 3600000 ORDER BY time")?;
            let mut rows = stmt.query(params![from_ms])?;
            let mut found: Vec<(String, i64, i64)> = Vec::new();
            while let Some(r) = rows.next()? {
                let time: i64 = r.get(0)?;
                let nodes: Vec<crate::stats::NodeBreakdown> = serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default();
                for n in nodes.into_iter().filter(|n| n.free_bytes > 0) {
                    if !found.iter().any(|f| f.0 == n.node) {
                        found.push((n.node, time, n.free_bytes));
                    }
                }
            }
            Ok(found)
        })
    }

    /// Problems that came up since then, and how many problems are open now.
    pub fn notices_since(&self, from: DateTime<Utc>) -> anyhow::Result<(usize, usize)> {
        self.with_read(|conn| {
            let (new, open): (i64, i64) = conn.query_row(
                "SELECT COALESCE(SUM(status != 'info' AND opened_at >= ?1), 0), COALESCE(SUM(status = 'open'), 0) FROM notices",
                params![from.to_rfc3339()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            Ok((new as usize, open as usize))
        })
    }

    /// Closes notices nobody answered in that many days.
    pub fn notices_expire(&self, prefix: &str, days: i64) -> anyhow::Result<usize> {
        let (now, cutoff) = (Utc::now(), Utc::now() - Duration::days(days));
        self.with_write(|conn| {
            Ok(conn.execute(
                "UPDATE notices SET active = 0, status = CASE status WHEN 'open' THEN 'resolved' ELSE status END, closed_at = COALESCE(closed_at, ?3), read = 1 \
                 WHERE active = 1 AND substr(key, 1, length(?1)) = ?1 AND opened_at < ?2",
                params![prefix, cutoff.to_rfc3339(), now.to_rfc3339()],
            )?)
        })
    }
}
