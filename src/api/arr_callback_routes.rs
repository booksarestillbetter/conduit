//! "Is this Sonarr/Radarr/Lidarr sending its events to Conduit?" — and a button that makes it so.
//!
//! Conduit already holds each instance's API key, so it can read the instance's
//! Settings → Connect list, find a Webhook that points at Conduit's inbound route, and check it
//! (right zone, POST, the events Conduit needs, the webhook secret). Setting one up writes the
//! Webhook through the same API. The Arr app tests the webhook before it saves it, so if it
//! can't reach Conduit (wrong address, a certificate it doesn't trust) its own error comes back
//! and nothing is saved.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::ToSchema;

use crate::auth::{AppState, RequireAdmin};
use crate::config::{AppConfig, ArrApp, ArrNodeConfig};
use crate::engines::arr_sync::api_base;

/// When each instance last sent Conduit a webhook that passed the secret check, keyed by
/// `"<app>|<zone id or empty>"`. In memory only: it starts empty after a restart.
static LAST_RECEIVED: LazyLock<Mutex<HashMap<String, DateTime<Utc>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn last_key(app: ArrApp, zone_id: Option<&str>) -> String {
    format!("{}|{}", app.key(), zone_id.unwrap_or(""))
}

/// Called by the inbound webhook routes once a webhook has been accepted.
pub fn record_webhook(app: ArrApp, zone_id: Option<&str>) {
    if let Ok(mut map) = LAST_RECEIVED.lock() {
        map.insert(last_key(app, zone_id), Utc::now());
    }
}

fn last_received(app: ArrApp, zone_id: Option<&str>) -> Option<DateTime<Utc>> {
    LAST_RECEIVED.lock().ok()?.get(&last_key(app, zone_id)).copied()
}

/// The secret a webhook from this instance must carry: the zone's own, else the app's.
fn expected_secret(config: &AppConfig, app: ArrApp, zone_id: Option<&str>) -> Option<String> {
    let global = match app {
        ArrApp::Sonarr => config.sonarr.webhook_secret.clone(),
        ArrApp::Radarr => config.radarr.webhook_secret.clone(),
        ArrApp::Lidarr => config.lidarr.webhook_secret.clone(),
    };
    let zone = zone_id.and_then(|id| config.zones.iter().find(|z| z.id == id)).and_then(|z| z.webhook_secret.clone());
    zone.or(global).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Header names Conduit accepts the secret in, for this app.
fn secret_headers(app: ArrApp) -> [String; 2] {
    [format!("x-{}-secret", app.key()), "x-webhook-secret".to_string()]
}

fn inbound_path(app: ArrApp) -> String {
    format!("/api/{}/inbound", app.key())
}

/// The webhook address for this instance, on the given Conduit address.
fn callback_url(conduit_url: &str, app: ArrApp, zone_id: Option<&str>) -> String {
    let mut url = format!("{}{}", conduit_url.trim_end_matches('/'), inbound_path(app));
    if let Some(z) = zone_id {
        url.push_str("?zone=");
        url.push_str(&urlencoding::encode(z));
    }
    url
}

pub(crate) fn field<'a>(notification: &'a Value, name: &str) -> Option<&'a Value> {
    notification["fields"].as_array()?.iter().find(|f| f["name"].as_str() == Some(name)).map(|f| &f["value"])
}

pub(crate) fn set_field(notification: &mut Value, name: &str, value: Value) {
    if let Some(fields) = notification["fields"].as_array_mut() {
        if let Some(f) = fields.iter_mut().find(|f| f["name"].as_str() == Some(name)) {
            f["value"] = value;
        }
    }
}

pub(crate) fn has_field(notification: &Value, name: &str) -> bool {
    notification["fields"].as_array().is_some_and(|fs| fs.iter().any(|f| f["name"].as_str() == Some(name)))
}

/// Does this Webhook point at Conduit's inbound route for `app`?
fn points_at_conduit(notification: &Value, app: ArrApp) -> bool {
    notification["implementation"].as_str() == Some("Webhook")
        && field(notification, "url")
            .and_then(Value::as_str)
            .and_then(|u| reqwest::Url::parse(u).ok())
            .is_some_and(|u| {
                let path = u.path().trim_end_matches('/');
                // The older alias paths reach the same handler.
                path == inbound_path(app)
                    || [format!("/api/webhook/{}", app.key()), format!("/api/webhooks/{}", app.key()), format!("/webhook/{}", app.key())]
                        .iter()
                        .any(|alias| path == alias)
            })
}

fn zone_of(url: &reqwest::Url) -> Option<String> {
    url.query_pairs().find(|(k, _)| k == "zone").map(|(_, v)| v.into_owned()).filter(|v| !v.is_empty())
}

/// Every event this Arr app can send that's switched off. Conduit uses grabs, imports, upgrades,
/// renames, deletes and health; turning on everything the app supports is simplest and matches
/// what the docs ask for.
fn events_off(notification: &Value) -> Vec<String> {
    let Some(obj) = notification.as_object() else { return Vec::new() };
    let mut off: Vec<String> = obj
        .iter()
        .filter_map(|(k, v)| {
            let event = k.strip_prefix("supportsOn")?;
            if v.as_bool() != Some(true) {
                return None;
            }
            let on_key = format!("on{event}");
            (obj.get(&on_key).and_then(Value::as_bool) != Some(true)).then(|| event_label(event))
        })
        .collect();
    off.sort();
    off
}

/// `"EpisodeFileDeleteForUpgrade"` → `"Episode file delete for upgrade"`.
fn event_label(event: &str) -> String {
    let mut out = String::new();
    for (i, c) in event.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ArrCallbackStatus {
    /// `sonarr`, `radarr` or `lidarr`.
    pub app: String,
    /// The zone this instance belongs to; absent for the global instance.
    pub zone_id: Option<String>,
    pub zone_name: Option<String>,
    pub instance_name: String,
    /// `connected`, `needs_fix`, `missing` (no webhook points at Conduit) or `unreachable`
    /// (Conduit couldn't read the instance's settings).
    pub state: String,
    /// What's wrong, in plain words. Empty when connected.
    pub problems: Vec<String>,
    /// The Webhook's name in the Arr app, when there is one.
    pub webhook_name: Option<String>,
    /// The address the Arr app sends to (no secrets: the secret travels in a header).
    pub webhook_url: Option<String>,
    /// The last time this instance sent Conduit a webhook (since Conduit started).
    pub last_received_at: Option<DateTime<Utc>>,
}

/// The configured instances that should send webhooks: the global one per app (when enabled)
/// and each zone's own.
fn instances(config: &AppConfig) -> Vec<(ArrApp, Option<String>, Option<String>, ArrNodeConfig)> {
    ArrApp::ALL
        .into_iter()
        .flat_map(|app| {
            config
                .arr_instances(app)
                .into_iter()
                .filter(|i| !i.node.base_url.trim().is_empty())
                .map(move |i| (app, i.zone.map(|z| z.id.clone()), i.zone.map(|z| z.name.clone()), i.node.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

async fn list_notifications(app: ArrApp, node: &ArrNodeConfig) -> Result<Vec<Value>, String> {
    let res = crate::api::shared_http_client()
        .get(format!("{}/notification", api_base(app, node)))
        .header("X-Api-Key", &node.api_key)
        .send()
        .await
        .map_err(|e| crate::api::arr_routes::describe_request_error(&e))?;
    match res.status() {
        s if s.is_success() => res.json::<Vec<Value>>().await.map_err(|e| format!("{} sent an unexpected answer: {e}", node.name)),
        StatusCode::UNAUTHORIZED => Err(format!("{} rejected the API key", node.name)),
        s => Err(format!("{} answered HTTP {s}", node.name)),
    }
}

fn check(
    config: &AppConfig,
    app: ArrApp,
    zone_id: Option<&str>,
    zone_name: Option<String>,
    node: &ArrNodeConfig,
    notifications: Result<Vec<Value>, String>,
) -> ArrCallbackStatus {
    let mut status = ArrCallbackStatus {
        app: app.key().to_string(),
        zone_id: zone_id.map(str::to_string),
        zone_name,
        instance_name: node.name.clone(),
        state: String::new(),
        problems: Vec::new(),
        webhook_name: None,
        webhook_url: None,
        last_received_at: last_received(app, zone_id),
    };
    let notifications = match notifications {
        Ok(n) => n,
        Err(e) => {
            status.state = "unreachable".into();
            status.problems.push(e);
            return status;
        }
    };
    let ours: Vec<&Value> = notifications.iter().filter(|n| points_at_conduit(n, app)).collect();
    let Some(hook) = ours.first() else {
        status.state = "missing".into();
        status.problems.push(format!("{} has no webhook pointing at Conduit, so Conduit doesn't hear about its grabs and imports.", node.name));
        return status;
    };
    status.webhook_name = hook["name"].as_str().map(str::to_string);
    let url_text = field(hook, "url").and_then(Value::as_str).unwrap_or_default().to_string();
    // Show the address without any user:password part.
    status.webhook_url = Some(match reqwest::Url::parse(&url_text) {
        Ok(mut u) => {
            let _ = u.set_username("");
            let _ = u.set_password(None);
            u.to_string()
        }
        Err(_) => url_text.clone(),
    });

    if ours.len() > 1 {
        status.problems.push(format!("{} webhooks point at Conduit, so every event arrives more than once. Keep one.", ours.len()));
    }
    if let Ok(url) = reqwest::Url::parse(&url_text) {
        let hook_zone = zone_of(&url);
        if hook_zone.as_deref() != zone_id {
            status.problems.push(match (zone_id, hook_zone.as_deref()) {
                (Some(z), None) => format!("The address has no ?zone={z}, so Conduit files this instance's events under Global."),
                (None, Some(z)) => format!("The address says ?zone={z}, but this is the global instance."),
                (Some(want), Some(got)) => format!("The address says ?zone={got}, but this instance belongs to zone {want}."),
                (None, None) => unreachable!(),
            });
        }
    }
    if field(hook, "method").and_then(Value::as_i64).is_some_and(|m| m != 1) {
        status.problems.push("The webhook's method isn't POST.".into());
    }
    let off = events_off(hook);
    if !off.is_empty() {
        status.problems.push(format!("Events switched off: {}.", off.join(", ")));
    }
    if let Some(secret) = expected_secret(config, app, zone_id) {
        let names = secret_headers(app);
        let sent = field(hook, "headers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|h| h["key"].as_str().is_some_and(|k| names.iter().any(|n| n.eq_ignore_ascii_case(k))))
            .and_then(|h| h["value"].as_str());
        match sent {
            None => status.problems.push("Conduit has a webhook secret, but the webhook doesn't send it, so Conduit rejects its events.".into()),
            Some(v) if v.trim() != secret => status.problems.push("The webhook sends a different secret from the one Conduit expects, so Conduit rejects its events.".into()),
            Some(_) => {}
        }
    }

    status.state = if status.problems.is_empty() { "connected" } else { "needs_fix" }.into();
    status
}

#[utoipa::path(
    get,
    path = "/api/arr/callbacks",
    tag = "Arr",
    summary = "Check that each Sonarr/Radarr/Lidarr sends its webhooks to Conduit",
    description = "Reads each configured instance's Settings → Connect list and reports whether a Webhook points at Conduit with the right zone, the events Conduit needs and the webhook secret, plus when Conduit last heard from it.",
    responses((status = 200, description = "One entry per instance", body = [ArrCallbackStatus]))
)]
pub async fn get_callbacks(_auth: RequireAdmin, State(state): State<AppState>) -> Json<Vec<ArrCallbackStatus>> {
    let config = state.config.get().await;
    let list = instances(&config);
    let lookups = futures_util::future::join_all(list.iter().map(|(app, _, _, node)| list_notifications(*app, node))).await;
    Json(
        list.into_iter()
            .zip(lookups)
            .map(|((app, zone_id, zone_name, node), notes)| check(&config, app, zone_id.as_deref(), zone_name, &node, notes))
            .collect(),
    )
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ArrCallbackSetupRequest {
    /// `sonarr`, `radarr` or `lidarr`.
    pub app: String,
    /// The instance's zone; absent for the global instance.
    #[serde(default)]
    pub zone_id: Option<String>,
    /// Conduit's address as the Arr app can reach it, such as `https://conduit.example.com`.
    pub conduit_url: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ArrCallbackTarget {
    pub app: String,
    #[serde(default)]
    pub zone_id: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ArrCallbackActionResult {
    pub success: bool,
    pub message: String,
    pub status: Option<ArrCallbackStatus>,
}

pub(crate) type ActionError = (StatusCode, Json<Value>);

pub(crate) fn bad_request(message: impl Into<String>) -> ActionError {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": message.into() })))
}

pub(crate) fn find_instance(config: &AppConfig, app: &str, zone_id: Option<&str>) -> Result<(ArrApp, Option<String>, ArrNodeConfig), ActionError> {
    let app = ArrApp::from_key(app).ok_or_else(|| bad_request("Unknown app"))?;
    let zone_id = zone_id.filter(|z| !z.is_empty());
    let found = config
        .arr_instances(app)
        .into_iter()
        .find(|i| i.zone.map(|z| z.id.as_str()) == zone_id)
        .ok_or_else(|| bad_request(format!("No {} instance is set up for {}", app.label(), zone_id.map_or("Global".to_string(), |z| format!("zone {z}")))))?;
    if found.node.base_url.trim().is_empty() {
        return Err(bad_request(format!("{} has no address yet", found.node.name)));
    }
    Ok((app, found.zone.map(|z| z.name.clone()), found.node.clone()))
}

/// The Arr app's own explanation of a refused save or test: its validation messages.
pub(crate) async fn arr_error_text(node: &ArrNodeConfig, res: reqwest::Response) -> String {
    let status = res.status();
    let body: Value = res.json().await.unwrap_or_default();
    let messages: Vec<String> = body
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["errorMessage"].as_str().map(str::to_string))
        .chain(body["message"].as_str().map(str::to_string))
        .collect();
    if messages.is_empty() {
        format!("{} answered HTTP {status}", node.name)
    } else {
        format!("{}: {}", node.name, messages.join(" "))
    }
}

#[utoipa::path(
    post,
    path = "/api/arr/callbacks/setup",
    tag = "Arr",
    summary = "Point an Arr instance's webhook at Conduit",
    description = "Creates the Webhook in the instance's Settings → Connect, or updates the one already pointing at Conduit: this Conduit address with the instance's zone, POST, every event the app supports, and the webhook secret header when one is set. The Arr app tests the webhook before saving, so nothing is saved if it can't reach Conduit.",
    request_body = ArrCallbackSetupRequest,
    responses((status = 200, description = "Result, with the new status", body = ArrCallbackActionResult))
)]
pub async fn setup_callback(
    _auth: RequireAdmin,
    State(state): State<AppState>,
    Json(req): Json<ArrCallbackSetupRequest>,
) -> Result<Json<ArrCallbackActionResult>, ActionError> {
    let conduit_url = req.conduit_url.trim().trim_end_matches('/').to_string();
    match reqwest::Url::parse(&conduit_url) {
        Ok(u) if (u.scheme() == "http" || u.scheme() == "https") && u.host_str().is_some() && u.query().is_none() => {}
        _ => return Err(bad_request("Enter Conduit's address as http(s)://host[:port]")),
    }
    let config = state.config.get().await;
    let zone_id = req.zone_id.as_deref().filter(|z| !z.is_empty());
    let (app, zone_name, node) = find_instance(&config, &req.app, zone_id)?;
    let http = crate::api::shared_http_client();
    let base = api_base(app, &node);

    let existing = list_notifications(app, &node).await.map_err(bad_request)?;
    let (mut hook, id) = match existing.into_iter().find(|n| points_at_conduit(n, app)) {
        Some(n) => {
            let id = n["id"].as_i64();
            (n, id)
        }
        None => {
            let schema: Vec<Value> = http
                .get(format!("{base}/notification/schema"))
                .header("X-Api-Key", &node.api_key)
                .send()
                .await
                .map_err(|e| bad_request(crate::api::arr_routes::describe_request_error(&e)))?
                .json()
                .await
                .map_err(|e| bad_request(format!("{} sent an unexpected answer: {e}", node.name)))?;
            let mut template = schema
                .into_iter()
                .find(|s| s["implementation"].as_str() == Some("Webhook"))
                .ok_or_else(|| bad_request(format!("{} doesn't offer a Webhook connection", node.name)))?;
            template["name"] = json!("Conduit");
            (template, None)
        }
    };

    set_field(&mut hook, "url", json!(callback_url(&conduit_url, app, zone_id)));
    set_field(&mut hook, "method", json!(1));
    if has_field(&hook, "headers") {
        let names = secret_headers(app);
        let mut headers: Vec<Value> = field(&hook, "headers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|h| !h["key"].as_str().is_some_and(|k| names.iter().any(|n| n.eq_ignore_ascii_case(k))))
            .collect();
        if let Some(secret) = expected_secret(&config, app, zone_id) {
            headers.push(json!({ "key": "X-Webhook-Secret", "value": secret }));
        }
        set_field(&mut hook, "headers", Value::Array(headers));
    } else if expected_secret(&config, app, zone_id).is_some() {
        return Err(bad_request(format!(
            "{} is too old to send custom headers, so it can't send Conduit's webhook secret. Update it, or remove the secret in Conduit.",
            node.name
        )));
    }
    if let Some(obj) = hook.as_object_mut() {
        let supported: Vec<String> = obj
            .iter()
            .filter(|(k, v)| k.starts_with("supportsOn") && v.as_bool() == Some(true))
            .map(|(k, _)| format!("on{}", &k["supportsOn".len()..]))
            .collect();
        for key in supported {
            obj.insert(key, json!(true));
        }
        if obj.contains_key("includeHealthWarnings") {
            obj.insert("includeHealthWarnings".into(), json!(true));
        }
    }

    let request = match id {
        Some(id) => http.put(format!("{base}/notification/{id}")),
        None => http.post(format!("{base}/notification")),
    };
    let res = request
        .header("X-Api-Key", &node.api_key)
        .json(&hook)
        .send()
        .await
        .map_err(|e| bad_request(crate::api::arr_routes::describe_request_error(&e)))?;
    if !res.status().is_success() {
        let message = arr_error_text(&node, res).await;
        return Ok(Json(ArrCallbackActionResult { success: false, message, status: None }));
    }

    let notes = list_notifications(app, &node).await;
    let status = check(&config, app, zone_id, zone_name, &node, notes);
    Ok(Json(ArrCallbackActionResult {
        success: true,
        message: format!(
            "{} now sends its events to {}",
            node.name,
            callback_url(&conduit_url, app, zone_id)
        ),
        status: Some(status),
    }))
}

#[utoipa::path(
    post,
    path = "/api/arr/callbacks/test",
    tag = "Arr",
    summary = "Have an Arr instance send Conduit a test webhook",
    description = "Runs the instance's own test of its Webhook to Conduit, so the result shows whether the Arr app can reach Conduit (address, certificate, secret).",
    request_body = ArrCallbackTarget,
    responses((status = 200, description = "Test result", body = ArrCallbackActionResult))
)]
pub async fn test_callback(
    _auth: RequireAdmin,
    State(state): State<AppState>,
    Json(req): Json<ArrCallbackTarget>,
) -> Result<Json<ArrCallbackActionResult>, ActionError> {
    let config = state.config.get().await;
    let zone_id = req.zone_id.as_deref().filter(|z| !z.is_empty());
    let (app, zone_name, node) = find_instance(&config, &req.app, zone_id)?;
    let existing = list_notifications(app, &node).await.map_err(bad_request)?;
    let Some(hook) = existing.into_iter().find(|n| points_at_conduit(n, app)) else {
        return Ok(Json(ArrCallbackActionResult {
            success: false,
            message: format!("{} has no webhook pointing at Conduit yet. Set it up first.", node.name),
            status: None,
        }));
    };
    let res = crate::api::shared_http_client()
        .post(format!("{}/notification/test", api_base(app, &node)))
        .header("X-Api-Key", &node.api_key)
        .json(&hook)
        .send()
        .await
        .map_err(|e| bad_request(crate::api::arr_routes::describe_request_error(&e)))?;
    let (success, message) = if res.status().is_success() {
        (true, format!("{} reached Conduit", node.name))
    } else {
        (false, arr_error_text(&node, res).await)
    };
    let notes = list_notifications(app, &node).await;
    Ok(Json(ArrCallbackActionResult { success, message, status: Some(check(&config, app, zone_id, zone_name, &node, notes)) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook(url: &str, extra: Value) -> Value {
        let mut v = json!({
            "id": 1,
            "name": "Conduit",
            "implementation": "Webhook",
            "fields": [
                {"name": "url", "value": url},
                {"name": "method", "value": 1},
                {"name": "headers", "value": []}
            ],
            "supportsOnGrab": true, "onGrab": true,
            "supportsOnDownload": true, "onDownload": true,
            "supportsOnRename": true, "onRename": true,
            "supportsOnTest": false
        });
        for (k, val) in extra.as_object().unwrap() {
            v[k] = val.clone();
        }
        v
    }

    fn node() -> ArrNodeConfig {
        ArrNodeConfig { name: "Sonarr".into(), base_url: "http://sonarr:8989".into(), api_key: "k".into(), ..Default::default() }
    }

    #[test]
    fn a_correct_webhook_is_connected() {
        let config = AppConfig::default();
        let s = check(&config, ArrApp::Sonarr, None, None, &node(), Ok(vec![hook("http://conduit:4242/api/sonarr/inbound", json!({}))]));
        assert_eq!(s.state, "connected", "{:?}", s.problems);
    }

    #[test]
    fn none_pointing_at_conduit_is_missing() {
        let config = AppConfig::default();
        let other = hook("http://elsewhere/hook", json!({}));
        let s = check(&config, ArrApp::Sonarr, None, None, &node(), Ok(vec![other]));
        assert_eq!(s.state, "missing");
    }

    #[test]
    fn wrong_zone_missing_events_and_secret_are_reported() {
        let mut config = AppConfig::default();
        config.sonarr.webhook_secret = Some("s3cret".into());
        let h = hook("https://conduit/api/sonarr/inbound", json!({"onRename": false}));
        let s = check(&config, ArrApp::Sonarr, Some("4k"), None, &node(), Ok(vec![h]));
        assert_eq!(s.state, "needs_fix");
        let text = s.problems.join(" ");
        assert!(text.contains("?zone=4k"), "{text}");
        assert!(text.contains("Rename"), "{text}");
        assert!(text.contains("secret"), "{text}");
        // The secret itself is never echoed back.
        assert!(!text.contains("s3cret"));
    }

    #[test]
    fn the_right_secret_header_passes() {
        let mut config = AppConfig::default();
        config.radarr.webhook_secret = Some("abc".into());
        let mut h = hook("http://conduit/api/radarr/inbound", json!({}));
        set_field(&mut h, "headers", json!([{"key": "X-Webhook-Secret", "value": "abc"}]));
        let s = check(&config, ArrApp::Radarr, None, None, &node(), Ok(vec![h]));
        assert_eq!(s.state, "connected", "{:?}", s.problems);
    }

    #[test]
    fn callback_urls_carry_the_zone() {
        assert_eq!(callback_url("https://c.example/", ArrApp::Radarr, None), "https://c.example/api/radarr/inbound");
        assert_eq!(callback_url("https://c.example", ArrApp::Sonarr, Some("4K")), "https://c.example/api/sonarr/inbound?zone=4K");
    }

    #[test]
    fn older_alias_paths_count_as_pointing_at_conduit() {
        for path in ["/api/sonarr/inbound", "/api/webhook/sonarr", "/api/webhooks/sonarr", "/webhook/sonarr/"] {
            assert!(points_at_conduit(&hook(&format!("https://conduit.example.com{path}"), json!({})), ArrApp::Sonarr), "{path}");
        }
        assert!(!points_at_conduit(&hook("https://conduit.example.com/api/webhook/radarr", json!({})), ArrApp::Sonarr));
    }
}
