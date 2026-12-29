//! Puts a repaired download back in the library. The first import copied damaged data, so once the
//! fetcher has downloaded the bad pieces again, the Arr app replaces its file with the good one.
//!
//! Only a file of exactly the same size is replaced: that one came from this release. If the library
//! has anything else by now (an upgrade, or nothing), it's left alone. The Arr app does the replacing.

use super::{arr_for, arr_get, check_files, join_path, ImportTarget, Source};
use crate::config::{AppConfig, ArrApp};
use crate::db::Database;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// How long the copy may take to reach the Arr app (it may be synced from another place).
const TRIES: u32 = 288;
const RETRY: Duration = Duration::from_secs(300);
/// How long an import may take, and how often to look.
const LOOKS: u32 = 60;
const LOOK: Duration = Duration::from_secs(10);

/// What an Arr app's library holds of the title a download was for.
struct Library {
    app: ArrApp,
    base: String,
    key: String,
    title: String,
    id: i64,
    /// By movie or episode id: the file's own id and its size.
    files: HashMap<i64, (i64, i64)>,
}

impl Library {
    async fn find(config: &AppConfig, db: &Database, hash: &str, name: &str) -> Result<Self, String> {
        let grab = db.find_arr_grab_by_hash_or_name(hash, name).ok().flatten().ok_or("Conduit has no record of what it is")?;
        let (app, external) = match grab.item_type.as_str() {
            "movie" => (ArrApp::Radarr, grab.tmdb_id.map(|i| format!("/movie?tmdbId={i}"))),
            "series" => (ArrApp::Sonarr, grab.tvdb_id.map(|i| format!("/series?tvdbId={i}"))),
            _ => return Err("it isn't a movie or show".into()),
        };
        let (base, key) = arr_for(config, app, grab.zone_id.as_deref()).ok_or_else(|| format!("{} isn't configured", app.label()))?;
        let client = crate::api::shared_http_client();
        // Arr IDs in older records can be another instance's, so those come second.
        let mut item = Value::Null;
        if let Some(path) = external {
            item = arr_get(client, &base, &key, &path).await?.get(0).cloned().unwrap_or_default();
        }
        if item["id"].as_i64().is_none() {
            let stored = match app {
                ArrApp::Radarr => grab.movie_id.map(|i| format!("/movie/{i}")),
                _ => grab.series_id.map(|i| format!("/series/{i}")),
            };
            item = arr_get(client, &base, &key, &stored.ok_or("Conduit's record doesn't say which title it is")?).await?;
        }
        let id = item["id"].as_i64().ok_or("the Arr app doesn't have the title any more")?;
        let mut lib = Self { app, title: item["title"].as_str().unwrap_or(name).to_string(), base, key, id, files: HashMap::new() };
        lib.files = lib.read_files().await?;
        Ok(lib)
    }

    async fn read_files(&self) -> Result<HashMap<i64, (i64, i64)>, String> {
        let client = crate::api::shared_http_client();
        let (items, field) = match self.app {
            ArrApp::Radarr => (json!([arr_get(client, &self.base, &self.key, &format!("/movie/{}", self.id)).await?]), "movieFile"),
            _ => (arr_get(client, &self.base, &self.key, &format!("/episode?seriesId={}&includeEpisodeFile=true", self.id)).await?, "episodeFile"),
        };
        let file = |i: &Value| Some((i["id"].as_i64()?, (i[field]["id"].as_i64()?, i[field]["size"].as_i64()?)));
        Ok(items.as_array().into_iter().flatten().filter_map(file).collect())
    }

    /// The library files that came from a download with files of these sizes.
    fn files_matching(&self, sizes: &[i64]) -> HashSet<i64> {
        self.files.values().filter(|(_, size)| *size > 0 && sizes.contains(size)).map(|(id, _)| *id).collect()
    }
}

/// Whether the library still has files from this download.
pub async fn wanted(config: &AppConfig, db: &Database, hash: &str, name: &str, sizes: &[i64]) -> bool {
    !sizes.is_empty() && Library::find(config, db, hash, name).await.is_ok_and(|l| !l.files_matching(sizes).is_empty())
}

/// Has the Arr app replace its damaged files with the repaired ones the done script just copied to
/// `target_dir`. Waits for that copy to arrive. Returns what happened, in plain words.
pub async fn run(config: &AppConfig, db: &Database, hash: &str, name: &str, target_dir: &str, sizes: &[i64]) -> Result<String, String> {
    let mut why = String::new();
    for attempt in 0..TRIES {
        if attempt > 0 {
            tokio::time::sleep(RETRY).await;
        }
        match start(config, db, hash, name, target_dir, sizes).await {
            Ok((lib, replaced)) => return finish(&lib, &replaced, LOOKS, LOOK).await,
            Err(e) => why = e,
        }
    }
    Err(why)
}

/// Checks everything and starts the import. Returns the library as it was, and the files being replaced.
async fn start(config: &AppConfig, db: &Database, hash: &str, name: &str, target_dir: &str, sizes: &[i64]) -> Result<(Library, HashSet<i64>), String> {
    let lib = Library::find(config, db, hash, name).await?;
    let expected = lib.files_matching(sizes);
    let label = lib.app.label();
    if expected.is_empty() {
        return Err(format!("{label}'s library no longer has the file that came from this download"));
    }
    let zone = db.find_arr_grab_by_hash_or_name(hash, name).ok().flatten().and_then(|g| g.zone_id);
    let fetcher_path = join_path(target_dir, name);
    let path = config.download_client(lib.app, zone.as_deref()).map_or(fetcher_path.clone(), |d| d.map_path(&fetcher_path));
    let target = match lib.app {
        ArrApp::Radarr => ImportTarget { movie_id: Some(lib.id), ..Default::default() },
        _ => ImportTarget { series_id: Some(lib.id), ..Default::default() },
    };
    let client = crate::api::shared_http_client();
    let checked = check_files(&lib.base, &lib.key, lib.app, &Source::Path(path.clone()), &target, &lib.title).await?;
    let listed = arr_get(client, &lib.base, &lib.key, &format!("/manualimport?folder={}&filterExistingFiles=false", urlencoding::encode(&path))).await?;
    let size_of: HashMap<&str, i64> = listed.as_array().into_iter().flatten().filter_map(|f| Some((f["path"].as_str()?, f["size"].as_i64()?))).collect();

    let mut replaced = HashSet::new();
    let mut files = Vec::new();
    for e in checked.good.into_iter().chain(checked.not_upgrades.into_iter().map(|n| n.entry)) {
        let Some(size) = e["path"].as_str().and_then(|p| size_of.get(p)) else { continue };
        let ids: Vec<i64> = match lib.app {
            ArrApp::Radarr => vec![lib.id],
            _ => e["episodeIds"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect(),
        };
        let old: Vec<_> = ids.iter().map(|i| lib.files.get(i)).collect();
        if !old.is_empty() && old.iter().all(|f| f.is_some_and(|(_, s)| s == size)) {
            replaced.extend(old.into_iter().flatten().map(|(id, _)| *id));
            files.push(e);
        }
    }
    // A sync may still be bringing files over.
    if !expected.is_subset(&replaced) {
        let more = if checked.problems.is_empty() { String::new() } else { format!(": {}", checked.problems.join("; ")) };
        return Err(format!("{label} can use {} of the {} repaired files{more}", replaced.len(), expected.len()));
    }
    let res = client
        .post(format!("{}/command", lib.base))
        .header("X-Api-Key", &lib.key)
        .json(&json!({ "name": "ManualImport", "importMode": "auto", "files": files }))
        .send()
        .await
        .map_err(|e| crate::net::error_text(&e))?;
    if !res.status().is_success() {
        return Err(format!("{label} refused the import (HTTP {})", res.status()));
    }
    Ok((lib, replaced))
}

/// Waits until the Arr app has put new files in place of the old ones.
async fn finish(lib: &Library, replaced: &HashSet<i64>, looks: u32, every: Duration) -> Result<String, String> {
    let label = lib.app.label();
    for _ in 0..looks {
        tokio::time::sleep(every).await;
        let Ok(now) = lib.read_files().await else { continue };
        let still: HashSet<i64> = now.values().map(|(id, _)| *id).collect();
        if lib.files.keys().all(|k| now.contains_key(k)) && replaced.is_disjoint(&still) {
            return Ok(format!("{label} replaced its damaged copy of {} with the repaired one", lib.title));
        }
    }
    Err(format!("{label} was asked to replace its copy of {}, but hasn't", lib.title))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::State, routing::get, Json, Router};
    use std::sync::{Arc, Mutex};

    type Sent = Arc<Mutex<Vec<Value>>>;

    /// A Radarr whose library has a file of `library` bytes, and which sees one of `queued` bytes in
    /// the queue folder. An import gives the movie a new file.
    async fn radarr(library: i64, queued: i64) -> (tempfile::TempDir, Database, AppConfig, Sent) {
        let sent = Sent::default();
        let movie = move |State(s): State<Sent>| async move {
            let file = 50 + s.lock().unwrap().len() as i64;
            Json(json!({"id": 7, "title": "Barkfast Club", "movieFile": {"id": file, "size": library}}))
        };
        let file = json!({"path": "/queue/movieQueue/Barkfast.1985.mkv", "name": "Barkfast.1985", "size": queued, "quality": {"quality": {"id": 6}}, "rejections": []});
        let list = json!([file]);
        let recheck = list.clone();
        let app = Router::new()
            .route("/api/v3/movie", get(|| async { Json(json!([{"id": 7, "title": "Barkfast Club"}])) }))
            .route("/api/v3/movie/7", get(movie))
            .route("/api/v3/manualimport", get(move || async move { Json(list) }).post(move || async move { Json(recheck) }))
            .route("/api/v3/command", axum::routing::post(|State(s): State<Sent>, Json(b): Json<Value>| async move { s.lock().unwrap().push(b); Json(json!({})) }))
            .with_state(sent.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut c = AppConfig::default();
        c.radarr.primary = Some(serde_json::from_value(json!({"name": "Radarr", "base_url": url, "api_key": "k"})).unwrap());
        c.radarr.enabled = true;
        let dir = tempfile::tempdir().unwrap();
        let db = Database::init(dir.path().join("t.db"), Some("secret")).unwrap();
        let grab = crate::db::ArrGrabRecord {
            id: "g".into(),
            item_type: "movie".into(),
            scene_name: "Barkfast.1985.mkv".into(),
            release_title: "Barkfast.1985".into(),
            tmdb_id: Some(9),
            download_id: Some("ab".repeat(20)),
            status: "imported".into(),
            ..blank_grab()
        };
        db.save_arr_grab(&grab).unwrap();
        (dir, db, c, sent)
    }

    fn blank_grab() -> crate::db::ArrGrabRecord {
        let now = chrono::Utc::now().to_rfc3339();
        serde_json::from_value(json!({
            "id": "", "scene_name": "", "release_title": "", "event_type": "Grab", "item_type": "", "status": "", "re_searched": false,
            "re_search_count": 0, "payload_json": "{}", "created_at": now, "updated_at": now
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn the_same_release_is_replaced_in_the_library() {
        let (_d, db, c, sent) = radarr(5000, 5000).await;
        let hash = "ab".repeat(20);
        assert!(wanted(&c, &db, &hash, "Barkfast.1985.mkv", &[5000, 10]).await);
        let (lib, replaced) = start(&c, &db, &hash, "Barkfast.1985.mkv", "/queue/movieQueue/", &[5000, 10]).await.unwrap();
        assert_eq!(sent.lock().unwrap()[0]["files"][0]["movieId"], json!(7));
        let said = finish(&lib, &replaced, 3, Duration::from_millis(5)).await.unwrap();
        assert!(said.contains("Barkfast Club"), "{said}");
    }

    #[tokio::test]
    async fn another_file_in_the_library_is_left_alone() {
        let (_d, db, c, sent) = radarr(9000, 5000).await;
        let hash = "ab".repeat(20);
        assert!(!wanted(&c, &db, &hash, "Barkfast.1985.mkv", &[5000]).await);
        assert!(start(&c, &db, &hash, "Barkfast.1985.mkv", "/queue/movieQueue/", &[5000]).await.is_err());
        assert!(sent.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_copy_that_is_still_arriving_is_waited_for() {
        let (_d, db, c, sent) = radarr(5000, 1200).await;
        let why = start(&c, &db, &"ab".repeat(20), "Barkfast.1985.mkv", "/queue/movieQueue/", &[5000]).await.err().unwrap();
        assert!(why.contains("0 of the 1"), "{why}");
        assert!(sent.lock().unwrap().is_empty());
    }
}
