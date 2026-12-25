use async_trait::async_trait;
use fetcher_core::{
    FetcherDriverFactory, FetcherNodeConfig, RetrieverClientType, Torrent, TorrentClientTrait,
    TorrentFile, TorrentPeer, TrackerStat,
};
use parking_lot::RwLock;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;
use tracing::debug;

#[derive(Debug, Clone)]
pub struct DelugeClient {
    config: FetcherNodeConfig,
    http: reqwest::Client,
    cookie_session: Arc<RwLock<Option<String>>>,
    rpc_url: String,
    msg_id: Arc<AtomicI64>,
}

impl DelugeClient {
    pub fn new(config: FetcherNodeConfig) -> Self {
        let scheme = if config.use_ssl { "https" } else { "http" };
        let rpc_url = format!("{}://{}:{}/json", scheme, fetcher_core::url_host(&config.host), config.port);

        let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(15));
        if !config.verify_tls {
            builder = builder.danger_accept_invalid_certs(true);
        }
        let http = builder.build().unwrap_or_default();

        Self {
            config,
            http,
            cookie_session: Arc::new(RwLock::new(None)),
            rpc_url,
            msg_id: Arc::new(AtomicI64::new(1)),
        }
    }

    async fn ensure_authenticated(&self) -> anyhow::Result<()> {
        if self.cookie_session.read().is_some() {
            return Ok(());
        }

        let password = self.config.password.as_deref().unwrap_or("deluge");
        let id = self.msg_id.fetch_add(1, Ordering::Relaxed);
        let payload = json!({
            "method": "auth.login",
            "params": [password],
            "id": id,
        });

        let resp = self.http.post(&self.rpc_url).json(&payload).send().await?;
        if !resp.status().is_success() {
            return Err(anyhow::anyhow!("Deluge auth request failed (HTTP {})", resp.status()));
        }

        // A cookie alone doesn't mean success: Deluge answers {"result": false} for a wrong
        // password, and a proxy in front may set cookies of its own.
        let cookie = resp
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|c| c.to_str().ok())
            .filter_map(|c| c.split(';').next())
            .find(|c| c.trim_start().starts_with("_session_id="))
            .map(str::to_string);
        let body: Value = resp.json().await.unwrap_or_default();
        if !body.get("result").and_then(|r| r.as_bool()).unwrap_or(false) {
            return Err(anyhow::anyhow!("Deluge authentication rejected: invalid password"));
        }
        *self.cookie_session.write() = Some(cookie.unwrap_or_else(|| "auth_ok".to_string()));
        debug!("Authenticated with Deluge node {}", self.config.name);
        Ok(())
    }

    async fn send_rpc(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        self.ensure_authenticated().await?;

        for attempt in 0..2 {
            let id = self.msg_id.fetch_add(1, Ordering::Relaxed);
            let payload = json!({
                "method": method,
                "params": params,
                "id": id,
            });

            let mut req = self.http.post(&self.rpc_url).json(&payload);
            if let Some(ref cookie) = *self.cookie_session.read() {
                if cookie != "auth_ok" {
                    req = req.header(reqwest::header::COOKIE, cookie);
                }
            }

            let resp = req.send().await?;
            if !resp.status().is_success() {
                return Err(anyhow::anyhow!("Deluge HTTP error (HTTP {})", resp.status()));
            }

            let body: Value = resp.json().await?;
            if let Some(err) = body.get("error") {
                if !err.is_null() {
                    let err_msg = err.get("message").and_then(|m| m.as_str()).unwrap_or("Deluge RPC error");
                    if err_msg.to_lowercase().contains("not authenticated") && attempt == 0 {
                        *self.cookie_session.write() = None;
                        self.ensure_authenticated().await?;
                        continue;
                    }
                    return Err(anyhow::anyhow!("Deluge RPC error: {}", err_msg));
                }
            }

            return Ok(body.get("result").cloned().unwrap_or(Value::Null));
        }

        Err(anyhow::anyhow!("Failed Deluge RPC call after re-authentication"))
    }

    async fn plugin_enabled(&self, name: &str) -> anyhow::Result<bool> {
        let on = self.send_rpc("core.get_enabled_plugins", json!([])).await?;
        Ok(on.as_array().is_some_and(|p| p.iter().any(|n| n == name)))
    }

    /// Ids of the Execute plugin's commands (`[id, event, command]`) that run `script` when a
    /// download finishes.
    async fn done_commands(&self, script: &str) -> anyhow::Result<Vec<String>> {
        let all = self.send_rpc("execute.get_commands", json!([])).await?;
        Ok(all
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c[1] == "complete" && c[2] == script)
            .filter_map(|c| c[0].as_str().map(str::to_string))
            .collect())
    }

    fn map_deluge_to_torrent(&self, hash: &str, obj: &Value) -> Torrent {
        let numeric_id = fetcher_core::id_from_hash(hash);
        let name = obj.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let state = obj.get("state").and_then(|v| v.as_str()).unwrap_or("");
        let progress = obj.get("progress").and_then(|v| v.as_f64()).unwrap_or(0.0) / 100.0;
        let upspeed = obj.get("upload_payload_rate").and_then(|v| v.as_i64()).unwrap_or(0);
        let dlspeed = obj.get("download_payload_rate").and_then(|v| v.as_i64()).unwrap_or(0);
        let uploaded = obj.get("total_uploaded").and_then(|v| v.as_i64()).unwrap_or(0);
        let downloaded = obj.get("total_done").and_then(|v| v.as_i64()).unwrap_or(0);
        let total_size = obj.get("total_size").and_then(|v| v.as_i64()).unwrap_or(0);
        let ratio = obj.get("ratio").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let eta = obj.get("eta").and_then(|v| v.as_i64()).unwrap_or(0);
        let save_path = obj.get("save_path").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let time_added = obj.get("time_added").and_then(|v| v.as_i64()).unwrap_or(0);
        let num_seeds = obj.get("num_seeds").and_then(|v| v.as_i64()).unwrap_or(0);
        let num_peers = obj.get("num_peers").and_then(|v| v.as_i64()).unwrap_or(0);

        // "files" ({index, path, size, offset} per Deluge's Torrent.get_files) and
        // "file_progress" (a flat list of 0.0-1.0 fractions, indexed identically to
        // "files") are only present when explicitly requested -- see
        // `get_torrent_details_by_hash`, the only caller that asks for them.
        let files = obj.get("files").and_then(|v| v.as_array()).map(|files_arr| {
            let progress_arr = obj.get("file_progress").and_then(|v| v.as_array());
            files_arr
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let length = f.get("size").and_then(|v| v.as_i64()).unwrap_or(0);
                    let frac = progress_arr
                        .and_then(|p| p.get(i))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    TorrentFile {
                        name: f.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        bytes_completed: (length as f64 * frac) as i64,
                        length,
                    }
                })
                .collect::<Vec<_>>()
        });

        let (status_code, error_str) = match state {
            "Downloading" => (4, None),
            "Seeding" => (6, None),
            "Paused" => (0, None),
            "Checking" => (2, None),
            "Queued" => (3, None),
            // Deluge's "Error" state is a local problem (disk, files).
            "Error" => (0, Some("Deluge reported error state".to_string())),
            _ => (0, None),
        };

        // "Announce OK", "Warning: …" or "Error: …" for the tracker in use.
        let tracker_status = obj.get("tracker_status").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let announce_ok = tracker_status == "Announce OK";
        let tracker_error = tracker_status.strip_prefix("Error: ").map(str::to_string);
        let mut tracker_stats = Vec::new();
        if let Some(trackers_arr) = obj.get("trackers").and_then(|t| t.as_array()) {
            for tr in trackers_arr {
                if let Some(url) = tr.get("url").and_then(|u| u.as_str()) {
                    tracker_stats.push(TrackerStat {
                        announce: url.to_string(),
                        host: fetcher_core::tracker_host(url),
                        seeder_count: num_seeds,
                        leecher_count: num_peers,
                        download_count: 0,
                        last_announce_succeeded: announce_ok,
                        last_announce_result: tracker_status.clone(),
                        is_backup: false,
                        last_announce_time: None,
                        next_announce_time: None,
                    });
                }
            }
        }

        Torrent {
            id: numeric_id,
            name,
            hash_string: hash.to_string(),
            status: status_code,
            rate_upload: upspeed,
            rate_download: dlspeed,
            uploaded_ever: uploaded,
            downloaded_ever: downloaded,
            upload_ratio: ratio,
            total_size,
            size_when_done: total_size,
            left_until_done: (total_size as f64 * (1.0 - progress)).max(0.0) as i64,
            percent_done: progress,
            eta,
            eta_idle: None,
            // 3 = local error, 2 = tracker error (as Transmission numbers them).
            error: if error_str.is_some() { 3 } else if tracker_error.is_some() { 2 } else { 0 },
            error_string: error_str.or(tracker_error).unwrap_or_default(),
            peers_connected: num_seeds + num_peers,
            // num_seeds are connected seeds (they send to us); num_peers are connected
            // non-seeds (we send to them).
            peers_sending_to_us: num_seeds,
            peers_getting_from_us: num_peers,
            added_date: time_added,
            done_date: 0,
            download_dir: save_path,
            tracker_stats,
            queue_position: 0,
            files,
            peers: None,
            comment: None,
            creator: None,
            date_created: None,
            piece_count: None,
            piece_size: None,
            is_private: None,
            magnet_link: None,
            corrupt_ever: None,
            seconds_downloading: None,
            seconds_seeding: obj.get("seeding_time").and_then(|v| v.as_i64()),
            activity_date: None,
            sequential_download: false,
            pieces: None,
            availability: None,
            category: None,
            tags: Vec::new(),
            seed_ratio_limit: None,
            seed_time_limit_secs: None,
            super_seeding: false,
            first_last_piece_priority: false,
        }
    }
}

#[async_trait]
impl TorrentClientTrait for DelugeClient {
    fn node_name(&self) -> &str {
        &self.config.name
    }

    fn config(&self) -> &FetcherNodeConfig {
        &self.config
    }

    fn client_type(&self) -> RetrieverClientType {
        RetrieverClientType::Deluge
    }

    async fn get_torrents(&self, _ids: Option<Vec<i64>>) -> anyhow::Result<Vec<Torrent>> {
        let fields = vec![
            "name", "hash", "state", "progress", "upload_payload_rate", "download_payload_rate",
            "total_uploaded", "total_done", "total_size", "tracker_status", "trackers",
            "save_path", "time_added", "num_seeds", "num_peers", "total_seeds", "total_peers",
            "eta", "ratio", "seeding_time",
        ];

        let result = self.send_rpc("core.get_torrents_status", json!([{}, fields])).await?;
        // An answer we can't read is an error, not an empty list: an empty list makes every
        // torrent look gone.
        let map: HashMap<String, Value> = serde_json::from_value(result)
            .map_err(|e| anyhow::anyhow!("Unreadable torrent list from Deluge node {}: {}", self.config.name, e))?;

        Ok(map.iter().map(|(hash, obj)| self.map_deluge_to_torrent(hash, obj)).collect())
    }

    async fn get_torrent_details(&self, id: i64) -> anyhow::Result<Torrent> {
        let torrents = self.get_torrents(None).await?;
        let hash = torrents
            .into_iter()
            .find(|t| t.id == id)
            .map(|t| t.hash_string)
            .ok_or_else(|| anyhow::anyhow!("Torrent id {} not found on node {}", id, self.config.name))?;
        // The list has only summary fields; this adds files and peers.
        self.get_torrent_details_by_hash(&hash).await
    }

    async fn get_torrent_details_by_hash(&self, hash: &str) -> anyhow::Result<Torrent> {
        let fields = vec![
            "name", "hash", "state", "progress", "upload_payload_rate", "download_payload_rate",
            "total_uploaded", "total_done", "total_size", "tracker_status", "trackers",
            "save_path", "time_added", "num_seeds", "num_peers", "files", "file_progress", "peers", "ratio", "eta", "seeding_time",
        ];

        let result = self.send_rpc("core.get_torrent_status", json!([hash, fields])).await?;
        let mut torrent = self.map_deluge_to_torrent(hash, &result);
        if let Some(peers) = result.get("peers").and_then(|p| p.as_array()) {
            torrent.peers = Some(peers.iter().map(map_deluge_peer).collect());
        }
        Ok(torrent)
    }

    async fn add_torrent(
        &self,
        magnet_or_url: Option<&str>,
        metainfo_b64: Option<&str>,
        download_dir: Option<&str>,
        paused: bool,
    ) -> anyhow::Result<Value> {
        let mut opts = json!({ "add_paused": paused });
        if let Some(dir) = download_dir {
            opts["download_location"] = json!(dir);
        }

        if let Some(url) = magnet_or_url {
            // A link to a .torrent file is not a magnet link.
            let method = if url.trim_start().to_ascii_lowercase().starts_with("magnet:") {
                "core.add_torrent_magnet"
            } else {
                "core.add_torrent_url"
            };
            let res = self.send_rpc(method, json!([url, opts])).await?;
            return Ok(json!({ "result": "success", "hash": res }));
        }

        if let Some(b64) = metainfo_b64 {
            let res = self.send_rpc("core.add_torrent_file", json!(["torrent.torrent", b64, opts])).await?;
            return Ok(json!({ "result": "success", "hash": res }));
        }

        Err(anyhow::anyhow!("No torrent URL or metainfo payload provided"))
    }

    async fn start_torrents(&self, ids: &[i64], _now: bool) -> anyhow::Result<()> {
        let torrents = self.get_torrents(None).await?;
        let hashes: Vec<String> = torrents.into_iter().filter(|t| ids.contains(&t.id)).map(|t| t.hash_string).collect();
        if hashes.is_empty() {
            return Ok(());
        }
        self.send_rpc("core.resume_torrents", json!([hashes])).await?;
        Ok(())
    }

    async fn stop_torrents(&self, ids: &[i64]) -> anyhow::Result<()> {
        let torrents = self.get_torrents(None).await?;
        let hashes: Vec<String> = torrents.into_iter().filter(|t| ids.contains(&t.id)).map(|t| t.hash_string).collect();
        if hashes.is_empty() {
            return Ok(());
        }
        self.send_rpc("core.pause_torrents", json!([hashes])).await?;
        Ok(())
    }

    async fn verify_torrents(&self, ids: &[i64]) -> anyhow::Result<()> {
        let torrents = self.get_torrents(None).await?;
        let hashes: Vec<String> = torrents.into_iter().filter(|t| ids.contains(&t.id)).map(|t| t.hash_string).collect();
        if hashes.is_empty() {
            return Err(anyhow::anyhow!("None of the requested torrents were found on this node"));
        }
        // One RPC per hash, and deliberately not `?` on the first error — a failure on one
        // torrent used to silently abort the loop (via `let _ =`, swallowed) and leave every
        // later torrent in the batch unrecheck, while the caller was told the whole batch
        // succeeded. Attempt every torrent regardless of earlier failures, then report if any
        // of them didn't actually take.
        let mut failed = Vec::new();
        for hash in &hashes {
            if let Err(e) = self.send_rpc("core.force_recheck", json!([[hash]])).await {
                failed.push(format!("{}: {}", hash, e));
            }
        }
        if !failed.is_empty() {
            return Err(anyhow::anyhow!("Recheck failed for {}/{} torrent(s): {}", failed.len(), hashes.len(), failed.join("; ")));
        }
        Ok(())
    }

    async fn reannounce_torrents(&self, ids: &[i64]) -> anyhow::Result<()> {
        let torrents = self.get_torrents(None).await?;
        let hashes: Vec<String> = torrents.into_iter().filter(|t| ids.contains(&t.id)).map(|t| t.hash_string).collect();
        if hashes.is_empty() {
            return Err(anyhow::anyhow!("None of the requested torrents were found on this node"));
        }
        let mut failed = Vec::new();
        for hash in &hashes {
            if let Err(e) = self.send_rpc("core.force_reannounce", json!([[hash]])).await {
                failed.push(format!("{}: {}", hash, e));
            }
        }
        if !failed.is_empty() {
            return Err(anyhow::anyhow!("Reannounce failed for {}/{} torrent(s): {}", failed.len(), hashes.len(), failed.join("; ")));
        }
        Ok(())
    }

    async fn remove_torrents(&self, ids: &[i64], delete_local_data: bool) -> anyhow::Result<()> {
        let torrents = self.get_torrents(None).await?;
        let hashes: Vec<String> = torrents.into_iter().filter(|t| ids.contains(&t.id)).map(|t| t.hash_string).collect();
        if hashes.is_empty() {
            return Err(anyhow::anyhow!("None of the requested torrents were found on this node"));
        }
        // Previously used `?` inside this loop: one removal failing (e.g. a transient RPC
        // error) returned immediately, abandoning every remaining torrent in the batch
        // un-removed while also reporting the whole node's batch as failed even though earlier
        // hashes in the loop had already been removed successfully. Remove every resolved hash
        // regardless of earlier failures, then report which ones didn't take.
        let mut failed = Vec::new();
        for hash in &hashes {
            if let Err(e) = self.send_rpc("core.remove_torrent", json!([hash, delete_local_data])).await {
                failed.push(format!("{}: {}", hash, e));
            }
        }
        if !failed.is_empty() {
            return Err(anyhow::anyhow!("Remove failed for {}/{} torrent(s): {}", failed.len(), hashes.len(), failed.join("; ")));
        }
        Ok(())
    }

    async fn set_location(&self, ids: &[i64], location: &str, _move_data: bool) -> anyhow::Result<()> {
        let torrents = self.get_torrents(None).await?;
        let hashes: Vec<String> = torrents.into_iter().filter(|t| ids.contains(&t.id)).map(|t| t.hash_string).collect();
        if hashes.is_empty() {
            return Ok(());
        }
        self.send_rpc("core.move_storage", json!([hashes, location])).await?;
        Ok(())
    }

    async fn queue_move(&self, ids: &[i64], direction: &str) -> anyhow::Result<()> {
        let torrents = self.get_torrents(None).await?;
        let hashes: Vec<String> = torrents.into_iter().filter(|t| ids.contains(&t.id)).map(|t| t.hash_string).collect();
        if hashes.is_empty() {
            return Ok(());
        }
        let method = match direction.to_lowercase().as_str() {
            "top" => "core.queue_top",
            "up" => "core.queue_up",
            "down" => "core.queue_down",
            "bottom" => "core.queue_bottom",
            other => return Err(anyhow::anyhow!("Invalid queue direction {}", other)),
        };
        // A single batched call (Deluge natively accepts the whole hash list) rather than
        // one RPC per torrent -- besides being slower, moving a multi-selection one torrent
        // at a time doesn't preserve their relative order the way a real batch move does,
        // and silently swallowing a per-call failure (the previous `let _ =` loop) hid any
        // torrent that failed to move from the caller entirely.
        self.send_rpc(method, json!([hashes])).await?;
        Ok(())
    }

    /// `sequential_download` is a per-torrent option under Deluge's generic
    /// `core.set_torrent_options(torrent_ids, options)` RPC (see `torrent.TorrentOptions`).
    async fn set_sequential_download(&self, ids: &[i64], enabled: bool) -> anyhow::Result<()> {
        let torrents = self.get_torrents(None).await?;
        let hashes: Vec<String> = torrents.into_iter().filter(|t| ids.contains(&t.id)).map(|t| t.hash_string).collect();
        if hashes.is_empty() {
            return Ok(());
        }
        self.send_rpc("core.set_torrent_options", json!([hashes, {"sequential_download": enabled}])).await?;
        Ok(())
    }

    /// Deluge splits file/folder renaming into two distinct RPCs: `core.rename_files`
    /// (by file index) and `core.rename_folder` (by current/new folder path string).
    /// `path` here is always a single file's current in-torrent relative path (the only
    /// caller is the per-file rename control in the torrent details UI, which lists
    /// individual files) -- so this resolves `path` to its file index via the same
    /// `files` listing `get_torrent_details_by_hash` now populates, then renames by index.
    async fn rename_path(&self, id: i64, path: &str, new_name: &str) -> anyhow::Result<Value> {
        let torrent = self.get_torrent_details(id).await?;
        let details = self.get_torrent_details_by_hash(&torrent.hash_string).await?;
        let files = details.files.unwrap_or_default();
        let index = files
            .iter()
            .position(|f| f.name == path)
            .ok_or_else(|| anyhow::anyhow!("No file matching path '{}' found in torrent", path))?;
        self.send_rpc("core.rename_files", json!([torrent.hash_string, [[index, new_name]]])).await?;
        Ok(json!({ "result": "success" }))
    }

    /// Unlike Transmission/qBittorrent, Deluge's core RPC has no built-in alternate-speed
    /// ("turtle mode") toggle -- only raw `max_download_speed`/`max_upload_speed` config
    /// values, with no remembered secondary "alt" limit pair to swap to/from. Implementing
    /// an equivalent would mean inventing new per-node "turtle speed" config that doesn't
    /// exist anywhere in Conduit today; returning a clear error here is honest about that
    /// gap instead of silently doing nothing while a UI toggle claims success.
    async fn set_turtle_mode(&self, _enabled: bool) -> anyhow::Result<()> {
        Err(fetcher_core::unsupported(
            "Deluge has no alternate-speed toggle; use per-node bandwidth limits instead",
        ))
    }

    /// Deluge blocks through its own Blocklist plugin, which comes with it. The plugin reads only
    /// IPv4, and stops at the first line it doesn't understand.
    async fn apply_blocklist(&self, list: &fetcher_core::HostedBlocklist) -> anyhow::Result<i64> {
        if !list.enabled {
            self.send_rpc("core.disable_plugin", json!(["Blocklist"])).await?;
            return Ok(0);
        }
        if list.url.is_empty() {
            anyhow::bail!("Fill in the address where fetchers can reach Conduit, so this one can download the list.");
        }
        if !self.plugin_enabled("Blocklist").await? {
            self.send_rpc("core.enable_plugin", json!(["Blocklist"])).await?;
        }
        // Conduit asks for every update itself.
        self.send_rpc("blocklist.set_config", json!([{ "url": list.url_v4, "check_after_days": 0, "load_on_start": true }])).await?;
        // It answers when the import is done, which can take longer than a request may.
        if let Err(e) = self.send_rpc("blocklist.check_import", json!([true])).await {
            if !e.downcast_ref::<reqwest::Error>().is_some_and(|e| e.is_timeout()) {
                return Err(e);
            }
        }
        for _ in 0..90 {
            let status = self.send_rpc("blocklist.get_status", json!([])).await?;
            if status["state"] == "Idle" {
                return match status["num_blocked"].as_i64() {
                    Some(n) if n > 0 => Ok(n),
                    _ => Err(anyhow::anyhow!("Its Blocklist plugin couldn't load the list from Conduit's address. Deluge's log says why.")),
                };
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        anyhow::bail!("Its Blocklist plugin was still loading the list after three minutes.")
    }

    async fn done_script(&self, script: &str) -> anyhow::Result<Option<String>> {
        if !self.plugin_enabled("Execute").await? {
            return Ok(None);
        }
        // Other commands may run too: they don't get in the way, so they aren't reported.
        Ok(self.done_commands(script).await?.first().map(|_| script.to_string()))
    }

    /// Deluge runs scripts through its own Execute plugin, which comes with it.
    async fn set_done_script(&self, script: &str, enabled: bool) -> anyhow::Result<()> {
        let was_on = self.plugin_enabled("Execute").await?;
        if !enabled {
            if was_on {
                for id in self.done_commands(script).await? {
                    self.send_rpc("execute.remove_command", json!([id])).await?;
                }
            }
            return Ok(());
        }
        if !was_on {
            self.send_rpc("core.enable_plugin", json!(["Execute"])).await?;
        }
        if self.done_commands(script).await?.is_empty() {
            self.send_rpc("execute.add_command", json!(["complete", script])).await?;
            // The plugin only starts listening for finished downloads when it's loaded.
            self.send_rpc("core.disable_plugin", json!(["Execute"])).await?;
            self.send_rpc("core.enable_plugin", json!(["Execute"])).await?;
        }
        Ok(())
    }

    async fn update_blocklist(&self) -> anyhow::Result<i64> {
        Err(fetcher_core::unsupported(
            "Deluge has no built-in blocklist to update; use the Blocklist plugin's own settings",
        ))
    }

    async fn get_free_space(&self, path: &str) -> anyhow::Result<i64> {
        let res = self.send_rpc("core.get_free_space", json!([path])).await?;
        Ok(res.as_i64().unwrap_or(0))
    }

    async fn get_session(&self) -> anyhow::Result<Value> {
        self.send_rpc("core.get_config", json!([])).await
    }

    async fn set_session(&self, settings: Value) -> anyhow::Result<()> {
        self.send_rpc("core.set_config", json!([settings])).await?;
        Ok(())
    }

    async fn get_session_stats(&self) -> anyhow::Result<Value> {
        self.send_rpc("core.get_session_state", json!([])).await
    }

    async fn test_port(&self) -> anyhow::Result<bool> {
        Err(fetcher_core::unsupported("Deluge has no port-check API"))
    }

    /// `tracker_list` is the caller's already-computed, post-replacement announce list --
    /// each line its own tier (see the caller in `src/api/torrent_routes.rs`). Deluge's
    /// `core.set_torrent_trackers` wants `[{"url", "tier"}]` rather than a flat string, so
    /// this just re-splits it back into that shape, assigning each line its own tier index
    /// (consistent with how the caller built it).
    async fn replace_trackers(&self, id: i64, tracker_list: &str, _old_url: &str, _new_url: &str) -> anyhow::Result<()> {
        let torrent = self.get_torrent_details(id).await?;
        let trackers: Vec<Value> = tracker_list
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .enumerate()
            .map(|(tier, url)| json!({"url": url, "tier": tier}))
            .collect();
        self.send_rpc("core.set_torrent_trackers", json!([torrent.hash_string, trackers])).await?;
        Ok(())
    }
}

pub struct DelugeDriverFactory;

impl FetcherDriverFactory for DelugeDriverFactory {
    fn client_type(&self) -> RetrieverClientType {
        RetrieverClientType::Deluge
    }

    fn create_client(&self, config: FetcherNodeConfig) -> Arc<dyn TorrentClientTrait> {
        Arc::new(DelugeClient::new(config))
    }
}


/// One entry of Deluge's `peers` status field (`client`, `country`, `ip` "addr:port",
/// `down_speed`, `up_speed`, `progress` 0–1, `seed`).
fn map_deluge_peer(p: &Value) -> TorrentPeer {
    let ip_port = p.get("ip").and_then(|v| v.as_str()).unwrap_or("");
    let (address, port) = match ip_port.rsplit_once(':') {
        Some((a, port)) => (a.trim_matches(|c| c == '[' || c == ']').to_string(), port.parse().unwrap_or(0)),
        None => (ip_port.to_string(), 0),
    };
    let down = p.get("down_speed").and_then(|v| v.as_i64()).unwrap_or(0);
    let up = p.get("up_speed").and_then(|v| v.as_i64()).unwrap_or(0);
    TorrentPeer {
        address,
        client_name: p.get("client").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        client_is_choked: false,
        client_is_interested: false,
        flagstr: String::new(),
        is_downloading_from: down > 0,
        is_encrypted: false,
        is_incoming: false,
        is_uploading_to: up > 0,
        is_utp: false,
        peer_is_choked: false,
        peer_is_interested: false,
        port,
        progress: p.get("progress").and_then(|v| v.as_f64()).unwrap_or(0.0),
        rate_to_client: down,
        rate_to_peer: up,
        country_code: p.get("country").and_then(|v| v.as_str()).filter(|c| !c.trim().is_empty()).map(|c| c.trim().to_string()),
        as_name: None,
    }
}
