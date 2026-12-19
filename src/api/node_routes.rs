// src/api/node_routes.rs
use crate::auth::{RequireRead, RequireTorrentsWrite};
use crate::fetcher::{NodeStats, FetcherPool};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

#[utoipa::path(
    get,
    path = "/api/nodes",
    tag = "Nodes",
    summary = "List all fetcher nodes",
    description = "Returns the status, connection latency, and storage stats for all configured nodes.",
    responses(
        (status = 200, description = "List of node statuses", body = [NodeStats]),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn list_nodes(
    _auth: RequireRead,
    State(pool): State<Arc<FetcherPool>>,
) -> Json<Vec<NodeStats>> {
    let stats = pool.get_aggregate_stats();
    Json(stats.nodes)
}

#[utoipa::path(
    get,
    path = "/api/nodes/capabilities",
    tag = "Nodes",
    summary = "What each node's backend can do",
    description = "For every node, whether its daemon supports queue reordering, sequential download, re-announce, tracker replacement, blocklist update, path rename, port test and alternate speed limits. A client should hide or disable an action the node cannot perform; calling it anyway returns 501.",
    responses(
        (status = 200, description = "Capabilities keyed by node name", body = std::collections::HashMap<String, fetcher_core::NodeCapabilities>),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_node_capabilities(
    _auth: RequireRead,
    State(pool): State<Arc<FetcherPool>>,
) -> Json<HashMap<String, fetcher_core::NodeCapabilities>> {
    Json(pool.all_node_capabilities())
}

#[utoipa::path(
    get,
    path = "/api/nodes/{name}/session",
    tag = "Nodes",
    summary = "Get fetcher daemon session settings",
    description = "Queries the remote fetcher daemon (Transmission, qBittorrent, or Deluge RPC — not supported on Synapse) for session settings (speed limits, alt-speeds, peer limits, dirs).",
    params(
        ("name" = String, Path, description = "Configured node name (e.g. 'seedbox')")
    ),
    responses(
        (status = 200, description = "Daemon session settings dictionary"),
        (status = 404, description = "Node not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_node_session(
    _auth: crate::auth::RequireAdmin,
    State(pool): State<Arc<FetcherPool>>,
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let client = pool.get_client(&name)
        .ok_or_else(|| (StatusCode::NOT_FOUND, Json(json!({"error": "Node not found"}))))?;

    let session = client.get_session().await
        .map_err(|e| crate::api::op_error::op_failure(&e))?;

    Ok(Json(session))
}

#[utoipa::path(
    put,
    path = "/api/nodes/{name}/session",
    tag = "Nodes",
    summary = "Update fetcher daemon session settings",
    description = "Applies configuration changes directly to the remote fetcher daemon (Transmission, qBittorrent, Deluge or Synapse) via RPC. Only keys the daemon has are applied; Synapse also accepts `synapse-dht-read-only`, `synapse-zeroconf` and `synapse-announce-ip`.",
    params(
        ("name" = String, Path, description = "Configured node name")
    ),
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Session updated successfully"),
        (status = 404, description = "Node not found"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn update_node_session(
    _auth: crate::auth::RequireAdmin,
    State(pool): State<Arc<FetcherPool>>,
    Path(name): Path<String>,
    Json(settings): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let client = pool.get_client(&name)
        .ok_or_else(|| (StatusCode::NOT_FOUND, Json(json!({"error": "Node not found"}))))?;

    client.set_session(settings).await
        .map_err(|e| crate::api::op_error::op_failure(&e))?;

    Ok(Json(json!({"message": "Node session updated"})))
}

#[utoipa::path(
    post,
    path = "/api/nodes/{name}/test-port",
    tag = "Nodes",
    summary = "Test incoming peer port",
    description = "Instructs the fetcher daemon to test if its incoming peer listening port is open to the internet.",
    params(
        ("name" = String, Path, description = "Configured node name")
    ),
    responses(
        (status = 200, description = "Port test result"),
        (status = 404, description = "Node not found"),
        (status = 501, description = "This node's backend cannot test its port"),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn test_node_port(
    _auth: crate::auth::RequireTorrentsWrite,
    State(pool): State<Arc<FetcherPool>>,
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let client = pool.get_client(&name)
        .ok_or_else(|| (StatusCode::NOT_FOUND, Json(json!({"error": "Node not found"}))))?;

    let is_open = client.test_port().await.map_err(|e| crate::api::op_error::op_failure(&e))?;

    Ok(Json(json!({"port_is_open": is_open})))
}

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct TurtleModePayload {
    pub enabled: bool,
}

#[utoipa::path(
    post,
    path = "/api/nodes/{name}/turtle-mode",
    tag = "Nodes",
    summary = "Toggle Turtle Mode (Alternative Speed Limits) for a node",
    params(
        ("name" = String, Path, description = "Node name")
    ),
    request_body = TurtleModePayload,
    responses(
        (status = 200, description = "Turtle mode updated"),
        (status = 404, description = "Node not found"),
        (status = 501, description = "This node's backend has no alternate speed limits")
    )
)]
pub async fn set_turtle_mode(
    _auth: RequireTorrentsWrite,
    State(pool): State<Arc<FetcherPool>>,
    Path(name): Path<String>,
    Json(payload): Json<TurtleModePayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let client = pool.get_client(&name)
        .ok_or_else(|| (StatusCode::NOT_FOUND, Json(json!({"error": "Node not found"}))))?;

    client.set_turtle_mode(payload.enabled).await.map_err(|e| crate::api::op_error::op_failure(&e))?;

    Ok(Json(json!({
        "node": name,
        "alt_speed_enabled": payload.enabled,
        "message": format!("Turtle mode {}", if payload.enabled { "enabled" } else { "disabled" })
    })))
}

#[utoipa::path(
    post,
    path = "/api/nodes/turtle-mode",
    tag = "Nodes",
    summary = "Toggle Turtle Mode for all connected nodes",
    request_body = TurtleModePayload,
    responses(
        (status = 200, description = "Turtle mode applied to all nodes")
    )
)]
pub async fn set_turtle_mode_all(
    _auth: RequireTorrentsWrite,
    State(pool): State<Arc<FetcherPool>>,
    Json(payload): Json<TurtleModePayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let mut updated = Vec::new();
    let mut errors = Vec::new();
    for client in pool.get_all_clients() {
        match client.set_turtle_mode(payload.enabled).await {
            Ok(()) => updated.push(client.node_name().to_string()),
            Err(e) => errors.push(json!({
                "node": client.node_name(),
                "error": e.to_string(),
            })),
        }
    }

    Ok(Json(json!({
        "updated_nodes": updated,
        "errors": errors,
        "alt_speed_enabled": payload.enabled
    })))
}

#[utoipa::path(
    post,
    path = "/api/nodes/{name}/blocklist-update",
    tag = "Nodes",
    summary = "Trigger daemon-side blocklist update",
    params(
        ("name" = String, Path, description = "Node name")
    ),
    responses(
        (status = 200, description = "Blocklist updated with rule count"),
        (status = 404, description = "Node not found"),
        (status = 501, description = "This node's backend has no blocklist to update")
    )
)]
pub async fn update_node_blocklist(
    _auth: RequireTorrentsWrite,
    State(pool): State<Arc<FetcherPool>>,
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let client = pool.get_client(&name)
        .ok_or_else(|| (StatusCode::NOT_FOUND, Json(json!({"error": "Node not found"}))))?;

    let count = client.update_blocklist().await.map_err(|e| crate::api::op_error::op_failure(&e))?;

    Ok(Json(json!({
        "node": name,
        "blocklist_size": count,
        "message": format!("Blocklist updated ({} rules active)", count)
    })))
}
