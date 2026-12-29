//! The qBittorrent Web API (v2) as Sonarr/Radarr/Lidarr's qBittorrent download client uses it,
//! served at `/api/dlclient/<zone>/api/v2/...` (the Arr app's "URL Base" is
//! `/api/dlclient/<zone>`). Only the calls those clients make are implemented, with the same
//! shapes qBittorrent returns. See `QBittorrentProxyV2.cs` / `QBittorrent.cs` in the Arr sources.

use super::{add_release, AddRequest, Instance};
use crate::auth::{hash_api_token, AppState, ClientIp};
use crate::db::DlItem;
use crate::fetcher::models::{TorrentStatus, UnifiedTorrent};
use axum::{
    body::Body,
    extract::{FromRequest, Multipart, Path, Request, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// qBittorrent 5.1's Web API version: new enough for `root_path`, share limits on add and the
/// v5 state names (`stoppedUP`), which the Arr clients all understand.
pub const API_VERSION: &str = "2.11.4";
pub const APP_VERSION: &str = "v5.1.0";

const SESSION_TTL: Duration = Duration::from_secs(24 * 3600);
const MAX_SESSIONS: usize = 512;
const TOKEN_CACHE_TTL: Duration = Duration::from_secs(60);

fn sessions() -> &'static Mutex<HashMap<String, (Instance, Instant)>> {
    static S: OnceLock<Mutex<HashMap<String, (Instance, Instant)>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

fn insert_session(map: &mut HashMap<String, (Instance, Instant)>, sid: String, inst: Instance, now: Instant) {
    map.retain(|_, (_, at)| now.saturating_duration_since(*at) < SESSION_TTL);
    if map.len() >= MAX_SESSIONS {
        let mut by_age: Vec<(String, Instant)> = map.iter().map(|(k, (_, at))| (k.clone(), *at)).collect();
        by_age.sort_by_key(|(_, at)| *at);
        let drop_count = map.len() - MAX_SESSIONS / 2;
        for (k, _) in by_age.into_iter().take(drop_count) {
            map.remove(&k);
        }
    }
    map.insert(sid, (inst, now));
}

type TokenCache = Mutex<HashMap<String, (Option<Instance>, Instant)>>;

/// Recently checked tokens, so a poll every minute doesn't write the database each time.
fn token_cache() -> &'static TokenCache {
    static C: OnceLock<TokenCache> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Forgets cached token checks (after a token is created or revoked).
pub fn forget_tokens() {
    token_cache().lock().clear();
    sessions().lock().clear();
}

async fn instance_for_token(state: &AppState, raw: &str) -> Option<Instance> {
    let hash = hash_api_token(raw.trim());
    if let Some((inst, at)) = token_cache().lock().get(&hash) {
        if at.elapsed() < TOKEN_CACHE_TTL {
            return inst.clone();
        }
    }
    let inst = state
        .db
        .verify_and_touch_token_async(&hash)
        .await
        .ok()
        .flatten()
        .and_then(|t| t.scopes.iter().find_map(|s| Instance::from_scope(s)));
    let mut cache = token_cache().lock();
    if cache.len() > 1000 {
        cache.clear();
    }
    cache.insert(hash, (inst.clone(), Instant::now()));
    inst
}

fn cookie_sid(headers: &HeaderMap) -> Option<String> {
    headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|c| {
        c.trim().strip_prefix("SID=").map(str::to_string)
    })
}

/// The instance a request is from: an API key (Bearer or `X-Api-Key`), HTTP basic with the token
/// as the password, or the cookie from `auth/login`. It must be for the zone in the path.
async fn authenticate(state: &AppState, headers: &HeaderMap, zone: &str) -> Option<Instance> {
    let mut tokens: Vec<String> = Vec::new();
    if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(t) = auth.strip_prefix("Bearer ") {
            tokens.push(t.to_string());
        } else if let Some(b) = auth.strip_prefix("Basic ") {
            use base64::Engine;
            if let Some((_, pass)) = base64::engine::general_purpose::STANDARD
                .decode(b.trim())
                .ok()
                .and_then(|d| String::from_utf8(d).ok())
                .and_then(|s| s.split_once(':').map(|(u, p)| (u.to_string(), p.to_string())))
            {
                tokens.push(pass);
            }
        }
    }
    if let Some(k) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        tokens.push(k.to_string());
    }
    let mut found = None;
    for t in tokens {
        if let Some(inst) = instance_for_token(state, &t).await {
            found = Some(inst);
            break;
        }
    }
    if found.is_none() {
        if let Some(sid) = cookie_sid(headers) {
            let mut s = sessions().lock();
            s.retain(|_, (_, at)| at.elapsed() < SESSION_TTL);
            found = s.get(&sid).map(|(i, _)| i.clone());
        }
    }
    found.filter(|i| i.zone_key().eq_ignore_ascii_case(zone))
}

/// Query string and form fields together, plus any uploaded `.torrent` files.
struct Params {
    fields: HashMap<String, String>,
    files: Vec<Vec<u8>>,
}

impl Params {
    fn get(&self, k: &str) -> Option<&str> {
        self.fields.get(k).map(String::as_str)
    }
    fn flag(&self, k: &str) -> bool {
        self.get(k).is_some_and(|v| v.eq_ignore_ascii_case("true"))
    }
}

fn parse_urlencoded(raw: &str, into: &mut HashMap<String, String>) {
    for pair in raw.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let dec = |s: &str| urlencoding::decode(&s.replace('+', " ")).map(|c| c.into_owned()).unwrap_or_else(|_| s.to_string());
        into.insert(dec(k), dec(v));
    }
}

async fn read_params(state: &AppState, req: Request) -> Result<Params, Box<Response>> {
    let mut fields = HashMap::new();
    if let Some(q) = req.uri().query() {
        parse_urlencoded(q, &mut fields);
    }
    let mut files = Vec::new();
    let ctype = req.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if ctype.starts_with("multipart/form-data") {
        let mut mp = Multipart::from_request(req, state).await.map_err(|e| Box::new(e.into_response()))?;
        while let Some(field) = mp.next_field().await.map_err(|e| Box::new((StatusCode::BAD_REQUEST, e.to_string()).into_response()))? {
            let name = field.name().unwrap_or("").to_string();
            let is_file = field.file_name().is_some();
            let data = field.bytes().await.map_err(|e| Box::new((StatusCode::BAD_REQUEST, e.to_string()).into_response()))?;
            if name == "torrents" || is_file {
                files.push(data.to_vec());
            } else {
                fields.insert(name, String::from_utf8_lossy(&data).into_owned());
            }
        }
    } else {
        let body = axum::body::to_bytes(req.into_body(), 4 * 1024 * 1024).await.map_err(|e| Box::new((StatusCode::BAD_REQUEST, e.to_string()).into_response()))?;
        if !body.is_empty() {
            parse_urlencoded(&String::from_utf8_lossy(&body), &mut fields);
        }
    }
    Ok(Params { fields, files })
}

fn text(s: &'static str) -> Response {
    ([(header::CONTENT_TYPE, "text/plain; charset=UTF-8")], s).into_response()
}

fn forbidden() -> Response {
    (StatusCode::FORBIDDEN, [(header::CONTENT_TYPE, "text/plain; charset=UTF-8")], "Forbidden").into_response()
}

/// One torrent in `torrents/info`, with the fields the Arr clients read.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct QbitTorrent {
    pub hash: String,
    pub name: String,
    pub size: i64,
    pub total_size: i64,
    pub progress: f64,
    pub eta: i64,
    pub state: String,
    pub category: String,
    pub tags: String,
    pub save_path: String,
    pub content_path: String,
    pub root_path: String,
    pub download_path: String,
    pub ratio: f64,
    pub ratio_limit: f64,
    pub max_ratio: f64,
    pub seeding_time: i64,
    pub seeding_time_limit: i64,
    pub inactive_seeding_time_limit: i64,
    pub max_seeding_time: i64,
    pub last_activity: i64,
    pub dlspeed: i64,
    pub upspeed: i64,
    pub num_seeds: i64,
    pub num_leechs: i64,
    pub added_on: i64,
    pub completion_on: i64,
    pub amount_left: i64,
    pub downloaded: i64,
    pub uploaded: i64,
    pub priority: i64,
    pub auto_tmm: bool,
    pub force_start: bool,
    pub seq_dl: bool,
    pub f_l_piece_prio: bool,
    pub super_seeding: bool,
    pub magnet_uri: String,
    pub tracker: String,
}

/// qBittorrent's "no ETA".
const ETA_UNKNOWN: i64 = 8_640_000;

pub(crate) fn parent_dir(p: &str) -> String {
    let t = p.trim_end_matches('/');
    match t.rfind('/') {
        Some(0) => "/".into(),
        Some(i) => t[..i].to_string(),
        None => String::new(),
    }
}

/// What the Arr app is told about one download. Finished means staged where the Arr app can
/// see it (`ready`); until then a finished torrent shows as `moving`, so the Arr app waits.
pub fn view(item: &DlItem, live: Option<&UnifiedTorrent>) -> QbitTorrent {
    let size = live.map(|t| if t.size_when_done > 0 { t.size_when_done } else { t.total_size }).filter(|s| *s > 0).unwrap_or(item.size);
    let done = matches!(item.status.as_str(), "ready" | "imported");
    let (state, progress) = if done {
        ("stoppedUP", 1.0)
    } else {
        match item.status.as_str() {
            "held" => ("queuedDL", 0.0),
            "staged" => ("moving", 1.0),
            _ => match live {
                None => ("queuedDL", 0.0),
                Some(t) if t.error == 2 || t.error == 3 => ("error", t.percent_done),
                Some(t) if t.percent_done >= 1.0 => ("moving", 1.0),
                Some(t) => (
                    match t.status {
                        TorrentStatus::Stopped => "stoppedDL",
                        TorrentStatus::Queued => "queuedDL",
                        TorrentStatus::CheckWait | TorrentStatus::Checking => "checkingDL",
                        TorrentStatus::Idle => "stalledDL",
                        _ if t.peers_sending_to_us == 0 && t.rate_download == 0 => "stalledDL",
                        _ => "downloading",
                    },
                    t.percent_done,
                ),
            },
        }
    };
    let (save_path, content_path, root_path) = if done {
        let content = item.content_path.clone().unwrap_or_default();
        let root = if item.content_is_dir { content.clone() } else { String::new() };
        (parent_dir(&content), content, root)
    } else {
        (String::new(), String::new(), String::new())
    };
    let eta = match live {
        _ if done || state == "moving" => 0,
        Some(t) if t.eta >= 0 => t.eta,
        _ => ETA_UNKNOWN,
    };
    QbitTorrent {
        hash: item.hash.clone(),
        // The release title the Arr app grabbed, once its Grab webhook says: the Arr app parses this
        // name, and a torrent's own name can be unhelpful (`movie-final-cut.mkv`).
        name: item
            .release_title
            .clone()
            .filter(|t| !t.trim().is_empty())
            .or_else(|| live.map(|t| t.name.clone()).filter(|n| !n.is_empty()))
            .unwrap_or_else(|| item.name.clone()),
        size,
        total_size: size,
        progress,
        eta,
        state: state.to_string(),
        category: item.category.clone(),
        tags: String::new(),
        save_path,
        content_path,
        root_path,
        download_path: String::new(),
        ratio: live.map(|t| t.upload_ratio.max(0.0)).unwrap_or(0.0),
        // Done items report a reached seed limit so the Arr app moves the staged copy out of the
        // queue folder. The torrent itself keeps seeding on the fetcher.
        ratio_limit: if done { 0.0 } else { -2.0 },
        max_ratio: -1.0,
        seeding_time: live.and_then(|t| t.seconds_seeding).unwrap_or(0),
        seeding_time_limit: -2,
        inactive_seeding_time_limit: -2,
        max_seeding_time: -1,
        last_activity: Utc::now().timestamp(),
        dlspeed: live.map(|t| t.rate_download).unwrap_or(0),
        upspeed: live.map(|t| t.rate_upload).unwrap_or(0),
        num_seeds: live.map(|t| t.peers_sending_to_us).unwrap_or(0),
        num_leechs: live.map(|t| t.peers_getting_from_us).unwrap_or(0),
        added_on: item.added_at.timestamp(),
        completion_on: item.completed_at.map(|t| t.timestamp()).unwrap_or(-1),
        amount_left: ((1.0 - progress) * size as f64).max(0.0) as i64,
        downloaded: live.map(|t| t.downloaded_ever).unwrap_or(0),
        uploaded: live.map(|t| t.uploaded_ever).unwrap_or(0),
        priority: 0,
        auto_tmm: false,
        force_start: false,
        seq_dl: false,
        f_l_piece_prio: false,
        super_seeding: false,
        magnet_uri: String::new(),
        tracker: String::new(),
    }
}

/// Live torrents for these hashes, from the poller's cache (no fetcher calls).
fn live_by_hash(state: &AppState, hashes: &[&str]) -> HashMap<String, UnifiedTorrent> {
    let want: std::collections::HashSet<String> = hashes.iter().map(|h| h.to_ascii_lowercase()).collect();
    let mut out = HashMap::new();
    state.fetcher_pool.for_each_torrent(|t| {
        let h = t.hash_string.to_ascii_lowercase();
        if want.contains(&h) {
            out.insert(h, t.clone());
        }
    });
    out
}

/// The instance's queue folder as the Arr app sees it, for `app/preferences` and categories.
async fn save_path_for(state: &AppState, inst: &Instance) -> String {
    let config = state.config.get().await;
    let dc = config.download_client(inst.app, inst.zone.as_deref());
    let to = dc.map(|d| d.path_to.trim().to_string()).unwrap_or_default();
    if to.is_empty() { "/downloads".to_string() } else { to }
}

fn wanted_hashes(p: &Params) -> Option<Vec<String>> {
    p.get("hashes").filter(|h| !h.is_empty() && *h != "all").map(|h| h.split('|').map(|x| x.trim().to_ascii_lowercase()).collect())
}

/// `/api/dlclient/{zone}/api/v2/{*call}`: every qBittorrent call, any method.
pub async fn api(
    State(state): State<AppState>,
    ClientIp(client_ip): ClientIp,
    Path((zone, call)): Path<(String, String)>,
    req: Request,
) -> Response {
    let headers = req.headers().clone();
    let params = match read_params(&state, req).await {
        Ok(p) => p,
        Err(r) => return *r,
    };
    let call = call.trim_matches('/');

    if call == "auth/login" {
        let pass = params.get("password").unwrap_or("");
        return match instance_for_token(&state, pass).await.filter(|i| i.zone_key().eq_ignore_ascii_case(&zone)) {
            Some(inst) => {
                super::touch(&inst);
                let sid = crate::auth::oidc::random_urlsafe_token(24);
                insert_session(&mut sessions().lock(), sid.clone(), inst, Instant::now());
                let secure = if crate::auth::middleware::is_https_request(&headers) { " Secure;" } else { "" };
                (
                    [(header::SET_COOKIE, format!("SID={sid}; HttpOnly; SameSite=Strict;{secure} path=/")), (header::CONTENT_TYPE, "text/plain; charset=UTF-8".into())],
                    "Ok.",
                )
                    .into_response()
            }
            // Only wrong passwords are slowed down: several Arr apps often share one address, and one
            // with an old token must not lock the others out.
            None if state.rate_limiter.check_action("qbit_login", &client_ip).is_err() => {
                (StatusCode::TOO_MANY_REQUESTS, [(header::CONTENT_TYPE, "text/plain; charset=UTF-8")], "Fails.").into_response()
            }
            None => {
                state.rate_limiter.record_action_failure("qbit_login", &client_ip);
                text("Fails.")
            }
        };
    }
    if call == "auth/logout" {
        if let Some(sid) = cookie_sid(&headers) {
            sessions().lock().remove(&sid);
        }
        return text("");
    }

    let Some(inst) = authenticate(&state, &headers, &zone).await else {
        return forbidden();
    };
    super::touch(&inst);

    match call {
        "app/webapiVersion" => text(API_VERSION),
        "app/version" => text(APP_VERSION),
        "app/buildInfo" => Json(json!({"qt": "6.7", "libtorrent": "2.0", "boost": "1.86", "openssl": "3", "bitness": 64})).into_response(),
        "app/preferences" => {
            let save_path = save_path_for(&state, &inst).await;
            Json(json!({
                "save_path": save_path,
                "temp_path_enabled": false,
                "max_ratio_enabled": false,
                "max_ratio": -1,
                "max_seeding_time_enabled": false,
                "max_seeding_time": -1,
                "max_inactive_seeding_time_enabled": false,
                "max_inactive_seeding_time": -1,
                "max_ratio_act": 0,
                "queueing_enabled": true,
                "dht": false,
            }))
            .into_response()
        }
        "app/setPreferences" => text(""),
        "torrents/categories" => {
            let save_path = save_path_for(&state, &inst).await;
            let mut cats: Vec<String> = state.db.dl_list_for_instance(inst.app.key(), inst.zone.as_deref()).unwrap_or_default().into_iter().map(|i| i.category).collect();
            let config = state.config.get().await;
            if let Some(dc) = config.download_client(inst.app, inst.zone.as_deref()) {
                cats.push(dc.category.clone());
            }
            cats.extend(created_categories(&inst));
            cats.retain(|c| !c.is_empty());
            cats.sort();
            cats.dedup();
            let map: serde_json::Map<String, serde_json::Value> =
                cats.into_iter().map(|c| (c.clone(), json!({"name": c, "savePath": save_path}))).collect();
            Json(serde_json::Value::Object(map)).into_response()
        }
        "torrents/createCategory" | "torrents/editCategory" => {
            if let Some(c) = params.get("category") {
                remember_category(&inst, c);
            }
            text("")
        }
        "torrents/add" => {
            let mut urls: Vec<String> = params.get("urls").map(|u| u.lines().map(str::to_string).collect()).unwrap_or_default();
            urls.retain(|u| !u.trim().is_empty());
            let req = AddRequest {
                torrents: params.files.clone(),
                urls,
                category: params.get("category").unwrap_or("").to_string(),
                paused: params.flag("paused") || params.flag("stopped"),
            };
            match add_release(&state, &inst, req).await {
                Ok(()) => text("Ok."),
                Err(why) => {
                    let config = state.config.get().await;
                    let _ = state.db.log_event("dlclient", "warn", &format!("{} couldn't add a download: {why}", inst.label(&config)), None);
                    (StatusCode::BAD_REQUEST, [(header::CONTENT_TYPE, "text/plain; charset=UTF-8")], why).into_response()
                }
            }
        }
        "torrents/info" => {
            let items = state.db.dl_list_for_instance(inst.app.key(), inst.zone.as_deref()).unwrap_or_default();
            let category = params.get("category").filter(|c| !c.is_empty());
            let hashes = wanted_hashes(&params);
            let items: Vec<DlItem> = items
                .into_iter()
                .filter(|i| category.is_none_or(|c| i.category == c))
                .filter(|i| hashes.as_ref().is_none_or(|h| h.contains(&i.hash)))
                .collect();
            let live = live_by_hash(&state, &items.iter().map(|i| i.hash.as_str()).collect::<Vec<_>>());
            Json(items.iter().map(|i| view(i, live.get(&i.hash))).collect::<Vec<_>>()).into_response()
        }
        "torrents/properties" => {
            let Some(item) = one_item(&state, &inst, params.get("hash")) else { return not_found() };
            let live = live_by_hash(&state, &[item.hash.as_str()]);
            let v = view(&item, live.get(&item.hash));
            Json(json!({
                "hash": v.hash, "save_path": v.save_path, "seeding_time": v.seeding_time, "total_size": v.size,
                "addition_date": v.added_on, "completion_date": v.completion_on, "share_ratio": v.ratio,
                "dl_speed": v.dlspeed, "up_speed": v.upspeed, "eta": v.eta,
            }))
            .into_response()
        }
        "torrents/files" => {
            let Some(item) = one_item(&state, &inst, params.get("hash")) else { return not_found() };
            let live = live_by_hash(&state, &[item.hash.as_str()]);
            let t = live.get(&item.hash);
            let progress = view(&item, t).progress;
            let files: Vec<serde_json::Value> = match t.and_then(|t| t.files.clone()).filter(|f| !f.is_empty()) {
                Some(files) => files
                    .iter()
                    .enumerate()
                    .map(|(i, f)| json!({"index": i, "name": f.name, "size": f.length, "progress": progress, "priority": 1, "is_seed": progress >= 1.0}))
                    .collect(),
                None => vec![json!({"index": 0, "name": item.name, "size": item.size, "progress": progress, "priority": 1, "is_seed": progress >= 1.0})],
            };
            Json(files).into_response()
        }
        "torrents/delete" => {
            delete(&state, &inst, wanted_hashes(&params), params.flag("deleteFiles")).await;
            text("")
        }
        "torrents/setCategory" => {
            if let (Some(hashes), Some(cat)) = (wanted_hashes(&params), params.get("category")) {
                for h in hashes {
                    if let Ok(Some(mut item)) = state.db.dl_get(&h) {
                        if item.app == inst.app.key() && item.zone_id == inst.zone {
                            item.category = cat.to_string();
                            let _ = state.db.dl_save(&item);
                        }
                    }
                }
            }
            text("")
        }
        // Seeding and queue order are Conduit's to decide (the purge logic keeps seeding as long
        // as it can), so these are accepted and ignored.
        "torrents/setShareLimits" | "torrents/topPrio" | "torrents/bottomPrio" | "torrents/increasePrio" | "torrents/decreasePrio"
        | "torrents/setForceStart" | "torrents/resume" | "torrents/start" | "torrents/pause" | "torrents/stop" | "torrents/recheck"
        | "torrents/reannounce" | "torrents/addTags" | "torrents/removeTags" | "torrents/createTags" | "torrents/setSuperSeeding"
        | "torrents/toggleSequentialDownload" | "torrents/toggleFirstLastPiecePrio" => text(""),
        "torrents/tags" => Json(json!([])).into_response(),
        _ => not_found(),
    }
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Body::from("Not Found")).into_response()
}

fn one_item(state: &AppState, inst: &Instance, hash: Option<&str>) -> Option<DlItem> {
    let item = state.db.dl_get(hash?).ok().flatten()?;
    (item.app == inst.app.key() && item.zone_id == inst.zone).then_some(item)
}

fn categories() -> &'static Mutex<HashMap<Instance, Vec<String>>> {
    static C: OnceLock<Mutex<HashMap<Instance, Vec<String>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn remember_category(inst: &Instance, c: &str) {
    let mut m = categories().lock();
    let list = m.entry(inst.clone()).or_default();
    if !list.iter().any(|x| x == c) {
        list.push(c.to_string());
    }
}

fn created_categories(inst: &Instance) -> Vec<String> {
    categories().lock().get(inst).cloned().unwrap_or_default()
}

/// The Arr app removed downloads. One still downloading is removed from its fetcher (with its
/// data if asked). One already staged only stops being listed: it keeps seeding, and the staged
/// copy and the library are never touched here.
async fn delete(state: &AppState, inst: &Instance, hashes: Option<Vec<String>>, delete_files: bool) {
    // Arr apps always name the downloads. "all" (or nothing) is refused rather than taking every
    // download off the fetchers.
    let Some(hashes) = hashes else { return };
    let items = state.db.dl_list_for_instance(inst.app.key(), inst.zone.as_deref()).unwrap_or_default();
    let config = state.config.get().await;
    let label = inst.label(&config);
    for mut item in items.into_iter().filter(|i| hashes.contains(&i.hash)) {
        // Arr apps remove a download right after importing it: keep the import on record.
        if item.status == "imported" {
            continue;
        }
        // A torrent someone added themselves stays on the fetcher; the Arr app only stops tracking it.
        if item.status == "added" && item.origin.is_none() {
            let live = live_by_hash(state, &[item.hash.as_str()]);
            if let Some(t) = live.get(&item.hash).filter(|t| t.percent_done < 1.0) {
                if let Some(client) = state.fetcher_pool.get_client(&t.node) {
                    match client.remove_torrents(&[t.id], delete_files).await {
                        Ok(()) => {
                            let _ = state.db.log_event("dlclient", "info", &format!("{label} removed '{}' from {} before it finished", item.name, t.node), None);
                        }
                        Err(e) => {
                            let _ = state.db.log_event("dlclient", "warn", &format!("{label} asked to remove '{}', but {} refused: {e}", item.name, t.node), None);
                            continue;
                        }
                    }
                }
            }
        }
        let was_ready = matches!(item.status.as_str(), "ready" | "staged");
        item.status = "removed".into();
        item.removed_at = Some(Utc::now());
        item.torrent_b64 = None;
        let _ = state.db.dl_save(&item);
        if was_ready {
            // Usually the Arr app just imported it. Its history says for sure.
            let (db, config, app, zone, hash) = (state.db.clone(), config.clone(), inst.app, inst.zone.clone(), item.hash.clone());
            tokio::spawn(async move {
                if super::imported_per_history(&config, app, zone.as_deref(), &hash).await {
                    if let Ok(Some(mut it)) = db.dl_get(&hash) {
                        if it.status == "removed" {
                            it.status = "imported".into();
                            it.imported_at = Some(Utc::now());
                            let _ = db.dl_save(&it);
                        }
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(status: &str) -> DlItem {
        DlItem {
            hash: "aa".repeat(20),
            app: "radarr".into(),
            category: "radarr".into(),
            name: "Some.Movie.2020.1080p".into(),
            status: status.into(),
            size: 1000,
            content_path: Some("/queue/movieQueue/Some.Movie.2020.1080p".into()),
            content_is_dir: true,
            ..Default::default()
        }
    }

    fn live(pct: f64, status: TorrentStatus) -> UnifiedTorrent {
        let mut t: UnifiedTorrent = serde_json::from_value(json!({
            "compound_id": "n:1", "node": "n", "id": 1, "name": "Some.Movie.2020.1080p", "hash_string": "aa",
            "status": "downloading", "raw_status": 4, "rate_upload": 0, "rate_download": 100, "uploaded_ever": 0,
            "downloaded_ever": 0, "upload_ratio": 0.5, "total_size": 1000, "size_when_done": 1000, "left_until_done": 0,
            "percent_done": pct, "eta": 60, "error": 0, "error_string": "", "peers_connected": 3, "peers_sending_to_us": 2,
            "peers_getting_from_us": 1, "added_date": 0, "done_date": 0, "download_dir": "/media", "tracker_stats": [], "files": null
        }))
        .unwrap();
        t.status = status;
        t
    }

    #[test]
    fn downloading_then_moving_until_staged_then_done() {
        let i = item("added");
        let v = view(&i, Some(&live(0.4, TorrentStatus::Downloading)));
        assert_eq!((v.state.as_str(), v.progress, v.eta), ("downloading", 0.4, 60));
        assert!(v.content_path.is_empty());
        // Finished on the fetcher but not staged yet: the Arr app must keep waiting.
        let v = view(&i, Some(&live(1.0, TorrentStatus::Seeding)));
        assert_eq!(v.state, "moving");
        let v = view(&item("staged"), None);
        assert_eq!(v.state, "moving");
        // Ready: completed, with the staged path, and a reached limit so the Arr app moves it.
        let v = view(&item("ready"), Some(&live(1.0, TorrentStatus::Seeding)));
        assert_eq!(v.state, "stoppedUP");
        assert_eq!(v.content_path, "/queue/movieQueue/Some.Movie.2020.1080p");
        assert_eq!(v.root_path, v.content_path);
        assert_eq!(v.save_path, "/queue/movieQueue");
        assert!(v.ratio_limit - v.ratio <= 0.001);
    }

    #[test]
    fn single_files_have_no_root_folder() {
        let mut i = item("ready");
        i.content_is_dir = false;
        i.content_path = Some("/queue/movieQueue/movie.mkv".into());
        let v = view(&i, None);
        assert_eq!((v.root_path.as_str(), v.save_path.as_str()), ("", "/queue/movieQueue"));
        assert_ne!(v.content_path, v.save_path);
    }

    #[test]
    fn held_and_errors() {
        assert_eq!(view(&item("held"), None).state, "queuedDL");
        let mut t = live(0.2, TorrentStatus::Downloading);
        t.error = 2;
        assert_eq!(view(&item("added"), Some(&t)).state, "error");
        assert_eq!(view(&item("added"), Some(&live(0.2, TorrentStatus::Stopped))).state, "stoppedDL");
        assert_eq!(view(&item("added"), Some(&live(0.2, TorrentStatus::Idle))).state, "stalledDL");
        assert_eq!(view(&item("added"), None).eta, ETA_UNKNOWN);
    }

    #[test]
    fn form_bodies_decode() {
        let mut m = HashMap::new();
        parse_urlencoded("hashes=ab%7Ccd&deleteFiles=true&category=tv+sonarr", &mut m);
        assert_eq!(m["hashes"], "ab|cd");
        assert_eq!(m["category"], "tv sonarr");
        assert_eq!(parent_dir("/queue/movieQueue/x.mkv"), "/queue/movieQueue");
        assert_eq!(parent_dir("/x"), "/");
    }

    #[test]
    fn sessions_map_is_bounded() {
        let mut map = HashMap::new();
        let inst = Instance { app: crate::config::ArrApp::Radarr, zone: None };
        let base = Instant::now();
        for i in 0..(MAX_SESSIONS + 20) {
            insert_session(&mut map, format!("sid-{i}"), inst.clone(), base);
        }
        assert!(map.len() <= MAX_SESSIONS);
    }
}
