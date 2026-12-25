// src/events.rs
//! The process-wide pub/sub bus behind Conduit's WebSocket channels. One in-process
//! `tokio::sync::broadcast` channel, not Redis or any external service — Conduit is a single
//! self-hosted binary, every publisher and every WebSocket connection already live in the same
//! process, so a broadcast channel gives cheap fan-out to N subscribers with zero deployment
//! surface. See docs/webhook_reference.md-adjacent architecture notes for the fuller rationale.
//!
//! Publishing is always push-on-write or push-on-poll-tick, never a separate broadcast timer:
//! DB-backed data (events, pipeline items) publishes from inside the same write that already
//! happens (`Database::log_event`, `Database::save_arr_grab`); external-API-backed data
//! (arr stats, platform health) publishes at the end of the same background-poller cycle that
//! already refreshes its REST-facing cache — so the cache and the broadcast can never drift out
//! of sync with each other.

use serde::Serialize;
use std::sync::Arc;
use tokio::sync::broadcast;

/// Generous enough that a burst of writes (e.g. a season-pack import logging several events at
/// once) doesn't lag a slow WebSocket consumer into missed messages; a lagged receiver just
/// skips ahead rather than blocking any publisher, which is the correct behavior for live
/// telemetry (a client that reconnects re-fetches the REST snapshot anyway).
const CHANNEL_CAPACITY: usize = 256;

pub const TOPIC_EVENTS: &str = "events";
pub const TOPIC_PIPELINE: &str = "pipeline";
pub const TOPIC_ARR_STATS: &str = "arr_stats";
pub const TOPIC_PLATFORM_HEALTH: &str = "platform_health";
/// The bell's list changed; pages fetch it again.
pub const TOPIC_NOTICES: &str = "notices";
/// Someone was signed out: live connections check whether they may stay. Never sent to clients.
pub const TOPIC_SESSIONS: &str = "sessions";
/// Live alerts pushed by nodes whose daemon streams them (Synapse): torrent finished, peer
/// banned, tracker announced, ... Payload is a `fetcher_core::NodeAlert`. Subscribe-gated like
/// every topic except telemetry.
pub const TOPIC_NODE_ALERTS: &str = "node_alerts";
/// The always-on cluster telemetry snapshot (aggregate stats + enriched torrent list),
/// published once per tick by `engines::telemetry::run_telemetry_publisher` and forwarded
/// unconditionally (not gated by a client's `subscribed_topics`) to every WebSocket connection
/// by `api::ws::handle_socket` — this is the pre-channel-system default stream every client
/// gets regardless of whether it ever sends a `subscribe` message.
pub const TOPIC_TELEMETRY: &str = "telemetry";

/// One published message, already turned into the exact WebSocket text every connection sends:
/// serialized once here instead of once per connected client.
#[derive(Debug, Clone)]
pub struct ChannelEvent {
    pub topic: Arc<str>,
    pub frame: Arc<str>,
}

impl ChannelEvent {
    /// The message's `data` (or, for telemetry, the whole message) as JSON: for tests and the
    /// rare in-process reader.
    pub fn data(&self) -> serde_json::Value {
        let v: serde_json::Value = serde_json::from_str(&self.frame).unwrap_or_default();
        if &*self.topic == TOPIC_TELEMETRY {
            v
        } else {
            v.get("data").cloned().unwrap_or_default()
        }
    }
}

pub type EventBus = broadcast::Sender<ChannelEvent>;

pub fn new_bus() -> EventBus {
    let (tx, _rx) = broadcast::channel(CHANNEL_CAPACITY);
    tx
}

/// Publishes `payload` on `topic` as `{"type":"channel","topic":..,"data":..}`. Silently drops
/// if nobody is listening (a `send` error just means "no subscribers right now") or if
/// serialization fails.
pub fn publish(bus: &EventBus, topic: &str, payload: &impl Serialize) {
    if bus.receiver_count() == 0 {
        return;
    }
    let (Ok(data), Ok(topic_json)) = (serde_json::to_string(payload), serde_json::to_string(topic)) else {
        return;
    };
    let frame = format!(r#"{{"type":"channel","topic":{topic_json},"data":{data}}}"#);
    let _ = bus.send(ChannelEvent { topic: topic.into(), frame: frame.into() });
}

/// Publishes an already-built message as is.
pub fn publish_frame(bus: &EventBus, topic: &str, frame: String) {
    if bus.receiver_count() == 0 {
        return;
    }
    let _ = bus.send(ChannelEvent { topic: topic.into(), frame: frame.into() });
}

/// Publishes `payload` as the whole message (the telemetry snapshot carries its own `type`).
pub fn publish_pre_serialized(bus: &EventBus, topic: &str, payload: &impl Serialize) {
    if bus.receiver_count() == 0 {
        return;
    }
    if let Ok(json_str) = serde_json::to_string(payload) {
        let _ = bus.send(ChannelEvent { topic: topic.into(), frame: json_str.into() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_message_is_built_once_with_its_topic() {
        let bus = new_bus();
        let mut rx = bus.subscribe();
        publish(&bus, TOPIC_EVENTS, &serde_json::json!({"id": 7, "message": "a \"quoted\" word"}));
        let evt = rx.try_recv().unwrap();
        let v: serde_json::Value = serde_json::from_str(&evt.frame).unwrap();
        assert_eq!(v["type"], "channel");
        assert_eq!(v["topic"], "events");
        assert_eq!(evt.data()["message"], "a \"quoted\" word");
    }
}
