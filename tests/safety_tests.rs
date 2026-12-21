// tests/safety_tests.rs
//! Regression tests for the 2026-12-18 audit's data-loss and lock-out fixes.
use conduit::db::{ArrGrabRecord, Database};
use serde_json::{json, Value};
use tempfile::TempDir;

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

/// The purge used to ignore everything but `app`, so purging one zone's view wiped every zone.
#[test]
fn purge_removes_only_what_the_filters_show() {
    let dir = TempDir::new().unwrap();
    let db = Database::init(dir.path().join("t.db"), Some("secret-key-123456")).unwrap();
    db.save_arr_grab(&record("g1", "movie", "Alpha", json!({"movie_id": 1}))).unwrap();
    db.save_arr_grab(&record("z1", "movie", "Bravo", json!({"movie_id": 2, "zone_id": "4K"}))).unwrap();
    db.save_arr_grab(&record("z2", "movie", "Charlie", json!({"movie_id": 3, "zone_id": "4K", "status": "imported"}))).unwrap();
    db.save_arr_grab(&record("s1", "series", "Delta", json!({"series_id": 4, "zone_id": "4K"}))).unwrap();

    // One zone, one status, one app.
    assert_eq!(db.purge_arr_grabs(Some("radarr"), Some("imported"), None, Some("4K")).unwrap(), 1);
    assert!(db.get_arr_grab_by_id("z2").unwrap().is_none());
    for id in ["g1", "z1", "s1"] {
        assert!(db.get_arr_grab_by_id(id).unwrap().is_some(), "{id} must survive");
    }

    // Search text.
    assert_eq!(db.purge_arr_grabs(None, None, Some("Bravo"), None).unwrap(), 1);
    assert!(db.get_arr_grab_by_id("g1").unwrap().is_some());

    // No filters: everything.
    assert_eq!(db.purge_arr_grabs(None, None, None, None).unwrap(), 2);
}

/// Changing the key must leave a database that opens with the saved key after a restart.
#[test]
fn rekey_saves_the_trimmed_key_privately_and_reopens() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("db.sqlite");
    {
        let db = Database::init(&path, Some("first-key-1234567890")).unwrap();
        db.create_user("admin", "hash", true).unwrap();
        assert!(db.rekey("short").is_err());
        db.rekey("  second-key-1234567890 \n").unwrap();
        db.create_user("after", "hash", false).unwrap();
        // Reads go through the read connections, which must have been reopened with the new key.
        assert_eq!(db.get_user_count().unwrap(), 2);
        assert!(db.get_user_by_username("after").unwrap().is_some());
    }
    let saved = std::fs::read_to_string(path.with_extension("key")).unwrap();
    assert_eq!(saved, "second-key-1234567890");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path.with_extension("key")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert!(!path.with_extension("key.new").exists());

    let db = Database::init(&path, Some(saved.trim())).unwrap();
    assert_eq!(db.get_user_count().unwrap(), 2);
    assert!(Database::init(&path, Some("first-key-1234567890")).and_then(|d| d.get_user_count()).is_err());
}

/// When the key comes from the environment, changing it from the API can't stick.
#[test]
fn rekey_is_refused_when_the_key_is_pinned() {
    let dir = TempDir::new().unwrap();
    let db = Database::init(dir.path().join("db.sqlite"), Some("env-key-1234567890")).unwrap();
    db.set_key_pinned(true);
    assert!(db.rekey("another-key-1234567890").is_err());
    assert!(!dir.path().join("db.key").exists());
}

/// An empty key used to give a silently unencrypted database.
#[test]
fn empty_key_is_refused() {
    let dir = TempDir::new().unwrap();
    assert!(Database::init(dir.path().join("db.sqlite"), Some("")).is_err());
    assert!(Database::init(dir.path().join("db2.sqlite"), Some("   ")).is_err());
}

/// Only one first-run setup can win, even when several arrive at once.
#[test]
fn only_one_first_admin() {
    let dir = TempDir::new().unwrap();
    let db = Database::init(dir.path().join("db.sqlite"), Some("setup-key-1234567890")).unwrap();
    let handles: Vec<_> = (0..8)
        .map(|i| {
            let db = db.clone();
            std::thread::spawn(move || db.create_first_admin(&format!("admin{i}"), "hash").unwrap().is_some())
        })
        .collect();
    let winners = handles.into_iter().map(|h| h.join().unwrap()).filter(|w| *w).count();
    assert_eq!(winners, 1);
    assert_eq!(db.get_user_count().unwrap(), 1);
}

/// Reads run on their own connections alongside the writer, from many threads at once, and
/// always see what was committed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reads_and_writes_run_together_on_a_multi_threaded_runtime() {
    let dir = TempDir::new().unwrap();
    let db = Database::init(dir.path().join("db.sqlite"), Some("pool-key-1234567890")).unwrap();
    let mut tasks = Vec::new();
    for i in 0..8 {
        let db = db.clone();
        tasks.push(tokio::spawn(async move {
            for j in 0..25 {
                db.log_event("test", "info", &format!("event {i}-{j}"), None).unwrap();
                assert!(!db.get_event_logs(5).unwrap().is_empty());
            }
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    assert_eq!(db.search_event_logs(None, Some("test"), None, 1000).unwrap().len(), 200);
}
