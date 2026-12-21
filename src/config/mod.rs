// src/config/mod.rs
pub mod backup;
pub mod model;
pub mod vault;

pub use backup::*;
pub use model::*;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::info;

#[derive(Clone)]
pub struct ConfigManager {
    config_path: PathBuf,
    /// The current config, shared read-only: a read hands out a pointer, not a copy. A change
    /// builds a new value and swaps it in.
    current: Arc<parking_lot::RwLock<Arc<AppConfig>>>,
    /// Held across a save, so two saves can't land on disk in a different order than in memory.
    save_lock: Arc<tokio::sync::Mutex<()>>,
}

impl ConfigManager {
    pub async fn load_or_init<P: AsRef<Path>>(path: P) -> anyhow::Result<Self> {
        let config_path = path.as_ref().to_path_buf();
        if let Some(parent) = config_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        // An empty file (e.g. one just created to hold the config) has nothing to lose.
        let has_content = match tokio::fs::read_to_string(&config_path).await {
            Ok(c) => !c.trim().is_empty(),
            Err(_) => false,
        };
        let mut config = if has_content {
            info!("Loading configuration from {}", config_path.display());
            let content = tokio::fs::read_to_string(&config_path).await?;
            match serde_json::from_str::<AppConfig>(&content) {
                Ok(parsed) => parsed,
                Err(err) => {
                    // Never start on defaults here: the next save would write the defaults over
                    // the real config and lose every node, key and zone. Keep a copy of the file
                    // as it is and refuse to start until it's fixed.
                    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
                    let backup = config_path.with_extension(format!("json.unreadable-{stamp}"));
                    let copied = tokio::fs::copy(&config_path, &backup).await.is_ok();
                    if copied {
                        restrict_permissions(&backup);
                    }
                    anyhow::bail!(
                        "Could not read the config file {} ({}). Conduit has not changed it.{} \
                         Fix the file (or restore a backup) and start Conduit again.",
                        config_path.display(),
                        err,
                        if copied { format!(" A copy is at {}.", backup.display()) } else { String::new() }
                    );
                }
            }
        } else {
            info!("No existing configuration found at {}. Creating default.", config_path.display());
            let default_cfg = AppConfig::default();
            write_config_file(&config_path, &default_cfg).await?;
            default_cfg
        };

        // Problems in a saved config are reported, not fatal: refusing to start would be worse
        // than the problem. The dangerous parts check themselves again before use.
        if let Err(problems) = config.validate() {
            for p in problems {
                tracing::warn!("Config problem: {p}");
            }
        }

        // Conduit's stable plex.tv device identity — generated once and persisted immediately so
        // it survives restarts and is reused for every OAuth/direct-server call from here on.
        if config.plex.client_identifier.is_empty() {
            config.plex.client_identifier = uuid::Uuid::new_v4().to_string();
            write_config_file(&config_path, &config).await?;
        }

        // One-time migration from the pre-0.11 single Mattermost/Discord/webhook slots to the
        // multi-target notification model. categories: vec![] means "every category" here,
        // preserving the old "every enabled channel gets every enabled event type" behavior
        // exactly. Runs once — after this, the legacy fields below are inert.
        if !config.notifications.targets.is_empty()
            && (config.notifications.mattermost.is_some() || config.notifications.discord.is_some() || config.notifications.generic_webhook.is_some())
        {
            // Already migrated by an older version that left the old slots behind.
            config.notifications.mattermost = None;
            config.notifications.discord = None;
            config.notifications.generic_webhook = None;
            write_config_file(&config_path, &config).await?;
        } else if config.notifications.targets.is_empty() {
            let mut migrated = false;
            if let Some(mm) = config.notifications.mattermost.clone() {
                config.notifications.targets.push(NotificationTarget {
                    id: "mattermost-legacy".to_string(),
                    name: "Mattermost".to_string(),
                    enabled: mm.enabled,
                    channel: NotificationChannel::Mattermost(mm),
                    categories: Vec::new(),
                    zone_id: None,
                });
                migrated = true;
            }
            if let Some(dc) = config.notifications.discord.clone() {
                config.notifications.targets.push(NotificationTarget {
                    id: "discord-legacy".to_string(),
                    name: "Discord".to_string(),
                    enabled: dc.enabled,
                    channel: NotificationChannel::Discord(dc),
                    categories: Vec::new(),
                    zone_id: None,
                });
                migrated = true;
            }
            if let Some(wh) = config.notifications.generic_webhook.clone() {
                config.notifications.targets.push(NotificationTarget {
                    id: "webhook-legacy".to_string(),
                    name: "Webhook".to_string(),
                    enabled: wh.enabled,
                    channel: NotificationChannel::Webhook(wh),
                    categories: Vec::new(),
                    zone_id: None,
                });
                migrated = true;
            }
            if migrated {
                // Clear the old slots, or deleting every target later would bring them back
                // on the next start.
                config.notifications.mattermost = None;
                config.notifications.discord = None;
                config.notifications.generic_webhook = None;
                info!("Migrated legacy Mattermost/Discord/Webhook notification config into the new multi-target model");
                write_config_file(&config_path, &config).await?;
            }
        }

        crate::auth::middleware::set_trusted_proxies(&config.system.trusted_proxies);
        Ok(Self {
            config_path,
            current: Arc::new(parking_lot::RwLock::new(Arc::new(config))),
            save_lock: Arc::new(tokio::sync::Mutex::new(())),
        })
    }

    /// The current config. Cheap: a shared pointer, not a copy. To change something, copy it
    /// with `(*cfg).clone()` and pass the copy to `update` (or use `modify`).
    pub async fn get(&self) -> Arc<AppConfig> {
        self.current.read().clone()
    }

    pub async fn update(&self, new_config: AppConfig) -> anyhow::Result<()> {
        let _save = self.save_lock.lock().await;
        write_config_file(&self.config_path, &new_config).await?;
        crate::auth::middleware::set_trusted_proxies(&new_config.system.trusted_proxies);
        *self.current.write() = Arc::new(new_config);
        info!("Configuration updated and saved to disk.");
        Ok(())
    }

    /// Changes the current config in place and saves it, all under the write lock. Use this
    /// for background changes: copying the config, doing slow work, then `update`-ing it back
    /// would undo any edit made in Settings meanwhile.
    pub async fn modify(&self, change: impl FnOnce(&mut AppConfig)) -> anyhow::Result<()> {
        let _save = self.save_lock.lock().await;
        let mut next = (**self.current.read()).clone();
        change(&mut next);
        write_config_file(&self.config_path, &next).await?;
        crate::auth::middleware::set_trusted_proxies(&next.system.trusted_proxies);
        *self.current.write() = Arc::new(next);
        Ok(())
    }
}

/// Writes the config the safe way: to a temporary file next to it (readable by the owner only,
/// since it holds secrets), flushed to disk, then renamed over the old file. A crash or full disk
/// mid-write leaves the old config in place instead of a half-written one.
pub async fn write_config_file(path: &Path, config: &AppConfig) -> anyhow::Result<()> {
    let json = serde_json::to_string_pretty(config)?;
    write_private_file_atomic(path, json.as_bytes()).await
}

/// Atomically replaces `path` with `bytes`, creating the file with owner-only permissions.
pub async fn write_private_file_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let path = path.to_path_buf();
    let bytes = bytes.to_vec();
    tokio::task::spawn_blocking(move || write_private_file_atomic_sync(&path, &bytes)).await?
}

/// Blocking form of [`write_private_file_atomic`].
pub fn write_private_file_atomic_sync(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::io::Write;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow::anyhow!("Not a file path: {}", path.display()))?;
    let tmp = path.with_file_name(format!(".{file_name}.tmp-{}", uuid::Uuid::new_v4().simple()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let result = (|| -> anyhow::Result<()> {
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(|e| anyhow::anyhow!("Could not write {}: {}", path.display(), e))
}

/// Makes an existing file readable by its owner only (no-op off Unix).
pub fn restrict_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unreadable_config_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("conduit-cfg-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let broken = "{ \"nodes\": { oops";
        std::fs::write(&path, broken).unwrap();

        assert!(ConfigManager::load_or_init(&path).await.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        let copies = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("unreadable"))
            .count();
        assert_eq!(copies, 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn new_config_is_private() {
        let dir = std::env::temp_dir().join(format!("conduit-cfg-{}", uuid::Uuid::new_v4().simple()));
        let path = dir.join("config.json");
        let mgr = ConfigManager::load_or_init(&path).await.unwrap();
        mgr.update((*mgr.get().await).clone()).await.unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
