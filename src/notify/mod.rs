// src/notify/mod.rs
pub mod discord;
pub mod mattermost;
pub mod pushover;
pub mod webhook;

use crate::config::{NotificationChannel, NotificationConfig, NotificationTarget};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;
use tracing::{info, warn};

pub struct NotificationManager;

/// The fixed set of event categories a `NotificationTarget.categories` entry may name. An empty
/// `categories` list means "every category" (used by the legacy-config migration to preserve
/// pre-0.11 "every enabled channel gets every event" behavior exactly).
#[allow(dead_code)] // documented reference for the Settings UI / API consumers, not read internally
pub const CATEGORY_KEYS: &[&str] = &["grab", "download", "replacement", "health", "error", "autopurge", "sync", "scrobble", "summary"];

/// Maps a raw `event_type` string (e.g. "sonarr.grab", "health.alert") to one of `CATEGORY_KEYS`.
/// `torrent.error_fixed` — the pipeline's self-heal of an unregistered/trumped torrent (auto-
/// purge + re-search) — is deliberately classified as "replacement", not "error": it's routine
/// cleanup, the same story as `torrent.replaced`/`pipeline.researched`, not an actual problem.
/// `health.*` (from `engines::health_monitor`) previously fell through to an always-on catch-all
/// with no toggle at all — it's now its own real, filterable category.
fn categorize_event(event_type: &str) -> &'static str {
    match event_type {
        t if t.starts_with("arr.grab") || t.starts_with("sonarr.grab") || t.starts_with("radarr.grab") || t.starts_with("lidarr.grab")
            || t.ends_with(".added") || t.starts_with("ombi.") || t == "torrent.enriched" => "grab",
        t if t.starts_with("sync.download") || t.starts_with("download.staged") || t.contains("download") || t == "torrent.started" || t == "torrent.restarted" => "download",
        t if t.starts_with("torrent.replaced") || t.starts_with("pipeline.researched") || t == "torrent.error_fixed" || t.ends_with(".delete") || t == "torrent.deleted" || t == "torrent.removed" => "replacement",
        t if t.starts_with("health.") || t.ends_with(".health") || t.ends_with(".update") || t == "tracker_circuit_breaker" || t == "system" => "health",
        t if t.starts_with("torrent.error") || t.starts_with("error") || t.ends_with(".manual") || t.starts_with("plex.admin") || t.starts_with("security.") => "error",
        t if t.starts_with("space.") => "autopurge",
        t if t.starts_with("summary.") => "summary",
        t if t.starts_with("sync.") || t.starts_with("arr.sync") || t.starts_with("plex.refresh") || t.starts_with("trakt.sync") || t.ends_with(".rename") || t == "torrent.location_changed" => "sync",
        t if t.starts_with("scrobble") || t.starts_with("plex.scrobble") || t.starts_with("media.scrobble") || t.starts_with("media.rate") => "scrobble",
        _ => "error",
    }
}

/// Whether `target` should receive an event of `category`, optionally tagged with `zone_id`
/// (the zone a Sonarr/Radarr/Lidarr webhook resolved, when known — see the 0.8.0 zones work).
/// A target with no `zone_id` is global and fires for every event, zoned or not; a zone-scoped
/// target only fires for that exact zone's events (never for zone-less ones, since those aren't
/// attributable to it).
pub fn target_applies(target: &NotificationTarget, category: &str, zone_id: Option<&str>) -> bool {
    if !target.enabled {
        return false;
    }
    if !target.categories.is_empty() && !target.categories.iter().any(|c| c == category) {
        return false;
    }
    match (target.zone_id.as_deref(), zone_id) {
        (None, _) => true,
        (Some(tz), Some(ez)) => tz == ez,
        (Some(_), None) => false,
    }
}

/// When to try again after the two quick attempts failed: about 15 minutes in all, so a chat
/// server that restarts or loses its database for a few minutes still gets the message.
const LATER: &[Duration] = &[
    Duration::from_secs(15),
    Duration::from_secs(45),
    Duration::from_secs(120),
    Duration::from_secs(240),
    Duration::from_secs(480),
];

/// How many messages may wait to be tried again. A service that is gone for good mustn't pile them up.
static WAITING: Semaphore = Semaphore::const_new(100);

/// Card edits that are waiting to be tried again, by post. A newer edit of the same card takes
/// its place: sending the old one afterwards would put the card back to an earlier state.
static WAITING_EDITS: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Default::default);
static EDIT: AtomicU64 = AtomicU64::new(0);

fn waiting_edits() -> std::sync::MutexGuard<'static, HashMap<String, u64>> {
    WAITING_EDITS.lock().unwrap_or_else(|e| e.into_inner())
}

/// One message, owned so it can outlive the request or engine that raised it.
struct Message {
    event_type: String,
    title: String,
    text: String,
    color: Option<String>,
    /// Only on the rich paths; a plain message has none.
    rich: Option<Rich>,
}

struct Rich {
    poster_url: Option<String>,
    fields: Vec<(String, String, bool)>,
    post_id: Option<String>,
    root_id: Option<String>,
}

/// `card` is whether this target gets the card that is edited in place, rather than a plain post.
async fn deliver(target: &NotificationTarget, m: &Message, card: bool) -> anyhow::Result<Option<String>> {
    let (title, text, color) = (m.title.as_str(), m.text.as_str(), m.color.as_deref());
    let fields: Vec<(&str, &str, bool)> = m.rich.iter().flat_map(|r| &r.fields).map(|(n, v, i)| (n.as_str(), v.as_str(), *i)).collect();
    match (&target.channel, &m.rich) {
        (NotificationChannel::Mattermost(mm), Some(r)) if card => {
            return mattermost::dispatch_or_update_mattermost_card(mm, r.post_id.as_deref(), r.root_id.as_deref(), title, text, r.poster_url.as_deref(), fields, color).await;
        }
        (NotificationChannel::Mattermost(mm), _) => mattermost::send_mattermost_notification(mm, title, text, color).await?,
        (NotificationChannel::Discord(dc), Some(r)) => discord::send_discord_rich_notification(dc, title, text, r.poster_url.as_deref(), fields, color).await?,
        (NotificationChannel::Discord(dc), None) => discord::send_discord_notification(dc, title, text, color).await?,
        (NotificationChannel::Pushover(po), _) => pushover::send_pushover_notification(po, title, text).await?,
        (NotificationChannel::Webhook(wh), r) => webhook::send_generic_webhook(wh, &m.event_type, title, text, r.as_ref().map(|_| fields.as_slice())).await?,
    }
    Ok(None)
}

/// Tries twice right away, then a few more times in the background: callers wait for the result,
/// and an Arr app's webhook can't wait minutes. Returns the post's id if it was sent right away.
async fn send(target: &NotificationTarget, m: &Arc<Message>, card: bool, later: &'static [Duration]) -> Option<String> {
    let edited = m.rich.as_ref().filter(|_| card).and_then(|r| r.post_id.clone());
    if let Some(post) = &edited {
        waiting_edits().remove(post);
    }
    match deliver(target, m, card).await {
        Ok(id) => return id,
        Err(e) => warn!("Notification to '{}' failed, trying again: {e}", target.name),
    }
    tokio::time::sleep(Duration::from_millis(750)).await;
    match deliver(target, m, card).await {
        Ok(id) => return id,
        Err(e) => warn!("Notification to '{}' failed twice, will keep trying for a few minutes: {e}", target.name),
    }

    let Ok(permit) = WAITING.try_acquire() else {
        warn!("Too many notifications are waiting already; dropped '{}' for '{}'", m.title, target.name);
        return None;
    };
    let turn = EDIT.fetch_add(1, Ordering::Relaxed);
    if let Some(post) = &edited {
        waiting_edits().insert(post.clone(), turn);
    }
    let (target, m) = (target.clone(), m.clone());
    tokio::spawn(async move {
        let _permit = permit;
        for wait in later {
            tokio::time::sleep(*wait).await;
            if edited.as_ref().is_some_and(|post| waiting_edits().get(post) != Some(&turn)) {
                return;
            }
            match deliver(&target, &m, card).await {
                Ok(_) => {
                    info!("Notification '{}' reached '{}' after all", m.title, target.name);
                    forget_edit(edited.as_deref(), turn);
                    return;
                }
                Err(e) => warn!("Notification to '{}' failed again: {e}", target.name),
            }
        }
        forget_edit(edited.as_deref(), turn);
        warn!("Gave up on notification '{}' for '{}'", m.title, target.name);
    });
    None
}

fn forget_edit(post: Option<&str>, turn: u64) {
    if let Some(post) = post {
        let mut edits = waiting_edits();
        if edits.get(post) == Some(&turn) {
            edits.remove(post);
        }
    }
}

impl NotificationManager {
    pub async fn dispatch(
        config: &NotificationConfig,
        event_type: &str,
        zone_id: Option<&str>,
        title: &str,
        message: &str,
        color_hex: Option<&str>,
    ) {
        let category = categorize_event(event_type);

        let m = Arc::new(Message {
            event_type: event_type.to_string(),
            title: title.to_string(),
            text: message.to_string(),
            color: color_hex.map(str::to_string),
            rich: None,
        });

        // Every target at once: one slow or retrying service doesn't delay the others.
        let sends = config.targets.iter().filter(|t| target_applies(t, category, zone_id)).map(|target| send(target, &m, false, LATER));
        futures_util::future::join_all(sends).await;
    }

    /// Sends in the background: a slow or retrying target must not hold up the webhook or
    /// engine that raised the event (Arr apps time out and retry their webhooks).
    #[allow(clippy::too_many_arguments)]
    pub async fn dispatch_rich(
        config: &NotificationConfig,
        event_type: &str,
        zone_id: Option<&str>,
        title: &str,
        overview: &str,
        poster_url: Option<&str>,
        fields: Vec<(&str, &str, bool)>,
        color_hex: Option<&str>,
    ) {
        let category = categorize_event(event_type);
        if !config.targets.iter().any(|t| target_applies(t, category, zone_id)) {
            return;
        }
        let config = config.clone();
        let event_type = event_type.to_string();
        let zone_id = zone_id.map(str::to_string);
        let title = title.to_string();
        let overview = overview.to_string();
        let poster_url = poster_url.map(str::to_string);
        let fields: Vec<(String, String, bool)> =
            fields.into_iter().map(|(n, v, i)| (n.to_string(), v.to_string(), i)).collect();
        let color_hex = color_hex.map(str::to_string);
        tokio::spawn(async move {
            let fields = fields.iter().map(|(n, v, i)| (n.as_str(), v.as_str(), *i)).collect();
            let _ = Self::dispatch_rich_or_update(
                &config,
                &event_type,
                zone_id.as_deref(),
                None,
                None,
                &title,
                &overview,
                poster_url.as_deref(),
                fields,
                color_hex.as_deref(),
            )
            .await;
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn dispatch_rich_or_update(
        config: &NotificationConfig,
        event_type: &str,
        zone_id: Option<&str>,
        existing_post_id: Option<&str>,
        root_id: Option<&str>,
        title: &str,
        overview: &str,
        poster_url: Option<&str>,
        fields: Vec<(&str, &str, bool)>,
        color_hex: Option<&str>,
    ) -> Option<String> {
        let category = categorize_event(event_type);
        let m = Arc::new(Message {
            event_type: event_type.to_string(),
            title: title.to_string(),
            text: overview.to_string(),
            color: color_hex.map(str::to_string),
            rich: Some(Rich {
                poster_url: poster_url.map(str::to_string),
                fields: fields.into_iter().map(|(n, v, i)| (n.to_string(), v.to_string(), i)).collect(),
                post_id: existing_post_id.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()),
                root_id: root_id.map(str::to_string),
            }),
        });
        let mut out_post_id: Option<String> = None;
        let mut mattermost_seen = false;

        for target in config.targets.iter().filter(|t| target_applies(t, category, zone_id)) {
            // Living-card in-place updates need a single post-id per grab, tracked on
            // the grab record itself — that only works for one Mattermost target. The
            // first applicable one in list order gets the real update-in-place behavior;
            // any additional Mattermost targets just get an independent fresh post.
            let mattermost = matches!(target.channel, NotificationChannel::Mattermost(_));
            let card = mattermost && !mattermost_seen;
            mattermost_seen |= mattermost;
            if let Some(id) = send(target, &m, card, LATER).await {
                out_post_id = Some(id);
            }
        }

        out_post_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DiscordConfig;

    fn discord_target(name: &str, categories: Vec<&str>, zone_id: Option<&str>) -> NotificationTarget {
        NotificationTarget {
            id: name.to_string(),
            name: name.to_string(),
            enabled: true,
            channel: NotificationChannel::Discord(DiscordConfig {
                enabled: true,
                webhook_url: "https://discord.example/hook".to_string(),
                username: "Conduit".to_string(),
                avatar_url: None,
            }),
            categories: categories.into_iter().map(|c| c.to_string()).collect(),
            zone_id: zone_id.map(|z| z.to_string()),
        }
    }

    #[test]
    fn categorizes_known_event_types() {
        assert_eq!(categorize_event("sonarr.grab"), "grab");
        assert_eq!(categorize_event("radarr.added"), "grab");
        assert_eq!(categorize_event("ombi.request"), "grab");
        assert_eq!(categorize_event("torrent.enriched"), "grab");
        assert_eq!(categorize_event("radarr.download"), "download");
        assert_eq!(categorize_event("torrent.started"), "download");
        // The pipeline's self-heal event is deliberately "replacement", not "error" -- routine
        // cleanup of a trumped/unregistered torrent, not an actual problem.
        assert_eq!(categorize_event("torrent.error_fixed"), "replacement");
        assert_eq!(categorize_event("torrent.replaced"), "replacement");
        assert_eq!(categorize_event("sonarr.delete"), "replacement");
        // health.* previously fell through to an always-on catch-all with no toggle at all.
        assert_eq!(categorize_event("health.alert"), "health");
        assert_eq!(categorize_event("health.recovery"), "health");
        assert_eq!(categorize_event("radarr.health"), "health");
        assert_eq!(categorize_event("sonarr.update"), "health");
        assert_eq!(categorize_event("space.autopurge"), "autopurge");
        assert_eq!(categorize_event("arr.sync"), "sync");
        assert_eq!(categorize_event("radarr.rename"), "sync");
        assert_eq!(categorize_event("media.scrobble"), "scrobble");
        assert_eq!(categorize_event("media.rate"), "scrobble");
        assert_eq!(categorize_event("radarr.manual"), "error");
        assert_eq!(categorize_event("something.unrecognized"), "error");
    }

    #[test]
    fn disabled_target_never_applies() {
        let mut t = discord_target("d1", vec![], None);
        t.enabled = false;
        assert!(!target_applies(&t, "health", None));
    }

    #[test]
    fn empty_categories_means_every_category() {
        let t = discord_target("d1", vec![], None);
        assert!(target_applies(&t, "health", None));
        assert!(target_applies(&t, "grab", None));
    }

    #[test]
    fn category_filter_is_respected() {
        let t = discord_target("d1", vec!["health"], None);
        assert!(target_applies(&t, "health", None));
        assert!(!target_applies(&t, "grab", None));
    }

    #[test]
    fn global_target_fires_for_every_zone_and_unzoned_events() {
        let t = discord_target("d1", vec![], None); // zone_id: None = global
        assert!(target_applies(&t, "grab", None));
        assert!(target_applies(&t, "grab", Some("4k")));
        assert!(target_applies(&t, "grab", Some("general")));
    }

    #[test]
    fn zone_scoped_target_only_fires_for_its_own_zone() {
        let t = discord_target("d1", vec![], Some("4k"));
        assert!(target_applies(&t, "grab", Some("4k")));
        assert!(!target_applies(&t, "grab", Some("general")));
        // No zone context on the event at all (e.g. a health check with no zone attribution) --
        // not attributable to this zone-scoped target, so it's skipped.
        assert!(!target_applies(&t, "grab", None));
    }

    /// A chat server that refuses everything while `down`, and keeps what it accepts.
    async fn chat() -> (NotificationTarget, Arc<std::sync::atomic::AtomicBool>, Arc<Mutex<Vec<String>>>) {
        use axum::{extract::State, http::StatusCode, routing::{post, put}, Json, Router};
        type Chat = (Arc<std::sync::atomic::AtomicBool>, Arc<Mutex<Vec<String>>>);
        async fn take(State((down, got)): State<Chat>, Json(body): Json<serde_json::Value>) -> (StatusCode, Json<serde_json::Value>) {
            if down.load(Ordering::SeqCst) {
                return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({"id": "api.context.session_expired.app_error"})));
            }
            got.lock().unwrap().push(body["props"]["attachments"][0]["title"].as_str().unwrap_or_default().to_string());
            (StatusCode::OK, Json(serde_json::json!({"id": "post1"})))
        }
        let chat: Chat = (Arc::new(true.into()), Default::default());
        let app = Router::new().route("/api/v4/posts", post(take)).route("/api/v4/posts/{id}", put(take)).with_state(chat.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut target = discord_target("chat", vec![], None);
        target.channel = NotificationChannel::Mattermost(
            serde_json::from_value(serde_json::json!({
                "enabled": true, "webhook_url": "", "bot_name": "", "bot_token": "t", "server_url": url, "channel_id": "c", "use_living_cards": true, "use_threading": false
            }))
            .unwrap(),
        );
        (target, chat.0, chat.1)
    }

    fn message(title: &str, post_id: Option<&str>) -> Arc<Message> {
        let rich = post_id.map(|p| Rich { poster_url: None, fields: Vec::new(), post_id: Some(p.into()), root_id: None });
        Arc::new(Message { event_type: "health.alert".into(), title: title.into(), text: String::new(), color: None, rich })
    }

    async fn until(done: impl Fn() -> bool) {
        for _ in 0..200 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("didn't happen in time");
    }

    #[tokio::test]
    async fn a_message_survives_a_short_outage() {
        const SOON: &[Duration] = &[Duration::from_millis(100); 30];
        let (target, down, got) = chat().await;
        assert_eq!(send(&target, &message("alert", None), false, SOON).await, None);
        assert!(got.lock().unwrap().is_empty());
        down.store(false, Ordering::SeqCst);
        until(|| !got.lock().unwrap().is_empty()).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(*got.lock().unwrap(), ["alert"], "sent once");
    }

    #[tokio::test]
    async fn a_late_card_edit_never_undoes_a_newer_one() {
        const SOON: &[Duration] = &[Duration::from_millis(400); 5];
        let (target, down, got) = chat().await;
        send(&target, &message("grabbed", Some("card-a")), true, SOON).await;
        down.store(false, Ordering::SeqCst);
        assert_eq!(send(&target, &message("imported", Some("card-a")), true, SOON).await.as_deref(), Some("card-a"));
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert_eq!(*got.lock().unwrap(), ["imported"]);
        assert!(!waiting_edits().contains_key("card-a"));
    }
}
