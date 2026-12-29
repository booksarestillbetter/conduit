//! When each torrent's data was last verified by the scheduled check (`engines::data_check`).

use super::Database;
use chrono::{DateTime, Duration, Utc};
use rusqlite::params;
use std::collections::HashMap;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS data_checks (
    node TEXT NOT NULL,
    hash TEXT NOT NULL,
    checked_at TEXT NOT NULL,
    size INTEGER NOT NULL,
    damaged INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (node, hash)
);";

/// What a check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Damage {
    None = 0,
    Some = 1,
    /// None of the data was there.
    All = 2,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DataCheck {
    pub at: DateTime<Utc>,
    pub size: i64,
    pub damage: Damage,
}

impl Database {
    pub fn data_check_started(&self, node: &str, hash: &str, size: i64) -> anyhow::Result<()> {
        self.with_write(|c| -> anyhow::Result<()> {
            c.execute(
                "INSERT INTO data_checks (node, hash, checked_at, size) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT(node, hash) DO UPDATE SET checked_at = ?3, size = ?4, damaged = 0",
                params![node, hash, Utc::now().to_rfc3339(), size],
            )?;
            Ok(())
        })
    }

    pub fn data_check_damaged(&self, node: &str, hash: &str, damage: Damage) -> anyhow::Result<()> {
        self.with_write(|c| -> anyhow::Result<()> {
            c.execute("UPDATE data_checks SET damaged = ?3 WHERE node = ?1 AND hash = ?2", params![node, hash, damage as i64])?;
            Ok(())
        })
    }

    /// One fetcher's checks, by hash.
    pub fn data_checks(&self, node: &str) -> anyhow::Result<HashMap<String, DataCheck>> {
        self.with_read(|c| -> anyhow::Result<_> {
            let mut stmt = c.prepare_cached("SELECT hash, checked_at, size, damaged FROM data_checks WHERE node = ?1")?;
            let rows = stmt.query_map(params![node], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get::<_, i64>(3)?)))?;
            let mut out = HashMap::new();
            for row in rows {
                let (hash, at, size, damaged) = row?;
                let damage = match damaged {
                    0 => Damage::None,
                    1 => Damage::Some,
                    _ => Damage::All,
                };
                if let Some(at) = super::insights::time(&at) {
                    out.insert(hash, DataCheck { at, size, damage });
                }
            }
            Ok(out)
        })
    }

    /// Forgets torrents that are long gone.
    pub fn data_checks_prune(&self, days: i64) -> anyhow::Result<()> {
        let before = (Utc::now() - Duration::days(days)).to_rfc3339();
        self.with_write(|c| -> anyhow::Result<()> {
            c.execute("DELETE FROM data_checks WHERE checked_at < ?1", params![before])?;
            Ok(())
        })
    }
}
