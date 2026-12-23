//! The bell: what needs a person, what happened, and the actions that settle it. Also the settings
//! for watch folders. Messages can name hosts and paths, so reading them takes an operator.

use super::arr_callback_routes::{bad_request, ActionError};
use crate::auth::{AppState, RequireAdmin, RequireTorrentsWrite};
use crate::config::{ArrApp, IntakeConfig};
use crate::db::Notice;
use crate::dlclient::intake::{self, Catalog, LibraryItem, Pick};
use crate::dlclient::setup::ActionResult;
use crate::dlclient::{import_path, manual_import, Instance};
use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Serialize, ToSchema)]
pub struct NoticeView {
    #[serde(flatten)]
    pub notice: Notice,
    /// "Radarr 4K", when it's about one instance.
    pub instance: Option<String>,
    /// The instance's queue page, for problems that have to be settled there.
    pub link: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NoticeList {
    pub open: Vec<NoticeView>,
    pub history: Vec<Notice>,
    /// Problems nobody has looked at yet.
    pub unread: usize,
}

#[utoipa::path(
    get,
    path = "/api/notices",
    tag = "Notices",
    summary = "What needs attention, and what happened",
    description = "Unresolved problems first (they close themselves once fixed), then the last 100 finished ones and events.",
    responses((status = 200, body = NoticeList))
)]
pub async fn list(_auth: RequireTorrentsWrite, State(state): State<AppState>) -> Result<Json<NoticeList>, ActionError> {
    let config = state.config.get().await;
    let open = state.db.notices_open().map_err(|e| bad_request(e.to_string()))?;
    let history = state.db.notices_history(100).map_err(|e| bad_request(e.to_string()))?;
    let unread = open.iter().filter(|n| !n.read).count();
    let open = open
        .into_iter()
        .map(|n| {
            let inst = n.app.as_deref().and_then(ArrApp::from_key).map(|app| Instance { app, zone: n.zone_id.clone() });
            let link = inst.as_ref().filter(|_| matches!(n.kind.as_str(), "queue" | "quality") || (n.kind == "incomplete" && !n.key.ends_with(":plex"))).and_then(|i| {
                let node = config.arr_for_zone(i.app, i.zone.as_deref())?;
                Some(format!("{}/activity/queue", node.base_url.trim_end_matches('/')))
            });
            NoticeView { instance: inst.map(|i| i.label(&config)), link, notice: n }
        })
        .collect();
    Ok(Json(NoticeList { open, history, unread }))
}

#[utoipa::path(post, path = "/api/notices/read", tag = "Notices", summary = "Mark every notice as seen", responses((status = 200, body = ActionResult)))]
pub async fn mark_read(_auth: RequireTorrentsWrite, State(state): State<AppState>) -> Result<Json<ActionResult>, ActionError> {
    state.db.notices_mark_read().map_err(|e| bad_request(e.to_string()))?;
    Ok(done("Marked as seen"))
}

fn done(message: impl Into<String>) -> Json<ActionResult> {
    Json(ActionResult { success: true, message: message.into(), steps: vec![], warnings: vec![] })
}

fn outcome(state: &AppState, r: Result<String, String>) -> Json<ActionResult> {
    match r {
        Ok(msg) => done(msg),
        Err(why) => {
            let _ = state.db.log_event("dlclient", "warn", &why, None);
            Json(ActionResult { success: false, message: why, steps: vec![], warnings: vec![] })
        }
    }
}

fn find(state: &AppState, id: i64) -> Result<Notice, ActionError> {
    state.db.notice_get(id).map_err(|e| bad_request(e.to_string()))?.ok_or_else(|| bad_request("That notice is gone"))
}

#[utoipa::path(
    post,
    path = "/api/notices/{id}/dismiss",
    tag = "Notices",
    summary = "Dismiss a notice",
    description = "Nothing is deleted. A dismissed problem comes back only if it goes away and happens again. Dismissing a download nobody could match leaves its torrent alone and stops following it.",
    params(("id" = i64, Path, description = "Notice id")),
    responses((status = 200, body = ActionResult))
)]
pub async fn dismiss(_auth: RequireTorrentsWrite, State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<ActionResult>, ActionError> {
    let n = find(&state, id)?;
    if n.kind == "match" && n.status == "open" {
        if let Some(mut item) = n.target.as_deref().and_then(|h| state.db.dl_get(h).ok().flatten()).filter(|i| i.needs_match) {
            let was_held = item.status == "held";
            item.status = "removed".into();
            item.removed_at = Some(chrono::Utc::now());
            item.message = None;
            state.db.dl_save(&item).map_err(|e| bad_request(e.to_string()))?;
            // Its pipeline entry was only a placeholder.
            if let Ok(Some(g)) = state.db.find_arr_grab_by_hash_or_name(&item.hash, "") {
                let _ = state.db.delete_arr_grab(&g.id);
            }
            let what = if was_held { "it won't be downloaded" } else { "the torrent stays on its fetcher" };
            let _ = state.db.log_event("dlclient", "info", &format!("Stopped following '{}': {what}", item.name), None);
        }
    }
    state.db.notice_dismiss(id).map_err(|e| bad_request(e.to_string()))?;
    Ok(done("Dismissed"))
}

#[utoipa::path(
    post,
    path = "/api/notices/{id}/import",
    tag = "Notices",
    summary = "Try importing a stuck download again",
    params(("id" = i64, Path, description = "Notice id")),
    responses((status = 200, body = ActionResult))
)]
pub async fn retry_import(_auth: RequireAdmin, State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<ActionResult>, ActionError> {
    let n = find(&state, id)?;
    let hash = n.target.filter(|_| n.kind == "import").ok_or_else(|| bad_request("There's nothing to import for that notice"))?;
    let config = state.config.get().await;
    let r = manual_import(&config, &state.db, &hash).await;
    if let Ok(msg) = &r {
        let _ = state.db.log_event("dlclient", "info", msg, None);
    }
    Ok(outcome(&state, r))
}

#[utoipa::path(
    post,
    path = "/api/notices/{id}/match",
    tag = "Notices",
    summary = "Say which movie or episodes something is",
    description = "With `add`, the title is added to the library first, without searching for it. For a download, it joins that instance's queue as the picked item. For a file left in a queue folder, the Arr app imports it as the picked item. Files the Arr app objects to for other reasons are never forced in.",
    params(("id" = i64, Path, description = "Notice id")),
    request_body = Pick,
    responses((status = 200, body = ActionResult))
)]
pub async fn match_notice(_auth: RequireAdmin, State(state): State<AppState>, Path(id): Path<i64>, Json(pick): Json<Pick>) -> Result<Json<ActionResult>, ActionError> {
    let n = find(&state, id)?;
    let target = n.target.clone().ok_or_else(|| bad_request("That notice isn't about a download"))?;
    let config = state.config.get().await;
    let r = match n.kind.as_str() {
        "match" | "import" => {
            let r = intake::match_download(&config, &state.db, &target, &pick).await;
            if r.is_ok() {
                let _ = state.db.notices_sync(&n.key, &[]);
            }
            r
        }
        "file" => {
            // The path is as one instance sees it; another may see that folder elsewhere.
            if n.app.as_deref() != Some(pick.app.as_str()) || n.zone_id != pick.zone_id {
                return Err(bad_request("A file can only be imported by the instance whose folder it's in"));
            }
            match intake::picked(&config, &pick, &n.title).await {
                Ok((inst, m)) => {
                    let r = import_path(&config, &inst, &target, &m).await;
                    if let Ok(msg) = &r {
                        let _ = state.db.log_event("dlclient", "info", msg, None);
                    }
                    r
                }
                Err(e) => Err(e),
            }
        }
        _ => return Err(bad_request("That can't be matched from here")),
    };
    Ok(outcome(&state, r))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct LibraryQuery {
    /// `radarr` or `sonarr`.
    pub app: String,
    pub zone: Option<String>,
    #[serde(default)]
    pub q: String,
}

#[utoipa::path(
    get,
    path = "/api/dlclient/library",
    tag = "Download client",
    summary = "Search an Arr instance's library by title",
    params(LibraryQuery),
    responses((status = 200, body = Vec<LibraryItem>))
)]
pub async fn library(_auth: RequireAdmin, State(state): State<AppState>, Query(q): Query<LibraryQuery>) -> Result<Json<Vec<LibraryItem>>, ActionError> {
    let app = ArrApp::from_key(&q.app).ok_or_else(|| bad_request("Unknown app"))?;
    let config = state.config.get().await;
    let inst = Instance { app, zone: q.zone.filter(|z| !z.is_empty()) };
    intake::search_library(&config, &inst, &q.q).await.map(Json).map_err(bad_request)
}

#[utoipa::path(
    get,
    path = "/api/dlclient/catalog",
    tag = "Download client",
    summary = "Search for titles an Arr instance could add",
    description = "The Arr app's own search for new titles, without the ones already in its library, plus the quality profiles and root folders to add one with.",
    params(LibraryQuery),
    responses((status = 200, body = Catalog))
)]
pub async fn catalog(_auth: RequireAdmin, State(state): State<AppState>, Query(q): Query<LibraryQuery>) -> Result<Json<Catalog>, ActionError> {
    let app = ArrApp::from_key(&q.app).ok_or_else(|| bad_request("Unknown app"))?;
    let config = state.config.get().await;
    let inst = Instance { app, zone: q.zone.filter(|z| !z.is_empty()) };
    intake::search_catalog(&config, &inst, &q.q).await.map(Json).map_err(bad_request)
}

#[derive(Debug, Serialize, ToSchema)]
pub struct IntakeView {
    pub config: IntakeConfig,
    /// What's wrong with the folders now, if anything.
    pub problems: Vec<String>,
}

#[utoipa::path(get, path = "/api/dlclient/intake", tag = "Download client", summary = "Watch folder settings", responses((status = 200, body = IntakeView)))]
pub async fn get_intake(_auth: RequireAdmin, State(state): State<AppState>) -> Json<IntakeView> {
    let config = state.config.get().await.intake.clone();
    let problems = check(&config).await;
    Json(IntakeView { config, problems })
}

async fn check(c: &IntakeConfig) -> Vec<String> {
    let c = c.clone();
    tokio::task::spawn_blocking(move || intake::folder_problems(&c)).await.unwrap_or_default()
}

#[utoipa::path(
    put,
    path = "/api/dlclient/intake",
    tag = "Download client",
    summary = "Change the watch folder settings",
    description = "Folders that don't exist yet are made. `adopt_since` is set by Conduit.",
    request_body = IntakeConfig,
    responses((status = 200, body = IntakeView))
)]
pub async fn put_intake(_auth: RequireAdmin, State(state): State<AppState>, Json(mut new): Json<IntakeConfig>) -> Result<Json<IntakeView>, ActionError> {
    let config = state.config.get().await;
    new.root = new.root.trim().trim_end_matches('/').to_string();
    for f in &mut new.folders {
        f.path = f.path.trim().trim_matches('/').to_string();
        f.zone = f.zone.take().filter(|z| !z.is_empty());
        f.app = f.app.take().filter(|a| !a.is_empty());
    }
    intake::check_config(&new, &config).map_err(bad_request)?;
    // Only what's added from now on, not everything already on the fetchers.
    new.adopt_since = match (new.adopt, config.intake.adopt) {
        (true, true) => config.intake.adopt_since,
        (true, false) => chrono::Utc::now().timestamp(),
        _ => 0,
    };
    let saved = new.clone();
    state.config.modify(move |c| c.intake = new).await.map_err(|e| bad_request(e.to_string()))?;
    let problems = check(&saved).await;
    crate::dlclient::engine::wake();
    Ok(Json(IntakeView { config: saved, problems }))
}
