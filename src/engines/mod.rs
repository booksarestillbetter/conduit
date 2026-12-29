// src/engines/mod.rs
pub mod arr_stats_poller;
pub mod arr_sync;
pub mod attention;
pub mod backup;
pub mod circuit_breaker;
pub mod file_sync;
pub mod grab_watch;
pub mod quality_watch;
pub mod weekly_summary;
pub mod hardlink_checker;
pub mod health_monitor;
pub mod influx_pusher;
pub mod ip_asn_updater;
pub mod node_alerts;
pub mod pipeline;
pub mod poller;
pub mod data_check;
pub mod registry;
pub mod repair;
pub mod retention;
pub mod sonarr_search;
pub mod space_manager;
pub mod stats_history;
mod supervisor;
pub mod telemetry;
pub mod watch_sync;

use crate::config::ConfigManager;
use crate::db::Database;
use crate::events::EventBus;
use crate::notify::NotificationManager;
use crate::fetcher::FetcherPool;
use registry::{EngineRegistry, TaskHandle};
use std::sync::Arc;
use supervisor::spawn_supervised;

#[allow(clippy::too_many_arguments)]
pub fn start_all_engines(
    config_mgr: ConfigManager,
    pool: Arc<FetcherPool>,
    db: Database,
    notifiers: Arc<NotificationManager>,
    arr_stats_cache: arr_stats_poller::ArrStatsCache,
    ip_asn_cache: crate::ip_asn::IpAsnCache,
    hardlink_cache: hardlink_checker::HardlinkCache,
    registry: EngineRegistry,
    event_bus: EventBus,
) -> tokio::sync::watch::Sender<bool> {
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);

    // 1. Fetcher Poller
    {
        let (config_mgr, pool, db, registry) = (config_mgr.clone(), pool.clone(), db.clone(), registry.clone());
        spawn_supervised("poller", registry.clone(), shutdown_rx.clone(), move || {
            poller::run_poller_loop(config_mgr.clone(), pool.clone(), db.clone(), TaskHandle::new(registry.clone(), "poller"))
        });
    }

    // Download client (Conduit as Sonarr/Radarr/Lidarr's qBittorrent)
    {
        let (config_mgr, pool, db, registry) = (config_mgr.clone(), pool.clone(), db.clone(), registry.clone());
        spawn_supervised("download_client", registry.clone(), shutdown_rx.clone(), move || {
            crate::dlclient::engine::run_loop(config_mgr.clone(), pool.clone(), db.clone(), TaskHandle::new(registry.clone(), "download_client"))
        });
    }

    // What needs a person (the bell)
    {
        let (config_mgr, pool, db, registry) = (config_mgr.clone(), pool.clone(), db.clone(), registry.clone());
        spawn_supervised("attention", registry.clone(), shutdown_rx.clone(), move || {
            attention::run_attention_loop(config_mgr.clone(), pool.clone(), db.clone(), TaskHandle::new(registry.clone(), "attention"))
        });
    }

    // How the week went
    {
        let (config_mgr, pool, db, registry) = (config_mgr.clone(), pool.clone(), db.clone(), registry.clone());
        spawn_supervised("weekly_summary", registry.clone(), shutdown_rx.clone(), move || {
            weekly_summary::run_loop(config_mgr.clone(), pool.clone(), db.clone(), TaskHandle::new(registry.clone(), "weekly_summary"))
        });
    }

    // Blocklists: download, merge, host and hand to the fetchers
    {
        let (config_mgr, pool, db, registry) = (config_mgr.clone(), pool.clone(), db.clone(), registry.clone());
        spawn_supervised("blocklists", registry.clone(), shutdown_rx.clone(), move || {
            crate::blocklists::run_loop(config_mgr.clone(), pool.clone(), db.clone(), TaskHandle::new(registry.clone(), "blocklists"))
        });
    }

    // 2. Space Manager & Auto-Purge
    {
        let (config_mgr, pool, db, registry) = (config_mgr.clone(), pool.clone(), db.clone(), registry.clone());
        spawn_supervised("space_manager", registry.clone(), shutdown_rx.clone(), move || {
            space_manager::run_space_manager_loop(config_mgr.clone(), pool.clone(), db.clone(), TaskHandle::new(registry.clone(), "space_manager"))
        });
    }

    // 3. Error Pipeline & MediaReplacer
    {
        let (config_mgr, pool, db, registry) = (config_mgr.clone(), pool.clone(), db.clone(), registry.clone());
        spawn_supervised("pipeline", registry.clone(), shutdown_rx.clone(), move || {
            pipeline::run_pipeline_loop(config_mgr.clone(), pool.clone(), db.clone(), TaskHandle::new(registry.clone(), "pipeline"))
        });
    }

    // 4. Tracker Circuit Breaker & Swarm Pressure Relief
    {
        let (config_mgr, pool, db, notifiers, registry) = (config_mgr.clone(), pool.clone(), db.clone(), notifiers.clone(), registry.clone());
        spawn_supervised("circuit_breaker", registry.clone(), shutdown_rx.clone(), move || {
            circuit_breaker::run_circuit_breaker_loop(config_mgr.clone(), pool.clone(), db.clone(), notifiers.clone(), TaskHandle::new(registry.clone(), "circuit_breaker"))
        });
    }

    // 5. File Sync & Queue Cleaner
    {
        let (config_mgr, db, registry) = (config_mgr.clone(), db.clone(), registry.clone());
        spawn_supervised("file_sync", registry.clone(), shutdown_rx.clone(), move || {
            file_sync::run_file_sync_loop(config_mgr.clone(), db.clone(), TaskHandle::new(registry.clone(), "file_sync"))
        });
    }

    // 6. Sonarr / Radarr Multi-Node Sync
    {
        let (config_mgr, db, registry) = (config_mgr.clone(), db.clone(), registry.clone());
        spawn_supervised("arr_sync", registry.clone(), shutdown_rx.clone(), move || {
            arr_sync::run_arr_sync_loop(config_mgr.clone(), db.clone(), TaskHandle::new(registry.clone(), "arr_sync"))
        });
    }

    // 7. Trakt & Plex Watch History Sync
    {
        let (config_mgr, db, registry) = (config_mgr.clone(), db.clone(), registry.clone());
        spawn_supervised("watch_sync", registry.clone(), shutdown_rx.clone(), move || {
            watch_sync::run_watch_sync_loop(config_mgr.clone(), db.clone(), TaskHandle::new(registry.clone(), "watch_sync"))
        });
    }

    // 8. InfluxDB Metrics Pusher
    {
        let (config_mgr, pool, registry) = (config_mgr.clone(), pool.clone(), registry.clone());
        spawn_supervised("influx_pusher", registry.clone(), shutdown_rx.clone(), move || {
            influx_pusher::run_influx_pusher_loop(config_mgr.clone(), pool.clone(), TaskHandle::new(registry.clone(), "influx_pusher"))
        });
    }

    // 9. Service Health Monitor & Failure Alerts
    {
        let (config_mgr, pool, db, notifiers, arr_stats_cache, registry) = (config_mgr.clone(), pool.clone(), db.clone(), notifiers.clone(), arr_stats_cache.clone(), registry.clone());
        spawn_supervised("health_monitor", registry.clone(), shutdown_rx.clone(), move || {
            health_monitor::run_health_monitor_loop(config_mgr.clone(), pool.clone(), db.clone(), notifiers.clone(), arr_stats_cache.clone(), TaskHandle::new(registry.clone(), "health_monitor"))
        });
    }

    // 10. Arr Ecosystem Stats Poller (backs the /api/arr/stats cache and the arr_stats topic)
    {
        let (config_mgr, db, arr_stats_cache, event_bus, registry) = (config_mgr.clone(), db.clone(), arr_stats_cache.clone(), event_bus.clone(), registry.clone());
        spawn_supervised("arr_stats_poller", registry.clone(), shutdown_rx.clone(), move || {
            arr_stats_poller::run_arr_stats_poller_loop(config_mgr.clone(), db.clone(), arr_stats_cache.clone(), event_bus.clone(), TaskHandle::new(registry.clone(), "arr_stats_poller"))
        });
    }

    // 11. IP-to-ASN Enrichment Updater (opt-in; see config.ip_asn.enabled)
    {
        let (config_mgr, ip_asn_cache, registry) = (config_mgr.clone(), ip_asn_cache.clone(), registry.clone());
        spawn_supervised("ip_asn_updater", registry.clone(), shutdown_rx.clone(), move || {
            ip_asn_updater::run_ip_asn_updater_loop(config_mgr.clone(), ip_asn_cache.clone(), TaskHandle::new(registry.clone(), "ip_asn_updater"))
        });
    }

    // 12. Platform Health Publisher (pushes the engine registry snapshot on the
    // platform_health topic — see registry::run_platform_health_publisher for why this is a
    // small standalone poll rather than threading the bus through every other engine above)
    {
        let (event_bus, registry) = (event_bus.clone(), registry.clone());
        spawn_supervised("platform_health_publisher", registry.clone(), shutdown_rx.clone(), move || {
            registry::run_platform_health_publisher(registry.clone(), event_bus.clone(), TaskHandle::new(registry.clone(), "platform_health_publisher"))
        });
    }

    // 13. Cluster Telemetry Publisher (computes the always-on aggregate-stats + enriched-torrent
    // snapshot once per second and publishes it on the telemetry topic — see
    // engines::telemetry for why this replaced N per-WebSocket-connection timers)
    {
        let (pool, db, event_bus, registry) = (pool.clone(), db.clone(), event_bus.clone(), registry.clone());
        spawn_supervised("telemetry_publisher", registry.clone(), shutdown_rx.clone(), move || {
            telemetry::run_telemetry_publisher(pool.clone(), db.clone(), event_bus.clone(), TaskHandle::new(registry.clone(), "telemetry_publisher"))
        });
    }

    // 14. Node Alert Forwarder (live events pushed by nodes that have an alert stream, on the
    // node_alerts topic — see engines::node_alerts)
    {
        let (pool, event_bus, registry) = (pool.clone(), event_bus.clone(), registry.clone());
        spawn_supervised("node_alerts", registry.clone(), shutdown_rx.clone(), move || {
            node_alerts::run_node_alerts_loop(pool.clone(), event_bus.clone(), TaskHandle::new(registry.clone(), "node_alerts"))
        });
    }

    // 15. Data Retention (opt-in; see config.system.history_retention_days)
    {
        let (config_mgr, db, registry) = (config_mgr.clone(), db.clone(), registry.clone());
        spawn_supervised("retention", registry.clone(), shutdown_rx.clone(), move || {
            retention::run_retention_loop(config_mgr.clone(), db.clone(), TaskHandle::new(registry.clone(), "retention"))
        });
    }

    // 16. Stats History (periodic snapshots + sampled peer-client breakdown for the Stats page)
    {
        let (pool, db, registry) = (pool.clone(), db.clone(), registry.clone());
        spawn_supervised("stats_history", registry.clone(), shutdown_rx.clone(), move || {
            stats_history::run_stats_history_loop(pool.clone(), db.clone(), TaskHandle::new(registry.clone(), "stats_history"))
        });
    }

    // 17. Hardlink & Staging Health Checker
    {
        let (config_mgr, db, notifiers, hardlink_cache, registry, rx) = (
            config_mgr.clone(),
            db.clone(),
            notifiers.clone(),
            hardlink_cache,
            registry.clone(),
            shutdown_rx.clone(),
        );
        // Supervised like the others, so a panic restarts it and shows in Platform Health.
        spawn_supervised("hardlink_checker", registry.clone(), rx.clone(), move || {
            hardlink_checker::run_hardlink_checker_loop(
                config_mgr.clone(), db.clone(), notifiers.clone(), hardlink_cache.clone(), registry.clone(), rx.clone(),
            )
        });
    }

    // 18. Automated Encrypted Off-Site Backups
    {
        let (config_mgr, db, notifiers, registry, rx) = (
            config_mgr.clone(),
            db.clone(),
            notifiers.clone(),
            registry.clone(),
            shutdown_rx,
        );
        spawn_supervised("offsite_backup", registry.clone(), rx.clone(), move || {
            backup::run_backup_loop(config_mgr.clone(), db.clone(), notifiers.clone(), registry.clone(), rx.clone())
        });
    }

    shutdown_tx
}
