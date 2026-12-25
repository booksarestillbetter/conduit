use async_trait::async_trait;
use crate::config::{FetcherNodeConfig, RetrieverClientType};
use crate::models::{
    NativeCircuitBreakerStatus, NodeAlert, NodeCapabilities, Torrent, TorrentMetadata,
    TorrentMetadataPatch,
};

#[async_trait]
pub trait TorrentClientTrait: Send + Sync {
    fn node_name(&self) -> &str;
    fn config(&self) -> &FetcherNodeConfig;
    fn client_type(&self) -> RetrieverClientType;

    /// Detects optional native features this specific daemon instance supports (e.g. a
    /// built-in tracker circuit breaker). Default: none — only backends that can actually
    /// support a given feature need to override this.
    async fn get_capabilities(&self) -> anyhow::Result<NodeCapabilities> {
        Ok(NodeCapabilities::baseline(self.client_type()))
    }

    /// A feed of live events from this node, for backends whose daemon pushes them (Synapse).
    /// Default: none, and the node is only observed by polling.
    fn subscribe_alerts(&self) -> Option<tokio::sync::broadcast::Receiver<NodeAlert>> {
        None
    }

    /// Lists this node's own native tracker circuit breaker status, for backends where
    /// `get_capabilities().native_tracker_circuit_breaker` is true. Default: empty — only
    /// meaningful once a backend actually has a native breaker to report.
    async fn list_circuit_breakers(&self) -> anyhow::Result<Vec<NativeCircuitBreakerStatus>> {
        Ok(Vec::new())
    }

    /// Forces a tracker host's native breaker into a tripped state.
    async fn force_trip_circuit_breaker(&self, _host: &str) -> anyhow::Result<()> {
        anyhow::bail!("Native tracker circuit breaker force-trip is not supported by {}", self.client_type())
    }

    /// Clears a tracker host's native breaker state entirely.
    async fn force_reset_circuit_breaker(&self, _host: &str) -> anyhow::Result<()> {
        anyhow::bail!("Native tracker circuit breaker force-reset is not supported by {}", self.client_type())
    }

    async fn get_torrents(&self, ids: Option<Vec<i64>>) -> anyhow::Result<Vec<Torrent>>;
    async fn get_torrent_details(&self, id: i64) -> anyhow::Result<Torrent>;
    async fn get_torrent_details_by_hash(&self, hash: &str) -> anyhow::Result<Torrent>;
    async fn add_torrent(
        &self,
        magnet_or_url: Option<&str>,
        metainfo_b64: Option<&str>,
        download_dir: Option<&str>,
        paused: bool,
    ) -> anyhow::Result<serde_json::Value>;
    async fn start_torrents(&self, ids: &[i64], now: bool) -> anyhow::Result<()>;
    async fn stop_torrents(&self, ids: &[i64]) -> anyhow::Result<()>;
    async fn verify_torrents(&self, ids: &[i64]) -> anyhow::Result<()>;
    async fn reannounce_torrents(&self, ids: &[i64]) -> anyhow::Result<()>;
    async fn remove_torrents(&self, ids: &[i64], delete_local_data: bool) -> anyhow::Result<()>;
    async fn set_location(&self, ids: &[i64], location: &str, move_data: bool) -> anyhow::Result<()>;
    async fn queue_move(&self, ids: &[i64], direction: &str) -> anyhow::Result<()>;
    async fn set_sequential_download(&self, ids: &[i64], enabled: bool) -> anyhow::Result<()>;
    async fn rename_path(&self, id: i64, path: &str, new_name: &str) -> anyhow::Result<serde_json::Value>;
    async fn set_turtle_mode(&self, enabled: bool) -> anyhow::Result<()>;
    async fn update_blocklist(&self) -> anyhow::Result<i64>;
    /// Uses the blocklist Conduit hosts, or stops using it. Returns how many ranges are active.
    async fn apply_blocklist(&self, _list: &crate::HostedBlocklist) -> anyhow::Result<i64> {
        Err(crate::models::unsupported(format!("Conduit can't give {} a blocklist", self.client_type())))
    }
    /// What the fetcher runs when a download finishes: `script` itself when it's that one, set up
    /// the way it needs, else whatever is there. `None` when nothing is.
    async fn done_script(&self, _script: &str) -> anyhow::Result<Option<String>> {
        Err(crate::models::unsupported(format!("Conduit can't read {}'s done-script setting", self.client_type())))
    }
    /// Runs `script` when a download finishes, or stops running it.
    async fn set_done_script(&self, _script: &str, _enabled: bool) -> anyhow::Result<()> {
        Err(crate::models::unsupported(format!("Conduit can't change {}'s done-script setting", self.client_type())))
    }
    async fn get_free_space(&self, path: &str) -> anyhow::Result<i64>;
    /// Free space plus, where the daemon reports it, the drive's total size.
    async fn get_disk_space(&self, path: &str) -> anyhow::Result<crate::models::DiskSpace> {
        Ok(crate::models::DiskSpace { free: self.get_free_space(path).await?, total: None })
    }
    async fn get_session(&self) -> anyhow::Result<serde_json::Value>;
    async fn set_session(&self, settings: serde_json::Value) -> anyhow::Result<()>;
    async fn get_session_stats(&self) -> anyhow::Result<serde_json::Value>;
    async fn test_port(&self) -> anyhow::Result<bool>;
    async fn replace_trackers(&self, id: i64, tracker_list: &str, old_url: &str, new_url: &str) -> anyhow::Result<()>;

    /// Toggles super-seeding mode on the given torrents.
    async fn set_super_seeding(&self, _ids: &[i64], _enabled: bool) -> anyhow::Result<()> {
        Err(crate::models::unsupported(format!("Super-seeding is not supported by {}", self.client_type())))
    }

    /// Toggles first/last piece priority on the given torrents.
    async fn set_first_last_piece_priority(&self, _ids: &[i64], _enabled: bool) -> anyhow::Result<()> {
        Err(crate::models::unsupported(format!("First/last piece priority is not supported by {}", self.client_type())))
    }

    /// Applies a partial update to a torrent's category/tags/seed limits, returning the
    /// metadata as it stands after the update.
    async fn update_torrent_metadata(&self, _id: i64, _patch: TorrentMetadataPatch) -> anyhow::Result<TorrentMetadata> {
        Err(crate::models::unsupported(format!("Category/tags/seed-limit metadata is not supported by {}", self.client_type())))
    }

    /// Exports a torrent's own `.torrent` file, returning `(filename, bytes)`.
    async fn export_torrent(&self, _id: i64) -> anyhow::Result<(String, Vec<u8>)> {
        Err(crate::models::unsupported(format!(".torrent export is not supported by {}", self.client_type())))
    }
}
