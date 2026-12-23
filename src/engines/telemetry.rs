// src/engines/telemetry.rs
//! Computes the always-on cluster telemetry snapshot (aggregate stats + grab-enriched torrent
//! list) once per tick and publishes it on the `telemetry` WebSocket topic.
//!
//! Previously every connected WebSocket client ran its own 1s timer and recomputed this
//! snapshot independently — cloning the full torrent list and re-running the grab-map
//! hash/name/stem matching loop over every torrent, once per connection, for an identical
//! result each time. With N connected clients (browser tabs, the mobile app, a second admin)
//! and M torrents that was O(N·M) work per second for data that's the same for everyone. This
//! engine computes it exactly once; `api::ws::handle_socket` just forwards the published event
//! to each connection unconditionally (see `events::TOPIC_TELEMETRY`).

use super::registry::TaskHandle;
use crate::db::Database;
use crate::events::{self, EventBus, TOPIC_TELEMETRY};
use crate::fetcher::FetcherPool;
use std::sync::Arc;
use std::time::Duration;

/// The torrent list as clients see it: matched to its grab, tracker passkeys removed.
fn enriched_torrents(pool: &FetcherPool, db: &Database) -> Vec<crate::fetcher::models::UnifiedTorrent> {
    let mut torrents = pool.get_torrents(None, None, None);
    let grab_map = db.get_arr_grabs_lookup_map();
    let mut redact_cache = std::collections::HashMap::new();
    for t in &mut torrents {
        if let Some(grab) = Database::match_grab_in_map(&grab_map, &t.hash_string, &t.name) {
            t.arr_grab = Some(grab.clone());
        }
        // This stream goes to every signed-in user, so tracker passkeys are never in it.
        t.redact_trackers_cached(&mut redact_cache);
    }
    torrents
}

/// The full snapshot: `{"type":"telemetry","stats":..,"torrents":[every torrent]}`. Sent to a
/// connection when it opens, and again when it falls behind. After that it gets deltas.
pub fn full_snapshot_frame(pool: &FetcherPool, db: &Database) -> String {
    let stats = pool.get_aggregate_stats();
    let torrents = enriched_torrents(pool, db);
    serde_json::to_string(&serde_json::json!({
        "type": "telemetry",
        "stats": stats,
        "torrents": torrents,
    }))
    .unwrap_or_default()
}

/// Remembers what each torrent looked like at the last tick, to send only what changed.
#[derive(Default)]
struct DeltaState {
    last: std::collections::HashMap<String, u64>,
    /// Reused for every torrent's JSON, so a quiet tick allocates almost nothing.
    buf: Vec<u8>,
    /// `(pool_generation, grab_cache_generation)` of the last full torrent diff.
    last_gen: Option<(u64, u64)>,
}

fn fingerprint(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

impl DeltaState {
    /// Emits a `telemetry_delta` frame carrying only updated stats when neither the fetcher
    /// pool nor the grab lookup cache changed since the previous tick.
    fn stats_only_frame(&self, stats: &impl serde::Serialize) -> String {
        format!(
            r#"{{"type":"telemetry_delta","stats":{},"changed":[],"removed":[]}}"#,
            serde_json::to_string(stats).unwrap_or_else(|_| "null".into()),
        )
    }

    /// Runs `frame` only when `(pool_gen, grab_gen)` changed; otherwise emits `stats_only_frame`
    /// without visiting or serializing any torrents.
    fn frame_for_gen(
        &mut self,
        gen: (u64, u64),
        stats: &impl serde::Serialize,
        torrents: impl FnOnce(&mut dyn FnMut(&crate::fetcher::models::UnifiedTorrent)),
    ) -> String {
        if self.last_gen == Some(gen) {
            return self.stats_only_frame(stats);
        }
        let frame = self.frame(stats, torrents);
        self.last_gen = Some(gen);
        frame
    }

    /// `{"type":"telemetry_delta","stats":..,"changed":[whole torrents],"removed":[compound ids]}`.
    /// A changed torrent is sent whole, so a client never has to combine field-level changes.
    /// `torrents` visits each torrent once, already enriched and redacted.
    fn frame(&mut self, stats: &impl serde::Serialize, torrents: impl FnOnce(&mut dyn FnMut(&crate::fetcher::models::UnifiedTorrent))) -> String {
        let mut next = std::collections::HashMap::with_capacity(self.last.len());
        let mut changed: Vec<u8> = Vec::new();
        let buf = &mut self.buf;
        let last = &self.last;
        torrents(&mut |t| {
            buf.clear();
            if serde_json::to_writer(&mut *buf, t).is_err() {
                return;
            }
            let fp = fingerprint(buf);
            if last.get(&t.compound_id) != Some(&fp) {
                if !changed.is_empty() {
                    changed.push(b',');
                }
                changed.extend_from_slice(buf);
            }
            next.insert(t.compound_id.clone(), fp);
        });
        let mut removed: Vec<&String> = self.last.keys().filter(|k| !next.contains_key(*k)).collect();
        removed.sort();
        let frame = format!(
            r#"{{"type":"telemetry_delta","stats":{},"changed":[{}],"removed":{}}}"#,
            serde_json::to_string(stats).unwrap_or_else(|_| "null".into()),
            // Only whole serde_json outputs were appended, so this is valid UTF-8.
            String::from_utf8_lossy(&changed),
            serde_json::to_string(&removed).unwrap_or_else(|_| "[]".into()),
        );
        self.last = next;
        // Don't hold on to one unusually large torrent's buffer forever.
        self.buf.shrink_to(64 * 1024);
        frame
    }
}

/// Visits every torrent as clients see it (matched to its grab, passkeys removed), one at a
/// time, so the full list is never copied.
fn visit_enriched(pool: &FetcherPool, db: &Database, f: &mut dyn FnMut(&crate::fetcher::models::UnifiedTorrent)) {
    let grab_map = db.get_arr_grabs_lookup_map();
    let mut redact_cache = std::collections::HashMap::new();
    pool.for_each_torrent(|t| {
        let mut t = t.clone();
        if let Some(grab) = Database::match_grab_in_map(&grab_map, &t.hash_string, &t.name) {
            t.arr_grab = Some(grab.clone());
        }
        t.redact_trackers_cached(&mut redact_cache);
        f(&t);
    });
}

/// The stats for a delta: the 5-minute chart history (300 points, ~200 KB with the top
/// torrents) went out with the full snapshot, so a delta carries only the newest point as
/// `bandwidth_latest` and the client appends it.
fn delta_stats(mut stats: crate::fetcher::models::AggregateStats) -> serde_json::Value {
    let latest = stats.bandwidth_history.pop();
    stats.bandwidth_history = Vec::new();
    let mut v = serde_json::to_value(&stats).unwrap_or(serde_json::Value::Null);
    if let serde_json::Value::Object(map) = &mut v {
        map.remove("bandwidth_history");
        map.insert("bandwidth_latest".into(), serde_json::to_value(latest).unwrap_or(serde_json::Value::Null));
    }
    v
}

pub async fn run_telemetry_publisher(pool: Arc<FetcherPool>, db: Database, bus: EventBus, handle: TaskHandle) {
    let mut state = DeltaState::default();
    loop {
        if bus.receiver_count() > 0 {
            let stats = delta_stats(pool.get_aggregate_stats_recent(1));
            let gen = (pool.generation(), db.grab_cache_generation());
            let frame = state.frame_for_gen(gen, &stats, |f| visit_enriched(&pool, &db, f));
            events::publish_frame(&bus, TOPIC_TELEMETRY, frame);
        } else {
            // Nobody listening: the next listener starts from a full snapshot anyway.
            state = DeltaState::default();
        }
        super::registry::heartbeat_sleep(&handle, Duration::from_secs(1)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn torrent(id: &str, rate: i64) -> crate::fetcher::models::UnifiedTorrent {
        let (node, num) = id.split_once(':').unwrap();
        let raw: crate::fetcher::models::Torrent = serde_json::from_value(serde_json::json!({
            "id": num.parse::<i64>().unwrap(),
            "name": "x",
            "hashString": format!("{num:0>40}"),
            "rateDownload": rate,
        }))
        .unwrap();
        crate::fetcher::models::UnifiedTorrent::from_torrent(node, raw)
    }

    fn list(ts: Vec<crate::fetcher::models::UnifiedTorrent>) -> impl FnOnce(&mut dyn FnMut(&crate::fetcher::models::UnifiedTorrent)) {
        move |f| ts.iter().for_each(f)
    }

    #[test]
    fn deltas_carry_only_changed_and_removed_torrents() {
        let mut st = DeltaState::default();
        let v = |f: String| serde_json::from_str::<serde_json::Value>(&f).unwrap();
        let first = v(st.frame(&1, list(vec![torrent("a:1", 0), torrent("a:2", 0)])));
        assert_eq!(first["changed"].as_array().unwrap().len(), 2);
        let quiet = v(st.frame(&1, list(vec![torrent("a:1", 0), torrent("a:2", 0)])));
        assert_eq!(quiet["changed"].as_array().unwrap().len(), 0);
        let moved = v(st.frame(&1, list(vec![torrent("a:1", 500)])));
        assert_eq!(moved["changed"][0]["compound_id"], "a:1");
        assert_eq!(moved["removed"], serde_json::json!(["a:2"]));
        assert_eq!(moved["type"], "telemetry_delta");
    }

    #[test]
    fn unchanged_generation_skips_visiting_torrents() {
        let mut st = DeltaState::default();
        let v = |f: String| serde_json::from_str::<serde_json::Value>(&f).unwrap();
        let mut visits = 0usize;
        let first = v(st.frame_for_gen((1, 1), &1, |f| {
            visits += 1;
            f(&torrent("a:1", 0));
        }));
        assert_eq!(visits, 1);
        assert_eq!(first["changed"].as_array().unwrap().len(), 1);

        let quiet = v(st.frame_for_gen((1, 1), &2, |_| {
            visits += 1;
        }));
        assert_eq!(visits, 1, "unchanged generation must not visit torrents");
        assert_eq!(quiet["stats"], 2);
        assert_eq!(quiet["changed"].as_array().unwrap().len(), 0);
        assert_eq!(quiet["removed"].as_array().unwrap().len(), 0);

        let next = v(st.frame_for_gen((2, 1), &3, |f| {
            visits += 1;
            f(&torrent("a:1", 100));
        }));
        assert_eq!(visits, 2);
        assert_eq!(next["changed"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn delta_stats_carry_only_the_newest_chart_point() {
        use crate::fetcher::models::{AggregateStats, BandwidthPoint};
        let point = |time| BandwidthPoint { time, download_speed: time * 10, upload_speed: 1, top_torrents: Vec::new() };
        let stats = AggregateStats {
            total_nodes: 1,
            connected_nodes: 1,
            total_torrents: 2,
            total_download_speed: 30,
            total_upload_speed: 1,
            total_size_bytes: 0,
            nodes: Vec::new(),
            bandwidth_history: vec![point(1), point(2), point(3)],
        };
        let v = delta_stats(stats);
        assert!(v.get("bandwidth_history").is_none());
        assert_eq!(v["bandwidth_latest"]["time"], 3);
        assert_eq!(v["total_torrents"], 2);

        let empty = delta_stats(AggregateStats {
            total_nodes: 0,
            connected_nodes: 0,
            total_torrents: 0,
            total_download_speed: 0,
            total_upload_speed: 0,
            total_size_bytes: 0,
            nodes: Vec::new(),
            bandwidth_history: Vec::new(),
        });
        assert!(empty["bandwidth_latest"].is_null());
    }
}
