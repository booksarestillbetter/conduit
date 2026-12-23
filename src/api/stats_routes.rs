// src/api/stats_routes.rs
use crate::auth::{AppState, RequireRead};
use crate::db::Database;
use crate::stats::{self, PeerClientSnapshot, StatsSnapshot, TopTorrentEntry, TopTorrentsPeriod, TopTorrentsSort};
use crate::auth::RequireAdmin;
use crate::engines::weekly_summary::{self, Summary};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
pub struct StatsHistoryQueryParams {
    /// How far back to look, in hours. Clamped to [1, 720] (30 days -- see
    /// `Database::insert_stats_snapshot`'s prune window). Defaults to 24.
    pub hours: Option<u32>,
}

#[utoipa::path(
    get,
    path = "/api/stats/current",
    tag = "Stats",
    summary = "Get live cluster stats totals & breakdowns",
    description = "Computes a fresh stats snapshot (totals, plus breakdowns by fetcher node, tracker, and media type) from whatever the poller already has cached -- no extra network calls. Distinct from the remote-peer-client breakdown, which is sampled periodically rather than computed live (see /api/stats/peer-clients/history).",
    responses(
        (status = 200, description = "Live stats snapshot", body = StatsSnapshot),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_current_stats(_auth: RequireRead, State(state): State<AppState>) -> Json<StatsSnapshot> {
    Json(stats::compute_stats_snapshot(&state.fetcher_pool, &state.db))
}

#[utoipa::path(
    get,
    path = "/api/stats/history",
    tag = "Stats",
    summary = "Get historical stats snapshots",
    description = "Returns periodic stats snapshots (one every ~5 minutes, see engines::stats_history) for up to the last 30 days, backing the Stats page's trend charts.",
    params(StatsHistoryQueryParams),
    responses(
        (status = 200, description = "Stats history, oldest first", body = [StatsSnapshot]),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_stats_history(
    _auth: RequireRead,
    State(db): State<Database>,
    Query(params): Query<StatsHistoryQueryParams>,
) -> Result<Json<Vec<StatsSnapshot>>, StatusCode> {
    let hours = params.hours.unwrap_or(24).clamp(1, 720) as i64;
    let since_ms = chrono::Utc::now().timestamp_millis() - hours * 3600 * 1000;
    let history = db.list_stats_history_async(since_ms).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(history))
}

#[utoipa::path(
    get,
    path = "/api/stats/peer-clients/history",
    tag = "Stats",
    summary = "Get historical remote peer-client breakdown samples",
    description = "Returns periodic peer-client-name breakdown samples (one every ~15 minutes, see engines::stats_history and stats::sample_peer_clients). There's no live/on-demand variant of this endpoint -- computing it fresh means fetching full peer lists per torrent, which is deliberately rate-limited to this background sampler. The frontend treats the last element as \"current\".",
    params(StatsHistoryQueryParams),
    responses(
        (status = 200, description = "Peer-client history, oldest first", body = [PeerClientSnapshot]),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_peer_client_history(
    _auth: RequireRead,
    State(db): State<Database>,
    Query(params): Query<StatsHistoryQueryParams>,
) -> Result<Json<Vec<PeerClientSnapshot>>, StatusCode> {
    let hours = params.hours.unwrap_or(24).clamp(1, 720) as i64;
    let since_ms = chrono::Utc::now().timestamp_millis() - hours * 3600 * 1000;
    let history = db.list_peer_client_history_async(since_ms).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(history))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct TopTorrentsQueryParams {
    /// Timeframe window: `"day"` (24h), `"week"` (7d), `"month"` (30d), or `"all"` (all time).
    pub period: Option<String>,
    /// Sort metric: `"uploaded"`, `"downloaded"`, or `"ratio"`.
    pub sort: Option<String>,
    /// Maximum number of entries to return, clamped to [1, 100]. Defaults to 15.
    pub limit: Option<usize>,
}

#[utoipa::path(
    get,
    path = "/api/stats/top-torrents",
    tag = "Stats",
    summary = "Get top torrents by transfer volume or ratio",
    description = "Returns the top torrents over the last 24h (day), 7d (week), 30d (month), or all time, ranked by uploaded bytes, downloaded bytes, or share ratio.",
    params(TopTorrentsQueryParams),
    responses(
        (status = 200, description = "Top torrents list", body = [TopTorrentEntry]),
        (status = 401, description = "Unauthorized")
    )
)]
pub async fn get_top_torrents(
    _auth: RequireRead,
    State(state): State<AppState>,
    Query(params): Query<TopTorrentsQueryParams>,
) -> Result<Json<Vec<TopTorrentEntry>>, StatusCode> {
    let period = TopTorrentsPeriod::from_str_opt(params.period.as_deref());
    let sort = TopTorrentsSort::from_str_opt(params.sort.as_deref());
    let limit = params.limit.unwrap_or(15).clamp(1, 100);
    let entries = stats::compute_top_torrents(&state.fetcher_pool, &state.db, period, sort, limit)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(entries))
}

#[utoipa::path(
    get,
    path = "/api/stats/summary",
    tag = "Stats",
    summary = "How the last seven days went",
    description = "What each Arr app added, what failed, which indexers gave trouble, how much was transferred, and how full the fetchers' disks are, over the last seven days. At most ten minutes old.",
    responses((status = 200, body = Summary), (status = 401, description = "Unauthorized"))
)]
pub async fn get_summary(_auth: RequireRead, State(state): State<AppState>) -> Json<Summary> {
    let config = state.config.get().await;
    Json(weekly_summary::recent(&config, &state.fetcher_pool, &state.db).await)
}

#[utoipa::path(
    post,
    path = "/api/stats/summary/send",
    tag = "Stats",
    summary = "Send the weekly summary now",
    description = "Sends it to every notification target that gets summaries, and adds it to the bell's history.",
    responses((status = 200, body = Summary), (status = 403, description = "Admins only"))
)]
pub async fn send_summary(_admin: RequireAdmin, State(state): State<AppState>) -> Json<Summary> {
    let config = state.config.get().await;
    Json(weekly_summary::send(&config, &state.fetcher_pool, &state.db).await)
}
