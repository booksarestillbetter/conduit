// src/engines/health_monitor.rs
use crate::config::{ArrApp, ConfigManager};
use crate::db::Database;
use crate::engines::arr_stats_poller::ArrStatsCache;
use crate::engines::registry::{heartbeat_sleep, snapshot, EngineState, TaskHandle};
use crate::notify::NotificationManager;
use crate::fetcher::FetcherPool;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// While a service or engine stays down, repeat its System Log entry this often (log only; the
/// notification is sent once per outage). Without it a long outage is a single entry that the
/// rest of the log quickly buries.
const STILL_DOWN_REMINDER: Duration = Duration::from_secs(6 * 3600);

#[derive(Debug, Clone, PartialEq, Eq)]
enum ServiceStatus {
    Online,
    Offline(String),
}

pub async fn run_health_monitor_loop(
    config_mgr: ConfigManager,
    pool: Arc<FetcherPool>,
    db: Database,
    _notifiers: Arc<NotificationManager>,
    arr_stats_cache: ArrStatsCache,
    handle: TaskHandle,
) {
    info!("Starting Conduit Service Health Monitor & Failure Alert Engine");
    let _ = db.log_event("health_monitor", "info", "🐕 Conduit Service Health Monitor Engine started", None);

    // Map of service_key -> previous known status
    let mut status_map: HashMap<String, ServiceStatus> = HashMap::new();
    let mut failure_counts: HashMap<String, usize> = HashMap::new();
    // When each still-down service was last written to the System Log.
    let mut last_down_log: HashMap<String, Instant> = HashMap::new();
    // Last state seen for every engine, and when a problem with it was last logged.
    let mut engine_seen: HashMap<String, (EngineState, Option<String>)> = HashMap::new();
    let mut engine_logged: HashMap<String, Instant> = HashMap::new();
    let mut rounds: u32 = 0;

    loop {
        heartbeat_sleep(&handle, Duration::from_secs(30)).await;

        log_engine_changes(&db, &handle, &mut engine_seen, &mut engine_logged);

        let config = config_mgr.get().await;
        let mut current_checks: Vec<(String, String, ServiceStatus)> = Vec::new();

        // 1. Check Fetcher Nodes via Pool Health
        let health = pool.get_system_health();
        for node in &health.nodes {
            let key = format!("fetcher:{}", node.name);
            let display = format!("Fetcher Node '{}'", node.name);

            if node.connected {
                current_checks.push((key, display, ServiceStatus::Online));
            } else {
                let err = node.last_error.clone().unwrap_or_else(|| "RPC Connection Refused / Timed Out".to_string());
                current_checks.push((key, display, ServiceStatus::Offline(err)));
            }
        }

        // 2-4. Sonarr/Radarr/Lidarr — read from the shared arr_stats_poller cache instead of
        // independently polling system/status ourselves. That poller already hits these same
        // endpoints every 30s for the dashboard; this used to duplicate that exact traffic on
        // its own uncoordinated timer. A stale-by-up-to-30s read is fine here since alerts only
        // fire after 2 consecutive Offline observations (60s) anyway.
        {
            let cache = arr_stats_cache.read();
            for app in ArrApp::ALL {
                for instance in config.arr_instances(app) {
                    let stats = match instance.zone {
                        Some(zone) => cache.zones.get(&zone.id),
                        None => cache.global.as_ref(),
                    };
                    let Some(stats) = stats else { continue };
                    let error = match app {
                        ArrApp::Sonarr => &stats.sonarr_error,
                        ArrApp::Radarr => &stats.radarr_error,
                        ArrApp::Lidarr => &stats.lidarr_error,
                    };
                    let (key, scope) = match instance.zone {
                        Some(zone) => (format!("arr:{}:{}", app.key(), zone.id), zone.name.as_str()),
                        None => (format!("arr:{}", app.key()), "global"),
                    };
                    let status = match error {
                        Some(err) => ServiceStatus::Offline(err.clone()),
                        None => ServiceStatus::Online,
                    };
                    current_checks.push((key, format!("{} \"{}\" ({})", app.label(), instance.node.name, scope), status));
                }
            }
        }

        // What the bell lists. After a start, wait until a service had time to fail twice, so
        // a notice from before the restart isn't closed and opened again.
        rounds = rounds.saturating_add(1);
        if rounds > 3 {
            let down: Vec<crate::db::NewNotice> = current_checks
                .iter()
                .filter_map(|(key, name, status)| match status {
                    ServiceStatus::Offline(err) if failure_counts.get(key).is_some_and(|c| *c >= 1) => Some(crate::db::NewNotice {
                        key: format!("service:{key}"),
                        kind: "service".into(),
                        title: format!("{name} can't be reached"),
                        message: err.clone(),
                        ..Default::default()
                    }),
                    _ => None,
                })
                .collect();
            // Not announced from here: the alert below is.
            let _ = db.notices_sync("service:", &down);
        }

        // 5. Evaluate state transitions and dispatch alerts
        for (key, display_name, status) in current_checks {
            let prev_status = status_map.get(&key).cloned().unwrap_or(ServiceStatus::Online);

            match &status {
                ServiceStatus::Online => {
                    failure_counts.insert(key.clone(), 0);
                    last_down_log.remove(&key);
                    if let ServiceStatus::Offline(err_msg) = prev_status {
                        info!("✅ Service Restored: {} (was offline: {})", display_name, err_msg);
                        let log_msg = format!("✅ Service Restored: {} is back online and responding normally", display_name);
                        let _ = db.log_event("health_monitor", "info", &log_msg, None);

                        let notif_title = format!("✅ Conduit Health Restored • {}", display_name);
                        let notif_body = format!("Service **{}** has recovered and is communicating normally.", display_name);
                        let config_notif = config.notifications.clone();
                        tokio::spawn(async move {
                            NotificationManager::dispatch(
                                &config_notif,
                                "health.recovery",
                                None,
                                &notif_title,
                                &notif_body,
                                Some("#10B981"),
                            ).await;
                        });
                    }
                    status_map.insert(key, ServiceStatus::Online);
                }
                ServiceStatus::Offline(err) => {
                    let count = failure_counts.entry(key.clone()).or_insert(0);
                    *count += 1;

                    // Require 2 consecutive failures before triggering high-priority alert to prevent flapping
                    if *count == 2 {
                        warn!("🚨 Service Alert: {} unreachable: {}", display_name, err);
                        let log_msg = format!("🚨 Service Alert: {} is UNREACHABLE: {}", display_name, err);
                        let _ = db.log_event("health_monitor", "error", &log_msg, None);

                        let notif_title = format!("🚨 Conduit Health Alert • {}", display_name);
                        let notif_body = format!(
                            "Service **{}** is currently UNREACHABLE / FAILING.\n\n• **Error:** `{}`\n• **Timestamp:** {}",
                            display_name,
                            err,
                            chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC")
                        );
                        let config_notif = config.notifications.clone();
                        tokio::spawn(async move {
                            NotificationManager::dispatch(
                                &config_notif,
                                "health.alert",
                                None,
                                &notif_title,
                                &notif_body,
                                Some("#EF4444"),
                            ).await;
                        });
                        last_down_log.insert(key.clone(), Instant::now());
                        status_map.insert(key, ServiceStatus::Offline(err.clone()));
                    } else if *count > 2 && last_down_log.get(&key).is_none_or(|t| t.elapsed() >= STILL_DOWN_REMINDER) {
                        let hours = (*count as u64 * 30) / 3600;
                        let log_msg = format!("🚨 Still unreachable after about {} h: {}: {}", hours.max(1), display_name, err);
                        let _ = db.log_event("health_monitor", "error", &log_msg, None);
                        last_down_log.insert(key.clone(), Instant::now());
                    }
                }
            }
        }
    }
}

/// Writes engine problems to the System Log. Platform Health only shows an engine's latest
/// error; this records when an engine starts failing, when its error changes, when it crashes and
/// when it recovers, plus a reminder every few hours while it stays degraded.
fn log_engine_changes(
    db: &Database,
    handle: &TaskHandle,
    seen: &mut HashMap<String, (EngineState, Option<String>)>,
    logged: &mut HashMap<String, Instant>,
) {
    for engine in snapshot(handle.registry()) {
        let prev = seen.get(&engine.name).cloned();
        let err = engine.last_error.clone().unwrap_or_else(|| "no details".to_string());
        let was_bad = matches!(prev, Some((EngineState::Degraded | EngineState::Crashed, _)));
        match engine.state {
            EngineState::Degraded | EngineState::Crashed => {
                let changed = match &prev {
                    Some((state, prev_err)) => *state != engine.state || prev_err.as_deref() != engine.last_error.as_deref(),
                    None => true,
                };
                let due = logged.get(&engine.name).is_none_or(|t| t.elapsed() >= STILL_DOWN_REMINDER);
                if changed || due {
                    let (level, msg) = if engine.state == EngineState::Crashed {
                        ("error", format!("💥 Engine '{}' crashed and is restarting (restart {}): {}", engine.name, engine.restart_count, err))
                    } else if changed {
                        ("warn", format!("⚠️ Engine '{}' reported a problem: {}", engine.name, err))
                    } else {
                        ("warn", format!("⚠️ Engine '{}' is still reporting a problem: {}", engine.name, err))
                    };
                    warn!("{}", msg);
                    let _ = db.log_event("health_monitor", level, &msg, None);
                    logged.insert(engine.name.clone(), Instant::now());
                }
            }
            EngineState::Running if was_bad => {
                let msg = format!("✅ Engine '{}' is working normally again", engine.name);
                info!("{}", msg);
                let _ = db.log_event("health_monitor", "info", &msg, None);
                logged.remove(&engine.name);
            }
            _ => {}
        }
        seen.insert(engine.name.clone(), (engine.state, engine.last_error.clone()));
    }
}
