// tests/arr_zone_tests.rs
//! Several Sonarr/Radarr instances side by side: one global, one per zone.
use axum::{
    body::Body,
    extract::State,
    http::{HeaderMap, Request, StatusCode},
    routing::{get, post},
    Json, Router,
};
use conduit::api::build_api_router;
use conduit::auth::AppState;
use conduit::config::{AppConfig, ArrApp, ArrNodeConfig, ConfigManager, ZoneConfig, SECRET_MASK};
use conduit::db::{ArrGrabRecord, Database, GrabKind, ZoneScope};
use conduit::engines::arr_sync::replicate_app;
use conduit::fetcher::FetcherPool;
use conduit::notify::NotificationManager;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tempfile::{NamedTempFile, TempDir};
use tower::ServiceExt;

/// A minimal Radarr: one library, two quality profiles, and a record of what it was sent.
#[derive(Clone, Default)]
struct FakeRadarr {
    movies: Arc<Mutex<Vec<Value>>>,
    commands: Arc<Mutex<Vec<Value>>>,
    profiles: Arc<Vec<Value>>,
}

impl FakeRadarr {
    async fn start(movies: Vec<Value>, profiles: Vec<Value>) -> (Self, ArrNodeConfig) {
        let fake = FakeRadarr { movies: Arc::new(Mutex::new(movies)), profiles: Arc::new(profiles), ..Default::default() };
        let app = Router::new()
            .route("/api/v3/system/status", get(|h: HeaderMap| async move {
                if h.get("x-api-key").is_some_and(|k| k == "real-key") {
                    Ok(Json(json!({"appName": "Radarr", "version": "6.0"})))
                } else {
                    Err(StatusCode::UNAUTHORIZED)
                }
            }))
            .route("/api/v3/movie", get(|State(f): State<FakeRadarr>| async move { Json(f.movies.lock().unwrap().clone()) })
                .post(|State(f): State<FakeRadarr>, Json(m): Json<Value>| async move {
                    f.movies.lock().unwrap().push(m);
                    (StatusCode::CREATED, Json(json!({})))
                }))
            .route("/api/v3/rootfolder", get(|| async { Json(json!([{"path": "/movies-4k"}])) }))
            .route("/api/v3/qualityprofile", get(|State(f): State<FakeRadarr>| async move { Json(f.profiles.to_vec()) }))
            .route("/api/v3/command", post(|State(f): State<FakeRadarr>, Json(c): Json<Value>| async move {
                f.commands.lock().unwrap().push(c);
                Json(json!({}))
            }))
            .with_state(fake.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (fake, node(&url, "real-key"))
    }
}

fn node(url: &str, key: &str) -> ArrNodeConfig {
    ArrNodeConfig { name: url.to_string(), base_url: url.to_string(), api_key: key.to_string(), ..Default::default() }
}

fn config_with(global: ArrNodeConfig, zone: ArrNodeConfig) -> AppConfig {
    let mut config = AppConfig::default();
    config.radarr.enabled = true;
    config.radarr.primary = Some(global);
    config.zones = vec![ZoneConfig {
        id: "4K".into(),
        name: "4K Library".into(),
        radarr: Some(zone),
        fetcher_node_names: vec!["uhd".into()],
        ..Default::default()
    }];
    config
}

async fn app(config: AppConfig) -> (Router, Database, String, ConfigManager, TempDir) {
    let dir = TempDir::new().unwrap();
    let db = Database::init(dir.path().join("t.db"), Some("secret")).unwrap();
    let config_mgr = ConfigManager::load_or_init(dir.path().join("c.json")).await.unwrap();
    let jwt_secret = config_mgr.get().await.system.jwt_secret.clone();
    let mut config = config;
    config.system.jwt_secret = jwt_secret.clone();
    config_mgr.update(config).await.unwrap();
    let state = AppState {
        config: config_mgr.clone(),
        db: db.clone(),
        fetcher_pool: Arc::new(FetcherPool::new()),
        notifiers: Arc::new(NotificationManager),
        rate_limiter: conduit::auth::RateLimiter::new(),
        ws_tickets: conduit::auth::WsTicketStore::new(),
        mobile_pairs: conduit::auth::MobilePairingStore::new(),
        arr_stats_cache: conduit::engines::arr_stats_poller::new_cache(),
        ip_asn_db: conduit::ip_asn::new_cache(),
        engine_registry: conduit::engines::registry::new_registry(),
        event_bus: conduit::events::new_bus(),
        hardlink_cache: Default::default(),
        oidc_states: Default::default(),
    };
    let admin = db.create_user("admin", &conduit::auth::hash_password("AdminPass123").unwrap(), true).unwrap();
    let token = conduit::auth::create_jwt(&admin.id, &admin.username, true, admin.token_version, &jwt_secret, 7).unwrap();
    (build_api_router(state), db, token, config_mgr, dir)
}

async fn send(router: &Router, token: &str, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {token}"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

fn grab(title: &str, tmdb: i64, hash: &str) -> Value {
    json!({
        "eventType": "Grab",
        "movie": {"id": 12, "title": title, "year": 2020, "tmdbId": tmdb},
        "release": {"releaseTitle": format!("{title}.2020.x264"), "indexer": "idx", "size": 1},
        "downloadClient": "t", "downloadId": hash
    })
}

#[tokio::test]
async fn same_movie_id_in_two_instances_stays_apart_and_re_search_asks_the_right_one() {
    let (general, general_node) = FakeRadarr::start(vec![], vec![]).await;
    let (uhd, uhd_node) = FakeRadarr::start(vec![], vec![]).await;
    let (router, db, token, _cfg, _dir) = app(config_with(general_node, uhd_node)).await;

    // Finished, so a later event with the same id would be allowed to reuse the row.
    let hash_a = "a".repeat(40);
    let hash_b = "b".repeat(40);
    send(&router, &token, "POST", "/api/radarr/inbound", grab("Alpha", 1, &hash_a)).await;
    let alpha = db.find_arr_grab_by_hash_or_name(&hash_a, "").unwrap().unwrap();
    db.mark_grab_status(&alpha.id, "imported", false).unwrap();
    send(&router, &token, "POST", "/api/radarr/inbound?zone=4K", grab("Zulu", 2, &hash_b)).await;

    let alpha = db.find_arr_grab_by_hash_or_name(&hash_a, "").unwrap().expect("global grab must survive");
    let zulu = db.find_arr_grab_by_hash_or_name(&hash_b, "").unwrap().unwrap();
    assert_eq!((alpha.title.as_deref(), alpha.zone_id.as_deref()), (Some("Alpha"), None));
    assert_eq!((zulu.title.as_deref(), zulu.zone_id.as_deref()), (Some("Zulu"), Some("4K")));

    let (_, res) = send(&router, &token, "POST", &format!("/api/arr/pipeline/{}/re-search", zulu.id), json!({})).await;
    assert_eq!(res["executed"], true, "{res}");
    assert_eq!(uhd.commands.lock().unwrap().len(), 1);
    assert!(general.commands.lock().unwrap().is_empty(), "the global Radarr would search its own movie 12");

    // Deleting movie 12 from the 4K Radarr says nothing about the global movie 12.
    let delete = json!({"eventType": "MovieDelete", "movie": {"id": 12, "title": "Zulu", "tmdbId": 2}, "deletedFiles": false});
    send(&router, &token, "POST", "/api/radarr/inbound?zone=4K", delete).await;
    assert_eq!(db.get_arr_grab_by_id(&alpha.id).unwrap().unwrap().status, "imported");
    assert_eq!(db.get_arr_grab_by_id(&zulu.id).unwrap().unwrap().status, "deleted");
    assert!(db.find_arr_grab_by_ids_or_title(ZoneScope::Only(None), GrabKind::Movie, Some(12), None, None, None, None, None).unwrap().unwrap().id == alpha.id);
}

#[test]
fn instance_lookup_by_zone_and_fetcher() {
    let mut config = config_with(node("http://general", "k1"), node("http://uhd", "k2"));
    config.zones.push(ZoneConfig { id: "kids".into(), name: "Kids".into(), ..Default::default() });
    let url = |zone| config.arr_for_zone(ArrApp::Radarr, zone).map(|n| n.base_url.as_str());
    assert_eq!(url(None), Some("http://general"));
    assert_eq!(url(Some("4K")), Some("http://uhd"));
    assert_eq!(url(Some("kids")), Some("http://general"), "a zone without its own uses the global one");
    assert_eq!(url(Some("gone")), None, "ids from a removed zone mean nothing to the global one");

    let order = |fetcher| config.arr_instances_for_fetcher(ArrApp::Radarr, fetcher).iter().map(|i| i.node.base_url.clone()).collect::<Vec<_>>();
    assert_eq!(order("uhd"), ["http://uhd", "http://general"]);
    assert_eq!(order("other"), ["http://general", "http://uhd"]);
}

#[test]
fn zone_keys_are_masked_and_survive_edits() {
    let mut saved = config_with(node("http://general", "k1"), node("http://uhd", "k2"));
    saved.zones[0].radarr_replicas = vec![node("http://copy", "k3")];
    let shown = saved.redacted();
    let json = serde_json::to_string(&shown).unwrap();
    for key in ["\"k1\"", "\"k2\"", "\"k3\""] {
        assert!(!json.contains(key), "{key} leaked");
    }

    let mut edited = shown.clone();
    edited.zones[0].radarr.as_mut().unwrap().name = "Renamed".into();
    edited.zones[0].radarr_replicas[0].base_url = "http://copy-moved".into();
    // Moved to another zone.
    let mut other = ZoneConfig { id: "new".into(), name: "New".into(), ..Default::default() };
    other.radarr = Some(node("http://uhd/", SECRET_MASK));
    edited.zones.push(other);
    edited.radarr.primary.as_mut().unwrap().name = "Also renamed".into();
    edited.restore_redacted_secrets(&saved);

    assert_eq!(edited.radarr.primary.unwrap().api_key, "k1");
    assert_eq!(edited.zones[0].radarr.as_ref().unwrap().api_key, "k2");
    assert_eq!(edited.zones[0].radarr_replicas[0].api_key, "k3");
    assert_eq!(edited.zones[1].radarr.as_ref().unwrap().api_key, "k2");
}

#[tokio::test]
async fn saved_instance_can_be_tested_with_its_masked_key_but_only_at_its_own_address() {
    let (_g, general) = FakeRadarr::start(vec![], vec![]).await;
    let (_u, uhd) = FakeRadarr::start(vec![], vec![json!({"id": 1, "name": "Ultra-HD"})]).await;
    let (_x, stranger) = FakeRadarr::start(vec![], vec![]).await;
    let uhd_url = uhd.base_url.clone();
    let (router, _db, token, _cfg, _dir) = app(config_with(general, uhd)).await;

    let test = |url: String| json!({"app_type": "radarr", "base_url": url, "api_key": SECRET_MASK});
    let (_, ok) = send(&router, &token, "POST", "/api/arr/test-connection", test(uhd_url.clone())).await;
    assert_eq!(ok["success"], true, "{ok}");
    assert_eq!(ok["quality_profiles"], json!(["Ultra-HD"]));
    assert_eq!(ok["root_folders"], json!(["/movies-4k"]));
    let (_, refused) = send(&router, &token, "POST", "/api/arr/test-connection", test(stranger.base_url)).await;
    assert_eq!(refused["success"], false);
    let (_, wrong_app) = send(&router, &token, "POST", "/api/arr/test-connection",
        json!({"app_type": "sonarr", "base_url": uhd_url, "api_key": "real-key"})).await;
    assert_eq!(wrong_app["message"], "That address is Radarr, not Sonarr");
}

#[tokio::test]
async fn copies_missing_items_to_a_linked_zone_instance() {
    let movie = |id: i64, tmdb: i64, monitored: bool| json!({
        "id": id, "tmdbId": tmdb, "title": format!("M{tmdb}"), "path": "/movies/x", "movieFile": {"id": 5},
        "qualityProfileId": 7, "tags": [3], "monitored": monitored
    });
    let (_general, general_node) =
        FakeRadarr::start(vec![movie(1, 100, true), movie(2, 200, false)], vec![json!({"id": 7, "name": "HD-1080p"})]).await;
    let (uhd, uhd_node) =
        FakeRadarr::start(vec![movie(9, 100, true)], vec![json!({"id": 1, "name": "HD-1080p"}), json!({"id": 2, "name": "Ultra-HD"})]).await;
    let mut config = config_with(general_node, uhd_node);
    config.radarr.replicas = vec![ArrNodeConfig {
        name: "4K".into(),
        instance: Some("zone:4K".into()),
        quality_profile: Some("ultra-hd".into()),
        ..Default::default()
    }];
    let temp = NamedTempFile::new().unwrap();
    let db = Database::init(temp.path(), Some("secret")).unwrap();

    let results = replicate_app(&config, ArrApp::Radarr, &db).await;
    assert_eq!((results[0].already_present, results[0].added, results[0].failed), (1, 1, 0), "{results:?}");
    let added = uhd.movies.lock().unwrap()[1].clone();
    assert_eq!(added["tmdbId"], 200);
    assert_eq!(added["qualityProfileId"], 2);
    assert_eq!(added["rootFolderPath"], "/movies-4k");
    assert_eq!(added["monitored"], false, "keeps the source's monitored state");
    for dropped in ["id", "path", "movieFile", "tags"] {
        assert!(added.get(dropped).is_none(), "{dropped} belongs to the source");
    }

    // Nothing left to do the second time, and a profile that doesn't exist is reported.
    assert_eq!(replicate_app(&config, ArrApp::Radarr, &db).await[0].added, 0);
    uhd.movies.lock().unwrap().clear();
    config.radarr.replicas[0].quality_profile = Some("Nope".into());
    let failed = &replicate_app(&config, ArrApp::Radarr, &db).await[0];
    assert_eq!((failed.added, failed.failed), (0, 2));
    assert!(failed.error.as_ref().unwrap().contains("no profile named 'Nope'"), "{failed:?}");

    // A link to an instance that was removed is an error, not a copy to somewhere else.
    config.zones.clear();
    assert!(replicate_app(&config, ArrApp::Radarr, &db).await[0].error.as_ref().unwrap().contains("no longer exists"));
}

#[test]
fn item_types_have_one_spelling() {
    use conduit::db::canonical_item_type;
    assert_eq!(canonical_item_type("tv"), "series");
    assert_eq!(canonical_item_type("Series"), "series");
    assert_eq!(canonical_item_type("movie"), "movie");
    assert_eq!(canonical_item_type("album"), "music");
    assert_eq!(canonical_item_type("books"), "books");
}


fn record(id: &str, item_type: &str, title: &str, extra: Value) -> ArrGrabRecord {
    let mut v = json!({
        "id": id, "scene_name": title, "release_title": title, "event_type": "Grab",
        "item_type": item_type, "status": "fetched", "re_searched": false, "re_search_count": 0,
        "title": title, "payload_json": "{}",
        "created_at": "2026-12-16T00:00:00Z", "updated_at": "2026-12-16T00:00:00Z",
    });
    for (k, val) in extra.as_object().unwrap() {
        v[k] = val.clone();
    }
    serde_json::from_value(v).unwrap()
}

/// A new episode must not be merged into a movie record with the same title (that routed a TV
/// episode to the movie queue) or into another episode's record (that hid new episodes from
/// the pipeline). It may take over a series-level record such as an Ombi request.
#[test]
fn new_episode_grab_matches_only_series_level_records_of_that_show() {
    let dir = TempDir::new().unwrap();
    let db = Database::init(dir.path().join("t.db"), Some("secret")).unwrap();
    db.save_arr_grab(&record("del_radarr_1", "movie", "Dexter: Resurrection", json!({"scene_name": "Dexter.Resurrection.2025.1080p", "release_title": "Dexter.Resurrection.2025.1080p", "movie_id": 5, "status": "deleted", "event_type": "MovieDelete", "created_at": "2026-12-17T00:00:00Z"}))).unwrap();
    db.save_arr_grab(&record("ep7", "series", "Dexter: Resurrection", json!({"scene_name": "Dexter.Resurrection.S02E07.1080p.WEB.H264-CAKES", "release_title": "Dexter.Resurrection.S02E07.1080p.WEB.H264-CAKES", "series_id": 42, "season_number": 2, "episode_numbers": "[7]", "episode_ids": "[700]"}))).unwrap();

    let found = db.find_arr_grab_by_ids_or_title(ZoneScope::Only(None), GrabKind::SeriesLevel, None, Some(42), None, None, Some(77), Some("Dexter: Resurrection")).unwrap();
    assert!(found.is_none(), "matched {:?}", found.map(|g| g.id));

    db.save_arr_grab(&record("ombi_9", "tv", "Dexter: Resurrection", json!({"tvdb_id": 77, "status": "requested", "event_type": "OmbiRequest"}))).unwrap();
    let found = db.find_arr_grab_by_ids_or_title(ZoneScope::Only(None), GrabKind::SeriesLevel, None, Some(42), None, None, Some(77), Some("Dexter: Resurrection")).unwrap();
    assert_eq!(found.map(|g| g.id).as_deref(), Some("ombi_9"));

    // Movies only ever match movie records.
    let found = db.find_arr_grab_by_ids_or_title(ZoneScope::Only(None), GrabKind::Movie, None, None, None, None, None, Some("Dexter: Resurrection")).unwrap();
    assert_eq!(found.map(|g| g.id).as_deref(), Some("del_radarr_1"));
}

/// Part of a word isn't a match, and neither is a title inside another when an id says otherwise.
#[test]
fn similar_titles_are_not_the_same_item() {
    let dir = TempDir::new().unwrap();
    let db = Database::init(dir.path().join("t.db"), Some("secret")).unwrap();
    db.save_arr_grab(&record("fetchin", "movie", "Fetching", json!({"movie_id": 5, "tmdb_id": 50}))).unwrap();
    db.save_arr_grab(&record("bark2", "movie", "Bark: The Sequel", json!({"movie_id": 6, "tmdb_id": 60}))).unwrap();
    let find = |tmdb, title| db.find_arr_grab_by_ids_or_title(ZoneScope::Only(None), GrabKind::Movie, None, None, None, tmdb, None, Some(title)).unwrap().map(|g| g.id);
    assert_eq!(find(None, "Fetch"), None);
    assert_eq!(find(None, "Fetching"), Some("fetchin".into()));
    assert_eq!(find(None, "Bark"), Some("bark2".into()), "whole words, and no id to tell them apart");
    assert_eq!(find(Some(61), "Bark"), None, "another movie's id");
    assert_eq!(find(Some(60), "Something Else"), Some("bark2".into()));
}

/// A movie record that a show's episode was once filed on loses the episode: at the first start,
/// and whenever the movie is grabbed again.
#[test]
fn a_movie_never_keeps_a_season_or_episode() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.db");
    let spoiled = json!({"movie_id": 5, "season_number": 1, "episode_numbers": "[1]", "episode_ids": "[9]", "tvdb_id": 77});
    let bare = |g: ArrGrabRecord| (g.season_number, g.episode_numbers, g.episode_ids);
    {
        let db = Database::init(&path, None).unwrap();
        db.save_arr_grab(&record("m", "movie", "Fetching", spoiled.clone())).unwrap();
        db.save_arr_grab(&record("m", "movie", "Fetching", json!({"movie_id": 5}))).unwrap();
        assert_eq!(bare(db.get_arr_grab_by_id("m").unwrap().unwrap()), (None, None, None));

        let mut other = spoiled;
        other["movie_id"] = json!(8);
        db.save_arr_grab(&record("old", "movie", "Old Dog", other)).unwrap();
        db.save_arr_grab(&record("ep", "series", "Barking", json!({"series_id": 3, "season_number": 2, "episode_numbers": "[4]"}))).unwrap();
    }
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("PRAGMA user_version = 3").unwrap();
    drop(conn);
    let db = Database::init(&path, None).unwrap();
    let old = db.get_arr_grab_by_id("old").unwrap().unwrap();
    assert_eq!((old.movie_id, old.tvdb_id), (Some(8), None));
    assert_eq!(bare(old), (None, None, None));
    assert_eq!(db.get_arr_grab_by_id("ep").unwrap().unwrap().season_number, Some(2), "shows keep theirs");
}

/// Saving the same event twice in a row (handlers re-save to store the notification's post id)
/// must not show up twice in the item's timeline; a different event still does.
#[test]
fn resaving_the_same_event_adds_one_timeline_entry() {
    let dir = TempDir::new().unwrap();
    let db = Database::init(dir.path().join("t.db"), Some("secret")).unwrap();
    let now = chrono::Utc::now().to_rfc3339();
    let mut g = record("m1", "movie", "Some Movie", json!({"movie_id": 1, "event_type": "Download", "status": "imported", "scene_name": "Some.Movie.2160p", "release_title": "Some.Movie.2160p", "download_id": "abc", "created_at": now, "updated_at": now}));
    db.save_arr_grab(&g).unwrap();
    g.mattermost_post_id = Some("post1".into());
    db.save_arr_grab(&g).unwrap();
    assert_eq!(db.list_grab_history("m1").unwrap().len(), 1);
    assert_eq!(db.find_arr_grab_by_hash_or_name("abc", "").unwrap().and_then(|r| r.mattermost_post_id).as_deref(), Some("post1"));

    g.event_type = "MovieFileDelete".into();
    g.status = "deleted".into();
    db.save_arr_grab(&g).unwrap();
    assert_eq!(db.list_grab_history("m1").unwrap().len(), 2);
}
