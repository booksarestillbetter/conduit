//! Fills a demo Conduit database with history, so the charts and timelines have something
//! to show on a freshly started demo (see `demo/README.md`). It never runs against a real
//! install: `demo/run.sh` points it at the throwaway database it just created.
//!
//! cargo run --example demo_backfill -- <db path> <db key> <plan.json>
//!
//! `plan.json` comes from `demo/seed.py webhooks` and says, per download id, how many hours
//! ago each grab and import should appear to have happened, plus each torrent's node, name
//! and size. This example then:
//!   * moves those timeline entries back in time,
//!   * writes 72 hours of minute-by-minute bandwidth,
//!   * writes 14 days of 5-minute stats snapshots and 15-minute peer-client samples,
//!   * writes 14 days of hourly per-torrent transfer, for the "top torrents" lists,
//!   * adds a handful of System Log entries.

use chrono::{Duration, Utc};
use rand::{Rng, SeedableRng};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

const MIN_MS: i64 = 60_000;
const HOUR_MS: i64 = 3_600_000;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        anyhow::bail!("usage: demo_backfill <db path> <db key> <plan.json>");
    }
    // Opening through Conduit itself makes sure every table exists before we write.
    drop(conduit::db::Database::init(&args[1], Some(&args[2]))?);
    let conn = Connection::open(&args[1])?;
    conn.pragma_update(None, "key", &args[2])?;
    conn.execute_batch("PRAGMA busy_timeout = 5000;")?;
    let plan: Value = serde_json::from_str(&std::fs::read_to_string(&args[3])?)?;
    let plan = plan.as_object().ok_or_else(|| anyhow::anyhow!("plan.json must be an object"))?;

    let now = Utc::now();
    let now_ms = now.timestamp_millis();
    let mut rng = rand::rngs::StdRng::seed_from_u64(7);

    // ── Timelines ──────────────────────────────────────────────────────────────────────────
    let mut moved = 0;
    for (download_id, entry) in plan {
        let grab_ids: Vec<String> = {
            let mut stmt = conn.prepare("SELECT id FROM arr_grabs WHERE download_id = ?1 COLLATE NOCASE")?;
            let rows = stmt.query_map(params![download_id], |r| r.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        for grab_id in grab_ids {
            let mut oldest = now;
            for (event, hours) in entry.get("ages").and_then(|a| a.as_object()).into_iter().flatten() {
                let Some(h) = hours.as_f64() else { continue };
                let at = now - Duration::seconds((h * 3600.0) as i64);
                oldest = oldest.min(at);
                moved += conn.execute(
                    "UPDATE arr_grab_history SET created_at = ?1 WHERE grab_id = ?2 AND event_type = ?3",
                    params![at.to_rfc3339(), grab_id, event],
                )?;
            }
            let newest: Option<String> = conn
                .query_row(
                    "SELECT MAX(created_at) FROM arr_grab_history WHERE grab_id = ?1",
                    params![grab_id],
                    |r| r.get(0),
                )
                .ok()
                .flatten();
            conn.execute(
                "UPDATE arr_grabs SET created_at = ?1, updated_at = COALESCE(?2, updated_at) WHERE id = ?3",
                params![oldest.to_rfc3339(), newest, grab_id],
            )?;
        }
    }

    // The System Log lines the webhooks wrote, moved back with them.
    for entry in plan.values() {
        let name = entry["name"].as_str().unwrap_or_default();
        for (event, hours) in entry.get("ages").and_then(|a| a.as_object()).into_iter().flatten() {
            let Some(h) = hours.as_f64() else { continue };
            let at = now - Duration::seconds((h * 3600.0) as i64);
            conn.execute(
                "UPDATE event_logs SET created_at = ?1 WHERE message LIKE ?2",
                params![at.to_rfc3339(), format!("%[{event}]%'{name}'%")],
            )?;
        }
    }

    // ── Bandwidth: 72 h at one point a minute ──────────────────────────────────────────────
    let curve = |t_ms: i64, rng: &mut rand::rngs::StdRng| -> (i64, i64) {
        let hour = (t_ms / HOUR_MS) % 24;
        // Busier in the evening, quiet overnight.
        let daily = 0.55 + 0.45 * (((hour as f64) - 20.0) / 24.0 * std::f64::consts::TAU).cos();
        let burst = if rng.random_bool(0.008) { rng.random_range(1.3..1.8) } else { 1.0 };
        let down = (82.0 * 1024.0 * 1024.0 * daily * burst * rng.random_range(0.88..1.08)) as i64;
        let up = (22.0 * 1024.0 * 1024.0 * (0.6 + 0.4 * daily) * rng.random_range(0.9..1.1)) as i64;
        (down, up)
    };
    let start = now_ms - 72 * HOUR_MS;
    let mut t = start - start % MIN_MS;
    while t < now_ms - 2 * MIN_MS {
        let (d, u) = curve(t, &mut rng);
        conn.execute(
            "INSERT OR REPLACE INTO bandwidth_history_downsampled (time, download_speed, upload_speed) VALUES (?1, ?2, ?3)",
            params![t, d, u],
        )?;
        t += MIN_MS;
    }

    // ── Stats snapshots: 14 days, every 5 minutes ──────────────────────────────────────────
    let trackers = ["tracker.pawprint.example:443", "announce.barkbay.example:443",
        "tracker.kibble.example:443", "open.fetchtracker.example:443"];
    let days = 14;
    let span = days * 24 * HOUR_MS;
    let mut t = now_ms - span;
    t -= t % (5 * MIN_MS);
    while t < now_ms - 5 * MIN_MS {
        let growth = (t - (now_ms - span)) as f64 / span as f64; // 0 → 1 across the window
        let (d, u) = curve(t, &mut rng);
        // Grow towards what the fake fetchers hold right now, so history meets the live numbers.
        let main = 19 + (growth * 9.0).round() as i64;
        let uhd = 3 + (growth * 3.0).round() as i64;
        let gib = 1024_i64.pow(3);
        let swarm = 1.0 + 0.08 * ((t as f64) / (6.0 * HOUR_MS as f64)).sin();
        let by_node = json!([
            {"node": "Kennel", "client_type": "transmission", "connected": true, "torrents": main,
             "size_bytes": main * 9 * gib + main * gib / 2, "rate_download": d * 7 / 10, "rate_upload": u * 6 / 10},
            {"node": "Kennel 4K", "client_type": "transmission", "connected": true, "torrents": uhd,
             "size_bytes": uhd * 40 * gib, "rate_download": d * 3 / 10, "rate_upload": u * 4 / 10},
        ]);
        let shares = [0.41, 0.27, 0.21, 0.11];
        let by_tracker: Vec<Value> = trackers.iter().zip(shares).map(|(h, s)| {
            let n = ((main + uhd) as f64 * s) as i64;
            let n = n.max(1);
            json!({"host": h, "torrents": n, "seeders": (n as f64 * 160.0 * swarm) as i64, "leechers": (n as f64 * 29.0 * swarm) as i64})
        }).collect();
        let total = main + uhd;
        let by_media = json!([
            {"media_type": "movie", "torrents": total * 53 / 100, "size_bytes": total * 53 / 100 * 23 * gib},
            {"media_type": "tv", "torrents": total * 33 / 100, "size_bytes": total * 33 / 100 * 5 * gib},
            {"media_type": "unknown", "torrents": total - total * 86 / 100, "size_bytes": (total - total * 86 / 100) * 4 * gib},
        ]);
        let seeders: i64 = by_tracker.iter().filter_map(|v| v["seeders"].as_i64()).sum();
        let leechers: i64 = by_tracker.iter().filter_map(|v| v["leechers"].as_i64()).sum();
        conn.execute(
            "INSERT OR REPLACE INTO stats_history (time, total_torrents, total_size_bytes, total_seeders, total_leechers,
                total_download_speed, total_upload_speed, by_node, by_tracker, by_media_type)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![t, total, main * 9 * gib + main * gib / 2 + uhd * 40 * gib, seeders, leechers, d, u,
                by_node.to_string(), Value::Array(by_tracker).to_string(), by_media.to_string()],
        )?;
        if t % (15 * MIN_MS) == 0 {
            let clients = [("qBittorrent 5.0.4", 30), ("Transmission 4.1.5", 22), ("libTorrent (Rakshasa) 0.15.1", 14),
                ("Deluge 2.1.1", 10), ("µTorrent 3.6.0", 8), ("Synapse 2.2.38", 6), ("BiglyBT 3.7.0.0", 5), ("Tixati 3.29", 3)];
            let by_client: Vec<Value> = clients.iter().map(|(name, w)| {
                let peers = (*w as f64 * rng.random_range(4.0..6.5)) as i64;
                json!({"client_name": name, "peer_count": peers, "torrents_seen_on": (peers / 3).max(1)})
            }).collect();
            conn.execute(
                "INSERT OR REPLACE INTO stats_peer_clients (time, by_client) VALUES (?1, ?2)",
                params![t, Value::Array(by_client).to_string()],
            )?;
        }
        t += 5 * MIN_MS;
    }

    // ── Per-torrent hourly transfer, for the top-torrents lists ────────────────────────────
    let hour_now = now_ms - now_ms % HOUR_MS;
    for (hash, entry) in plan {
        let node = entry["node"].as_str().unwrap_or("Kennel");
        let size = entry["size"].as_i64().unwrap_or(0);
        let grabbed_h = entry["ages"]["Grab"].as_f64().unwrap_or(24.0) as i64;
        let popular = rng.random_range(0.2..1.6);
        let mut up_total = 0i64;
        let mut down_total = 0i64;
        for h in 0..(days * 24).min(grabbed_h) {
            let hour = hour_now - h * HOUR_MS;
            let fresh = (grabbed_h - h) < 6;
            let down = if fresh { size / 6 } else { 0 };
            let decay = 1.0 / (1.0 + (grabbed_h - h) as f64 / 72.0);
            let up = (size as f64 * 0.012 * popular * decay * rng.random_range(0.0..2.0)) as i64;
            up_total += up;
            down_total += down;
            conn.execute(
                "INSERT OR REPLACE INTO torrent_transfer_hourly (hour_ms, hash_string, node, uploaded_delta, downloaded_delta)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![hour, hash.to_lowercase(), node, up, down],
            )?;
        }
        conn.execute(
            "INSERT OR IGNORE INTO torrent_transfer_totals (hash_string, node, name, total_size, total_uploaded, total_downloaded,
                upload_ratio, added_date, last_seen_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![hash.to_lowercase(), node, entry["name"].as_str().unwrap_or(""), size, up_total, down_total,
                up_total as f64 / down_total.max(1) as f64, (now_ms / 1000) - grabbed_h * 3600, now_ms],
        )?;
    }

    // ── System Log ─────────────────────────────────────────────────────────────────────────
    let events = [
        (70.07, "health_monitor", "error", "🚨 Service Alert: Radarr \"Radarr 4K\" (4K Library) is UNREACHABLE: connection refused (127.0.0.1:17879)"),
        (70.0, "health_monitor", "info", "✅ Service Restored: Radarr \"Radarr 4K\" (4K Library) is back online and responding normally"),
        (52.0, "tracker_circuit_breaker", "warn",
         "⚡ Tracker Circuit Breaker Tripped: 'announce.barkbay.example' is unreachable (9/11 failing, 81.8%, Error: Connection timed out). Paused 10 torrents, keeping 1 canary probe ('Citizen.Canine.1941.1080p.BluRay.x264.DTS-HD.MA.5.1-SNOUT') active to relieve swarm pressure."),
        (51.6, "tracker_circuit_breaker", "info",
         "⚡ Tracker Recovering: 'announce.barkbay.example' canary probe succeeded. Ramping traffic back up over the next 300s to avoid slamming it."),
        (51.5, "tracker_circuit_breaker", "info",
         "⚡ Tracker Recovered: 'announce.barkbay.example' completed its recovery ramp-up and is back to full speed. Resumed 10 remaining torrents."),
        (2.5, "watch_sync", "info", "Synced 3 watched episodes from Plex to Trakt"),
    ];
    for (hours, kind, level, msg) in events {
        let at = now - Duration::seconds((hours * 3600.0) as i64);
        conn.execute(
            "INSERT INTO event_logs (event_type, level, message, details_json, created_at) VALUES (?1, ?2, ?3, NULL, ?4)",
            params![kind, level, msg, at.to_rfc3339()],
        )?;
    }

    // The System Log lists newest id first, so put the rows back in time order.
    conn.execute_batch(
        "BEGIN;
         CREATE TEMP TABLE demo_events AS
           SELECT event_type, level, message, details_json, created_at FROM event_logs ORDER BY created_at;
         DELETE FROM event_logs;
         INSERT INTO event_logs (event_type, level, message, details_json, created_at)
           SELECT event_type, level, message, details_json, created_at FROM demo_events ORDER BY created_at;
         DROP TABLE demo_events;
         COMMIT;",
    )?;

    println!("demo history written ({moved} timeline entries moved back in time)");
    Ok(())
}
