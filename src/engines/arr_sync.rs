// src/engines/arr_sync.rs
//! Copies library entries from an instance to its replicas: anything the source has and the
//! target lacks is added there. Nothing is ever removed, and no search is started.
use crate::config::{AppConfig, ArrApp, ArrNodeConfig, ConfigManager};
use crate::db::Database;
use crate::engines::registry::{heartbeat_sleep, TaskHandle};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use tracing::{info, warn};

/// Stop copying to a target after this many refusals in a row: the cause is then the target
/// (wrong folder, down, out of disk), not the items.
const MAX_CONSECUTIVE_FAILURES: usize = 5;

/// Scheduled and manual runs must not overlap, or both would add the same items.
static RUN_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone, Default, PartialEq, Serialize, utoipa::ToSchema)]
pub struct ReplicationResult {
    pub app: String,
    pub source: String,
    pub target: String,
    pub already_present: usize,
    pub added: usize,
    pub failed: usize,
    /// Why the copy stopped, or the first reason an item was refused.
    pub error: Option<String>,
}

impl ReplicationResult {
    pub fn summary(&self) -> String {
        let mut text = format!(
            "{} → {}: {} added, {} already there",
            self.source, self.target, self.added, self.already_present
        );
        if self.failed > 0 {
            text.push_str(&format!(", {} failed", self.failed));
        }
        if let Some(e) = &self.error {
            text.push_str(&format!(" ({e})"));
        }
        text
    }
}

pub async fn run_arr_sync_loop(config_mgr: ConfigManager, db: Database, handle: TaskHandle) {
    info!("Starting Sonarr/Radarr/Lidarr library replication");

    loop {
        let config = config_mgr.get().await;
        for app in ArrApp::ALL {
            replicate_app(&config, app, &db).await;
        }

        let interval_mins = ArrApp::ALL
            .into_iter()
            .filter(|app| config.arr_instances(*app).iter().any(|i| !i.replicas.is_empty()))
            .map(|app| config.arr_sync_interval_mins(app))
            .min()
            .unwrap_or(60)
            .max(5);
        heartbeat_sleep(&handle, Duration::from_secs(interval_mins * 60)).await;
    }
}

/// Run every configured copy for `app`, from the global instance and from each zone's.
pub async fn replicate_app(config: &AppConfig, app: ArrApp, db: &Database) -> Vec<ReplicationResult> {
    let jobs: Vec<(&ArrNodeConfig, &ArrNodeConfig)> = config
        .arr_instances(app)
        .into_iter()
        .flat_map(|i| i.replicas.iter().map(move |r| (i.node, r)))
        .collect();
    if jobs.is_empty() {
        return Vec::new();
    }

    let _running = RUN_LOCK.lock().await;
    let http = crate::net::client_builder()
        .timeout(Duration::from_secs(60))
        .connect_timeout(Duration::from_secs(5))
        .build()
        .unwrap_or_default();

    let mut results = Vec::with_capacity(jobs.len());
    for (source, replica) in jobs {
        let mut result = ReplicationResult {
            app: app.key().to_string(),
            source: source.name.clone(),
            target: replica.name.clone(),
            ..Default::default()
        };
        let outcome = match resolve_target(config, app, replica) {
            Ok(target) => {
                result.target = target.name.clone();
                if target.base_url.trim_end_matches('/') == source.base_url.trim_end_matches('/') {
                    Err(anyhow::anyhow!("an instance can't be copied to itself"))
                } else {
                    replicate(&http, app, source, &target, &mut result).await
                }
            }
            Err(e) => Err(e),
        };
        if let Err(e) = outcome {
            result.error = Some(e.to_string());
        }

        let message = format!("{} replication: {}", app.label(), result.summary());
        if result.error.is_some() {
            warn!("{message}");
            let _ = db.log_event("arr_sync", "warn", &message, None);
        } else if result.added > 0 {
            info!("{message}");
            let _ = db.log_event("arr_sync", "info", &message, None);
        }
        results.push(result);
    }
    results
}

/// A replica is either its own server or a link to an instance configured elsewhere, whose
/// address and key are then used; the replica's folder and quality profile still apply.
fn resolve_target(config: &AppConfig, app: ArrApp, replica: &ArrNodeConfig) -> anyhow::Result<ArrNodeConfig> {
    let Some(link) = replica.instance.as_deref() else {
        return Ok(replica.clone());
    };
    let linked = match link.strip_prefix("zone:") {
        Some(id) => config.zones.iter().find(|z| z.id == id).and_then(|z| z.arr(app)),
        None => config.arr_primary(app),
    };
    let linked = linked.ok_or_else(|| anyhow::anyhow!("the linked {} instance ('{link}') no longer exists", app.label()))?;
    Ok(ArrNodeConfig {
        base_path: replica.base_path.clone().or_else(|| linked.base_path.clone()),
        quality_profile: replica.quality_profile.clone(),
        ..linked.clone()
    })
}

/// The base of `app`'s API. The path version is fixed per app and unrelated to the release
/// number: Radarr 4, 5 and 6 all serve `/api/v3`.
pub fn api_base(app: ArrApp, node: &ArrNodeConfig) -> String {
    let version = if app == ArrApp::Lidarr { 1 } else { 3 };
    format!("{}/api/v{version}", node.base_url.trim_end_matches('/'))
}

fn library_path(app: ArrApp) -> &'static str {
    match app {
        ArrApp::Sonarr => "series",
        ArrApp::Radarr => "movie",
        ArrApp::Lidarr => "artist",
    }
}

/// The catalogue ID shared by all instances of an app.
fn item_key(app: ArrApp, item: &Value) -> Option<String> {
    let number = |k: &str| item[k].as_i64().filter(|id| *id > 0).map(|id| id.to_string());
    match app {
        ArrApp::Sonarr => number("tvdbId"),
        ArrApp::Radarr => number("tmdbId"),
        ArrApp::Lidarr => item["foreignArtistId"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
    }
}

pub async fn get_list(http: &reqwest::Client, app: ArrApp, node: &ArrNodeConfig, path: &str) -> anyhow::Result<Vec<Value>> {
    let res = http
        .get(format!("{}/{path}", api_base(app, node)))
        .header("X-Api-Key", &node.api_key)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("can't reach {}: {}", node.name, e.without_url()))?;
    if !res.status().is_success() {
        anyhow::bail!("{} answered HTTP {}", node.name, res.status());
    }
    Ok(res.json().await?)
}

fn names_by_id(profiles: &[Value]) -> HashMap<i64, String> {
    profiles
        .iter()
        .filter_map(|p| Some((p["id"].as_i64()?, p["name"].as_str()?.to_string())))
        .collect()
}

/// Source profile ID -> target profile ID. Profile IDs differ between instances, so they are
/// matched by name, unless `chosen` names the one to use for everything.
fn map_profile(chosen: Option<&str>, source_name: Option<&String>, target: &HashMap<i64, String>) -> Result<i64, String> {
    let wanted = chosen
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .or(source_name.map(String::as_str))
        .ok_or("the source item has no profile")?;
    target
        .iter()
        .find(|(_, name)| name.eq_ignore_ascii_case(wanted))
        .map(|(id, _)| *id)
        .ok_or_else(|| format!("the target has no profile named '{wanted}'"))
}

/// Turn a source library entry into an "add" request for the target: everything that only
/// means something on the source (IDs, paths, files, tags) is dropped.
fn prepare_item(app: ArrApp, mut item: Value, root_folder: &str, profile: i64, metadata_profile: Option<i64>) -> Value {
    if let Some(obj) = item.as_object_mut() {
        for key in [
            "id", "path", "folder", "folderName", "rootFolderPath", "movieFile", "movieFileId", "hasFile",
            "sizeOnDisk", "statistics", "tags", "added", "lastSearchTime", "lastAlbum", "nextAlbum", "artistMetadataId",
        ] {
            obj.remove(key);
        }
        if let Some(seasons) = obj.get_mut("seasons").and_then(Value::as_array_mut) {
            for season in seasons.iter_mut().filter_map(Value::as_object_mut) {
                season.remove("statistics");
            }
        }
        obj.insert("rootFolderPath".into(), json!(root_folder));
        obj.insert("qualityProfileId".into(), json!(profile));
        if let Some(id) = metadata_profile {
            obj.insert("metadataProfileId".into(), json!(id));
        }
        let add_options = match app {
            ArrApp::Sonarr => json!({ "searchForMissingEpisodes": false }),
            ArrApp::Radarr => json!({ "searchForMovie": false }),
            ArrApp::Lidarr => json!({ "searchForMissingAlbums": false }),
        };
        obj.insert("addOptions".into(), add_options);
    }
    item
}

/// The readable part of an Arr error reply, which is a list of validation failures or an object.
fn refusal_reason(status: reqwest::StatusCode, body: &str) -> String {
    let parsed: Value = serde_json::from_str(body).unwrap_or_default();
    parsed[0]["errorMessage"]
        .as_str()
        .or_else(|| parsed["message"].as_str())
        .map(str::to_string)
        .unwrap_or_else(|| format!("HTTP {status}"))
}

async fn replicate(
    http: &reqwest::Client,
    app: ArrApp,
    source: &ArrNodeConfig,
    target: &ArrNodeConfig,
    result: &mut ReplicationResult,
) -> anyhow::Result<()> {
    let path = library_path(app);
    let source_items = get_list(http, app, source, path).await?;
    let present: HashSet<String> = get_list(http, app, target, path).await?.iter().filter_map(|i| item_key(app, i)).collect();

    let mut missing = Vec::new();
    for item in source_items {
        match item_key(app, &item) {
            Some(key) if present.contains(&key) => result.already_present += 1,
            Some(_) => missing.push(item),
            None => {}
        }
    }
    if missing.is_empty() {
        return Ok(());
    }

    let root_folder = match target.base_path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => p.to_string(),
        None => get_list(http, app, target, "rootfolder")
            .await?
            .iter()
            .find_map(|f| f["path"].as_str().map(str::to_string))
            .ok_or_else(|| anyhow::anyhow!("{} has no root folder set up", target.name))?,
    };
    let source_profiles = names_by_id(&get_list(http, app, source, "qualityprofile").await?);
    let target_profiles = names_by_id(&get_list(http, app, target, "qualityprofile").await?);
    let (source_metadata, target_metadata) = if app == ArrApp::Lidarr {
        (
            names_by_id(&get_list(http, app, source, "metadataprofile").await?),
            names_by_id(&get_list(http, app, target, "metadataprofile").await?),
        )
    } else {
        Default::default()
    };

    let url = format!("{}/{path}", api_base(app, target));
    let mut failures_in_a_row = 0;
    for item in missing {
        let title = item["title"].as_str().or_else(|| item["artistName"].as_str()).unwrap_or("?").to_string();
        let profile_name = |key: &str, names: &HashMap<i64, String>| item[key].as_i64().and_then(|id| names.get(&id)).cloned();

        let prepared = map_profile(
            target.quality_profile.as_deref(),
            profile_name("qualityProfileId", &source_profiles).as_ref(),
            &target_profiles,
        )
        .and_then(|profile| {
            let metadata = (app == ArrApp::Lidarr)
                .then(|| map_profile(None, profile_name("metadataProfileId", &source_metadata).as_ref(), &target_metadata))
                .transpose()?;
            Ok((profile, metadata))
        })
        .map(|(profile, metadata)| prepare_item(app, item, &root_folder, profile, metadata));

        let outcome = match prepared {
            Ok(body) => match http.post(&url).header("X-Api-Key", &target.api_key).json(&body).send().await {
                Ok(res) if res.status().is_success() => Ok(()),
                Ok(res) => {
                    let status = res.status();
                    Err(refusal_reason(status, &res.text().await.unwrap_or_default()))
                }
                Err(e) => Err(e.without_url().to_string()),
            },
            Err(e) => Err(e),
        };

        match outcome {
            Ok(()) => {
                result.added += 1;
                failures_in_a_row = 0;
            }
            Err(reason) => {
                warn!("{} replication: {} did not accept '{}': {}", app.label(), target.name, title, reason);
                result.failed += 1;
                failures_in_a_row += 1;
                result.error.get_or_insert_with(|| format!("'{title}': {reason}"));
                if failures_in_a_row >= MAX_CONSECUTIVE_FAILURES {
                    anyhow::bail!("stopped after {MAX_CONSECUTIVE_FAILURES} failures in a row; '{title}': {reason}");
                }
            }
        }
    }
    Ok(())
}
