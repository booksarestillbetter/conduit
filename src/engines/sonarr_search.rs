// src/engines/sonarr_search.rs
//! Which Sonarr search to run for one grab.
//!
//! A replacement search must stay as narrow as the release it replaces. Sonarr's `SeriesSearch`
//! searches every monitored episode the show is missing, so asking it to replace one episode
//! could grab a dozen old season packs. Conduit never sends it: it searches the grab's episodes,
//! or its season for a season pack, or nothing.
//!
//! Trackers often drop single episodes for a season pack once a season is over. So for a finished
//! season nothing is searched when the library has all of it, and a pack is looked for when it doesn't.

use crate::db::ArrGrabRecord;
use chrono::{DateTime, Duration, Utc};
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

/// What a release covers, as far as the grab record or its name tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseScope {
    /// One season, some episodes.
    Episodes { season: i64, episodes: Vec<i64> },
    /// A whole season (a season pack).
    Season(i64),
}

static EPISODE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[^a-z0-9])S(\d{1,3})[ ._-]?E(\d{1,4})((?:[ ._]?E\d{1,4})*)(?:-E?(\d{1,4}))?(?:[^0-9]|$)").unwrap());
static MORE_EPISODES_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)E(\d{1,4})").unwrap());
static SEASON_PACK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[^a-z0-9])(?:S(\d{1,3})|Season[ ._-]?(\d{1,3}))(?:[^a-z0-9]|$)").unwrap());

/// Reads `S01E02`, `S01E02E03`, `S01E02-E04`, `S01E02-04` or a season pack (`S01`, `Season 1`).
/// Daily and absolute numbering return `None`.
pub fn parse_release_scope(name: &str) -> Option<ReleaseScope> {
    if let Some(c) = EPISODE_RE.captures(name) {
        let season: i64 = c[1].parse().ok()?;
        let first: i64 = c[2].parse().ok()?;
        let mut episodes = vec![first];
        for m in MORE_EPISODES_RE.captures_iter(c.get(3).map_or("", |m| m.as_str())) {
            if let Ok(n) = m[1].parse::<i64>() {
                episodes.push(n);
            }
        }
        if let Some(end) = c.get(4).and_then(|m| m.as_str().parse::<i64>().ok()) {
            let last = *episodes.last().unwrap_or(&first);
            if end > last && end - last <= 50 {
                episodes.extend(last + 1..=end);
            }
        }
        episodes.sort_unstable();
        episodes.dedup();
        return Some(ReleaseScope::Episodes { season, episodes });
    }
    let c = SEASON_PACK_RE.captures(name)?;
    let season = c.get(1).or_else(|| c.get(2))?.as_str().parse().ok()?;
    Some(ReleaseScope::Season(season))
}

/// The grab's own season/episode numbers, else what its release, scene or torrent name says.
pub fn grab_scope(grab: &ArrGrabRecord, torrent_name: &str) -> Option<ReleaseScope> {
    if let Some(season) = grab.season_number {
        let episodes: Vec<i64> = grab.episode_numbers.as_deref().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
        if !episodes.is_empty() {
            return Some(ReleaseScope::Episodes { season, episodes });
        }
    }
    [grab.release_title.as_str(), grab.scene_name.as_str(), torrent_name]
        .into_iter()
        .filter(|n| !n.is_empty())
        .find_map(parse_release_scope)
}

/// Whether the record tells of another release than this torrent: its release name and the
/// torrent's say different episodes. The two are compared by name, because the episode numbers in
/// the record are the Arr app's and may rightly differ from both.
pub fn is_about_another(grab: &ArrGrabRecord, torrent_name: &str) -> bool {
    match (parse_release_scope(torrent_name), parse_release_scope(&grab.release_title)) {
        (Some(t), Some(r)) => t != r,
        _ => false,
    }
}

/// What the dead torrent covered: its own name when the record is about something else.
fn covered(grab: &ArrGrabRecord, torrent_name: &str) -> Option<ReleaseScope> {
    if is_about_another(grab, torrent_name) {
        parse_release_scope(torrent_name)
    } else {
        grab_scope(grab, torrent_name)
    }
}

fn recorded_episode_ids(grab: &ArrGrabRecord) -> Vec<i64> {
    grab.episode_ids.as_deref().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
}

/// The Sonarr command that searches only what this grab covered, or why there is none.
/// `base` is the instance URL without a trailing slash. May ask Sonarr for the episode IDs.
pub async fn command_for_grab(
    client: &reqwest::Client,
    base: &str,
    api_key: &str,
    grab: &ArrGrabRecord,
    torrent_name: &str,
) -> Result<Value, String> {
    let ids = recorded_episode_ids(grab);
    if !ids.is_empty() && !is_about_another(grab, torrent_name) {
        return Ok(json!({ "name": "EpisodeSearch", "episodeIds": ids }));
    }
    let Some(series_id) = grab.series_id else {
        return Err("no Sonarr series is recorded for this grab".into());
    };
    let Some(scope) = covered(grab, torrent_name) else {
        return Err("couldn't tell which season or episodes the release covered".into());
    };
    match scope {
        ReleaseScope::Season(season) => Ok(json!({ "name": "SeasonSearch", "seriesId": series_id, "seasonNumber": season })),
        ReleaseScope::Episodes { season, episodes } => {
            let list = season_episodes(client, base, api_key, series_id, season).await?;
            let ids = episode_ids_for(&list, season, &episodes);
            if ids.is_empty() {
                return Err(format!("Sonarr has no S{season:02} episodes {episodes:?} for this series"));
            }
            Ok(json!({ "name": "EpisodeSearch", "episodeIds": ids }))
        }
    }
}

async fn season_episodes(client: &reqwest::Client, base: &str, api_key: &str, series_id: i64, season: i64) -> Result<Vec<Value>, String> {
    let url = format!("{base}/api/v3/episode?seriesId={series_id}&seasonNumber={season}");
    let res = client
        .get(&url)
        .header("X-Api-Key", api_key)
        .send()
        .await
        .map_err(|e| format!("couldn't ask Sonarr for the episodes: {}", crate::net::error_text(&e)))?;
    if !res.status().is_success() {
        return Err(format!("Sonarr answered HTTP {} when asked for the episodes", res.status()));
    }
    res.json().await.map_err(|e| format!("couldn't read Sonarr's episode list: {e}"))
}

/// What to do about a release its tracker dropped.
#[derive(Debug, Clone, PartialEq)]
pub enum Replacement {
    /// Send Sonarr this search.
    Search(Value),
    /// The season is over and the library has every episode.
    HaveSeason(i64),
    /// The season is over and the library lacks these episodes.
    CompleteSeason(SeasonGap),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SeasonGap {
    pub series_id: i64,
    pub season: i64,
    /// Sonarr's ids of the missing episodes.
    pub missing: Vec<i64>,
}

pub async fn replacement_for(client: &reqwest::Client, base: &str, api_key: &str, grab: &ArrGrabRecord, torrent_name: &str) -> Result<Replacement, String> {
    let season = match covered(grab, torrent_name) {
        Some(ReleaseScope::Season(s) | ReleaseScope::Episodes { season: s, .. }) => Some(s),
        None => grab.season_number,
    };
    let command = command_for_grab(client, base, api_key, grab, torrent_name).await;
    // Specials never make a finished season.
    let (Some(series_id), Some(season)) = (grab.series_id, season.filter(|s| *s > 0)) else { return command.map(Replacement::Search) };
    let Ok(list) = season_episodes(client, base, api_key, series_id, season).await else { return command.map(Replacement::Search) };
    let Some(missing) = missing_from_finished(&list, season, Utc::now()) else { return command.map(Replacement::Search) };
    if missing.is_empty() {
        return Ok(Replacement::HaveSeason(season));
    }
    Ok(Replacement::CompleteSeason(SeasonGap { series_id, season, missing }))
}

/// The episodes a finished season lacks, or `None` while it may still be going: something hasn't
/// aired, or the last one is recent and isn't marked as the finale.
fn missing_from_finished(list: &[Value], season: i64, now: DateTime<Utc>) -> Option<Vec<i64>> {
    let eps: Vec<&Value> = list.iter().filter(|e| e["seasonNumber"].as_i64() == Some(season)).collect();
    let mut last = DateTime::<Utc>::MIN_UTC;
    for e in &eps {
        let aired = e["airDateUtc"].as_str().and_then(|d| DateTime::parse_from_rfc3339(d).ok())?.with_timezone(&Utc);
        last = last.max(aired);
    }
    let finale = eps.iter().any(|e| matches!(e["finaleType"].as_str(), Some("season" | "series")));
    if eps.is_empty() || last > now || !(finale || now - last > Duration::days(30)) {
        return None;
    }
    Some(eps.iter().filter(|e| e["hasFile"].as_bool() != Some(true)).filter_map(|e| e["id"].as_i64()).collect())
}

/// Whether Sonarr's objection to a pack is only that the library already has some of it.
fn has_some_of_it(reason: &str) -> bool {
    let r = reason.to_lowercase();
    r.starts_with("existing file ") || r.starts_with("season pack does not meet the upgrade criteria")
}

fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v[key].as_array().into_iter().flatten()
}

fn can_be_had(r: &Value) -> bool {
    r["downloadAllowed"].as_bool() == Some(true) && r["seeders"].as_i64() != Some(0)
}

/// A season pack that has every missing episode, which Sonarr has nothing else against.
fn fills(r: &Value, gap: &SeasonGap) -> bool {
    let season = r["mappedSeasonNumber"].as_i64().or(r["seasonNumber"].as_i64());
    let has: Vec<i64> = list(r, "mappedEpisodeInfo").filter_map(|e| e["id"].as_i64()).collect();
    can_be_had(r)
        && r["fullSeason"].as_bool() == Some(true)
        && r["seasonNumbers"].as_array().is_none_or(|s| s.len() <= 1)
        && season == Some(gap.season)
        && r["mappedSeriesId"].as_i64() == Some(gap.series_id)
        && gap.missing.iter().all(|m| has.contains(m))
        && list(r, "rejections").all(|x| x.as_str().is_some_and(has_some_of_it))
}

/// Above this many missing episodes, only a pack is looked for.
const MAX_SINGLES: usize = 6;

struct Sonarr<'a> {
    client: &'a reqwest::Client,
    base: &'a str,
    key: &'a str,
}

impl Sonarr<'_> {
    async fn send(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
        let res = req.header("X-Api-Key", self.key).send().await.map_err(|e| format!("couldn't reach Sonarr: {}", crate::net::error_text(&e)))?;
        if res.status().is_success() {
            Ok(res)
        } else {
            Err(format!("Sonarr answered HTTP {}", res.status()))
        }
    }

    async fn get(&self, path: &str) -> Result<Value, String> {
        let res = self.send(self.client.get(format!("{}/api/v3/{path}", self.base))).await?;
        res.json().await.map_err(|e| format!("couldn't read Sonarr's answer: {}", crate::net::error_text(&e)))
    }

    async fn grab(&self, r: &Value, more: Value) -> Result<(), String> {
        let mut body = json!({ "guid": r["guid"], "indexerId": r["indexerId"] });
        if let (Some(b), Value::Object(m)) = (body.as_object_mut(), more) {
            b.extend(m);
        }
        self.send(self.client.post(format!("{}/api/v3/release", self.base)).json(&body)).await.map(|_| ())
    }

    /// The best release of one episode that Sonarr would take.
    async fn single(&self, episode: i64) -> Result<Option<Value>, String> {
        let found = self.get(&format!("release?episodeId={episode}")).await?;
        Ok(found.as_array().into_iter().flatten().find(|r| can_be_had(r) && r["fullSeason"].as_bool() != Some(true) && list(r, "rejections").next().is_none()).cloned())
    }

    /// The show's quality profile, and the qualities of the files its season has.
    async fn owned(&self, gap: &SeasonGap) -> Result<(Value, Vec<i64>), String> {
        let series = self.get(&format!("series/{}", gap.series_id)).await?;
        let profile = self.get(&format!("qualityprofile/{}", series["qualityProfileId"].as_i64().ok_or("the show has no quality profile")?)).await?;
        let episodes = self.get(&format!("episode?seriesId={}&seasonNumber={}&includeEpisodeFile=true", gap.series_id, gap.season)).await?;
        let with_file = episodes.as_array().ok_or("there's no episode list")?.iter().filter(|e| e["hasFile"].as_bool() != Some(false));
        Ok((profile, with_file.map(|e| e["episodeFile"]["quality"]["quality"]["id"].as_i64().unwrap_or(-1)).collect()))
    }
}

/// Whether nothing the library has is of better quality than this release.
fn as_good_as(r: &Value, profile: &Value, owned: &[i64]) -> bool {
    let rank = |id: i64| crate::dlclient::quality_rank(profile, id);
    let Some(new) = r["quality"]["quality"]["id"].as_i64().and_then(rank) else { return false };
    owned.iter().all(|q| rank(*q).is_some_and(|old| old <= new))
}

/// Gets what a finished season lacks: the episodes by themselves when an indexer still has them,
/// else a season pack to replace the whole season with. Sonarr's own season search won't do: it
/// refuses a pack with an unmonitored episode, or one it mostly has. A pack of lower quality than
/// the library's is grabbed for the missing episodes only. Sonarr does the importing and replacing.
/// Returns what happened, in plain words.
pub async fn complete_season(client: &reqwest::Client, base: &str, api_key: &str, gap: &SeasonGap) -> Result<String, String> {
    let sonarr = Sonarr { client, base, key: api_key };
    let n = gap.missing.len();
    let lacks = format!("Your library lacks {n} episode{} of season {}", if n == 1 { "" } else { "s" }, gap.season);

    let mut singles = Vec::new();
    if n <= MAX_SINGLES {
        for id in &gap.missing {
            singles.extend(sonarr.single(*id).await?);
        }
    }
    let packs = if singles.len() == n { Value::Null } else { sonarr.get(&format!("release?seriesId={}&seasonNumber={}", gap.series_id, gap.season)).await? };
    let packs: Vec<&Value> = packs.as_array().into_iter().flatten().filter(|r| fills(r, gap)).collect();
    if packs.is_empty() {
        for r in &singles {
            sonarr.grab(r, json!({})).await?;
        }
        return Ok(match singles.len() {
            0 => format!("{lacks}, but no indexer has them or a season pack"),
            got if got == n => format!("{lacks}, so Sonarr is getting {}", if n == 1 { "it" } else { "them" }),
            got => format!("{lacks}. Sonarr is getting the {got} it found; there's no season pack for the rest"),
        });
    }
    // Without knowing what the library has, nothing in it is put at risk.
    let (profile, owned) = sonarr.owned(gap).await.unwrap_or((Value::Null, vec![-1]));
    let title = |r: &Value| r["title"].as_str().unwrap_or_default().to_string();
    if let Some(p) = packs.iter().find(|r| as_good_as(r, &profile, &owned)) {
        sonarr.grab(p, json!({})).await?;
        return Ok(format!("{lacks} and no indexer has it by itself, so Sonarr is getting the season pack '{}' for the whole season", title(p)));
    }
    let p = packs[0];
    let only = json!({ "shouldOverride": true, "seriesId": gap.series_id, "episodeIds": gap.missing, "quality": p["quality"], "languages": p["languages"] });
    sonarr.grab(p, only).await?;
    Ok(format!("{lacks}, so Sonarr is getting the season pack '{}'. It's lower quality than what you have, so it only fills the gap", title(p)))
}

fn episode_ids_for(list: &[Value], season: i64, episodes: &[i64]) -> Vec<i64> {
    list.iter()
        .filter(|e| e["seasonNumber"].as_i64() == Some(season))
        .filter(|e| e["episodeNumber"].as_i64().is_some_and(|n| episodes.contains(&n)))
        .filter_map(|e| e["id"].as_i64())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eps(season: i64, episodes: &[i64]) -> Option<ReleaseScope> {
        Some(ReleaseScope::Episodes { season, episodes: episodes.to_vec() })
    }

    #[test]
    fn reads_episodes_and_season_packs() {
        assert_eq!(parse_release_scope("The.Amazing.Race.S39E03.This.is.Sick.and.Twisted.1080p.AMZN.WEB-DL"), eps(39, &[3]));
        assert_eq!(parse_release_scope("Show.S01E02E03.720p"), eps(1, &[2, 3]));
        assert_eq!(parse_release_scope("Show.S01E02-E04.720p"), eps(1, &[2, 3, 4]));
        assert_eq!(parse_release_scope("Show.S01E02-04.720p"), eps(1, &[2, 3, 4]));
        assert_eq!(parse_release_scope("Show S02 E05 1080p"), eps(2, &[5]));
        assert_eq!(parse_release_scope("The.Amazing.Race.S30.1080p.WEB-DL.AAC2.0.H.264-TBS"), Some(ReleaseScope::Season(30)));
        assert_eq!(parse_release_scope("Show Season 4 Complete 1080p"), Some(ReleaseScope::Season(4)));
        assert_eq!(parse_release_scope("Masters.of.Illusion.2014.S11.1080p.WEB-DL"), Some(ReleaseScope::Season(11)));
        // 2160p, x265, H.264 etc. are not seasons; daily shows have no season/episode.
        assert_eq!(parse_release_scope("The.Daily.Show.2026.12.18.1080p.WEB.H264"), None);
        assert_eq!(parse_release_scope("Some.Movie.2019.2160p.x265"), None);
    }

    fn grab(episode_ids: Option<&str>, season: Option<i64>, numbers: Option<&str>, title: &str) -> ArrGrabRecord {
        let mut g: ArrGrabRecord = serde_json::from_value(json!({
            "id": "g", "scene_name": "", "release_title": title, "event_type": "Grab", "item_type": "series",
            "series_id": 438, "movie_id": null, "season_number": season, "episode_numbers": numbers,
            "episode_ids": episode_ids, "indexer": null, "download_client": null, "download_id": null,
            "status": "fetched", "re_searched": false, "re_search_count": 0,
            "payload_json": "{}", "created_at": "2026-12-20T00:00:00Z", "updated_at": "2026-12-20T00:00:00Z"
        }))
        .expect("grab record");
        g.release_title = title.into();
        g
    }

    #[tokio::test]
    async fn never_searches_the_whole_series() {
        let client = reqwest::Client::new();
        // Recorded episode IDs win.
        let g = grab(Some("[11, 12]"), None, None, "");
        let cmd = command_for_grab(&client, "http://127.0.0.1:9", "k", &g, "").await.unwrap();
        assert_eq!(cmd, json!({"name": "EpisodeSearch", "episodeIds": [11, 12]}));
        // A season pack searches that season only.
        let g = grab(None, None, None, "The.Amazing.Race.S30.1080p.WEB-DL");
        let cmd = command_for_grab(&client, "http://127.0.0.1:9", "k", &g, "").await.unwrap();
        assert_eq!(cmd, json!({"name": "SeasonSearch", "seriesId": 438, "seasonNumber": 30}));
        // Nothing to go on: no search at all.
        let g = grab(None, None, None, "The.Amazing.Race.1080p");
        assert!(command_for_grab(&client, "http://127.0.0.1:9", "k", &g, "").await.is_err());
        // Recorded numbers are used over the name.
        assert_eq!(grab_scope(&grab(None, Some(2), Some("[5]"), "Show.S09E01"), ""), eps(2, &[5]));
        // The torrent name is the last resort.
        assert_eq!(grab_scope(&grab(None, None, None, ""), "Show.S03E07.mkv"), eps(3, &[7]));
    }

    #[tokio::test]
    async fn a_record_of_another_episode_is_not_searched() {
        let (base, _) = sonarr(vec![ep(8, 8, true, "2020-01-01T00:00:00Z"), ep(9, 9, false, "2999-01-01T00:00:00Z"), ep(10, 10, false, "2999-01-01T00:00:00Z")], vec![]).await;
        let client = reqwest::Client::new();
        // The record was overwritten by episode 10's; the dropped torrent is episode 9.
        let g = grab(Some("[10]"), Some(4), Some("[10]"), "Good.Boys.S04E10.1080p.WEB");
        assert!(is_about_another(&g, "Good.Boys.S04E09.1080p.WEB.mkv"));
        let cmd = command_for_grab(&client, &base, "k", &g, "Good.Boys.S04E09.1080p.WEB.mkv").await.unwrap();
        assert_eq!(cmd, json!({"name": "EpisodeSearch", "episodeIds": [9]}));
        // Names that agree: Sonarr's own numbers win, even when they differ (scene numbering).
        let g = grab(Some("[10]"), Some(5), Some("[1]"), "Good.Boys.S04E09.1080p.WEB");
        let cmd = command_for_grab(&client, &base, "k", &g, "Good.Boys.S04E09.1080p.WEB.mkv").await.unwrap();
        assert_eq!(cmd["episodeIds"], json!([10]));
    }

    type Sent = std::sync::Arc<std::sync::Mutex<Vec<Value>>>;

    fn ep(id: i64, n: i64, has: bool, aired: &str) -> Value {
        json!({"id": id, "seasonNumber": 4, "episodeNumber": n, "hasFile": has, "monitored": false, "airDateUtc": aired,
            "episodeFile": if has { json!({"quality": {"quality": {"id": 3}}}) } else { Value::Null }})
    }

    /// A Sonarr with one season in 1080p WEB (3), these single episodes and these packs; what it's
    /// told to grab is kept.
    async fn sonarr_with(episodes: Vec<Value>, singles: Vec<Value>, packs: Vec<Value>) -> (String, Sent) {
        use axum::{extract::{Query, State}, routing::{get, post}, Json, Router};
        let sent = Sent::default();
        let found = move |Query(q): Query<std::collections::HashMap<String, String>>| async move { Json(if q.contains_key("episodeId") { singles } else { packs }) };
        let app = Router::new()
            .route("/api/v3/episode", get(move || async move { Json(episodes) }))
            .route("/api/v3/series/438", get(|| async { Json(json!({"qualityProfileId": 1})) }))
            .route("/api/v3/qualityprofile/1", get(|| async { Json(json!({"items": [{"quality": {"id": 5}}, {"quality": {"id": 3}}, {"quality": {"id": 7}}]})) }))
            .route("/api/v3/release", post(|State(s): State<Sent>, Json(b): Json<Value>| async move { s.lock().unwrap().push(b); Json(json!({})) }).get(found))
            .with_state(sent.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (base, sent)
    }

    async fn sonarr(episodes: Vec<Value>, packs: Vec<Value>) -> (String, Sent) {
        sonarr_with(episodes, vec![], packs).await
    }

    fn pack(title: &str, rejections: &[&str]) -> Value {
        json!({"title": title, "guid": title, "indexerId": 3, "fullSeason": true, "seasonNumber": 4, "mappedSeasonNumber": 4, "seasonNumbers": [4],
            "mappedSeriesId": 438, "downloadAllowed": true, "seeders": 5, "rejections": rejections, "quality": {"quality": {"id": 3}}, "languages": [{"id": 1}],
            "mappedEpisodeInfo": [{"id": 1}, {"id": 2}]})
    }

    const OLD: &str = "2020-01-01T00:00:00Z";

    #[tokio::test]
    async fn a_finished_season_the_library_has_needs_nothing() {
        let (base, _) = sonarr(vec![ep(1, 1, true, OLD), ep(2, 2, true, OLD)], vec![]).await;
        let g = grab(Some("[2]"), Some(4), Some("[2]"), "Good.Boys.S04E02.1080p");
        assert_eq!(replacement_for(&reqwest::Client::new(), &base, "k", &g, "Good.Boys.S04E02.1080p.mkv").await.unwrap(), Replacement::HaveSeason(4));
    }

    #[tokio::test]
    async fn a_season_still_airing_gets_the_episode_search() {
        let (base, _) = sonarr(vec![ep(1, 1, true, OLD), ep(2, 2, true, "2999-01-01T00:00:00Z")], vec![]).await;
        let g = grab(Some("[1]"), Some(4), Some("[1]"), "Good.Boys.S04E01.1080p");
        let r = replacement_for(&reqwest::Client::new(), &base, "k", &g, "Good.Boys.S04E01.1080p.mkv").await.unwrap();
        assert_eq!(r, Replacement::Search(json!({"name": "EpisodeSearch", "episodeIds": [1]})));
    }

    #[test]
    fn a_season_is_over_after_its_finale_or_a_quiet_month() {
        let now: DateTime<Utc> = "2026-12-20T00:00:00Z".parse().unwrap();
        let mut list = vec![ep(1, 1, true, "2026-12-01T00:00:00Z"), ep(2, 2, false, "2026-12-15T00:00:00Z")];
        assert_eq!(missing_from_finished(&list, 4, now), None);
        list[1]["finaleType"] = json!("midseason");
        assert_eq!(missing_from_finished(&list, 4, now), None);
        list[1]["finaleType"] = json!("season");
        assert_eq!(missing_from_finished(&list, 4, now), Some(vec![2]));
        assert_eq!(missing_from_finished(&[ep(1, 1, true, OLD), ep(2, 2, false, "2026-11-01T00:00:00Z")], 4, now), Some(vec![2]));
        assert_eq!(missing_from_finished(&[ep(1, 1, true, OLD), json!({"id": 2, "seasonNumber": 4, "hasFile": false})], 4, now), None, "no air date yet");
        assert_eq!(missing_from_finished(&[], 4, now), None);
    }

    fn gap(missing: &[i64]) -> SeasonGap {
        SeasonGap { series_id: 438, season: 4, missing: missing.to_vec() }
    }

    fn single(title: &str, rejections: &[&str]) -> Value {
        json!({"title": title, "guid": title, "indexerId": 3, "fullSeason": false, "downloadAllowed": true, "seeders": 2, "rejections": rejections})
    }

    const HAS_SOME: &str = "Season pack does not meet the upgrade criteria. Upgradable: 1/2 (50%), Mode: All, Threshold: 100%";

    #[tokio::test]
    async fn a_finished_season_with_a_hole_is_completed() {
        let (base, _) = sonarr(vec![ep(1, 1, true, OLD), ep(2, 2, false, OLD)], vec![]).await;
        let g = grab(Some("[1]"), Some(4), Some("[1]"), "Good.Boys.S04E01.1080p");
        let r = replacement_for(&reqwest::Client::new(), &base, "k", &g, "Good.Boys.S04E01.1080p").await.unwrap();
        assert_eq!(r, Replacement::CompleteSeason(gap(&[2])));
    }

    #[tokio::test]
    async fn an_episode_that_can_still_be_had_needs_no_pack() {
        let singles = vec![single("blocked", &["Release is blocklisted"]), single("Good.Boys.S04E02.1080p", &[])];
        let (base, sent) = sonarr_with(vec![], singles, vec![pack("Good.Boys.S04.1080p", &[HAS_SOME])]).await;
        complete_season(&reqwest::Client::new(), &base, "k", &gap(&[2])).await.unwrap();
        assert_eq!(*sent.lock().unwrap(), [json!({"guid": "Good.Boys.S04E02.1080p", "indexerId": 3})]);
    }

    #[tokio::test]
    async fn without_the_episode_the_whole_season_is_replaced_by_a_pack() {
        let mut two = pack("Good.Boys.S04-S05", &[]);
        two["seasonNumbers"] = json!([4, 5]);
        let mut sd = pack("Good.Boys.S04.480p", &[HAS_SOME]);
        sd["quality"]["quality"]["id"] = json!(5);
        let packs = vec![
            two,
            pack("blocklisted", &["Release is blocklisted"]),
            pack("queued", &["Existing file on disk meets quality cutoff: x", "Release in queue is of equal or higher preference: x"]),
            sd.clone(),
            pack("Good.Boys.S04.1080p", &[HAS_SOME]),
        ];
        let (base, sent) = sonarr(vec![ep(1, 1, true, OLD), ep(2, 2, false, OLD)], packs).await;
        let client = reqwest::Client::new();
        let said = complete_season(&client, &base, "k", &gap(&[2])).await.unwrap();
        assert!(said.contains("lacks 1 episode of season 4") && said.contains("Good.Boys.S04.1080p"), "{said}");
        assert_eq!(*sent.lock().unwrap(), [json!({"guid": "Good.Boys.S04.1080p", "indexerId": 3})]);

        // Only a worse one: the library's better files aren't up for replacing.
        let (base, sent) = sonarr(vec![ep(1, 1, true, OLD), ep(2, 2, false, OLD)], vec![sd]).await;
        let said = complete_season(&client, &base, "k", &gap(&[2])).await.unwrap();
        assert!(said.contains("only fills the gap"), "{said}");
        assert_eq!(sent.lock().unwrap()[0]["episodeIds"], json!([2]));
    }

    #[tokio::test]
    async fn nothing_to_be_had_is_said() {
        let (base, sent) = sonarr(vec![], vec![]).await;
        let said = complete_season(&reqwest::Client::new(), &base, "k", &gap(&[2])).await.unwrap();
        assert!(said.contains("no indexer has"), "{said}");
        assert!(sent.lock().unwrap().is_empty());
    }

    #[test]
    fn picks_the_matching_episode_ids() {
        let list = vec![
            json!({"id": 1, "seasonNumber": 39, "episodeNumber": 2}),
            json!({"id": 2, "seasonNumber": 39, "episodeNumber": 3}),
            json!({"id": 3, "seasonNumber": 38, "episodeNumber": 3}),
        ];
        assert_eq!(episode_ids_for(&list, 39, &[3]), vec![2]);
        assert!(episode_ids_for(&list, 40, &[3]).is_empty());
    }
}
