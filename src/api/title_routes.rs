//! One movie or show and everything Conduit knows about it: who asked for it, each library's copy,
//! every download with the time of each step, and what Plex has.

use super::arr_routes::extract_poster_url;
use crate::auth::{AppState, RequireRead};
use crate::config::{AppConfig, ArrApp};
use crate::db::grab_watch::{GrabWatch, WatchItem};
use crate::db::insights::time;
use crate::db::{ArrGrabHistoryEntry, ArrGrabRecord, Database};
use crate::dlclient::{self, Instance};
use crate::engines::grab_watch::{ask_plex, PlexAnswer};
use crate::fetcher::UnifiedTorrent;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;
use utoipa::{IntoParams, ToSchema};

/// A slow app shouldn't keep the rest of the page waiting.
const ANSWER_WITHIN: Duration = Duration::from_secs(15);
/// Downloads listed per library; a long-running show can have hundreds.
const DOWNLOADS: usize = 40;

/// Name one: a TMDB id (movies), a TVDB id (shows), a grab, or a download's hash.
#[derive(Debug, Default, Deserialize, IntoParams)]
pub struct TitleQuery {
    pub tmdb: Option<i64>,
    pub tvdb: Option<i64>,
    pub grab: Option<String>,
    pub download: Option<String>,
}

#[derive(Debug, Default, Serialize, ToSchema)]
pub struct TitlePage {
    /// `movie` or `series`.
    pub kind: String,
    pub title: String,
    pub year: Option<i64>,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
    pub tmdb_id: Option<i64>,
    pub tvdb_id: Option<i64>,
    pub requests: Vec<TitleRequest>,
    /// One per Radarr or Sonarr: the regular library first, then each zone's.
    pub copies: Vec<TitleCopy>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TitleRequest {
    pub by: String,
    pub status: String,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Default, Serialize, ToSchema)]
pub struct TitleCopy {
    pub app: String,
    pub zone_id: Option<String>,
    pub instance: String,
    /// False when the app didn't answer, so the rest is only what Conduit remembers.
    pub answered: bool,
    pub in_library: bool,
    pub has_file: bool,
    pub monitored: bool,
    pub quality: Option<String>,
    pub quality_profile: Option<String>,
    pub size_bytes: i64,
    /// Its page in the app.
    pub open_url: Option<String>,
    /// `yes`, `no`, `partly`, `unknown` (Plex didn't answer), or `none` (nothing to look for).
    pub plex: String,
    pub episodes: Vec<TitleEpisode>,
    pub downloads: Vec<TitleDownload>,
    /// Older downloads that aren't listed.
    pub older_downloads: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TitleEpisode {
    pub season: i64,
    pub episode: i64,
    pub title: String,
    pub air_date: Option<DateTime<Utc>>,
    pub aired: bool,
    pub monitored: bool,
    pub has_file: bool,
    pub in_plex: bool,
}

#[derive(Debug, Default, Serialize, ToSchema)]
pub struct TitleDownload {
    pub download_id: Option<String>,
    pub release: String,
    /// `S01E02, S01E03`; empty for a movie.
    pub what: String,
    pub quality: Option<String>,
    pub size_bytes: Option<i64>,
    pub indexer: Option<String>,
    /// Still on its way, as far as Conduit knows.
    pub active: bool,
    /// When Conduit removed it because its tracker dropped it, and searched again.
    pub replaced_at: Option<DateTime<Utc>>,
    pub steps: Vec<TitleStep>,
    pub torrent: Option<TitleTorrent>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TitleStep {
    /// `grabbed`, `fetcher`, `downloaded`, `queued`, `imported` or `plex`.
    pub step: String,
    pub done: bool,
    /// Not known for everything that happened before Conduit kept these times.
    pub at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TitleTorrent {
    pub compound_id: String,
    pub node: String,
    pub percent_done: f64,
}

/// What the page is about.
struct Subject {
    movie: bool,
    /// The TMDB id of a movie, the TVDB id of a show: the same in every library.
    ext: Option<i64>,
    /// The instance and id it was found by, when that's all there is.
    anchor: Option<(Option<String>, i64)>,
    grab: Option<ArrGrabRecord>,
}

impl Subject {
    fn app(&self) -> ArrApp {
        if self.movie { ArrApp::Radarr } else { ArrApp::Sonarr }
    }
}

async fn resolve(config: &AppConfig, db: &Database, q: &TitleQuery) -> anyhow::Result<Option<Subject>> {
    if let Some(id) = q.tmdb.or(q.tvdb) {
        return Ok(Some(Subject { movie: q.tmdb.is_some(), ext: Some(id), anchor: None, grab: None }));
    }
    let grab = match (&q.grab, &q.download) {
        (Some(id), _) => db.get_arr_grab_by_id(id)?,
        (None, Some(hash)) if !hash.is_empty() => db.grab_of_download(hash)?,
        _ => None,
    };
    let Some(g) = grab.filter(|g| matches!(g.item_type.as_str(), "movie" | "series")) else { return Ok(None) };
    let movie = g.item_type == "movie";
    let anchor = if movie { g.movie_id } else { g.series_id }.filter(|id| *id > 0).map(|id| (g.zone_id.clone(), id));
    let mut ext = if movie { g.tmdb_id } else { g.tvdb_id }.filter(|id| *id > 0);
    if let (None, Some((zone, id))) = (ext, &anchor) {
        let (app, path, key) = if movie { (ArrApp::Radarr, "movie", "tmdbId") } else { (ArrApp::Sonarr, "series", "tvdbId") };
        if let Some((base, api_key)) = dlclient::arr_for(config, app, zone.as_deref()) {
            let path = format!("/{path}/{id}");
            let asked = dlclient::arr_get(super::shared_http_client(), &base, &api_key, &path);
            ext = tokio::time::timeout(ANSWER_WITHIN, asked).await.ok().and_then(Result::ok).and_then(|v| v[key].as_i64()).filter(|id| *id > 0);
        }
    }
    Ok(Some(Subject { movie, ext, anchor, grab: Some(g) }))
}

/// What one Arr app says about it now.
struct Found {
    entry: Value,
    episodes: Vec<Value>,
    profile: Option<String>,
}

async fn ask_arr(config: &AppConfig, inst: &Instance, s: &Subject) -> Result<Option<Found>, String> {
    let (base, key) = dlclient::arr_for(config, inst.app, inst.zone.as_deref()).ok_or("not configured")?;
    let client = super::shared_http_client();
    let (list, one, ext_key) = if s.movie { ("/movie?tmdbId=", "/movie/", "tmdbId") } else { ("/series?tvdbId=", "/series/", "tvdbId") };
    let entry = match (s.ext, &s.anchor) {
        (Some(ext), _) => dlclient::arr_get(client, &base, &key, &format!("{list}{ext}")).await?.as_array().and_then(|a| a.iter().find(|e| e[ext_key].as_i64() == Some(ext)).cloned()),
        // Without an id shared by all libraries, only the one it came from can be asked.
        (None, Some((zone, id))) if *zone == inst.zone => dlclient::arr_get(client, &base, &key, &format!("{one}{id}")).await.ok(),
        _ => None,
    };
    let Some(entry) = entry else { return Ok(None) };
    let episodes = async {
        match entry["id"].as_i64().filter(|_| !s.movie) {
            Some(id) => dlclient::arr_get(client, &base, &key, &format!("/episode?seriesId={id}")).await.map(|v| v.as_array().cloned().unwrap_or_default()),
            None => Ok(Vec::new()),
        }
    };
    let (episodes, profiles) = tokio::join!(episodes, dlclient::quality_profiles(config, inst));
    let profile = entry["qualityProfileId"].as_i64().and_then(|id| profiles?.into_iter().find(|p| p.id == id)).map(|p| p.name);
    Ok(Some(Found { episodes: episodes?, entry, profile }))
}

fn code(season: i64, episode: i64) -> String {
    format!("S{season:02}E{episode:02}")
}

/// Which episodes a grab record is for.
fn episodes_of(g: &ArrGrabRecord) -> String {
    let numbers: Vec<i64> = g.episode_numbers.as_deref().and_then(|e| serde_json::from_str(e).ok()).unwrap_or_default();
    match (g.season_number, numbers.is_empty()) {
        (Some(s), false) => numbers.iter().map(|e| code(s, *e)).collect::<Vec<_>>().join(", "),
        (Some(s), true) => format!("Season {s}"),
        _ => String::new(),
    }
}

struct Sources<'a> {
    movie: bool,
    plex: &'a str,
    episodes: &'a [TitleEpisode],
    torrents: &'a HashMap<String, UnifiedTorrent>,
}

/// Puts one download's story together from what each part of Conduit recorded about it.
/// `newest` is whether it's the latest download of this movie: only that one can be what Plex has.
fn download(g: &ArrGrabRecord, history: &[&ArrGrabHistoryEntry], w: Option<&GrabWatch>, times: Option<[Option<DateTime<Utc>>; 4]>, src: &Sources, newest: bool) -> TitleDownload {
    let id = history.iter().find_map(|h| h.download_id.clone()).or_else(|| w.and_then(|w| w.download_id.clone())).or_else(|| g.download_id.clone()).filter(|d| !d.is_empty());
    // The grab record holds its latest download, which may be another one.
    let own = id.is_none() || g.download_id.as_deref().zip(id.as_deref()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    let torrent = id.as_ref().and_then(|d| src.torrents.get(&d.to_lowercase()));
    let times_of = |status: &str| history.iter().filter(|h| h.status == status).filter_map(|h| time(&h.created_at)).collect::<Vec<_>>();
    let [added, completed, staged, taken] = times.unwrap_or_default();

    let grabbed_at = w.map(|w| w.grabbed_at).or_else(|| times_of("fetched").into_iter().min()).or(added).or(own.then_some(g.created_at));
    // Old records can share one id between several downloads. What happened before this one was
    // grabbed belongs to another, so its time isn't this one's.
    let when = |status: &str| times_of(status).into_iter().filter(|t| grabbed_at.is_none_or(|g| *t >= g)).min();
    let seen_at = w.and_then(|w| w.seen_at).or(added);
    let finished_at = w.and_then(|w| w.finished_at).or(completed);
    let staged_at = w.and_then(|w| w.staged_at).or(staged);
    let imported_at = w.and_then(|w| w.imported_at.filter(|_| w.all_imported())).or_else(|| if w.is_none() { when("imported").or(taken) } else { None });
    let imported = imported_at.is_some() || (w.is_none() && (own && g.status == "imported" || history.iter().any(|h| h.status == "imported")));
    let replaced_at = when("replaced");
    let plex_at = w.and_then(|w| w.plex_at);
    let in_plex = plex_at.is_some()
        || (imported
            && if src.movie {
                newest && src.plex == "yes"
            } else {
                w.is_some_and(|w| !w.items.is_empty() && w.items.iter().all(|i| i.in_plex || src.episodes.iter().any(|e| e.in_plex && Some(e.season) == i.season && Some(e.episode) == i.episode)))
            });

    let mut steps = vec![
        ("grabbed", true, grabbed_at),
        ("fetcher", seen_at.is_some() || torrent.is_some(), seen_at),
        ("downloaded", finished_at.is_some() || torrent.is_some_and(|t| t.percent_done >= 1.0), finished_at),
    ];
    // Not every fetcher's done-hook says so, and then it isn't known rather than not done.
    if staged_at.is_some() {
        steps.push(("queued", true, staged_at));
    }
    steps.push(("imported", imported, imported_at));
    if src.plex != "none" && (in_plex || !src.movie && w.is_some() || src.movie && newest) {
        steps.push(("plex", in_plex, plex_at));
    }
    // What came after can't have happened without what came before.
    let last = steps.iter().rposition(|s| s.1).unwrap_or(0);
    let steps: Vec<TitleStep> = steps.into_iter().enumerate().map(|(i, (step, done, at))| TitleStep { step: step.into(), done: done || i <= last, at }).collect();

    let from_history = |f: fn(&ArrGrabHistoryEntry) -> Option<String>| history.iter().rev().find_map(|h| f(h).filter(|v| !v.is_empty()));
    TitleDownload {
        release: w
            .map(|w| w.release.clone())
            .filter(|r| !r.is_empty())
            .or_else(|| from_history(|h| h.release_title.clone()))
            .or_else(|| own.then(|| g.release_title.clone()))
            .unwrap_or_default(),
        what: match w {
            _ if src.movie => String::new(),
            Some(w) => w.items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>().join(", "),
            None if own => episodes_of(g),
            None => String::new(),
        },
        quality: from_history(|h| h.quality.clone()).or_else(|| g.quality.clone().filter(|_| own)),
        size_bytes: history.iter().rev().find_map(|h| h.size_bytes).or(g.size_bytes.filter(|_| own)).filter(|s| *s > 0),
        indexer: from_history(|h| h.indexer.clone()).or_else(|| g.indexer.clone().filter(|_| own)),
        active: replaced_at.is_none() && steps.iter().any(|s| !s.done) && (w.is_some_and(|w| !w.closed) || torrent.is_some_and(|t| t.percent_done < 1.0)),
        replaced_at,
        steps,
        torrent: torrent.map(|t| TitleTorrent { compound_id: t.compound_id.clone(), node: t.node.clone(), percent_done: t.percent_done }),
        download_id: id,
    }
}

async fn copy_in(config: &AppConfig, db: &Database, inst: &Instance, s: &Subject, torrents: &HashMap<String, UnifiedTorrent>) -> anyhow::Result<(TitleCopy, Option<Value>)> {
    let asked = tokio::time::timeout(ANSWER_WITHIN, ask_arr(config, inst, s)).await.unwrap_or_else(|_| Err("too slow".into()));
    let answered = asked.is_ok();
    let found = asked.ok().flatten();
    let mut copy = TitleCopy { app: inst.app.key().into(), zone_id: inst.zone.clone(), instance: inst.label(config), answered, plex: "none".into(), ..Default::default() };

    if let Some(f) = &found {
        let e = &f.entry;
        let base = config.arr_for_zone(inst.app, inst.zone.as_deref()).map(|n| n.base_url.trim_end_matches('/').to_string()).unwrap_or_default();
        copy.in_library = true;
        copy.monitored = e["monitored"].as_bool().unwrap_or(false);
        copy.quality_profile = f.profile.clone();
        copy.quality = e["movieFile"]["quality"]["quality"]["name"].as_str().map(str::to_string);
        copy.size_bytes = e["sizeOnDisk"].as_i64().or(e["statistics"]["sizeOnDisk"].as_i64()).unwrap_or(0);
        copy.open_url = if s.movie { s.ext.map(|id| format!("{base}/movie/{id}")) } else { e["titleSlug"].as_str().map(|slug| format!("{base}/series/{slug}")) };
        let now = Utc::now();
        let mut items = Vec::new();
        for ep in &f.episodes {
            let (Some(season), Some(episode)) = (ep["seasonNumber"].as_i64(), ep["episodeNumber"].as_i64()) else { continue };
            let air_date = ep["airDateUtc"].as_str().and_then(time);
            let has_file = ep["hasFile"].as_bool().unwrap_or(false);
            if has_file {
                items.push(WatchItem { id: ep["id"].as_i64().unwrap_or(0), season: Some(season), episode: Some(episode), ..Default::default() });
            }
            copy.episodes.push(TitleEpisode {
                season,
                episode,
                title: ep["title"].as_str().unwrap_or_default().to_string(),
                aired: has_file || air_date.is_some_and(|d| d <= now),
                air_date,
                monitored: ep["monitored"].as_bool().unwrap_or(false),
                has_file,
                in_plex: false,
            });
        }
        copy.episodes.sort_by_key(|e| (e.season, e.episode));
        copy.has_file = if s.movie { e["hasFile"].as_bool().unwrap_or(false) } else { !items.is_empty() };
        if s.movie && copy.has_file {
            items.push(WatchItem::default());
        }
        if copy.has_file {
            let guids = [("tmdb", "tmdbId"), ("tvdb", "tvdbId")].iter().filter_map(|(k, f)| e[*f].as_i64().filter(|id| *id > 0).map(|id| format!("{k}://{id}")));
            let guids = guids.chain(e["imdbId"].as_str().filter(|i| !i.is_empty()).map(|i| format!("imdb://{i}"))).collect();
            let mut look = GrabWatch { zone_id: inst.zone.clone(), items, guids, plex_title: e["title"].as_str().unwrap_or_default().to_string(), ..Default::default() };
            copy.plex = match tokio::time::timeout(ANSWER_WITHIN, ask_plex(config, &mut look, inst.app, false)).await {
                Ok(PlexAnswer::Yes) => "yes",
                // Plex may list it under another title, which only a slow look at the whole library shows.
                Ok(PlexAnswer::No) => "no",
                Ok(PlexAnswer::Partly) => "partly",
                Ok(PlexAnswer::NotKept) => "none",
                Ok(PlexAnswer::Unknown) | Err(_) => "unknown",
            }
            .into();
            for ep in copy.episodes.iter_mut() {
                ep.in_plex = look.items.iter().any(|i| i.in_plex && i.season == Some(ep.season) && i.episode == Some(ep.episode));
            }
        }
    }

    let arr_id = found.as_ref().and_then(|f| f.entry["id"].as_i64()).or_else(|| s.anchor.as_ref().filter(|(z, _)| *z == inst.zone).map(|(_, id)| *id));
    let grabs = db.title_grabs(s.movie, inst.zone.as_deref(), arr_id, s.ext)?;
    let watches = arr_id.map(|id| db.watches_of(inst.app.key(), inst.zone.as_deref(), id)).transpose()?.unwrap_or_default();
    let (plex, episodes) = (copy.plex.clone(), std::mem::take(&mut copy.episodes));
    let src = Sources { movie: s.movie, plex: &plex, episodes: &episodes, torrents };

    // A grab record is reused for the next download of the same thing; its history keeps them apart.
    let mut all: Vec<(DateTime<Utc>, String, &ArrGrabRecord, Vec<ArrGrabHistoryEntry>)> = Vec::new();
    for g in &grabs {
        let mut by_download: HashMap<String, Vec<ArrGrabHistoryEntry>> = HashMap::new();
        for h in db.list_grab_history(&g.id)? {
            if let Some(d) = h.download_id.as_deref().filter(|d| !d.is_empty()) {
                by_download.entry(d.to_lowercase()).or_default().push(h);
            }
        }
        if let Some(d) = g.download_id.as_deref().filter(|d| !d.is_empty()) {
            by_download.entry(d.to_lowercase()).or_default();
        }
        for (d, h) in by_download {
            let at = h.iter().filter_map(|h| time(&h.created_at)).min().unwrap_or(g.created_at);
            match all.iter_mut().find(|(_, other, _, _)| *other == d) {
                Some(same) => {
                    same.0 = same.0.min(at);
                    same.3.extend(h);
                }
                None => all.push((at, d, g, h)),
            }
        }
    }
    all.sort_by_key(|a| std::cmp::Reverse(a.0));
    copy.older_downloads = all.len().saturating_sub(DOWNLOADS);
    for (n, (_, d, g, history)) in all.into_iter().take(DOWNLOADS).enumerate() {
        let w = watches.iter().rev().find(|w| w.is_download(&d));
        copy.downloads.push(download(g, &history.iter().collect::<Vec<_>>(), w, db.download_times(&d)?, &src, n == 0));
    }
    copy.episodes = episodes;
    Ok((copy, found.map(|f| f.entry)))
}

async fn build(config: &AppConfig, db: &Database, torrents: Vec<UnifiedTorrent>, s: &Subject) -> anyhow::Result<Option<TitlePage>> {
    let torrents: HashMap<String, UnifiedTorrent> = torrents.into_iter().map(|t| (t.hash_string.to_lowercase(), t)).collect();
    let instances: Vec<Instance> = config.arr_instances(s.app()).iter().map(|i| Instance { app: s.app(), zone: i.zone.map(|z| z.id.clone()) }).collect();
    let copies = futures_util::future::join_all(instances.iter().map(|i| copy_in(config, db, i, s, &torrents))).await;
    let copies = copies.into_iter().collect::<anyhow::Result<Vec<_>>>()?;

    let entry = copies.iter().find_map(|(_, e)| e.clone()).unwrap_or_else(|| json!({}));
    let grab = match &s.grab {
        Some(g) => Some(g.clone()),
        None => {
            let mut any = None;
            for i in &instances {
                any = any.or(db.title_grabs(s.movie, i.zone.as_deref(), None, s.ext)?.into_iter().next());
            }
            any
        }
    };
    let text = |k: &str| entry[k].as_str().filter(|t| !t.is_empty()).map(str::to_string);
    let title = text("title").or_else(|| grab.as_ref().and_then(|g| g.title.clone().or_else(|| Some(g.scene_name.clone()))));
    let year = entry["year"].as_i64().or(grab.as_ref().and_then(|g| g.year));
    let requests = db.title_requests(s.movie, s.ext, title.as_deref().unwrap_or_default(), year)?;
    let Some(title) = title.or_else(|| requests.first().map(|r| r.title.clone())) else { return Ok(None) };

    let mut page = TitlePage {
        kind: if s.movie { "movie" } else { "series" }.into(),
        title,
        year: year.or(requests.first().and_then(|r| r.year.map(i64::from))),
        overview: text("overview").or_else(|| grab.as_ref().and_then(|g| g.overview.clone())).or_else(|| requests.first().and_then(|r| r.overview.clone())),
        poster_url: extract_poster_url(Some(&entry)).or_else(|| grab.as_ref().and_then(|g| g.poster_url.clone())).or_else(|| requests.first().and_then(|r| r.poster_url.clone())),
        tmdb_id: entry["tmdbId"].as_i64().or(s.ext.filter(|_| s.movie)),
        tvdb_id: entry["tvdbId"].as_i64().or(s.ext.filter(|_| !s.movie)),
        ..Default::default()
    };
    // Every step of a request is its own record; the newest says how it ended, the oldest when it began.
    for r in requests {
        match page.requests.iter_mut().find(|q| q.by == r.requested_by) {
            Some(q) => q.at = q.at.min(r.created_at),
            None => page.requests.push(TitleRequest { by: r.requested_by, status: r.status, at: r.created_at }),
        }
    }
    page.copies = copies.into_iter().map(|(c, _)| c).collect();
    Ok(Some(page))
}

#[utoipa::path(
    get,
    path = "/api/title",
    tag = "Search",
    summary = "Everything about one movie or show",
    description = "Who requested it, the copy in each Radarr or Sonarr, every download with the time of each step from grab to Plex, and for a show every episode. Name it by TMDB id, TVDB id, grab or download hash.",
    params(TitleQuery),
    responses(
        (status = 200, description = "The title", body = TitlePage),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Nothing is known about it")
    )
)]
pub async fn get_title(_auth: RequireRead, State(state): State<AppState>, Query(q): Query<TitleQuery>) -> Result<Json<TitlePage>, StatusCode> {
    let config = state.config.get().await;
    let failed = |e: anyhow::Error| {
        tracing::error!("Could not put a title page together: {e:#}");
        StatusCode::INTERNAL_SERVER_ERROR
    };
    let subject = resolve(&config, &state.db, &q).await.map_err(failed)?.ok_or(StatusCode::NOT_FOUND)?;
    let torrents = state.fetcher_pool.get_torrents(None, None, None);
    let page = build(&config, &state.db, torrents, &subject).await.map_err(failed)?;
    page.map(Json).ok_or(StatusCode::NOT_FOUND)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::grab_watch::{on_arr_event, on_staged};
    use axum::{routing::get, Router};

    const OLD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const NEW: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    async fn setup() -> (AppConfig, Database, tempfile::TempDir) {
        let url = serve(
            Router::new()
                // Like the real one, which gives back what was asked for.
                .route("/api/v3/movie", get(|| async { Json(json!([{"id": 7, "title": "Good Movie", "year": 2020, "tmdbId": 70, "hasFile": true, "monitored": true, "qualityProfileId": 4, "sizeOnDisk": 5, "movieFile": {"quality": {"quality": {"name": "WEBDL-1080p"}}}}])) }))
                .route("/api/v3/movie/7", get(|| async { Json(json!({"id": 7, "title": "Good Movie", "tmdbId": 70})) }))
                .route("/api/v3/series", get(|| async { Json(json!([{"id": 9, "title": "Good Show", "year": 2021, "tvdbId": 90, "titleSlug": "good-show"}])) }))
                .route("/api/v3/episode", get(|| async {
                    Json(json!([
                        {"id": 902, "seasonNumber": 1, "episodeNumber": 2, "title": "Two", "hasFile": false, "monitored": true, "airDateUtc": "2021-01-02T00:00:00Z"},
                        {"id": 901, "seasonNumber": 1, "episodeNumber": 1, "title": "One", "hasFile": true, "monitored": true, "airDateUtc": "2021-01-01T00:00:00Z"},
                        {"id": 903, "seasonNumber": 1, "episodeNumber": 3, "title": "Three", "hasFile": false, "monitored": true, "airDateUtc": "2999-01-01T00:00:00Z"},
                    ]))
                }))
                .route("/api/v3/qualityprofile", get(|| async { Json(json!([{"id": 4, "name": "Regular HD"}])) }))
                .route("/library/sections", get(|| async { Json(json!({"MediaContainer": {"Directory": [{"key": "1", "type": "movie", "title": "Movies"}, {"key": "2", "type": "show", "title": "TV"}]}})) }))
                .route("/library/sections/1/all", get(|| async { Json(json!({"MediaContainer": {"size": 1, "totalSize": 1, "Metadata": [{"ratingKey": "1", "title": "Good Movie", "Guid": [{"id": "tmdb://70"}]}]}})) }))
                .route("/library/sections/2/all", get(|| async { Json(json!({"MediaContainer": {"size": 1, "totalSize": 1, "Metadata": [{"ratingKey": "2", "title": "Good Show", "Guid": [{"id": "tvdb://90"}]}]}})) }))
                .route("/library/metadata/2/allLeaves", get(|| async { Json(json!({"MediaContainer": {"size": 1, "totalSize": 1, "Metadata": [{"ratingKey": "3", "parentIndex": 1, "index": 1}]}})) })),
        )
        .await;
        let node = |url: &str| crate::config::ArrNodeConfig { name: "Main".into(), base_url: url.into(), api_key: "k".into(), ..Default::default() };
        let mut config = AppConfig::default();
        config.radarr.enabled = true;
        config.radarr.primary = Some(node(&url));
        config.sonarr.enabled = true;
        config.sonarr.primary = Some(node(&url));
        config.zones = vec![crate::config::ZoneConfig { id: "uhd".into(), name: "Big Screen".into(), radarr: Some(node("http://127.0.0.1:9")), ..Default::default() }];
        config.plex.enabled = true;
        config.plex.token = "t".into();
        config.plex.nodes = vec![serde_json::from_value(json!({"name": "Plex", "url": url, "enabled": true})).unwrap()];
        let dir = tempfile::TempDir::new().unwrap();
        let db = Database::init(dir.path().join("t.db"), Some("secret")).unwrap();
        (config, db, dir)
    }

    fn grab(id: &str, extra: Value) -> ArrGrabRecord {
        let mut v = json!({
            "id": id, "scene_name": id, "release_title": id, "event_type": "Grab", "item_type": "movie", "status": "fetched", "re_searched": false,
            "re_search_count": 0, "payload_json": "{}", "created_at": Utc::now(), "updated_at": Utc::now()
        });
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    fn done(d: &TitleDownload) -> Vec<String> {
        d.steps.iter().filter(|s| s.done).map(|s| s.step.clone()).collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_movie_keeps_its_downloads_apart_and_shows_each_library() {
        let (config, db, _dir) = setup().await;
        let ids = json!({"movie_id": 7, "title": "Good Movie", "year": 2020});
        let with = |hash: &str, status: &str, release: &str| {
            let mut v = ids.clone();
            v.as_object_mut().unwrap().extend(json!({"download_id": hash, "status": status, "release_title": release}).as_object().unwrap().clone());
            v
        };
        db.save_arr_grab(&grab("g1", with(OLD, "fetched", "Good.Movie.720p"))).unwrap();
        db.save_arr_grab(&grab("g1", with(OLD, "imported", "Good.Movie.720p"))).unwrap();
        db.save_arr_grab(&grab("g2", with(NEW, "fetched", "Good.Movie.1080p"))).unwrap();
        let payload = json!({"movie": {"id": 7, "title": "Good Movie", "year": 2020, "tmdbId": 70}, "release": {"releaseTitle": "Good.Movie.1080p"}, "downloadId": NEW});
        on_arr_event(&db, ArrApp::Radarr, None, "Grab", &payload);
        on_staged(&db, Some(NEW), "Good.Movie.1080p", "box", true);

        // Found through a download whose record doesn't name the movie's TMDB id: Radarr knows it.
        let q = TitleQuery { download: Some(NEW.to_uppercase()), ..Default::default() };
        let s = resolve(&config, &db, &q).await.unwrap().unwrap();
        assert_eq!((s.movie, s.ext), (true, Some(70)));
        let page = build(&config, &db, Vec::new(), &s).await.unwrap().unwrap();
        assert_eq!((page.title.as_str(), page.year, page.copies.len()), ("Good Movie", Some(2020), 2));

        let c = &page.copies[0];
        assert!(c.answered && c.in_library && c.has_file);
        assert_eq!((c.quality.as_deref(), c.quality_profile.as_deref(), c.plex.as_str()), (Some("WEBDL-1080p"), Some("Regular HD"), "yes"));
        assert_eq!(c.downloads.iter().map(|d| d.release.as_str()).collect::<Vec<_>>(), ["Good.Movie.1080p", "Good.Movie.720p"]);
        // On its way: copied, but what Plex has is still the old file.
        assert_eq!(done(&c.downloads[0]), ["grabbed", "fetcher", "downloaded", "queued"]);
        assert!(c.downloads[0].active);
        assert_eq!(done(&c.downloads[1]), ["grabbed", "fetcher", "downloaded", "imported"]);
        assert!(!c.downloads[1].active);

        // The other library's Radarr is off, which isn't the same as not having it.
        assert!(!page.copies[1].answered && !page.copies[1].in_library);
        assert_eq!(page.copies[1].instance, "Radarr (Big Screen)");

        on_arr_event(&db, ArrApp::Radarr, None, "Download", &payload);
        let page = build(&config, &db, Vec::new(), &s).await.unwrap().unwrap();
        assert_eq!(done(&page.copies[0].downloads[0]).last().unwrap(), "plex");
    }

    #[test]
    fn an_import_from_before_the_grab_has_no_time() {
        let entry = |status: &str, at: &str| ArrGrabHistoryEntry {
            id: 0,
            grab_id: "g1".into(),
            event_type: String::new(),
            status: status.into(),
            release_title: None,
            scene_name: None,
            quality: None,
            size_bytes: None,
            indexer: None,
            download_client: None,
            download_id: Some("box_1".into()),
            payload_json: None,
            created_at: at.into(),
        };
        let g = grab("g1", json!({"download_id": "box_1"}));
        let torrents = HashMap::new();
        let src = Sources { movie: true, plex: "none", episodes: &[], torrents: &torrents };
        let imported = |h: &[ArrGrabHistoryEntry]| {
            let d = download(&g, &h.iter().collect::<Vec<_>>(), None, None, &src, true);
            let s = d.steps.iter().find(|s| s.step == "imported").unwrap();
            (s.done, s.at)
        };
        let old = [entry("imported", "2020-01-08T10:00:00Z"), entry("fetched", "2020-01-15T10:00:00Z")];
        assert_eq!(imported(&old), (true, None));
        let mut both = old.to_vec();
        both.push(entry("imported", "2020-01-15T11:00:00Z"));
        assert_eq!(imported(&both), (true, time("2020-01-15T11:00:00Z")));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_show_lists_its_episodes_and_unknown_titles_are_not_found() {
        let (config, db, _dir) = setup().await;
        let s = resolve(&config, &db, &TitleQuery { tvdb: Some(90), ..Default::default() }).await.unwrap().unwrap();
        let page = build(&config, &db, Vec::new(), &s).await.unwrap().unwrap();
        let c = &page.copies[0];
        assert_eq!((page.kind.as_str(), c.plex.as_str()), ("series", "yes"));
        assert!(c.open_url.as_deref().unwrap().ends_with("/series/good-show"));
        let eps: Vec<_> = c.episodes.iter().map(|e| (e.episode, e.aired, e.has_file, e.in_plex)).collect();
        assert_eq!(eps, [(1, true, true, true), (2, true, false, false), (3, false, false, false)]);

        let s = resolve(&config, &db, &TitleQuery { tvdb: Some(12345), ..Default::default() }).await.unwrap().unwrap();
        assert!(build(&config, &db, Vec::new(), &s).await.unwrap().is_none());
        assert!(resolve(&config, &db, &TitleQuery { download: Some(OLD.into()), ..Default::default() }).await.unwrap().is_none());
        assert!(resolve(&config, &db, &TitleQuery::default()).await.unwrap().is_none());
    }
}
