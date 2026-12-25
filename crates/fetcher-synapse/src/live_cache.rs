//! High-performance local caching engine backed by the live delta stream.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::RwLock;
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};

use crate::client::SynapseClient;
use crate::proto::v2::torrent_list_event::Event;
use crate::proto::v2::{TorrentDelta, TorrentSummary};

/// Force a full reconnect (and therefore a fresh snapshot) on this cadence even when the
/// stream looks perfectly healthy. A single delta carrying multiple torrents' changes
/// (`Event::UpdatedBatch`) that the daemon sends but this client doesn't yet know how to
/// decode -- or any other silently-dropped update -- otherwise leaves a torrent's cached
/// field stuck at a stale value forever, since the daemon only resends a field when it next
/// changes, not on a schedule. This is cheap insurance against exactly that class of bug.
const PERIODIC_RESYNC_INTERVAL: Duration = Duration::from_secs(300);

/// Thread-safe in-memory cache of all active swarms synchronized via sparse delta streams.
#[derive(Clone)]
pub struct SynapseLiveCache {
    torrents: Arc<RwLock<HashMap<String, TorrentSummary>>>,
    connected: Arc<AtomicBool>,
    _task_handle: Arc<AbortOnDrop>,
}

struct AbortOnDrop(JoinHandle<()>);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl SynapseLiveCache {
    /// Spawns a background task maintaining a synchronized local replica of all swarms.
    pub fn spawn(client: SynapseClient) -> Self {
        let torrents = Arc::new(RwLock::new(HashMap::new()));
        let connected = Arc::new(AtomicBool::new(false));

        let cache_clone = torrents.clone();
        let conn_clone = connected.clone();

        let handle = tokio::spawn(async move {
            run_delta_sync_loop(client, cache_clone, conn_clone).await;
        });

        Self {
            torrents,
            connected,
            _task_handle: Arc::new(AbortOnDrop(handle)),
        }
    }

    /// Whether the background stream is actively connected to the Synapse daemon.
    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    /// Returns a point-in-time snapshot list of all currently tracked torrents.
    pub fn list_torrents(&self) -> Vec<TorrentSummary> {
        self.torrents.read().values().cloned().collect()
    }

    /// Looks up a specific torrent by its info-hash.
    pub fn get_torrent(&self, hash: &str) -> Option<TorrentSummary> {
        // Keys are stored lowercase; callers may pass an uppercase hash.
        self.torrents.read().get(&hash.to_ascii_lowercase()).cloned()
    }

    /// Returns the total number of cached torrents.
    pub fn count(&self) -> usize {
        self.torrents.read().len()
    }
}

async fn run_delta_sync_loop(
    client: SynapseClient,
    torrents: Arc<RwLock<HashMap<String, TorrentSummary>>>,
    connected: Arc<AtomicBool>,
) {
    let mut backoff = Duration::from_secs(1);
    let max_backoff = Duration::from_secs(30);

    loop {
        debug!("Connecting to Synapse live delta stream at {}", client.endpoint());
        let mut periodic_resync_due = false;
        match client.subscribe_torrents(250, 100).await {
            Ok(mut stream) => {
                info!("Connected to Synapse live delta stream");
                connected.store(true, Ordering::Release);
                // The backoff resets only once the stream has actually delivered something, so
                // a daemon that accepts and immediately drops the stream isn't hammered.
                let mut received_any = false;

                let mut snapshot_buffer: Vec<TorrentSummary> = Vec::new();
                let resync_deadline = tokio::time::sleep(PERIODIC_RESYNC_INTERVAL);
                tokio::pin!(resync_deadline);

                loop {
                    let next = tokio::select! {
                        biased;
                        _ = &mut resync_deadline => {
                            periodic_resync_due = true;
                            break;
                        }
                        msg = stream.message() => msg,
                    };
                    if matches!(next, Ok(Some(_))) && !received_any {
                        received_any = true;
                        backoff = Duration::from_secs(1);
                    }
                    match next {
                        Ok(Some(event)) => match event.event {
                            Some(Event::Snapshot(chunk)) => {
                                snapshot_buffer.extend(chunk.items);
                                if chunk.is_last_chunk {
                                    let mut map = HashMap::with_capacity(snapshot_buffer.len());
                                    for t in snapshot_buffer.drain(..) {
                                        map.insert(t.hash.to_ascii_lowercase(), t);
                                    }
                                    *torrents.write() = map;
                                    debug!("Applied full torrent snapshot ({} swarms)", torrents.read().len());
                                }
                            }
                            Some(Event::Added(t)) => {
                                torrents.write().insert(t.hash.to_ascii_lowercase(), t);
                            }
                            Some(Event::Updated(delta)) => {
                                apply_delta(&mut torrents.write(), delta);
                            }
                            Some(Event::UpdatedBatch(batch)) => {
                                apply_batch(&mut torrents.write(), batch.deltas);
                            }
                            Some(Event::RemovedHash(hash)) => {
                                torrents.write().remove(&hash.to_ascii_lowercase());
                            }
                            None => {}
                        },
                        _ => break,
                    }
                }

                if periodic_resync_due {
                    // Planned: the cache stays valid until the new snapshot replaces it.
                    debug!("Periodic Synapse live-cache resync due; reconnecting for a fresh snapshot");
                } else {
                    warn!("Synapse delta stream ended, will reconnect");
                    connected.store(false, Ordering::Release);
                }
            }
            Err(e) => {
                connected.store(false, Ordering::Release);
                warn!("Failed to connect to Synapse stream: {e}; retrying in {:?}", backoff);
            }
        }

        if periodic_resync_due {
            // A planned, healthy resync -- reconnect right away, not subject to error backoff.
            backoff = Duration::from_secs(1);
            continue;
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(max_backoff);
    }
}

fn apply_delta(torrents: &mut HashMap<String, TorrentSummary>, delta: TorrentDelta) {
    if let Some(t) = torrents.get_mut(&delta.hash.to_ascii_lowercase()) {
        if let Some(pos) = delta.queue_position {
            t.queue_position = pos;
        }
        if let Some(progress) = delta.progress {
            t.progress = progress;
        }
        if let Some(state) = delta.state {
            t.state = state;
        }
        if let Some(rate_dl) = delta.rate_download {
            t.rate_download = rate_dl;
        }
        if let Some(rate_ul) = delta.rate_upload {
            t.rate_upload = rate_ul;
        }
        if let Some(peers) = delta.peers_connected {
            t.peers_connected = peers;
        }
        if let Some(sending) = delta.peers_sending {
            t.peers_sending = sending;
        }
        if let Some(eta) = delta.eta_seconds {
            t.eta_seconds = eta;
        }
        if let Some(ratio) = delta.ratio {
            t.ratio = ratio;
        }
        if delta.uploaded_bytes.is_some() {
            t.uploaded_bytes = delta.uploaded_bytes;
        }
        if delta.error_message.is_some() {
            t.error_message = delta.error_message;
        }
    }
}

/// Applies every delta in a coalesced `Event::UpdatedBatch` -- the daemon sends this instead
/// of several individual `Event::Updated` messages whenever more than one torrent changes in
/// the same flush window (see `TorrentListEvent.event`'s `updated_batch` variant). Before this
/// variant existed in Conduit's vendored proto, a batch like this decoded as `event: None` and
/// every delta inside it was silently dropped -- see the module doc comment on
/// `PERIODIC_RESYNC_INTERVAL` for the symptom this caused.
fn apply_batch(torrents: &mut HashMap<String, TorrentSummary>, deltas: Vec<TorrentDelta>) {
    for delta in deltas {
        apply_delta(torrents, delta);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(hash: &str) -> TorrentSummary {
        TorrentSummary {
            hash: hash.to_string(),
            rate_upload: 131072,
            peers_connected: 4,
            ..Default::default()
        }
    }

    #[test]
    fn apply_delta_only_touches_fields_the_delta_carries() {
        let mut torrents = HashMap::new();
        torrents.insert("aa".to_string(), summary("aa"));

        apply_delta(
            &mut torrents,
            TorrentDelta {
                hash: "aa".to_string(),
                peers_connected: Some(0),
                rate_upload: Some(0),
                ..Default::default()
            },
        );

        let t = &torrents["aa"];
        assert_eq!(t.rate_upload, 0, "rate_upload should follow the delta down to 0");
        assert_eq!(t.peers_connected, 0);
    }

    /// Regression test for the stale-upload-rate bug: a single `Event::Updated` per changed
    /// torrent works today, but a batch covering several torrents at once must update every
    /// one of them, not just the first or none at all.
    #[test]
    fn apply_batch_updates_every_torrent_in_the_batch() {
        let mut torrents = HashMap::new();
        torrents.insert("aa".to_string(), summary("aa"));
        torrents.insert("bb".to_string(), summary("bb"));
        torrents.insert("cc".to_string(), summary("cc"));

        apply_batch(
            &mut torrents,
            vec![
                TorrentDelta {
                    hash: "aa".to_string(),
                    rate_upload: Some(0),
                    peers_connected: Some(0),
                    ..Default::default()
                },
                TorrentDelta {
                    hash: "bb".to_string(),
                    rate_upload: Some(0),
                    peers_connected: Some(0),
                    ..Default::default()
                },
                TorrentDelta {
                    hash: "cc".to_string(),
                    rate_upload: Some(0),
                    peers_connected: Some(0),
                    ..Default::default()
                },
            ],
        );

        for hash in ["aa", "bb", "cc"] {
            let t = &torrents[hash];
            assert_eq!(t.rate_upload, 0, "{hash} should have been corrected by the batch");
            assert_eq!(t.peers_connected, 0, "{hash} should have been corrected by the batch");
        }
    }
}
