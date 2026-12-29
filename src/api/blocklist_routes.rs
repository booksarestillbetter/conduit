// src/api/blocklist_routes.rs
use crate::api::op_error::{status_only, ApiError};
use crate::auth::RequireAdmin;
use crate::blocklists::{self, NodeState, SearchResult, SourceState};
use crate::config::ConfigManager;
use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::Response,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct BlocklistsStatus {
    /// Something is being downloaded, merged or handed out right now.
    pub busy: bool,
    /// The combined list's address, once Conduit's own address is filled in.
    pub url: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
    /// Ranges in the combined list, and how much of the public IPv4 internet they cover.
    pub ranges: usize,
    pub v4_percent: f64,
    /// By list id; `own` is your own entries.
    pub sources: BTreeMap<String, SourceState>,
    /// By fetcher name.
    pub nodes: BTreeMap<String, NodeState>,
}

#[utoipa::path(
    get,
    path = "/api/blocklists",
    tag = "Blocklists",
    summary = "How the blocklists are doing",
    description = "When each list was last downloaded, what's in it, the combined list, and which fetchers use it. The lists themselves are part of the settings (`blocklists`).",
    responses((status = 200, description = "Status", body = BlocklistsStatus))
)]
pub async fn get_blocklists(_admin: RequireAdmin, State(config): State<ConfigManager>) -> Json<BlocklistsStatus> {
    let config = config.get().await;
    let state = blocklists::load_state(&blocklists::dir(&config.system.data_dir));
    Json(BlocklistsStatus {
        busy: blocklists::busy(),
        url: blocklists::list_url(&config.blocklists, &blocklists::key(&config.system.jwt_secret), false),
        updated_at: state.updated_at,
        ranges: state.ranges,
        v4_percent: state.v4_percent,
        sources: state.sources,
        nodes: state.nodes,
    })
}

#[utoipa::path(
    post,
    path = "/api/blocklists/refresh",
    tag = "Blocklists",
    summary = "Update the blocklists now",
    description = "Downloads every list again, merges them and hands the result to the fetchers. It runs in the background; `busy` in the status says when it's done.",
    responses((status = 202, description = "Started"), (status = 409, description = "Blocklists are off"))
)]
pub async fn refresh_blocklists(_admin: RequireAdmin, State(config): State<ConfigManager>) -> Result<(StatusCode, Json<Value>), ApiError> {
    if !config.get().await.blocklists.enabled {
        return Err((StatusCode::CONFLICT, Json(json!({ "error": "Turn blocklists on and save first" }))));
    }
    blocklists::wake(true);
    Ok((StatusCode::ACCEPTED, Json(json!({ "message": "Updating the blocklists" }))))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct SearchQuery {
    /// An address, a range (`1.2.3.0/24`), a host name, or a word from an entry's name.
    pub q: String,
}

#[utoipa::path(
    get,
    path = "/api/blocklists/search",
    tag = "Blocklists",
    summary = "Search the blocklists",
    description = "Which lists have an address, range or host name, and whether it's blocked once your allowed entries are taken out.",
    params(SearchQuery),
    responses((status = 200, description = "Matches", body = SearchResult), (status = 400, description = "Too short"))
)]
pub async fn search_blocklists(_admin: RequireAdmin, State(config): State<ConfigManager>, Query(q): Query<SearchQuery>) -> Result<Json<SearchResult>, ApiError> {
    if q.q.trim().chars().count() < 2 {
        return Err((StatusCode::BAD_REQUEST, Json(json!({ "error": "Type at least two characters" }))));
    }
    let config = config.get().await;
    let dir = blocklists::dir(&config.system.data_dir);
    blocklists::search(config.blocklists.clone(), dir, &q.q)
        .await
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))
}

#[utoipa::path(
    get,
    path = "/api/blocklist/{key}/{file}",
    tag = "Blocklists",
    summary = "The combined blocklist",
    description = "For fetchers, which can't sign in to download it: the key in the address stands in for that. PeerGuardian text format.",
    params(
        ("key" = String, Path, description = "From the `url` in the status"),
        ("file" = String, Path, description = "`all.p2p`, or `ipv4.p2p` without IPv6")
    ),
    responses((status = 200, description = "The list", content_type = "text/plain"), (status = 404, description = "Wrong key, or no list"))
)]
pub async fn hosted_blocklist(State(config): State<ConfigManager>, Path((key, file)): Path<(String, String)>) -> Result<Response, ApiError> {
    let config = config.get().await;
    let v4_only = match file.as_str() {
        "all.p2p" => false,
        "ipv4.p2p" => true,
        _ => return Err(status_only(StatusCode::NOT_FOUND)),
    };
    let expected = blocklists::key(&config.system.jwt_secret);
    let key_ok: bool = subtle::ConstantTimeEq::ct_eq(key.as_bytes(), expected.as_bytes()).into();
    if !config.blocklists.enabled || !key_ok {
        return Err(status_only(StatusCode::NOT_FOUND));
    }
    let path = blocklists::combined(&blocklists::dir(&config.system.data_dir), v4_only);
    let file = tokio::fs::File::open(path).await.map_err(|_| status_only(StatusCode::NOT_FOUND))?;
    let content_length = file.metadata().await.ok().map(|m| m.len());
    let stream = futures_util::stream::try_unfold(file, |mut f| async move {
        use tokio::io::AsyncReadExt;
        let mut buf = vec![0u8; 64 * 1024];
        match f.read(&mut buf).await {
            Ok(0) => Ok(None),
            Ok(n) => {
                buf.truncate(n);
                Ok(Some((bytes::Bytes::from(buf), f)))
            }
            Err(e) => Err(e),
        }
    });
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8");
    if let Some(len) = content_length {
        builder = builder.header(header::CONTENT_LENGTH, len);
    }
    builder
        .body(axum::body::Body::from_stream(stream))
        .map_err(|_| status_only(StatusCode::INTERNAL_SERVER_ERROR))
}
