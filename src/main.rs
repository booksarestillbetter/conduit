// src/main.rs

// The binary uses the library crate's modules instead of compiling them a second time.
#[allow(unused_imports)]
use conduit::{api, auth, config, db, engines, events, fetcher, ip_asn, notify, web};
use auth::AppState;
use axum_server::tls_rustls::RustlsConfig;
use axum_server::Handle;
use clap::Parser;
use config::ConfigManager;
use db::Database;
use notify::NotificationManager;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::signal;
use tracing::{error, info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use fetcher::FetcherPool;

#[derive(Parser, Debug)]
#[command(author, version, about = "Conduit - Unified Media Fetching Commander & Automation")]
struct Args {
    #[arg(short, long, env = "CONDUIT_CONFIG", default_value = "data/config.json")]
    config: String,

    #[arg(short, long, env = "CONDUIT_DB", default_value = "data/db.sqlite")]
    db: String,

    #[arg(long, env = "CONDUIT_DB_KEY")]
    db_key: Option<String>,

    #[arg(short, long, env = "CONDUIT_BIND")]
    bind: Option<String>,

    #[arg(short, long, env = "CONDUIT_PORT")]
    port: Option<u16>,

    #[arg(short, long, env = "CONDUIT_LOG", default_value = "info")]
    log_level: String,

    #[arg(long, env = "CONDUIT_SSL_CERT")]
    ssl_cert: Option<String>,

    #[arg(long, env = "CONDUIT_SSL_KEY")]
    ssl_key: Option<String>,

    #[arg(long, env = "CONDUIT_SSL_ENABLED")]
    ssl_enabled: Option<String>,
}

#[cfg(target_os = "linux")]
#[global_allocator]
static GLOBAL: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

/// jemalloc settings: cap arenas and tcache, disable THP in jemalloc, and return freed pages
/// quickly via a background thread so bursts (large Arr library lists, telemetry spikes) don't
/// stay resident on multi-core servers.
#[cfg(target_os = "linux")]
const MALLOC_CONF: &[u8] = b"narenas:4,tcache_max:16384,background_thread:true,dirty_decay_ms:1000,muzzy_decay_ms:0,thp:never,metadata_thp:disabled,oversize_threshold:2097152\0";

#[cfg(target_os = "linux")]
#[allow(non_upper_case_globals)]
#[export_name = "malloc_conf"]
pub static malloc_conf: Option<&'static [u8; MALLOC_CONF.len()]> = Some(
    match MALLOC_CONF.first_chunk::<{ MALLOC_CONF.len() }>() {
        Some(arr) => arr,
        None => unreachable!(),
    },
);

fn main() -> anyhow::Result<()> {
    // Two TLS crypto backends are compiled in (the HTTPS listener's and the HTTP client's), so
    // rustls can't pick one by itself: choose it once, before anything uses TLS.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    // Prevent the Linux kernel (khugepaged on THP=[always] hosts) from promoting 4 KiB heap
    // extents into 2 MiB transparent huge pages. Must run before Tokio spawns worker threads
    // so all threads inherit the setting.
    #[cfg(target_os = "linux")]
    // SAFETY: PR_SET_THP_DISABLE takes a single boolean flag (1 = disable) and has no
    // memory-safety invariants.
    unsafe {
        libc::prctl(libc::PR_SET_THP_DISABLE, 1, 0, 0, 0);
    }

    let worker_threads = std::env::var("CONDUIT_WORKER_THREADS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&n| n > 0)
        .map(|n| n.clamp(1, 64))
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get().clamp(2, 6))
                .unwrap_or(4)
        });

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(worker_threads)
        .max_blocking_threads(32)
        .enable_all()
        .build()?;
    rt.block_on(async_main(worker_threads))
}

async fn async_main(worker_threads: usize) -> anyhow::Result<()> {
    let args = Args::parse();

    let config_path = args.config;
    let db_path = args.db;
    let bind_opt = args.bind;
    let port_opt = args.port;
    let ssl_cert_opt = args.ssl_cert;
    let ssl_key_opt = args.ssl_key;
    let ssl_enabled_opt = args.ssl_enabled;

    // Setup logging
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| {
            // The fetcher drivers are their own crates: without them here, their warnings
            // (e.g. why a Synapse node can't connect) never reached the log.
            format!(
                "conduit={0},fetcher_core={0},fetcher_synapse={0},fetcher_transmission={0},\
                 fetcher_qbittorrent={0},fetcher_deluge={0},tower_http=info",
                args.log_level
            )
            .into()
        });

    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .init();

    info!(
        "Starting Conduit v{} ({} runtime worker threads)",
        env!("CARGO_PKG_VERSION"),
        worker_threads
    );

    // Ensure data dir exists
    if let Some(parent) = std::path::Path::new(&config_path).parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    if let Some(parent) = std::path::Path::new(&db_path).parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    // 1. Initialize Configuration Manager
    let config_mgr = ConfigManager::load_or_init(&config_path).await?;
    let mut config = (*config_mgr.get().await).clone();

    // Apply CLI overrides
    if let Some(bind) = bind_opt {
        config.system.bind_addr = bind;
    }
    if let Some(port) = port_opt {
        config.system.port = port;
    }
    if let Some(cert) = ssl_cert_opt.clone() {
        config.system.ssl_cert = Some(cert);
    }
    if let Some(key) = ssl_key_opt.clone() {
        config.system.ssl_key = Some(key);
    }
    let ssl_enabled_cli = ssl_enabled_opt.as_deref().and_then(|val| {
        match val.to_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" => Some(false),
            _ => None, // "auto" or unrecognized strings defer to config
        }
    });
    if let Some(enabled) = ssl_enabled_cli {
        config.system.ssl_enabled = enabled;
    }

    // Install Fatal Panic Hook with Backtraces & Post-Mortem Crash Log
    let crash_dir = config.system.data_dir.clone();
    std::panic::set_hook(Box::new(move |panic_info| {
        let location = panic_info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());

        let message = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            *s
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.as_str()
        } else {
            "unknown panic payload"
        };

        let bt = std::backtrace::Backtrace::capture();
        let timestamp = chrono::Utc::now().to_rfc3339();
        let crash_entry = format!(
            "[{}] 💥 FATAL PANIC at {}: {}\nBacktrace:\n{}\n\n",
            timestamp, location, message, bt
        );

        eprintln!("{}", crash_entry);
        error!("{}", crash_entry);

        let crash_file = std::path::Path::new(&crash_dir).join("crash.log");
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&crash_file)
        {
            use std::io::Write;
            let _ = file.write_all(crash_entry.as_bytes());
        }
    }));

    // 2. Initialize Encrypted SQLite Database (SQLCipher)
    let key_pinned = args.db_key.as_deref().is_some_and(|k| !k.trim().is_empty());
    if key_pinned && std::env::var_os("CONDUIT_DB_KEY").is_none() {
        warn!("The database key was given with --db-key, where other users of this machine can see it in the process list. Use CONDUIT_DB_KEY or the key file instead.");
    }
    let db_passphrase = if let Some(ref key) = args.db_key {
        if key.trim().is_empty() {
            anyhow::bail!("CONDUIT_DB_KEY / --db-key is set but empty. Remove it or give the real key.");
        }
        key.trim().to_string()
    } else {
        let key_path = std::path::Path::new(&db_path).with_extension("key");
        let pending = key_path.with_extension("key.new");
        if pending.exists() {
            warn!(
                "{} exists: a key change may not have finished. If Conduit can't open the database, copy it over {}.",
                pending.display(), key_path.display()
            );
        }
        if key_path.exists() {
            let key = std::fs::read_to_string(&key_path)?.trim().to_string();
            if key.is_empty() {
                anyhow::bail!("The database key file {} is empty", key_path.display());
            }
            key
        } else if std::path::Path::new(&db_path).exists() {
            // Existing DB created prior to dedicated key generation
            config.system.jwt_secret.clone()
        } else {
            let new_key = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
            // A key that can't be saved would make a database nobody can open after a restart.
            config::write_private_file_atomic_sync(&key_path, new_key.as_bytes())?;
            info!("Generated dedicated SQLCipher database encryption key at {}", key_path.display());
            new_key
        }
    };
    let db = Database::init(&db_path, Some(&db_passphrase))?;
    db.set_key_pinned(key_pinned);
    info!("Encrypted SQLite database (SQLCipher) initialized at {}", db_path);

    // Process-wide WebSocket channel bus — wired into Database now so log_event/save_arr_grab
    // can push straight to subscribed clients; wired into AppState/engines below.
    let event_bus = events::new_bus();
    db.set_event_bus(event_bus.clone());

    // 3. Initialize Multi-Daemon Fetcher Pool & Restore Persisted State
    let fetcher_pool = Arc::new(FetcherPool::new());
    fetcher_pool.sync_nodes_from_config(&config);
    if let Ok(persisted_breakers) = db.list_circuit_breakers() {
        for b in persisted_breakers {
            info!(
                "⚡ Restored active tracker circuit breaker for '{}' (Canary: '{}', {} paused torrents)",
                b.tracker_host, b.canary_name, b.paused_torrents.len()
            );
            fetcher_pool.set_active_breaker(b.tracker_host.clone(), b);
        }
    }

    // 4. Initialize Notification Dispatcher
    let notifiers = Arc::new(NotificationManager);
    let arr_stats_cache = engines::arr_stats_poller::new_cache();
    let engine_registry = engines::registry::new_registry();
    let ip_asn_db = ip_asn::new_cache();
    let hardlink_cache = engines::hardlink_checker::HardlinkCache::default();

    // 5. Build Shared AppState
    let state = AppState {
        config: config_mgr.clone(),
        db: db.clone(),
        fetcher_pool: fetcher_pool.clone(),
        notifiers: notifiers.clone(),
        rate_limiter: auth::RateLimiter::new(),
        ws_tickets: auth::WsTicketStore::new(),
        mobile_pairs: auth::MobilePairingStore::new(),
        arr_stats_cache: arr_stats_cache.clone(),
        engine_registry: engine_registry.clone(),
        event_bus: event_bus.clone(),
        ip_asn_db: ip_asn_db.clone(),
        hardlink_cache: hardlink_cache.clone(),
        oidc_states: auth::oidc::OidcStateStore::default(),
    };

    // 6. Launch Background Engine Supervisor
    let engine_shutdown_tx = engines::start_all_engines(config_mgr.clone(), fetcher_pool.clone(), db.clone(), notifiers, arr_stats_cache, ip_asn_db, hardlink_cache, engine_registry, event_bus);
    info!("Background worker engines started successfully");

    // 7. Build API & Web Routers
    let app = api::build_api_router(state.clone())
        .fallback(web::static_handler)
        .layer(axum::middleware::from_fn(api::security::security_headers))
        // Room for config backups and batches of .torrent files (axum's default of 2 MB
        // refused them), without letting a webhook body grow without bound.
        .layer(axum::extract::DefaultBodyLimit::max(32 * 1024 * 1024))
        .layer(tower_http::compression::CompressionLayer::new())
        // Outermost: forwarded headers from untrusted senders never reach anything else.
        .layer(axum::middleware::from_fn(api::security::strip_untrusted_forwarded));

    // 8. Start HTTP / HTTPS Server
    // `SocketAddr::new` also handles IPv6 addresses like "::", which "{addr}:{port}" can't.
    let addr: SocketAddr = match config.system.bind_addr.trim_matches(|c| c == '[' || c == ']').parse::<std::net::IpAddr>() {
        Ok(ip) => SocketAddr::new(ip, config.system.port),
        Err(_) => format!("{}:{}", config.system.bind_addr, config.system.port).parse()?,
    };

    let (auto_cert, auto_key) = auto_discover_ssl();
    let ssl_cert = ssl_cert_opt.or(config.system.ssl_cert.clone()).or(auto_cert);
    let ssl_key = ssl_key_opt.or(config.system.ssl_key.clone()).or(auto_key);
    // The command line wins, then the setting. Certificates found on disk no longer switch
    // HTTPS on when the setting says off.
    let ssl_enabled = ssl_enabled_cli.unwrap_or(config.system.ssl_enabled);
    if !ssl_enabled && ssl_cert.is_some() && ssl_key.is_some() && ssl_enabled_cli.is_none() {
        info!("A TLS certificate was found but HTTPS is turned off in Settings; serving plain HTTP.");
    }

    let handle = Handle::new();
    let handle_clone = handle.clone();
    tokio::spawn(async move {
        shutdown_signal().await;
        let _ = engine_shutdown_tx.send(true);
        handle_clone.graceful_shutdown(Some(std::time::Duration::from_secs(5)));
    });

    if ssl_enabled {
        if let (Some(cert_path), Some(key_path)) = (ssl_cert, ssl_key) {
            info!("🔒 Loading TLS certificates (Cert: {}, Key: {})...", cert_path, key_path);
            let rustls_config = RustlsConfig::from_pem_file(&cert_path, &key_path).await?;
            auth::middleware::set_native_tls(true);
            info!("🔒 Conduit HTTPS Server listening on https://{}", addr);
            info!("Swagger API documentation available at https://{}/swagger-ui", addr);

            axum_server::bind_rustls(addr, rustls_config)
                .handle(handle)
                .serve(app.into_make_service_with_connect_info::<std::net::SocketAddr>())
                .await?;
        } else {
            warn!("⚠️ SSL enabled in configuration but missing certificate or private key paths! Falling back to standard HTTP.");
            info!("Conduit HTTP Server listening on http://{}", addr);
            info!("Swagger API documentation available at http://{}/swagger-ui", addr);

            axum_server::bind(addr)
                .handle(handle)
                .serve(app.into_make_service_with_connect_info::<std::net::SocketAddr>())
                .await?;
        }
    } else {
        info!("Conduit HTTP Server listening on http://{}", addr);
        info!("Swagger API documentation available at http://{}/swagger-ui", addr);

        axum_server::bind(addr)
            .handle(handle)
            .serve(app.into_make_service_with_connect_info::<std::net::SocketAddr>())
            .await?;
    }

    // Let the engines see the shutdown flag, then fold the WAL into the database file so a
    // stop never leaves recent writes only in the -wal file.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    match db.checkpoint() {
        Ok(()) => info!("Database checkpointed."),
        Err(e) => warn!("Database checkpoint on shutdown failed: {e}"),
    }
    info!("Conduit daemon stopped cleanly.");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            info!("Received Ctrl+C, initiating graceful shutdown...");
        },
        _ = terminate => {
            info!("Received SIGTERM, initiating graceful shutdown...");
        },
    }
}

fn auto_discover_ssl() -> (Option<String>, Option<String>) {
    let candidate_dirs = ["/data/ssl", "/data/certs", "/data", "ssl", "./ssl", "data/ssl"];
    let cert_names = [
        "conduit.crt", "conduit.pem", "conduit-fullchain.pem",
        "fullchain.pem", "cert.pem", "tls.crt",
    ];
    let key_names = [
        "conduit.key", "conduit-key.pem",
        "privkey.pem", "key.pem", "tls.key",
    ];

    let mut found_cert = None;
    let mut found_key = None;

    for dir in &candidate_dirs {
        let dir_path = std::path::Path::new(dir);
        if dir_path.is_dir() {
            if found_cert.is_none() {
                for c in &cert_names {
                    let p = dir_path.join(c);
                    if p.is_file() {
                        found_cert = Some(p.to_string_lossy().to_string());
                        break;
                    }
                }
            }
            if found_key.is_none() {
                for k in &key_names {
                    let p = dir_path.join(k);
                    if p.is_file() {
                        found_key = Some(p.to_string_lossy().to_string());
                        break;
                    }
                }
            }
        }
        if found_cert.is_some() && found_key.is_some() {
            break;
        }
    }

    (found_cert, found_key)
}
