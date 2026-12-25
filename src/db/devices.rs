//! Who is signed in: phones and tablets paired with the mobile app, each of which can be signed
//! out on its own, and web sessions that were signed out before they expired.

use super::{Database, UserRecord};
use crate::auth::Claims;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

/// How often a device's "last used" is written down at most.
const TOUCH_EVERY_SECS: i64 = 60;

#[derive(Debug, Clone, Serialize, PartialEq, ToSchema)]
pub struct PairedDevice {
    pub id: String,
    pub user_id: String,
    pub username: String,
    pub name: String,
    /// `android` or `ios`, when the app said so.
    pub platform: Option<String>,
    pub app_version: Option<String>,
    pub paired_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
    pub last_ip: Option<String>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct NewDevice {
    pub name: String,
    /// Made up by the app when it's installed, so pairing again replaces the old entry.
    pub install_id: Option<String>,
    pub platform: Option<String>,
    pub app_version: Option<String>,
    pub ip: Option<String>,
}

/// Where a request came from, to keep "last used" current.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub ip: String,
    pub app_version: Option<String>,
}

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS paired_devices (
        id TEXT PRIMARY KEY,
        user_id TEXT NOT NULL,
        token_version INTEGER NOT NULL,
        name TEXT NOT NULL,
        install_id TEXT,
        platform TEXT,
        app_version TEXT,
        paired_at TEXT NOT NULL,
        last_used_at TEXT NOT NULL,
        last_ip TEXT,
        expires_at TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS ended_sessions (
        sid TEXT PRIMARY KEY,
        expires_at INTEGER NOT NULL
    );
";

// A password, role or 2FA change ends every session, so a device from before one is gone too.
const LIST: &str = "SELECT d.id, d.user_id, u.username, d.name, d.platform, d.app_version, d.paired_at, d.last_used_at, d.last_ip, d.expires_at \
                    FROM paired_devices d JOIN users u ON u.id = d.user_id AND u.token_version = d.token_version";

fn when(raw: String) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&raw).map(|d| d.with_timezone(&Utc)).unwrap_or_default()
}

fn map_row(r: &Row) -> rusqlite::Result<PairedDevice> {
    Ok(PairedDevice {
        id: r.get(0)?,
        user_id: r.get(1)?,
        username: r.get(2)?,
        name: r.get(3)?,
        platform: r.get(4)?,
        app_version: r.get(5)?,
        paired_at: when(r.get(6)?),
        last_used_at: when(r.get(7)?),
        last_ip: r.get(8)?,
        expires_at: when(r.get(9)?),
    })
}

/// One line of plain text, at most `max` characters; `None` when nothing is left.
pub fn clean_text(raw: &str, max: usize) -> Option<String> {
    let s: String = raw.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(max).collect();
    (!s.is_empty()).then_some(s)
}

impl Database {
    /// Open live connections check at once whether they may stay.
    pub(super) fn sessions_changed(&self) {
        self.publish_event(crate::events::TOPIC_SESSIONS, &serde_json::json!({}));
    }

    pub fn device_add(&self, user: &UserRecord, new: &NewDevice, valid_days: i64) -> anyhow::Result<PairedDevice> {
        let now = Utc::now();
        let d = PairedDevice {
            id: Uuid::new_v4().to_string(),
            user_id: user.id.clone(),
            username: user.username.clone(),
            name: clean_text(&new.name, 60).unwrap_or_else(|| "Mobile app".into()),
            platform: new.platform.as_deref().and_then(|s| clean_text(s, 20)),
            app_version: new.app_version.as_deref().and_then(|s| clean_text(s, 20)),
            paired_at: now,
            last_used_at: now,
            last_ip: new.ip.clone(),
            expires_at: now + Duration::days(valid_days),
        };
        let install = new.install_id.as_deref().and_then(|s| clean_text(s, 100));
        self.with_write(|conn| -> anyhow::Result<()> {
            let tx = conn.unchecked_transaction()?;
            tx.execute(
                "DELETE FROM paired_devices WHERE expires_at < ?1 OR NOT EXISTS \
                 (SELECT 1 FROM users u WHERE u.id = paired_devices.user_id AND u.token_version = paired_devices.token_version)",
                params![now.to_rfc3339()],
            )?;
            if let Some(i) = &install {
                tx.execute("DELETE FROM paired_devices WHERE user_id = ?1 AND install_id = ?2", params![user.id, i])?;
            }
            tx.execute(
                "INSERT INTO paired_devices (id, user_id, token_version, name, install_id, platform, app_version, paired_at, last_used_at, last_ip, expires_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9, ?10)",
                params![d.id, d.user_id, user.token_version, d.name, install, d.platform, d.app_version, now.to_rfc3339(), d.last_ip, d.expires_at.to_rfc3339()],
            )?;
            tx.commit()?;
            Ok(())
        })?;
        self.sessions_changed();
        Ok(d)
    }

    /// One user's devices, or everyone's with `None`; the most recently used first.
    pub fn devices(&self, user_id: Option<&str>) -> anyhow::Result<Vec<PairedDevice>> {
        self.with_read(|conn| {
            let mut stmt = conn.prepare_cached(&format!("{LIST} WHERE (?1 IS NULL OR d.user_id = ?1) AND d.expires_at > ?2 ORDER BY d.last_used_at DESC"))?;
            let rows = stmt.query_map(params![user_id, Utc::now().to_rfc3339()], map_row)?;
            Ok(rows.collect::<Result<_, _>>()?)
        })
    }

    pub fn device_get(&self, id: &str) -> anyhow::Result<Option<PairedDevice>> {
        self.with_read(|conn| Ok(conn.query_row(&format!("{LIST} WHERE d.id = ?1"), params![id], map_row).optional()?))
    }

    pub fn device_rename(&self, id: &str, name: &str) -> anyhow::Result<()> {
        self.with_write(|conn| -> anyhow::Result<()> {
            conn.execute("UPDATE paired_devices SET name = ?2 WHERE id = ?1", params![id, name])?;
            Ok(())
        })
    }

    /// Signs one device out.
    pub fn device_remove(&self, id: &str) -> anyhow::Result<bool> {
        let n = self.with_write(|conn| -> anyhow::Result<usize> { Ok(conn.execute("DELETE FROM paired_devices WHERE id = ?1", params![id])?) })?;
        self.sessions_changed();
        Ok(n > 0)
    }

    /// Ends just the session these claims belong to.
    pub fn end_session(&self, claims: &Claims) -> anyhow::Result<()> {
        if let Some(device) = &claims.device {
            self.device_remove(device)?;
            return Ok(());
        }
        self.with_write(|conn| -> anyhow::Result<()> {
            conn.execute("DELETE FROM ended_sessions WHERE expires_at < ?1", params![Utc::now().timestamp()])?;
            conn.execute("INSERT OR IGNORE INTO ended_sessions (sid, expires_at) VALUES (?1, ?2)", params![claims.sid, claims.exp as i64])?;
            Ok(())
        })?;
        self.sessions_changed();
        Ok(())
    }

    /// The user behind a session token that is still good: the account exists, nothing ended all
    /// its sessions, and this one wasn't signed out. `seen` updates a device's "last used".
    pub fn session_user(&self, claims: &Claims, seen: Option<&Seen>) -> anyhow::Result<Option<UserRecord>> {
        // Tokens from before sessions could be ended one by one can't be told apart or listed.
        if claims.sid.is_empty() {
            return Ok(None);
        }
        let Some(user) = self.get_user_by_id(&claims.sub)?.filter(|u| u.token_version == claims.token_version) else {
            return Ok(None);
        };
        let Some(device) = &claims.device else {
            let ended = self.with_read(|conn| -> anyhow::Result<bool> {
                Ok(conn.prepare_cached("SELECT 1 FROM ended_sessions WHERE sid = ?1")?.exists(params![claims.sid])?)
            })?;
            return Ok((!ended).then_some(user));
        };
        let found: Option<(String, Option<String>)> = self.with_read(|conn| -> anyhow::Result<_> {
            Ok(conn
                .prepare_cached("SELECT last_used_at, app_version FROM paired_devices WHERE id = ?1 AND user_id = ?2")?
                .query_row(params![device, claims.sub], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?)
        })?;
        let Some((last, version)) = found else { return Ok(None) };
        if let Some(seen) = seen {
            let app = seen.app_version.as_deref().and_then(|s| clean_text(s, 20));
            if (Utc::now() - when(last)).num_seconds() >= TOUCH_EVERY_SECS || (app.is_some() && app != version) {
                self.with_write(|conn| -> anyhow::Result<()> {
                    conn.execute(
                        "UPDATE paired_devices SET last_used_at = ?2, last_ip = ?3, app_version = COALESCE(?4, app_version) WHERE id = ?1",
                        params![device, Utc::now().to_rfc3339(), seen.ip, app],
                    )?;
                    Ok(())
                })?;
            }
        }
        Ok(Some(user))
    }

    pub async fn session_user_async(&self, claims: &Claims, seen: Seen) -> anyhow::Result<Option<UserRecord>> {
        let (db, claims) = (self.clone(), claims.clone());
        tokio::task::spawn_blocking(move || db.session_user(&claims, Some(&seen))).await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{create_device_jwt, create_jwt, verify_jwt};

    fn claims(u: &UserRecord, device: Option<&str>) -> Claims {
        let t = match device {
            Some(d) => create_device_jwt(&u.id, &u.username, u.is_admin, u.token_version, "s", 90, d),
            None => create_jwt(&u.id, &u.username, u.is_admin, u.token_version, "s", 30),
        };
        verify_jwt(&t.unwrap(), "s").unwrap()
    }

    #[test]
    fn devices_and_web_sessions_end_one_at_a_time() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        let db = Database::init(temp.path(), Some("k")).unwrap();
        let u = db.create_user("rex", "x", true).unwrap();
        let add = |name: &str, install: &str| db.device_add(&u, &NewDevice { name: name.into(), install_id: Some(install.into()), ..Default::default() }, 90).unwrap();
        let phone = add("Phone", "a");
        let tablet = add("Tablet\n", "b");
        assert_eq!(tablet.name, "Tablet");
        let (web, other_web) = (claims(&u, None), claims(&u, None));
        let (on_phone, on_tablet) = (claims(&u, Some(&phone.id)), claims(&u, Some(&tablet.id)));
        let ok = |c: &Claims| db.session_user(c, None).unwrap().is_some();
        assert!(ok(&web) && ok(&other_web) && ok(&on_phone) && ok(&on_tablet));

        db.end_session(&web).unwrap();
        assert!(!ok(&web) && ok(&other_web) && ok(&on_phone), "only that browser is signed out");
        db.device_remove(&phone.id).unwrap();
        assert!(!ok(&on_phone) && ok(&on_tablet));

        // Pairing the same install again replaces its entry.
        let again = add("Tablet", "b");
        assert!(!ok(&on_tablet));
        assert_eq!(db.devices(Some(&u.id)).unwrap().iter().map(|d| d.id.clone()).collect::<Vec<_>>(), vec![again.id.clone()]);

        // The app updated itself: the list follows.
        let on_tablet = claims(&u, Some(&again.id));
        db.session_user(&on_tablet, Some(&Seen { ip: "192.0.2.7".into(), app_version: Some("9.9.9".into()) })).unwrap();
        let d = db.device_get(&again.id).unwrap().unwrap();
        assert_eq!((d.app_version.as_deref(), d.last_ip.as_deref()), (Some("9.9.9"), Some("192.0.2.7")));

        // A password change ends everything, and the list says so.
        db.update_user_password(&u.id, "y").unwrap();
        assert!(!ok(&other_web) && !ok(&on_tablet));
        assert!(db.devices(None).unwrap().is_empty());

        // Tokens without a session id are from before 0.41.0.
        let u = db.get_user_by_id(&u.id).unwrap().unwrap();
        let mut old = claims(&u, None);
        assert!(ok(&old));
        old.sid.clear();
        assert!(!ok(&old));
    }
}
