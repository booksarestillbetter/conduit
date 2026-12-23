//! Looks at every grab for a quality nobody expects: 4K going to the regular library, a file far
//! bigger than usual for its length, or a new title on another quality profile than the rest of
//! the library. It tells at grab time, so the download can still be stopped. It never stops one.

use crate::auth::AppState;
use crate::config::{AppConfig, ArrApp, QualityWatchConfig};
use crate::db::{Database, NewNotice, PastGrab};
use crate::dlclient::{self, intake, Instance};
use serde_json::Value;

pub const PREFIX: &str = "quality:";
/// Fewer earlier grabs than this say nothing about what's usual.
const MIN_SAMPLES: usize = 10;
/// A profile counts as the usual one when at least this share of the library has it.
const USUAL_SHARE: f64 = 0.6;
/// Small files aren't worth a notice, however big they are for their length.
const MIN_SIZE: i64 = 4_000_000_000;

/// The picture height a release name or quality says. "UHD" alone isn't enough when it also gives
/// a height: a 1080p encode of a UHD disc is 1080p.
fn height(text: &str) -> Option<u32> {
    let text = text.to_lowercase();
    [2160, 1080, 720, 576, 480]
        .into_iter()
        .find(|h| text.contains(&h.to_string()))
        .or_else(|| text.split(|c: char| !c.is_alphanumeric()).any(|w| w == "4k" || w == "uhd").then_some(2160))
}

fn gb(bytes: f64) -> String {
    format!("{:.1} GB", bytes / 1e9)
}

/// A zone with its own instance of this app that's named for 4K, so 4K belongs there.
fn zone_for_4k(config: &AppConfig, app: ArrApp) -> Option<&str> {
    config
        .zones
        .iter()
        .filter(|z| z.arr(app).is_some())
        .find(|z| height(&format!("{} {}", z.id, z.name)) == Some(2160))
        .map(|z| z.name.as_str())
}

/// What's known about a grab when it's judged.
struct Grab<'a> {
    label: &'a str,
    height: Option<u32>,
    size: i64,
    /// Minutes it plays in all, when the Arr app knows.
    minutes: Option<i64>,
    /// Release names grabbed for the same title before.
    before: &'a [String],
    /// Its quality profile, and the one most of the library has.
    profile: Option<(String, String)>,
    /// (height, bytes per minute) of earlier grabs.
    usual: &'a [(u32, f64)],
}

fn surprises(c: &QualityWatchConfig, zone_4k: Option<&str>, g: &Grab) -> Vec<String> {
    let mut out = Vec::new();
    if let (true, Some(zone), Some(2160)) = (c.uhd_in_regular, zone_4k, g.height) {
        // A title that gets 4K here all the time is meant to.
        if !g.before.iter().any(|r| height(r) == Some(2160)) {
            out.push(format!("It's 4K, and {} is the regular library ({zone} is the one for 4K).", g.label));
        }
    }
    if let Some((mine, usual)) = g.profile.as_ref().filter(|_| c.odd_profile && g.before.is_empty()) {
        out.push(format!("Its quality profile is \"{mine}\", and most of {} uses \"{usual}\".", g.label));
    }
    if let (true, Some(minutes), Some(h)) = (c.size_factor > 0.0 && g.size >= MIN_SIZE, g.minutes.filter(|m| *m > 0), g.height) {
        let mut rates: Vec<f64> = g.usual.iter().filter(|(x, _)| *x == h).map(|(_, r)| *r).collect();
        if rates.len() >= MIN_SAMPLES {
            rates.sort_by(f64::total_cmp);
            let normal = rates[rates.len() / 2] * minutes as f64;
            if g.size as f64 >= normal * c.size_factor {
                out.push(format!("It's {}, and {h}p of this length is usually about {} here.", gb(g.size as f64), gb(normal)));
            }
        }
    }
    out
}

/// Where a title's notices are kept, so a newer grab of it replaces the older one's.
fn key_for(app: ArrApp, zone: Option<&str>, item: i64) -> String {
    format!("{PREFIX}{}:{}:{item}:", app.key(), zone.unwrap_or_default())
}

/// Called for every Sonarr/Radarr webhook. The check itself runs in the background.
pub fn on_arr_event(state: &AppState, app: ArrApp, zone: Option<&str>, event: &str, payload: &Value) {
    if app == ArrApp::Lidarr {
        return;
    }
    if event.eq_ignore_ascii_case("MovieDelete") {
        if let Some(id) = payload["movie"]["id"].as_i64() {
            let _ = state.db.notices_sync(&key_for(app, zone, id), &[]);
        }
    }
    if !event.eq_ignore_ascii_case("Grab") {
        return;
    }
    let (state, inst, payload) = (state.clone(), Instance { app, zone: zone.map(str::to_string) }, payload.clone());
    tokio::spawn(async move {
        let config = state.config.get().await;
        let opened = check(&config, &state.db, &inst, &payload).await;
        super::attention::tell(&config, opened);
    });
}

pub async fn check(config: &AppConfig, db: &Database, inst: &Instance, p: &Value) -> Vec<NewNotice> {
    let c = &config.quality_watch;
    let Some(w) = super::grab_watch::from_grab(inst.app, inst.zone.as_deref(), p, chrono::Utc::now()).filter(|_| c.enabled) else { return vec![] };
    let owner = w.parent_id.unwrap_or(w.items[0].id);
    let download = w.download_id.clone().unwrap_or_default();
    let label = inst.label(config);
    let zone = inst.zone.as_deref();

    let item = dlclient::library_entry(config, inst, owner).await;
    let library = intake::library(config, inst).await.unwrap_or_default();
    let runtimes: std::collections::HashMap<i64, i64> = library.iter().filter_map(|i| Some((i.id, i.runtime.filter(|r| *r > 0)?))).collect();
    let past: Vec<PastGrab> = db.past_grabs(inst.item_type(), zone, &download, 1000).unwrap_or_default();
    let usual: Vec<(u32, f64)> = past.iter().filter_map(|g| Some((height(&g.release)?, g.size as f64 / (runtimes.get(&g.item)? * g.episodes) as f64))).collect();

    let profile = async {
        let mine = item.as_ref()?.quality_profile_id?;
        let ids: Vec<i64> = library.iter().filter_map(|i| i.quality_profile_id).collect();
        let usual = intake::most_common(ids.iter().copied())?;
        let share = ids.iter().filter(|i| **i == usual).count() as f64 / ids.len() as f64;
        if mine == usual || share < USUAL_SHARE || ids.len() < MIN_SAMPLES {
            return None;
        }
        let names = dlclient::quality_profiles(config, inst).await?;
        let name = |id: i64| names.iter().find(|p| p.id == id).map(|p| p.name.clone());
        Some((name(mine)?, name(usual)?))
    }
    .await;

    let release = &p["release"];
    let grab = Grab {
        label: &label,
        height: height(&format!("{} {}", release["quality"].as_str().unwrap_or_default(), w.release)),
        size: release["size"].as_i64().unwrap_or(0),
        minutes: item.as_ref().and_then(|i| i.runtime).map(|r| r * w.items.len() as i64),
        before: &db.releases_before(inst.item_type(), zone, owner, &download).unwrap_or_default(),
        profile,
        usual: &usual,
    };
    let why = surprises(c, zone_for_4k(config, inst.app).filter(|_| zone.is_none()), &grab);
    let notices: Vec<NewNotice> = (!why.is_empty())
        .then(|| NewNotice {
            key: format!("{}{}", key_for(inst.app, zone, w.items[0].id), download.to_lowercase()),
            kind: "quality".into(),
            title: w.title.clone(),
            message: format!("{} If that's not what you want, remove it from {label}'s queue. Otherwise dismiss this.", why.join(" ")),
            target: w.download_id.clone(),
            app: Some(w.app.clone()),
            zone_id: w.zone_id.clone(),
        })
        .into_iter()
        .collect();
    db.notices_sync(&key_for(inst.app, zone, w.items[0].id), &notices).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grab<'a>(before: &'a [String], usual: &'a [(u32, f64)]) -> Grab<'a> {
        Grab { label: "Radarr", height: Some(1080), size: 6_000_000_000, minutes: Some(100), before, profile: None, usual }
    }

    #[test]
    fn heights_are_read_from_names() {
        assert_eq!(height("Some.Movie.2020.1080p.UHD.BluRay"), Some(1080));
        assert_eq!(height("WEBDL-2160p"), Some(2160));
        assert_eq!(height("Some Movie 4K HDR"), Some(2160));
        assert_eq!(height("4K Library"), Some(2160));
        assert_eq!(height("Some.Movie.DVDRip"), None);
    }

    #[test]
    fn four_k_in_the_regular_library_is_told_once_per_title() {
        let c = QualityWatchConfig::default();
        let g = Grab { height: Some(2160), ..grab(&[], &[]) };
        assert_eq!(surprises(&c, Some("4K Library"), &g).len(), 1);
        assert!(surprises(&c, None, &g).is_empty(), "there's no 4K library to put it in");
        let before = ["Show.S01E01.2160p".to_string()];
        assert!(surprises(&c, Some("4K Library"), &Grab { height: Some(2160), ..grab(&before, &[]) }).is_empty());
        assert!(surprises(&QualityWatchConfig { uhd_in_regular: false, ..c }, Some("4K Library"), &g).is_empty());
    }

    #[test]
    fn size_is_compared_with_the_same_quality_and_length() {
        let c = QualityWatchConfig::default();
        // Usually 20 MB a minute: 2 GB for this one.
        let usual = vec![(1080, 20e6); 10];
        assert_eq!(surprises(&c, None, &grab(&[], &usual)).len(), 1);
        assert!(surprises(&c, None, &grab(&[], &usual[..5])).is_empty(), "too few to know");
        assert!(surprises(&c, None, &grab(&[], &[(2160, 20e6); 10])).is_empty(), "other quality");
        assert!(surprises(&c, None, &Grab { minutes: Some(200), ..grab(&[], &usual) }).is_empty(), "long, so big is fine");
        assert!(surprises(&c, None, &Grab { minutes: None, ..grab(&[], &usual) }).is_empty());
        assert!(surprises(&QualityWatchConfig { size_factor: 0.0, ..c }, None, &grab(&[], &usual)).is_empty());
    }

    #[test]
    fn another_profile_is_told_only_for_a_new_title() {
        let c = QualityWatchConfig::default();
        let profile = Some(("Any".to_string(), "Regular HD".to_string()));
        assert!(surprises(&c, None, &Grab { profile: profile.clone(), ..grab(&[], &[]) })[0].contains("\"Any\""));
        assert!(surprises(&c, None, &Grab { profile, ..grab(&["Some.Movie.720p".to_string()], &[]) }).is_empty());
    }

    /// Through Radarr and the database: what it asks, and that a newer grab replaces the notice.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_surprise_lasts_until_another_grab_of_the_title() {
        use axum::{routing::get, Json, Router};
        use serde_json::json;
        let library: Vec<Value> = (1..=20).map(|i| json!({"id": i, "title": format!("M{i}"), "qualityProfileId": if i == 20 { 1 } else { 4 }, "runtime": 100})).collect();
        let app = Router::new()
            .route("/api/v3/movie", get(move || async move { Json(library) }))
            .route("/api/v3/movie/{id}", get(|| async { Json(json!({"id": 20, "title": "M20", "qualityProfileId": 1, "runtime": 100})) }))
            .route("/api/v3/qualityprofile", get(|| async { Json(json!([{"id": 1, "name": "Any"}, {"id": 4, "name": "Regular HD"}])) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let node = |u: &str| crate::config::ArrNodeConfig { name: "R".into(), base_url: u.into(), api_key: "k".into(), ..Default::default() };
        let mut config = AppConfig::default();
        config.radarr.enabled = true;
        config.radarr.primary = Some(node(&url));
        config.zones = vec![crate::config::ZoneConfig { id: "uhd".into(), name: "Big Screen".into(), radarr: Some(node("http://127.0.0.1:9")), ..Default::default() }];
        let dir = tempfile::TempDir::new().unwrap();
        let db = Database::init(dir.path().join("t.db"), Some("secret")).unwrap();
        let inst = Instance { app: ArrApp::Radarr, zone: None };
        let grab = |id: i64, hash: &str, release: &str| json!({
            "movie": {"id": id, "title": "Some Movie", "year": 2020}, "downloadId": hash,
            "release": {"releaseTitle": release, "quality": "", "size": 30_000_000_000i64}
        });

        let first = grab(20, &"a".repeat(40), "Some.Movie.2160p");
        let opened = check(&config, &db, &inst, &first).await;
        assert_eq!(opened.len(), 1);
        assert!(opened[0].message.contains("(Big Screen is the one for 4K)") && opened[0].message.contains("\"Any\""), "{}", opened[0].message);
        // The same webhook again doesn't bring back a dismissed one.
        db.notice_dismiss(db.notices_open().unwrap()[0].id).unwrap();
        assert!(check(&config, &db, &inst, &first).await.is_empty());
        assert_eq!(check(&config, &db, &inst, &grab(20, &"b".repeat(40), "Some.Movie.2160p.v2")).await.len(), 1);
        // Another movie leaves it alone; a normal grab of this one ends it.
        config.quality_watch.odd_profile = false;
        assert!(check(&config, &db, &inst, &grab(2, &"c".repeat(40), "Other.1080p")).await.is_empty());
        assert_eq!(db.notices_open().unwrap().len(), 1);
        check(&config, &db, &inst, &grab(20, &"d".repeat(40), "Some.Movie.1080p")).await;
        assert!(db.notices_open().unwrap().is_empty());
        config.quality_watch.enabled = false;
        assert!(check(&config, &db, &inst, &first).await.is_empty());
    }
}
