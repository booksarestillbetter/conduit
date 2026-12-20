// src/engines/sonarr_search.rs
//! Which Sonarr search to run for one grab.
//!
//! A replacement search must stay as narrow as the release it replaces. Sonarr's `SeriesSearch`
//! searches every monitored episode the show is missing, so asking it to replace one episode
//! could grab a dozen old season packs. Conduit never sends it: it searches the grab's episodes,
//! or its season for a season pack, or nothing.

use crate::db::ArrGrabRecord;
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
    if !ids.is_empty() {
        return Ok(json!({ "name": "EpisodeSearch", "episodeIds": ids }));
    }
    let Some(series_id) = grab.series_id else {
        return Err("no Sonarr series is recorded for this grab".into());
    };
    let Some(scope) = grab_scope(grab, torrent_name) else {
        return Err("couldn't tell which season or episodes the release covered".into());
    };
    match scope {
        ReleaseScope::Season(season) => Ok(json!({ "name": "SeasonSearch", "seriesId": series_id, "seasonNumber": season })),
        ReleaseScope::Episodes { season, episodes } => {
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
            let list: Vec<Value> = res.json().await.map_err(|e| format!("couldn't read Sonarr's episode list: {e}"))?;
            let ids = episode_ids_for(&list, season, &episodes);
            if ids.is_empty() {
                return Err(format!("Sonarr has no S{season:02} episodes {episodes:?} for this series"));
            }
            Ok(json!({ "name": "EpisodeSearch", "episodeIds": ids }))
        }
    }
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
