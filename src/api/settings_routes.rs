// src/api/settings_routes.rs
use crate::auth::{AppState, RequireAdmin};
use crate::config::{
    create_backup_bundle, restore_backup_bundle, AppConfig, BackupBundle, BackupExportRequest,
    BackupRestoreRequest, ConfigManager,
};
use crate::db::{Database, RekeyDbRequest};
use axum::{extract::State, http::StatusCode, Json};
use serde_json::json;

#[utoipa::path(
    get,
    path = "/api/settings",
    tag = "Settings",
    summary = "Get Conduit application settings",
    description = "Retrieves full application configuration (nodes, sync paths, Arr sync, Plex/Trakt, notifications, pipeline rules).",
    responses(
        (status = 200, description = "Current Conduit configuration", body = AppConfig),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_settings(
    _admin: RequireAdmin,
    State(config_mgr): State<ConfigManager>,
) -> Json<AppConfig> {
    Json(config_mgr.get().await.redacted())
}

#[utoipa::path(
    put,
    path = "/api/settings",
    tag = "Settings",
    summary = "Update Conduit application settings",
    description = "Saves and persists modified application configuration.",
    request_body = AppConfig,
    responses(
        (status = 200, description = "Settings updated successfully"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn update_settings(
    _admin: RequireAdmin,
    State(config_mgr): State<ConfigManager>,
    Json(mut new_config): Json<AppConfig>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let prev = config_mgr.get().await;
    new_config.restore_redacted_secrets(&prev);
    // Download-client routing has its own endpoints; a settings page opened earlier must not undo them.
    new_config.download_clients = prev.download_clients.clone();
    new_config.intake = prev.intake.clone();
    if let Err(problems) = new_config.validate() {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": problems.join(" "), "problems": problems}))));
    }
    // A settings page opened before a Trakt token refresh must not put the old tokens back.
    crate::trakt_client::keep_newer_tokens(&prev.trakt, &mut new_config.trakt);
    config_mgr.update(new_config).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    crate::blocklists::wake(false);
    Ok(Json(json!({"message": "Settings updated successfully"})))
}

#[utoipa::path(
    post,
    path = "/api/settings/backup",
    tag = "Settings",
    summary = "Export configuration backup bundle",
    description = "Creates an encrypted (AES-256-GCM, Argon2id) backup bundle of the application configuration. A passphrase of at least 8 characters is required.",
    request_body = BackupExportRequest,
    responses(
        (status = 200, description = "Backup bundle created", body = BackupBundle),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn export_backup(
    _admin: RequireAdmin,
    State(config_mgr): State<ConfigManager>,
    Json(req): Json<BackupExportRequest>,
) -> Result<Json<BackupBundle>, (StatusCode, Json<serde_json::Value>)> {
    let passphrase = req.passphrase.as_deref().unwrap_or("").trim();
    if passphrase.len() < 8 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "A passphrase of at least 8 characters is required to export a backup — it contains every configured API key, credential, and secret in plaintext once decrypted."})),
        ));
    }

    let cfg = config_mgr.get().await;
    // Argon2 key derivation is slow on purpose: run it on a blocking thread.
    let pass = passphrase.to_string();
    let bundle = tokio::task::spawn_blocking(move || create_backup_bundle(&cfg, Some(&pass)))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    Ok(Json(bundle))
}

#[utoipa::path(
    post,
    path = "/api/settings/restore",
    tag = "Settings",
    summary = "Restore configuration from backup bundle",
    description = "Restores and decrypts an application configuration backup bundle.",
    request_body = BackupRestoreRequest,
    responses(
        (status = 200, description = "Configuration restored successfully"),
        (status = 400, description = "Invalid backup or incorrect passphrase"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn restore_backup(
    _admin: RequireAdmin,
    State(config_mgr): State<ConfigManager>,
    Json(req): Json<BackupRestoreRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    // Trimmed the same way as on export, so a pasted passphrase with a stray space still works.
    let restored_config = tokio::task::spawn_blocking(move || restore_backup_bundle(&req.bundle, req.passphrase.as_deref().map(str::trim)))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({"error": e.to_string()}))))?;
    if let Err(problems) = restored_config.validate() {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": format!("This backup can't be restored: {}", problems.join(" ")), "problems": problems}))));
    }

    config_mgr.update(restored_config).await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?;

    Ok(Json(json!({"message": "Settings restored successfully"})))
}

#[utoipa::path(
    post,
    path = "/api/settings/rekey-db",
    tag = "Settings",
    summary = "Rotate database encryption key",
    description = "Rotates the live SQLite database encryption key using SQLCipher PRAGMA rekey.",
    request_body = RekeyDbRequest,
    responses(
        (status = 200, description = "Database rekeyed successfully"),
        (status = 400, description = "Invalid key"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn rekey_database(
    _admin: RequireAdmin,
    State(db): State<Database>,
    Json(req): Json<RekeyDbRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    if req.new_key.trim().len() < 16 {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": "The new key must be at least 16 characters"}))));
    }

    let key = req.new_key.clone();
    let db2 = db.clone();
    tokio::task::spawn_blocking(move || db2.rekey(&key))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))))?
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({"error": format!("Key not changed: {}", e)}))))?;

    Ok(Json(json!({"message": "Database rekeyed successfully with new encryption key"})))
}

#[utoipa::path(
    post,
    path = "/api/settings/purge-history",
    tag = "Settings",
    summary = "Purge historical data older than the configured retention",
    description = "Runs the data-retention purge immediately using `system.history_retention_days`, instead of waiting for the hourly engine cycle. Deletes from event logs, Plex watch history, Ombi requests and grab lineage history — never from the Ghost Archive (`arr_grabs`) itself, since that table holds current state, not pure history. Requires `history_retention_days` to be set to a positive number of days.",
    responses(
        (status = 200, description = "Rows purged, by table", body = crate::db::RetentionPurgeSummary),
        (status = 400, description = "No retention period is configured"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn purge_history_now(
    _admin: RequireAdmin,
    State(config_mgr): State<ConfigManager>,
    State(db): State<Database>,
) -> Result<Json<crate::db::RetentionPurgeSummary>, (StatusCode, Json<serde_json::Value>)> {
    let config = config_mgr.get().await;
    let days = config.system.history_retention_days.filter(|d| *d > 0).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "Set \"Keep history for\" under Settings \u{2192} System before purging."})),
        )
    })?;

    Ok(Json(crate::engines::retention::run_purge(&db, days)))
}

pub async fn run_offsite_backup_now(
    _admin: RequireAdmin,
    State(state): State<AppState>,
) -> Result<Json<crate::engines::backup::OffsiteBackupResult>, (StatusCode, Json<serde_json::Value>)> {
    let cfg = state.config.get().await;
    crate::engines::backup::run_offsite_backup_once(&cfg)
        .await
        .map(Json)
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({"error": e.to_string()}))))
}

/// Keeps only `keys` of a JSON object (missing keys are left out).
fn pick(v: &serde_json::Value, keys: &[&str]) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    if let Some(obj) = v.as_object() {
        for k in keys {
            if let Some(x) = obj.get(*k) {
                out.insert((*k).to_string(), x.clone());
            }
        }
    }
    serde_json::Value::Object(out)
}

/// The Arr instance fields the dashboard and sidebar show: name, link and on/off. No keys.
fn arr_summary(v: &serde_json::Value) -> serde_json::Value {
    let node = |n: &serde_json::Value| if n.is_null() { n.clone() } else { pick(n, &["name", "base_url"]) };
    let list = |l: &serde_json::Value| {
        serde_json::Value::Array(l.as_array().map(|a| a.iter().map(node).collect()).unwrap_or_default())
    };
    json!({
        "enabled": v.get("enabled").cloned().unwrap_or(json!(false)),
        "master": node(v.get("master").unwrap_or(&serde_json::Value::Null)),
        "primary": node(v.get("primary").unwrap_or(&serde_json::Value::Null)),
        "replicas": list(v.get("replicas").unwrap_or(&serde_json::Value::Null)),
    })
}

#[utoipa::path(
    get,
    path = "/api/ui/bootstrap",
    tag = "Settings",
    summary = "Settings the web UI needs for any signed-in user",
    description = "Zones, Arr instance names and links, portal links and the file-sync summary. Unlike /api/settings this works for every role and holds no keys or tokens.",
    responses(
        (status = 200, description = "UI settings subset"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn ui_bootstrap(
    _auth: crate::auth::RequireAuth,
    State(config_mgr): State<ConfigManager>,
) -> Json<serde_json::Value> {
    let cfg = serde_json::to_value(config_mgr.get().await.redacted()).unwrap_or_default();
    let null = serde_json::Value::Null;
    let zones: Vec<serde_json::Value> = cfg
        .get("zones")
        .and_then(|z| z.as_array())
        .map(|zs| {
            zs.iter()
                .map(|z| {
                    let inst = |k: &str| match z.get(k) {
                        Some(n) if !n.is_null() => pick(n, &["name", "base_url"]),
                        _ => serde_json::Value::Null,
                    };
                    let mut out = pick(z, &["id", "name", "fetcher_node_names", "plex_node_names"]);
                    out["sonarr"] = inst("sonarr");
                    out["radarr"] = inst("radarr");
                    out["lidarr"] = inst("lidarr");
                    out
                })
                .collect()
        })
        .unwrap_or_default();
    Json(json!({
        "zones": zones,
        "sonarr": arr_summary(cfg.get("sonarr").unwrap_or(&null)),
        "radarr": arr_summary(cfg.get("radarr").unwrap_or(&null)),
        "lidarr": arr_summary(cfg.get("lidarr").unwrap_or(&null)),
        "system": pick(cfg.get("system").unwrap_or(&null), &[
            "request_portal_url", "request_portal_label", "media_portal_url", "media_portal_label", "dashboard_title",
        ]),
        "file_sync": pick(cfg.get("file_sync").unwrap_or(&null), &[
            "enabled", "interval_secs", "tv_post", "movie_post", "clean_queue_days",
        ]),
    }))
}

#[cfg(test)]
mod bootstrap_tests {
    use super::*;

    #[test]
    fn arr_summary_keeps_names_and_links_only() {
        let v = json!({
            "enabled": true,
            "master": {"name": "Sonarr", "base_url": "http://sonarr:8989", "api_key": "k1"},
            "primary": null,
            "replicas": [{"name": "Copy", "base_url": "http://copy:8989", "api_key": "k2"}],
        });
        let out = arr_summary(&v);
        assert_eq!(out["master"], json!({"name": "Sonarr", "base_url": "http://sonarr:8989"}));
        assert_eq!(out["replicas"][0], json!({"name": "Copy", "base_url": "http://copy:8989"}));
        assert!(out["primary"].is_null());
        assert!(!out.to_string().contains("api_key"));
    }
}
