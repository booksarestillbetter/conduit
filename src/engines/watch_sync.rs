// src/engines/watch_sync.rs
use crate::config::{AppConfig, ConfigManager, PlexNodeConfig};
use crate::db::Database;
use crate::engines::registry::{heartbeat_sleep, TaskHandle};
use crate::plex_client;
use crate::trakt_client;
use chrono::{DateTime, Utc};
use std::collections::{BTreeSet, HashMap};
use std::time::Duration;
use tracing::{debug, info, warn};

/// `sync_state` key for the watermark gating Trakt -> Plex push-back — see
/// `pull_watched_back_to_plex`. Deliberately advanced to the newest `last_watched_at` actually
/// seen in a cycle, not wall-clock "now": Trakt can expose a watch event slightly after it
/// actually happened, and using "now" as the watermark would permanently skip anything that
/// lagged behind a poll cycle.
const WATERMARK_KEY: &str = "trakt_watch_sync:last_checked";

/// How often to look for plays still waiting to go to Trakt. Normally there are none, because
/// `request_sync` sends each one at once; this retries after Trakt or Plex was unreachable.
const RETRY_INTERVAL: Duration = Duration::from_secs(15 * 60);

static SYNC_REQUESTED: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Runs a sync now instead of at the next interval: something was just watched, or Trakt was
/// just connected.
pub fn request_sync() {
    SYNC_REQUESTED.notify_one();
}

pub async fn run_watch_sync_loop(config_mgr: ConfigManager, db: Database, handle: TaskHandle) {
    info!("Starting Plex & Trakt Watch History Sync Engine");
    let mut last_pull: Option<tokio::time::Instant> = None;

    loop {
        let config = config_mgr.get().await;
        if config.trakt.enabled && !config.trakt.client_id.is_empty() {
            // Renews the token first when it is about to expire (and saves the new pair), then
            // syncs with whichever token is current.
            let access = trakt_client::current_access_token(&config_mgr, trakt_client::API_BASE, Utc::now().timestamp()).await;
            if let Some(access_token) = access {
                // Re-read: a refresh above rewrote the token fields, and the steps below save
                // a copy of the config, which must not carry the old tokens back.
                let config = config_mgr.get().await;
                ensure_server_uuids(&config_mgr, &config).await;
                push_scrobbles_to_trakt(&config, &db, trakt_client::API_BASE, &access_token).await;

                let interval = Duration::from_secs(config.trakt.sync_interval_mins.max(15) * 60);
                if config.trakt.sync_watched_back_to_plex && last_pull.is_none_or(|t| t.elapsed() >= interval) {
                    pull_watched_back_to_plex(&config, &db, trakt_client::API_BASE, &access_token).await;
                    last_pull = Some(tokio::time::Instant::now());
                }
            }
        }

        tokio::select! {
            _ = heartbeat_sleep(&handle, RETRY_INTERVAL) => {}
            _ = SYNC_REQUESTED.notified() => {}
        }
    }
}

fn node_token<'a>(node: &'a PlexNodeConfig, shared_token: &'a str) -> &'a str {
    node.token_override.as_deref().filter(|t| !t.is_empty()).unwrap_or(shared_token)
}

/// Lazily detects and persists `server_uuid` for any node that opted into the sync but doesn't
/// have one yet — same one-time-detect-and-persist shape as `plex.client_identifier` in
/// `config/mod.rs::load_or_init`. Self-heals within one cycle of enabling `sync_watch_status`;
/// no manual "detect" step needed in Settings.
async fn ensure_server_uuids(config_mgr: &ConfigManager, config: &AppConfig) {
    let needs_detection = config.plex.nodes.iter().any(|n| n.sync_watch_status && n.server_uuid.is_none());
    if !needs_detection {
        return;
    }

    let mut updated = config.clone();
    let mut changed = false;
    for node in updated.plex.nodes.iter_mut() {
        if !node.sync_watch_status || node.server_uuid.is_some() {
            continue;
        }
        let token = node_token(node, &config.plex.token).to_string();
        if token.is_empty() {
            continue;
        }
        match plex_client::fetch_server_identity(&node.url, &token, &config.plex.client_identifier).await {
            Ok(uuid) => {
                info!("Detected Plex server identity for node '{}'", node.name);
                node.server_uuid = Some(uuid);
                changed = true;
            }
            Err(e) => {
                warn!("Failed to detect Plex server identity for node '{}' (will retry next cycle): {}", node.name, e);
            }
        }
    }

    if changed {
        // Only the detected IDs are written, onto the current config.
        let found: Vec<(String, String)> = updated
            .plex
            .nodes
            .iter()
            .filter_map(|n| n.server_uuid.clone().map(|u| (n.name.clone(), u)))
            .collect();
        let res = config_mgr
            .modify(|cfg| {
                for node in cfg.plex.nodes.iter_mut().filter(|n| n.server_uuid.is_none()) {
                    if let Some((_, uuid)) = found.iter().find(|(name, _)| *name == node.name) {
                        node.server_uuid = Some(uuid.clone());
                    }
                }
            })
            .await;
        if let Err(e) = res {
            warn!("Failed to persist detected Plex server UUID(s): {}", e);
        }
    }
}

/// Plays per request to Trakt.
const PUSH_BATCH: usize = 50;

/// Push direction: what the owner finished on a participating Plex server -> Trakt history. See
/// `Database::list_unsynced_scrobbles_from_nodes` for exactly which plays qualify.
async fn push_scrobbles_to_trakt(config: &AppConfig, db: &Database, trakt_base: &str, access_token: &str) {
    let participating: Vec<String> = config.plex.nodes.iter().filter(|n| n.sync_watch_status).map(|n| n.name.clone()).collect();
    let owners = crate::plex_client::owner_account_ids(&config.plex).await;
    // Rows from before only the owner's plays were stored: once the owner's plex.tv id is known,
    // nobody else's are kept.
    if owners.len() > 1 {
        if let Err(e) = db.delete_plex_scrobbles_not_from(&owners) {
            warn!("Failed to drop other accounts' Plex plays: {}", e);
        }
    }

    loop {
        let unsynced = match db.list_unsynced_scrobbles_from_nodes(&participating, &owners, PUSH_BATCH) {
            Ok(list) => list,
            Err(e) => {
                warn!("Failed to query unsynced Plex scrobbles: {}", e);
                return;
            }
        };
        if unsynced.is_empty() {
            return;
        }

        let mut movies = Vec::new();
        let mut episodes = Vec::new();
        for play in &unsynced {
            let ids = trakt_client::TraktIds { imdb: play.imdb_id.clone(), tmdb: play.tmdb_id, tvdb: play.tvdb_id };
            let mut id_map = serde_json::Map::new();
            if let Some(imdb) = ids.imdb {
                id_map.insert("imdb".into(), imdb.into());
            }
            if let Some(tmdb) = ids.tmdb {
                id_map.insert("tmdb".into(), tmdb.into());
            }
            let watched_at = play.created_at.to_rfc3339();
            if play.media_type == "movie" {
                movies.push(serde_json::json!({ "title": play.title, "year": play.year, "ids": id_map, "watched_at": watched_at }));
            } else {
                if let Some(tvdb) = ids.tvdb {
                    id_map.insert("tvdb".into(), tvdb.into());
                }
                episodes.push(serde_json::json!({ "ids": id_map, "watched_at": watched_at }));
            }
        }

        let body = serde_json::json!({ "movies": movies, "episodes": episodes });
        match trakt_client::add_to_history(trakt_base, &config.trakt.client_id, access_token, &body).await {
            Ok(added) => {
                let msg = format!("Sent {} finished Plex play(s) to Trakt; {} recorded", unsynced.len(), added);
                info!("{}", msg);
                let _ = db.log_event("watch_sync", "info", &msg, None);
            }
            Err(e) => {
                warn!("Failed to send watch history to Trakt, will retry: {}", e);
                return;
            }
        }
        for play in &unsynced {
            if let Err(e) = db.delete_plex_scrobble(&play.id) {
                // Carrying on would send the same plays again, forever.
                warn!("Failed to record that a play was sent to Trakt: {}", e);
                return;
            }
        }
        if unsynced.len() < PUSH_BATCH {
            return;
        }
    }
}

fn advance_watermark(current_max: &mut Option<DateTime<Utc>>, candidate: Option<DateTime<Utc>>) {
    if let Some(c) = candidate {
        if current_max.is_none_or(|m| c > m) {
            *current_max = Some(c);
        }
    }
}

/// Pull direction: Trakt's history -> every participating Plex server, marking watched what that
/// server has but doesn't show as watched yet. Only runs when `trakt.sync_watched_back_to_plex`
/// is explicitly enabled (off by default, unlike the push direction above): this is Conduit
/// writing to a live Plex server, based on an imdb/tmdb/tvdb id match.
async fn pull_watched_back_to_plex(config: &AppConfig, db: &Database, trakt_base: &str, access_token: &str) {
    let participating: Vec<&PlexNodeConfig> = config.plex.nodes.iter()
        .filter(|n| n.sync_watch_status && !node_token(n, &config.plex.token).is_empty())
        .collect();
    if participating.is_empty() {
        return;
    }

    let watermark: Option<DateTime<Utc>> = db.get_sync_state(WATERMARK_KEY).ok().flatten()
        .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
        .map(|dt| dt.with_timezone(&Utc));
    let mut history = match trakt_client::fetch_history(trakt_base, &config.trakt.client_id, access_token, watermark).await {
        Ok(h) => h,
        Err(e) => {
            warn!("Failed to fetch Trakt watch history: {}", e);
            return;
        }
    };

    let mut new_watermark = watermark;
    history.retain(|entry| {
        let watched_at = DateTime::parse_from_rfc3339(&entry.watched_at).ok().map(|dt| dt.with_timezone(&Utc));
        if let (Some(wm), Some(wa)) = (watermark, watched_at) {
            if wa <= wm {
                return false;
            }
        }
        advance_watermark(&mut new_watermark, watched_at);
        true
    });
    if history.is_empty() {
        return;
    }

    let mut complete = true;
    for node in participating {
        match mark_history_watched(config, node, &history).await {
            Ok(0) => debug!("Plex '{}' already shows everything new on Trakt as watched", node.name),
            Ok(marked) => {
                let msg = format!("Marked {} item(s) watched on '{}' from Trakt", marked, node.name);
                info!("{}", msg);
                let _ = db.log_event("watch_sync", "info", &msg, None);
            }
            Err(e) => {
                warn!("Failed to bring Trakt history to Plex '{}', will retry: {}", node.name, e);
                complete = false;
            }
        }
    }

    // Only move on once every server has this history; a repeat skips what is already watched.
    if let (true, Some(wm)) = (complete, new_watermark) {
        let _ = db.set_sync_state(WATERMARK_KEY, &wm.to_rfc3339());
    }
}

/// Marks everything in `history` that `node` has and doesn't show as watched. Returns how many.
async fn mark_history_watched(config: &AppConfig, node: &PlexNodeConfig, history: &[trakt_client::HistoryEntry]) -> anyhow::Result<usize> {
    let token = node_token(node, &config.plex.token);
    let client_id = &config.plex.client_identifier;
    let mut to_mark = BTreeSet::new();

    if history.iter().any(|h| h.movie.is_some()) {
        let movies = plex_client::index_library(&node.url, token, client_id, "movie").await?;
        for movie in history.iter().filter_map(|h| h.movie.as_ref()) {
            to_mark.extend(movies.find(&movie.ids.plex_guids()).into_iter().filter(|i| !i.watched).map(|i| i.rating_key));
        }
    }
    if history.iter().any(|h| h.episode.is_some()) {
        let shows = plex_client::index_library(&node.url, token, client_id, "show").await?;
        let mut episodes_of = HashMap::new();
        for entry in history {
            let (Some(show), Some(ep)) = (&entry.show, &entry.episode) else {
                continue;
            };
            for copy in shows.find(&show.ids.plex_guids()) {
                if !episodes_of.contains_key(&copy.rating_key) {
                    let eps = plex_client::fetch_episodes(&node.url, token, client_id, &copy.rating_key).await?;
                    episodes_of.insert(copy.rating_key.clone(), eps);
                }
                let found = episodes_of[&copy.rating_key].get(&(ep.season, ep.number));
                to_mark.extend(found.filter(|i| !i.watched).map(|i| i.rating_key.clone()));
            }
        }
    }

    for rating_key in &to_mark {
        plex_client::mark_watched(&node.url, token, client_id, rating_key).await?;
    }
    Ok(to_mark.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn dt(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).unwrap()
    }

    #[test]
    fn advances_to_the_latest_candidate() {
        let mut current = None;
        advance_watermark(&mut current, Some(dt(100)));
        assert_eq!(current, Some(dt(100)));
        advance_watermark(&mut current, Some(dt(200)));
        assert_eq!(current, Some(dt(200)));
    }

    #[test]
    fn never_moves_backward() {
        // A later-processed entry with an earlier watched_at (e.g. Trakt returning results
        // out of order) must not regress the watermark past what's already been seen.
        let mut current = Some(dt(200));
        advance_watermark(&mut current, Some(dt(50)));
        assert_eq!(current, Some(dt(200)));
    }

    #[test]
    fn none_candidate_is_a_no_op() {
        let mut current = Some(dt(100));
        advance_watermark(&mut current, None);
        assert_eq!(current, Some(dt(100)));
    }

    type Calls = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

    /// Serves `routes` (path -> body) and records every request, with its query or body.
    async fn serve(routes: Vec<(&'static str, serde_json::Value)>) -> (String, Calls) {
        let calls = Calls::default();
        let seen = calls.clone();
        let app = axum::Router::new().fallback(move |req: axum::extract::Request| {
            let (routes, seen) = (routes.clone(), seen.clone());
            async move {
                let (parts, body) = req.into_parts();
                let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
                seen.lock().unwrap().push(format!("{} {} {}", parts.method, parts.uri, String::from_utf8_lossy(&body)));
                match routes.iter().find(|(p, _)| *p == parts.uri.path()) {
                    Some((_, v)) => Ok(axum::Json(v.clone())),
                    None => Err(axum::http::StatusCode::NOT_FOUND),
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (base, calls)
    }

    fn config(plex_url: &str) -> AppConfig {
        let mut cfg = AppConfig::default();
        cfg.trakt.client_id = "cid".into();
        cfg.plex.token = "tok".into();
        cfg.plex.nodes = vec![serde_json::from_value(serde_json::json!({
            "name": "Main", "url": plex_url, "sync_watch_status": true
        }))
        .unwrap()];
        cfg
    }

    fn play(db: &Database, id: &str, event: &str, account: i64, node: &str, media: &str) {
        db.save_plex_scrobble(&crate::db::PlexScrobbleRecord {
            id: id.into(),
            event: event.into(),
            user_name: "someone".into(),
            media_type: media.into(),
            title: id.into(),
            series_title: None,
            season_number: Some(1),
            episode_number: Some(2),
            year: Some(2000),
            imdb_id: None,
            tmdb_id: Some(7),
            tvdb_id: None,
            rating_key: None,
            duration_ms: None,
            view_offset_ms: None,
            trakt_synced: false,
            raw_json: String::new(),
            created_at: dt(1000),
            source_node_name: Some(node.into()),
            account_id: Some(account),
        })
        .unwrap();
    }

    #[tokio::test]
    async fn only_the_owners_finished_plays_go_to_trakt_and_only_once() {
        let db = Database::init(":memory:", None).unwrap();
        play(&db, "mine", "media.scrobble", 1, "Main", "movie");
        play(&db, "mine-episode", "media.scrobble", 1, "Main", "episode");
        play(&db, "friend", "media.scrobble", 4242, "Main", "movie");
        play(&db, "started", "media.play", 1, "Main", "movie");
        play(&db, "stopped", "media.stop", 1, "Main", "movie");
        play(&db, "added", "library.new", 1, "Main", "movie");
        play(&db, "song", "media.scrobble", 1, "Main", "track");
        play(&db, "elsewhere", "media.scrobble", 1, "Other", "movie");
        let (trakt, calls) = serve(vec![("/sync/history", serde_json::json!({ "added": { "movies": 1, "episodes": 1 } }))]).await;
        let cfg = config("http://unused");

        push_scrobbles_to_trakt(&cfg, &db, &trakt, "t").await;
        push_scrobbles_to_trakt(&cfg, &db, &trakt, "t").await;

        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1, "{calls:?}");
        let body: serde_json::Value = serde_json::from_str(calls[0].splitn(3, ' ').nth(2).unwrap()).unwrap();
        assert_eq!(body["movies"].as_array().unwrap().len(), 1);
        assert_eq!(body["movies"][0]["title"], "mine");
        assert_eq!(body["episodes"].as_array().unwrap().len(), 1);
        assert_eq!(body["episodes"][0]["ids"]["tmdb"], 7);
    }

    #[tokio::test]
    async fn plays_trakt_did_not_accept_are_kept_for_the_next_try() {
        let db = Database::init(":memory:", None).unwrap();
        play(&db, "mine", "media.scrobble", 1, "Main", "movie");
        let (trakt, _) = serve(vec![]).await;
        push_scrobbles_to_trakt(&config("http://unused"), &db, &trakt, "t").await;
        assert_eq!(db.list_unsynced_scrobbles_from_nodes(&["Main".into()], &[1], 10).unwrap().len(), 1);
    }

    #[test]
    fn the_owner_can_be_known_by_plex_tv_id_and_other_accounts_are_dropped() {
        let db = Database::init(":memory:", None).unwrap();
        play(&db, "mine", "media.scrobble", 5550001, "Main", "movie");
        play(&db, "friend", "media.scrobble", 4242, "Main", "movie");
        let owners = [1, 5550001];
        let pending = db.list_unsynced_scrobbles_from_nodes(&["Main".into()], &owners, 10).unwrap();
        assert_eq!(pending.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["mine"]);
        assert_eq!(db.delete_plex_scrobbles_not_from(&owners).unwrap(), 1);
        assert!(db.list_unsynced_scrobbles_from_nodes(&["Main".into()], &[4242], 10).unwrap().is_empty());
    }

    fn history() -> serde_json::Value {
        serde_json::json!([
            { "watched_at": "2026-01-03T00:00:00.000Z", "movie": { "ids": { "imdb": "tt1", "tmdb": 1 } } },
            { "watched_at": "2026-01-02T00:00:00.000Z", "movie": { "ids": { "tmdb": 2 } } },
            { "watched_at": "2026-01-01T00:00:00.000Z", "movie": { "ids": { "tmdb": 99 } } },
            { "watched_at": "2026-01-01T00:00:00.000Z", "episode": { "season": 1, "number": 2 }, "show": { "ids": { "tvdb": 5 } } },
            { "watched_at": "2026-01-01T00:00:00.000Z", "episode": { "season": 1, "number": 1 }, "show": { "ids": { "tvdb": 5 } } }
        ])
    }

    fn library() -> Vec<(&'static str, serde_json::Value)> {
        vec![
            ("/library/sections", serde_json::json!({ "MediaContainer": { "Directory": [
                { "key": "1", "type": "movie" }, { "key": "2", "type": "show" }
            ] } })),
            ("/library/sections/1/all", serde_json::json!({ "MediaContainer": { "Metadata": [
                { "ratingKey": "10", "Guid": [{ "id": "imdb://tt1" }, { "id": "tmdb://1" }] },
                { "ratingKey": "11", "viewCount": 1, "Guid": [{ "id": "tmdb://2" }] },
                { "ratingKey": "12", "Guid": [{ "id": "tmdb://3" }] }
            ] } })),
            ("/library/sections/2/all", serde_json::json!({ "MediaContainer": { "Metadata": [
                { "ratingKey": "20", "Guid": [{ "id": "tvdb://5" }] }
            ] } })),
            ("/library/metadata/20/allLeaves", serde_json::json!({ "MediaContainer": { "Metadata": [
                { "ratingKey": "21", "parentIndex": 1, "index": 1, "viewCount": 2 },
                { "ratingKey": "22", "parentIndex": 1, "index": 2 }
            ] } })),
        ]
    }

    #[tokio::test]
    async fn trakt_history_marks_only_unwatched_matches_on_plex() {
        let db = Database::init(":memory:", None).unwrap();
        let (trakt, _) = serve(vec![("/sync/history", history())]).await;
        let mut routes = library();
        routes.push(("/:/scrobble", serde_json::json!({})));
        let (plex, calls) = serve(routes).await;

        pull_watched_back_to_plex(&config(&plex), &db, &trakt, "t").await;

        let calls = calls.lock().unwrap();
        let marked: Vec<&String> = calls.iter().filter(|c| c.contains("scrobble")).collect();
        assert_eq!(marked.len(), 2, "{marked:?}");
        assert!(marked[0].contains("key=10&") && marked[1].contains("key=22&"), "{marked:?}");
        assert!(calls.iter().filter(|c| c.contains("/all?")).all(|c| c.contains("includeGuids=1")));
        assert_eq!(calls.iter().filter(|c| c.contains("/sections/1/all")).count(), 1);
        assert!(db.get_sync_state(WATERMARK_KEY).unwrap().unwrap().starts_with("2026-01-03"));
    }

    #[tokio::test]
    async fn a_failed_plex_update_is_tried_again() {
        let db = Database::init(":memory:", None).unwrap();
        let (trakt, _) = serve(vec![("/sync/history", history())]).await;
        let (plex, _) = serve(library()).await; // marking watched fails
        pull_watched_back_to_plex(&config(&plex), &db, &trakt, "t").await;
        assert_eq!(db.get_sync_state(WATERMARK_KEY).unwrap(), None);
    }
}
