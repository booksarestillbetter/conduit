// src/api/ws.rs
use crate::auth::AppState;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::StatusCode,
    response::IntoResponse,
};
use crate::events::{TOPIC_SESSIONS, TOPIC_TELEMETRY};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::collections::HashSet;
use tracing::debug;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct WsAuthParams {
    /// Single-use ticket minted via `POST /api/auth/ws-ticket` — required, the connection is
    /// rejected with 401 without one.
    ticket: Option<String>,
}

/// Client -> server control message. `{"type":"subscribe","topics":["pipeline","events",...]}`
/// opts this connection into additional push channels beyond the always-on `telemetry` stream
/// (unchanged from before this existed, for backward compatibility with any client that never
/// sends a subscribe message at all). `{"type":"unsubscribe","topics":[...]}` removes them.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMessage {
    Subscribe { topics: Vec<String> },
    Unsubscribe { topics: Vec<String> },
}

#[utoipa::path(
    get,
    path = "/api/ws",
    tag = "System",
    summary = "Real-time telemetry & channel WebSocket stream",
    description = "Upgrades to a WebSocket connection (not representable as a normal HTTP response — OpenAPI has no native WebSocket support, so this entry documents the protocol only). \
\
Server pushes a `{\"type\":\"telemetry\",\"stats\":...,\"torrents\":[...]}` snapshot every ~1s unconditionally, for backward compatibility with clients that predate the channel system below. \
\
Client may additionally send `{\"type\":\"subscribe\",\"topics\":[\"events\",\"pipeline\",\"arr_stats\",\"platform_health\"]}` (or `\"unsubscribe\"` with the same shape) at any time to opt into push-on-write/push-on-poll updates on those topics, delivered as `{\"type\":\"channel\",\"topic\":\"...\",\"data\":...}`: \
`events` and `pipeline` publish the instant a row is written to the database (new audit-log line / new or updated Arr grab); \
`arr_stats` and `platform_health` publish at the end of their respective ~30s/~5s background poller cycles.",
    params(WsAuthParams),
    responses(
        (status = 101, description = "Switching Protocols — WebSocket connection established"),
        (status = 401, description = "Missing or invalid WebSocket ticket")
    )
)]
pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Query(params): Query<WsAuthParams>,
) -> impl IntoResponse {
    // The WS upgrade previously accepted any connection with no server-side auth check at all —
    // the frontend sent a JWT in the query string, but nothing here ever validated it. Require
    // a valid, single-use ticket minted via the authenticated /api/auth/ws-ticket endpoint.
    let valid_user = params
        .ticket
        .as_deref()
        .and_then(|t| state.ws_tickets.redeem(t));

    match valid_user {
        Some(grant) => ws.on_upgrade(move |socket| handle_socket(socket, state, grant)).into_response(),
        None => (StatusCode::UNAUTHORIZED, "Missing or invalid WebSocket ticket").into_response(),
    }
}

/// Topics a client may subscribe to. `events` carries the audit and sign-in log, so it's for
/// admins only.
const OPEN_TOPICS: &[&str] = &["pipeline", "arr_stats", "platform_health", "notices"];
const ADMIN_TOPICS: &[&str] = &["events"];

fn topic_allowed(topic: &str, grant: &crate::auth::WsGrant) -> bool {
    OPEN_TOPICS.contains(&topic) || (grant.is_admin && ADMIN_TOPICS.contains(&topic))
}

/// Whether the session behind a connection is still valid (not signed out, password not
/// changed, token not revoked).
async fn session_still_valid(state: &AppState, grant: &crate::auth::WsGrant) -> bool {
    let db = state.db.clone();
    let grant = grant.clone();
    tokio::task::spawn_blocking(move || {
        if grant.is_api_token {
            db.api_token_active(&grant.user_id).unwrap_or(true)
        } else {
            match &grant.session {
                Some(claims) => db.session_user(claims, None).map(|u| u.is_some()).unwrap_or(true),
                None => db.get_user_by_id(&grant.user_id).map(|u| u.is_some()).unwrap_or(true),
            }
        }
    })
    .await
    .unwrap_or(true)
}

async fn handle_socket(socket: WebSocket, state: AppState, grant: crate::auth::WsGrant) {
    debug!("New WebSocket client connected");

    let (mut sender, mut receiver) = socket.split();
    let mut bus_rx = state.event_bus.subscribe();
    let mut subscribed_topics: HashSet<String> = HashSet::new();

    // Send one immediate snapshot on connect rather than making a fresh client wait up to 1s
    // for the shared publisher's next tick (see engines::telemetry::compute_snapshot — this is
    // the only place outside that engine's own loop that computes a snapshot, so it doesn't
    // reintroduce the per-tick-per-connection cost this design replaced).
    // The full torrent list once; after that the shared publisher sends only what changed.
    let initial = crate::engines::telemetry::full_snapshot_frame(&state.fetcher_pool, &state.db);
    if sender.send(Message::Text(initial.into())).await.is_err() {
        return;
    }

    let mut recheck = tokio::time::interval(std::time::Duration::from_secs(30));
    recheck.tick().await;

    loop {
        tokio::select! {
            // 0. End the stream once the session behind it is gone.
            _ = recheck.tick() => {
                if !session_still_valid(&state, &grant).await {
                    let _ = sender.send(Message::Close(None)).await;
                    break;
                }
            }

            // 1. Push-on-write/push-on-poll-tick channel events. `telemetry` is forwarded to
            // every connection unconditionally — it's the always-on default stream every client
            // gets whether or not it ever sends a `subscribe` message, unchanged in shape/cadence
            // from before the channel system existed (see engines::telemetry, which now computes
            // this once per tick for all connections instead of each connection computing its
            // own copy). Every other topic is filtered to what this connection subscribed to
            // (see events::TOPIC_* — events, pipeline, arr_stats, platform_health).
            bus_msg = bus_rx.recv() => {
                match bus_msg {
                    // Someone was signed out: don't wait for the next check to find out who.
                    Ok(evt) if &*evt.topic == TOPIC_SESSIONS => {
                        if !session_still_valid(&state, &grant).await {
                            let _ = sender.send(Message::Close(None)).await;
                            break;
                        }
                    }
                    // The message text was built once when it was published; every connection
                    // sends the same shared string.
                    Ok(evt) if &*evt.topic == TOPIC_TELEMETRY || subscribed_topics.contains(&*evt.topic) => {
                        if sender.send(Message::Text(evt.frame.as_ref().into())).await.is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    // A slow connection fell behind the broadcast buffer and missed messages.
                    // Tell it, so it can reload what it shows instead of silently going stale.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(missed)) => {
                        // Torrent deltas were lost too: start this connection over from a full list.
                        let full = crate::engines::telemetry::full_snapshot_frame(&state.fetcher_pool, &state.db);
                        if sender.send(Message::Text(full.into())).await.is_err() {
                            break;
                        }
                        let mut topics: Vec<&String> = subscribed_topics.iter().collect();
                        topics.sort();
                        let notice = serde_json::json!({"type": "resync", "missed": missed, "topics": topics});
                        if sender.send(Message::Text(notice.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }

            // 2. Client control messages (subscribe/unsubscribe) and close detection.
            client_msg = receiver.next() => {
                match client_msg {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(cmd) = serde_json::from_str::<ClientMessage>(&text) {
                            match cmd {
                                ClientMessage::Subscribe { topics } => {
                                    subscribed_topics.extend(topics.into_iter().filter(|t| topic_allowed(t, &grant)));
                                }
                                ClientMessage::Unsubscribe { topics } => {
                                    for t in &topics {
                                        subscribed_topics.remove(t);
                                    }
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }

    debug!("WebSocket client disconnected");
}
