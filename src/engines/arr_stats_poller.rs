// src/engines/arr_stats_poller.rs
use crate::api::arr_routes::{compute_arr_stats, compute_zone_arr_stats, ArrStatsResponse};
use crate::config::ArrApp;
use crate::config::ConfigManager;
use crate::db::Database;
use crate::engines::registry::TaskHandle;
use crate::events::EventBus;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::sleep;
use tracing::info;

/// `global` mirrors the legacy single-instance stats (`config.sonarr.primary` etc.) exactly as
/// before zones existed. `zones` holds one additional entry per configured zone, keyed by
/// `ZoneConfig.id`, computed against that zone's own Sonarr/Radarr/Lidarr instance and grabs
/// tagged with that `zone_id` — empty when no zones are configured.
#[derive(Debug, Clone, Default)]
pub struct ArrStatsSnapshot {
    pub global: Option<ArrStatsResponse>,
    pub zones: HashMap<String, ArrStatsResponse>,
}

/// Shared cache read instantly by `GET /api/arr/stats` and written by this poller — replaces
/// making ~15 sequential live HTTP calls to Sonarr/Radarr/Lidarr on every request from the
/// dashboard, which was the source of multi-second load times on that endpoint.
pub type ArrStatsCache = Arc<RwLock<ArrStatsSnapshot>>;

pub fn new_cache() -> ArrStatsCache {
    Arc::new(RwLock::new(ArrStatsSnapshot::default()))
}

const POLL_INTERVAL_SECS: u64 = 30;

pub async fn run_arr_stats_poller_loop(config_mgr: ConfigManager, db: Database, cache: ArrStatsCache, bus: EventBus, handle: TaskHandle) {
    info!("Starting Arr Ecosystem Stats Poller (refreshing every {}s)", POLL_INTERVAL_SECS);
    let _ = db.log_event("arr_stats_poller", "info", "🐕 Arr Ecosystem Stats Poller started", None);

    loop {
        let stats = compute_arr_stats(&config_mgr, &db).await;

        // WS `arr_stats` topic stays global-only (unchanged wire contract) — zone-scoped stats
        // are fetched on demand via `GET /api/arr/stats?zone=<id>` (see arr_routes::get_arr_stats)
        // rather than pushed, since only a zone actively being viewed needs live refreshes.
        crate::events::publish(&bus, crate::events::TOPIC_ARR_STATS, &stats);

        let config = config_mgr.get().await;
        let zone_entries = futures_util::future::join_all(config.zones.iter().map(|zone| {
            let db = &db;
            async move { (zone.id.clone(), compute_zone_arr_stats(db, zone).await) }
        }))
        .await;
        let zone_stats: HashMap<String, ArrStatsResponse> = zone_entries.into_iter().collect();

        // Report degraded (not just "alive") when an enabled+configured app failed to respond —
        // this shows up distinctly from a plain crash in the Platform Health panel. Each error
        // names the app, the instance and its zone, so it is clear which one is failing.
        let mut errors: Vec<String> = Vec::new();
        for app in ArrApp::ALL {
            for instance in config.arr_instances(app) {
                let (snapshot, scope) = match instance.zone {
                    Some(zone) => (zone_stats.get(&zone.id), zone.name.as_str()),
                    None => (Some(&stats), "global"),
                };
                let Some(snapshot) = snapshot else { continue };
                let err = match app {
                    ArrApp::Sonarr => &snapshot.sonarr_error,
                    ArrApp::Radarr => &snapshot.radarr_error,
                    ArrApp::Lidarr => &snapshot.lidarr_error,
                };
                if let Some(err) = err {
                    errors.push(format!("{} \"{}\" ({}): {}", app.label(), instance.node.name, scope, err));
                }
            }
        }
        if errors.is_empty() {
            handle.tick();
        } else {
            handle.tick_err(errors.join("; "));
        }

        *cache.write() = ArrStatsSnapshot { global: Some(stats), zones: zone_stats };

        sleep(Duration::from_secs(POLL_INTERVAL_SECS)).await;
    }
}
