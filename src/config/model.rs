// src/config/model.rs
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::ToSchema;

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct AppConfig {
    #[serde(default)]
    pub system: SystemConfig,
    #[serde(default)]
    pub nodes: HashMap<String, FetcherNodeConfig>,
    #[serde(default)]
    pub sonarr: SonarrConfig,
    #[serde(default)]
    pub radarr: RadarrConfig,
    #[serde(default)]
    pub lidarr: LidarrConfig,
    #[serde(default)]
    pub plex: PlexConfig,
    #[serde(default)]
    pub trakt: TraktConfig,
    #[serde(default)]
    pub notifications: NotificationConfig,
    #[serde(default)]
    pub influx: InfluxConfig,
    #[serde(default)]
    pub space_manager: SpaceManagerConfig,
    #[serde(default)]
    pub file_sync: FileSyncConfig,
    #[serde(default)]
    pub queue_routing: QueueRoutingConfig,
    #[serde(default)]
    pub rule_pipeline: RulePipelineConfig,
    #[serde(default)]
    pub ombi: OmbiConfig,
    #[serde(default)]
    pub bazarr: BazarrConfig,
    #[serde(default)]
    pub overseerr: OverseerrConfig,
    #[serde(default)]
    pub jellyfin: JellyfinConfig,
    #[serde(default)]
    pub tracker_circuit_breaker: TrackerCircuitBreakerConfig,
    /// Independent stacks ("zones") — e.g. a general library and a separate 4K library, each
    /// with its own Sonarr/Radarr/Lidarr/Plex and a subset of fetcher nodes. Additive and
    /// opt-in: empty by default, in which case every existing single-instance behavior (global
    /// webhook URLs, unfiltered dashboard/pipeline/fetchers views) is unchanged. Distinct from
    /// `sonarr.primary`/`.replicas`, which is a library-*mirroring* concept, not multi-tenancy —
    /// a zone's Sonarr/Radarr/Lidarr is only ever copied to the replicas listed for it.
    #[serde(default)]
    pub zones: Vec<ZoneConfig>,
    #[serde(default)]
    pub ip_asn: IpAsnConfig,
    #[serde(default)]
    pub hardlink_checker: HardlinkCheckerConfig,
    #[serde(default)]
    pub oidc: OidcConfig,
    #[serde(default)]
    pub offsite_backup: OffsiteBackupConfig,
    /// Conduit as a download client (qBittorrent-compatible) for each Sonarr/Radarr/Lidarr
    /// instance: which fetcher gets its downloads and how its paths map. Changed only through
    /// `/api/dlclient/instances/*`, never by a whole-settings save.
    #[serde(default)]
    pub download_clients: Vec<DownloadClientConfig>,
    /// Watch folders, and torrents added straight on a fetcher. Changed only through
    /// `/api/dlclient/intake`.
    #[serde(default)]
    pub intake: IntakeConfig,
    /// Following every grab until it's in the library and in Plex.
    #[serde(default)]
    pub grab_watch: GrabWatchConfig,
    /// Telling when a grab has a quality nobody expects.
    #[serde(default)]
    pub quality_watch: QualityWatchConfig,
    #[serde(default)]
    pub weekly_summary: WeeklySummaryConfig,
    /// Verifies finished torrents in clients that don't notice damaged data themselves.
    #[serde(default)]
    pub data_check: DataCheckConfig,
    /// Blocklists merged into one for every fetcher.
    #[serde(default)]
    pub blocklists: BlocklistsConfig,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ZoneConfig {
    /// Stable slug used as the routing key (e.g. "general", "4k") — this is what goes in the
    /// `?zone=` query param on each zone's webhook URLs.
    pub id: String,
    /// Display name (e.g. "General Library").
    pub name: String,
    #[serde(default)]
    pub sonarr: Option<ArrNodeConfig>,
    #[serde(default)]
    pub radarr: Option<ArrNodeConfig>,
    #[serde(default)]
    pub lidarr: Option<ArrNodeConfig>,
    /// Instances that receive a copy of this zone's Sonarr/Radarr/Lidarr library, exactly like
    /// the global instance's `replicas`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sonarr_replicas: Vec<ArrNodeConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub radarr_replicas: Vec<ArrNodeConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lidarr_replicas: Vec<ArrNodeConfig>,
    /// References `PlexConfig.nodes[].name` — which of the configured Plex servers belong to
    /// this zone (for scoping the Plex notify-takeover to just this zone's server(s)).
    #[serde(default)]
    pub plex_node_names: Vec<String>,
    /// References keys of the top-level `nodes` (Transmission / qBittorrent / Deluge / Synapse
    /// fetchers) map.
    #[serde(default, rename = "fetcher_node_names", alias = "transmission_node_names")]
    pub fetcher_node_names: Vec<String>,
    /// One shared secret for this zone's Sonarr/Radarr/Lidarr inbound webhooks.
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SystemConfig {
    #[serde(default = "default_bind_addr")]
    pub bind_addr: String,
    /// Reverse proxies whose `X-Forwarded-For` is believed, as IPs or CIDR ranges (for example
    /// `192.168.1.5` or `10.0.0.0/8`). Loopback is always trusted (the container's own nginx).
    /// Anyone else's forwarded headers are ignored, so they can't pretend to be another address.
    #[serde(default)]
    pub trusted_proxies: Vec<String>,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_poll_interval")]
    pub poll_interval_secs: u64,
    #[serde(default = "default_jwt_secret")]
    pub jwt_secret: String,
    /// Reserved for the multi-user / RBAC milestone (see `TODO.md`) — not yet consulted
    /// anywhere. There is currently no registration endpoint at all for it to gate; the
    /// only way to create a user today is `POST /api/auth/setup`, which is itself only
    /// reachable once, before the first admin account exists.
    #[serde(default = "default_true")]
    pub enable_registration: bool,
    #[serde(default = "default_log_level")]
    pub log_level: String,
    #[serde(default = "default_data_dir")]
    pub data_dir: String,
    /// Serve `/metrics` without credentials. Off by default: the endpoint lists node names and
    /// counts, so Prometheus should scrape it with a bearer token (an API token works). Turn this
    /// on only for a scraper that cannot send one.
    #[serde(default = "default_false")]
    pub metrics_public: bool,
    /// Whether /swagger-ui and /api-docs can be opened without signing in.
    #[serde(default = "default_true")]
    pub docs_public: bool,
    #[serde(default = "default_false")]
    pub ssl_enabled: bool,
    #[serde(default)]
    pub ssl_cert: Option<String>,
    #[serde(default)]
    pub ssl_key: Option<String>,
    /// Display name shown in the navbar wordmark and browser tab title. Purely cosmetic —
    /// doesn't affect the product/package identity, just what a given deployment's dashboard
    /// calls itself (e.g. a household naming their instance something other than "Conduit").
    #[serde(default = "default_dashboard_title")]
    pub dashboard_title: String,
    /// Optional sidebar quick-link to a media request portal (e.g. Ombi/Overseerr/Jellyseerr, or
    /// any other request-intake UI). Hidden from the sidebar entirely when unset. Default: unset.
    #[serde(default)]
    pub request_portal_url: Option<String>,
    /// Label shown for `request_portal_url`. Default: "Media Requests".
    #[serde(default = "default_request_portal_label")]
    pub request_portal_label: String,
    /// Optional sidebar quick-link to a media playback portal (Plex/Jellyfin/Emby, or any other
    /// front-end viewers use to actually watch/listen). Hidden from the sidebar entirely when
    /// unset. Default: unset.
    #[serde(default)]
    pub media_portal_url: Option<String>,
    /// Label shown for `media_portal_url`. Default: "Media Portal".
    #[serde(default = "default_media_portal_label")]
    pub media_portal_label: String,
    /// Keep event logs, Plex watch history, Ombi requests and per-item grab lineage for this
    /// many days; older rows are purged by `engines::retention`. `None` (the default) keeps
    /// everything forever, so upgrading never starts deleting data nobody asked to lose.
    /// Deliberately excludes `arr_grabs` itself (the Ghost Archive) — see
    /// `Database::purge_history_older_than`.
    #[serde(default)]
    pub history_retention_days: Option<u32>,
}

fn default_bind_addr() -> String { "0.0.0.0".to_string() }
fn default_port() -> u16 { 3000 }
fn default_poll_interval() -> u64 { 2 }
/// 256 random bits for signing sign-in tokens (a UUID only has 122).
fn default_jwt_secret() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bytes)
}
fn default_true() -> bool { true }
fn default_false() -> bool { false }
fn default_log_level() -> String { "info".to_string() }
fn default_data_dir() -> String { "data".to_string() }
fn default_dashboard_title() -> String { "Conduit".to_string() }
fn default_request_portal_label() -> String { "Media Requests".to_string() }
fn default_media_portal_label() -> String { "Media Portal".to_string() }

impl Default for SystemConfig {
    fn default() -> Self {
        Self {
            bind_addr: default_bind_addr(),
            trusted_proxies: Vec::new(),
            port: default_port(),
            poll_interval_secs: default_poll_interval(),
            jwt_secret: default_jwt_secret(),
            enable_registration: true,
            log_level: default_log_level(),
            data_dir: default_data_dir(),
            metrics_public: false,
            docs_public: true,
            ssl_enabled: false,
            ssl_cert: None,
            ssl_key: None,
            dashboard_title: default_dashboard_title(),
            request_portal_url: None,
            request_portal_label: default_request_portal_label(),
            media_portal_url: None,
            media_portal_label: default_media_portal_label(),
            history_retention_days: None,
        }
    }
}

pub use fetcher_core::config::{FetcherNodeConfig, RetrieverClientType};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SonarrConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_arr_interval")]
    pub sync_interval_mins: u64,
    #[serde(default, alias = "master")]
    pub primary: Option<ArrNodeConfig>,
    #[serde(default, alias = "slaves")]
    pub replicas: Vec<ArrNodeConfig>,
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

impl Default for SonarrConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            sync_interval_mins: 60,
            primary: None,
            replicas: Vec::new(),
            webhook_secret: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RadarrConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_arr_interval")]
    pub sync_interval_mins: u64,
    #[serde(default, alias = "master")]
    pub primary: Option<ArrNodeConfig>,
    #[serde(default, alias = "slaves")]
    pub replicas: Vec<ArrNodeConfig>,
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

fn default_arr_interval() -> u64 { 60 }

impl Default for RadarrConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            sync_interval_mins: 60,
            primary: None,
            replicas: Vec::new(),
            webhook_secret: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LidarrConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_arr_interval")]
    pub sync_interval_mins: u64,
    #[serde(default, alias = "master")]
    pub primary: Option<ArrNodeConfig>,
    #[serde(default, alias = "slaves")]
    pub replicas: Vec<ArrNodeConfig>,
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

impl Default for LidarrConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            sync_interval_mins: 60,
            primary: None,
            replicas: Vec::new(),
            webhook_secret: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ArrNodeConfig {
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    #[serde(default)]
    pub base_path: Option<String>,
    #[serde(default = "default_arr_version")]
    pub version: u32,
    /// Replicas only: copy to an instance Conduit already knows instead of a separate server.
    /// `"global"` or `"zone:<id>"`; the address and API key then come from that instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// Replicas only: quality profile (by name) for copied items. Unset uses the profile with
    /// the same name as on the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality_profile: Option<String>,
    /// Plex path mapping, like Sonarr/Radarr's "Map Paths From / To": this instance's root
    /// folder as the instance sees it, and the same folder as Plex sees it. Optional: without it
    /// Conduit asks every Plex library of the right type to scan the item's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plex_map_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plex_map_to: Option<String>,
}

fn default_arr_version() -> u32 { 3 }

/// How long each step of a grab may take before the bell says it stopped there.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(default)]
pub struct GrabWatchConfig {
    pub enabled: bool,
    /// Minutes from the grab to showing up on a fetcher.
    pub start_mins: i64,
    /// Hours a download may go without any progress.
    pub stalled_hours: i64,
    /// Minutes a torrent must be missing from its fetcher before it counts as vanished.
    pub gone_mins: i64,
    /// Hours a replacement may take to be grabbed, after Conduit removed an unregistered torrent.
    pub replace_hours: i64,
    /// Minutes to wait when the fetcher had already finished the torrent before the grab.
    pub had_mins: i64,
    /// Minutes from finished to copied into the queue folder, on fetchers whose done-hook reports.
    pub copy_mins: i64,
    /// Hours from there to imported. Leaves room for a sync between machines.
    pub import_hours: i64,
    /// Hours from imported to showing up in Plex.
    pub plex_hours: i64,
}

impl Default for GrabWatchConfig {
    fn default() -> Self {
        Self { enabled: true, start_mins: 30, stalled_hours: 24, gone_mins: 15, replace_hours: 6, had_mins: 15, copy_mins: 60, import_hours: 6, plex_hours: 2 }
    }
}

/// What counts as a surprising quality.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(default)]
pub struct QualityWatchConfig {
    pub enabled: bool,
    /// 4K grabbed for the regular library, when a 4K zone has its own instance of the app.
    pub uhd_in_regular: bool,
    /// A new title on another quality profile than most of the library.
    pub odd_profile: bool,
    /// This many times bigger than usual for its quality and length. 0 turns it off.
    pub size_factor: f64,
}

impl Default for QualityWatchConfig {
    fn default() -> Self {
        Self { enabled: true, uhd_in_regular: true, odd_profile: true, size_factor: 2.5 }
    }
}

/// A message about how the last seven days went.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(default)]
pub struct WeeklySummaryConfig {
    pub enabled: bool,
    /// 0 is Monday, 6 is Sunday.
    pub weekday: u32,
    /// In the server's own time zone.
    pub hour: u32,
}

impl Default for WeeklySummaryConfig {
    fn default() -> Self {
        Self { enabled: true, weekday: 0, hour: 9 }
    }
}

/// A schedule for verifying finished torrents on qBittorrent and Deluge. Transmission and Synapse
/// report damaged data by themselves.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(default)]
pub struct DataCheckConfig {
    pub enabled: bool,
    /// Checks start from this hour until `to_hour`, in the server's own time zone. The same hour
    /// twice means all day.
    pub from_hour: u32,
    pub to_hour: u32,
    /// How much may be read per fetcher in 24 hours.
    pub max_gb_per_day: u32,
    /// How long until a torrent is checked again.
    pub every_days: u32,
}

impl Default for DataCheckConfig {
    fn default() -> Self {
        Self { enabled: false, from_hour: 1, to_hour: 7, max_gb_per_day: 200, every_days: 90 }
    }
}

/// Lists of addresses fetchers shouldn't talk to, merged into one that Conduit hosts.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(default)]
pub struct BlocklistsConfig {
    pub enabled: bool,
    pub sources: Vec<BlocklistSource>,
    /// Your own entries, one per line, in any format a list can have.
    pub blocked: String,
    /// Never blocked, whatever the lists say. One per line.
    pub allowed: String,
    pub refresh_hours: u32,
    /// Where fetchers reach Conduit, to download the list (`http://192.168.1.10:4242`).
    pub conduit_url: String,
    /// Fetchers that shouldn't get it. New fetchers get it by themselves.
    pub skip_nodes: Vec<String>,
}

impl Default for BlocklistsConfig {
    fn default() -> Self {
        Self { enabled: false, sources: Vec::new(), blocked: String::new(), allowed: String::new(), refresh_hours: 24, conduit_url: String::new(), skip_nodes: Vec::new() }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(default)]
pub struct BlocklistSource {
    pub id: String,
    pub name: String,
    pub url: String,
    pub enabled: bool,
}

/// Torrents that don't come from an Arr app.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema, PartialEq)]
pub struct IntakeConfig {
    /// Watch the folders below for `.torrent` and `.magnet` files.
    #[serde(default)]
    pub watch_enabled: bool,
    /// The main watch folder, as Conduit sees it (`/queue/watch`).
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub folders: Vec<WatchFolder>,
    /// Also hand over torrents someone adds straight on a fetcher.
    #[serde(default)]
    pub adopt: bool,
    /// Only torrents added after this (Unix time) are picked up. Set when `adopt` is turned on.
    #[serde(default)]
    pub adopt_since: i64,
}

/// A folder inside the main watch folder and what it's for.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema, PartialEq)]
pub struct WatchFolder {
    /// Relative to the main folder: `4k`, `general/movies`.
    pub path: String,
    /// The zone its downloads belong to; none for the global stack.
    #[serde(default)]
    pub zone: Option<String>,
    /// `sonarr`, `radarr` or `lidarr`; none to work it out from each release's name.
    #[serde(default)]
    pub app: Option<String>,
}

/// One Arr instance's use of Conduit as its download client.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema, PartialEq)]
pub struct DownloadClientConfig {
    /// `sonarr`, `radarr` or `lidarr`.
    pub app: String,
    /// The zone id, or none for the global instance.
    #[serde(default)]
    pub zone: Option<String>,
    /// Fetchers to send downloads to, in order. Empty: the zone's only fetcher.
    #[serde(default)]
    pub fetchers: Vec<String>,
    /// When the first fetcher is offline, use the next one. Off: hold the download until it's back.
    #[serde(default)]
    pub fallback: bool,
    /// Category the Arr app uses (`radarr`, `tv-sonarr`, …). Informational: routing is per instance.
    #[serde(default)]
    pub category: String,
    /// Path mapping from where the fetcher's done-hook stages files (`/media/queue/`) to where
    /// this Arr instance sees the same folder (`/queue/`). Empty: the paths are the same.
    #[serde(default)]
    pub path_from: String,
    #[serde(default)]
    pub path_to: String,
    /// The API token this instance signs in with (its id; the token itself is only shown once).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_id: Option<String>,
    /// The download client Conduit created in the Arr app, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arr_client_id: Option<i64>,
    /// Torrent Blackhole clients (their ids in the Arr app) to turn off once the downloads they
    /// already started have been imported. Both read the same queue folder, so while a Blackhole
    /// client is on, the Arr app lists each finished download twice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blackhole_handover: Vec<i64>,
}

impl DownloadClientConfig {
    pub fn zone_key(&self) -> String {
        zone_key(self.zone.as_deref())
    }

    /// The fetcher-side staged path as this instance sees it.
    pub fn map_path(&self, fetcher_path: &str) -> String {
        let from = self.path_from.trim();
        if from.is_empty() {
            return fetcher_path.to_string();
        }
        let from_dir = from.trim_end_matches('/');
        match fetcher_path.strip_prefix(from_dir) {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => {
                format!("{}{}", self.path_to.trim().trim_end_matches('/'), rest)
            }
            _ => fetcher_path.to_string(),
        }
    }
}

/// `global` for the global instance, else the zone id: the path segment in
/// `/api/dlclient/<zone>` and in the token's scope.
pub fn zone_key(zone: Option<&str>) -> String {
    match zone {
        Some(z) if !z.trim().is_empty() => z.trim().to_string(),
        _ => "global".to_string(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArrApp {
    Sonarr,
    Radarr,
    Lidarr,
}

impl ArrApp {
    pub const ALL: [ArrApp; 3] = [ArrApp::Sonarr, ArrApp::Radarr, ArrApp::Lidarr];

    pub fn key(self) -> &'static str {
        match self {
            ArrApp::Sonarr => "sonarr",
            ArrApp::Radarr => "radarr",
            ArrApp::Lidarr => "lidarr",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ArrApp::Sonarr => "Sonarr",
            ArrApp::Radarr => "Radarr",
            ArrApp::Lidarr => "Lidarr",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key().eq_ignore_ascii_case(key))
    }
}

/// One configured instance and the zone it belongs to (`None` = global).
#[derive(Debug, Clone, Copy)]
pub struct ArrInstance<'a> {
    pub zone: Option<&'a ZoneConfig>,
    pub node: &'a ArrNodeConfig,
    pub replicas: &'a [ArrNodeConfig],
}

impl ArrInstance<'_> {
    pub fn zone_id(&self) -> Option<String> {
        self.zone.map(|z| z.id.clone())
    }
}

impl ZoneConfig {
    pub fn arr(&self, app: ArrApp) -> Option<&ArrNodeConfig> {
        match app {
            ArrApp::Sonarr => self.sonarr.as_ref(),
            ArrApp::Radarr => self.radarr.as_ref(),
            ArrApp::Lidarr => self.lidarr.as_ref(),
        }
    }

    pub fn arr_replicas(&self, app: ArrApp) -> &[ArrNodeConfig] {
        match app {
            ArrApp::Sonarr => &self.sonarr_replicas,
            ArrApp::Radarr => &self.radarr_replicas,
            ArrApp::Lidarr => &self.lidarr_replicas,
        }
    }

    fn arr_nodes_mut(&mut self, app: ArrApp) -> (Option<&mut ArrNodeConfig>, &mut Vec<ArrNodeConfig>) {
        match app {
            ArrApp::Sonarr => (self.sonarr.as_mut(), &mut self.sonarr_replicas),
            ArrApp::Radarr => (self.radarr.as_mut(), &mut self.radarr_replicas),
            ArrApp::Lidarr => (self.lidarr.as_mut(), &mut self.lidarr_replicas),
        }
    }
}

fn same_base_url(a: &str, b: &str) -> bool {
    a.trim().trim_end_matches('/').eq_ignore_ascii_case(b.trim().trim_end_matches('/'))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlexConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub token: String,
    /// Optional secret for Plex's webhooks. Plex can't send headers, so it goes in the webhook
    /// address: `…/api/plex/inbound?secret=<value>`.
    #[serde(default)]
    pub webhook_secret: Option<String>,
    #[serde(default)]
    pub nodes: Vec<PlexNodeConfig>,
    #[serde(default = "default_true")]
    pub refresh_on_sync: bool,
    #[serde(default = "default_true")]
    pub digest_scrobbles: bool,
    /// Conduit's own stable plex.tv client/device identity — generated once (see
    /// `ensure_plex_client_identifier`) and reused for every OAuth and direct-server call so
    /// Plex recognizes Conduit as one consistent registered device rather than a new one each time.
    #[serde(default)]
    pub client_identifier: String,
    /// When true, Conduit itself tells Plex to scan the specific folder on every Sonarr/Radarr
    /// import — intended to replace Sonarr/Radarr's own built-in Plex notification connection
    /// (which should be disabled on their end to avoid double-triggering scans).
    #[serde(default = "default_true")]
    pub notify_on_import: bool,
}

impl Default for PlexConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            token: String::new(),
            webhook_secret: None,
            nodes: Vec::new(),
            refresh_on_sync: true,
            digest_scrobbles: true,
            client_identifier: String::new(),
            notify_on_import: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PlexNodeConfig {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub token_override: Option<String>,
    /// Opt this server into the Trakt-backed multi-server watch-status sync (see
    /// `engines::watch_sync`). Off by default — purely additive.
    #[serde(default)]
    pub sync_watch_status: bool,
    /// Plex's permanent machine identifier for this server, auto-detected and persisted the
    /// first sync cycle after `sync_watch_status` is enabled (see `plex_client::fetch_server_identity`)
    /// — never user-entered. Used to match an incoming webhook's `Server.uuid` back to this node.
    #[serde(default)]
    pub server_uuid: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct OmbiConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct BazarrConfig {
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct OverseerrConfig {
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct JellyfinConfig {
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TraktConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub token_expiry: Option<i64>,
    #[serde(default = "default_trakt_interval")]
    pub sync_interval_mins: u64,
    /// Separate, off-by-default opt-in for the riskier direction of the watch-status sync:
    /// Conduit writing a "watched" status onto a live Plex server on its own initiative, based on
    /// a best-effort imdb/tmdb/tvdb ID match against that server's library (see
    /// `engines::watch_sync`). Pushing local scrobbles *to* Trakt only needs
    /// `plex.nodes[].sync_watch_status` and is unaffected by this flag.
    #[serde(default)]
    pub sync_watched_back_to_plex: bool,
}

fn default_trakt_interval() -> u64 { 360 }

impl Default for TraktConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            client_id: String::new(),
            client_secret: String::new(),
            access_token: None,
            refresh_token: None,
            token_expiry: None,
            sync_interval_mins: 360,
            sync_watched_back_to_plex: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct NotificationConfig {
    /// Deprecated — kept only so `ConfigManager::load_or_init`'s one-time migration can read a
    /// pre-0.11 config and synthesize an equivalent `NotificationTarget`. Never read by dispatch
    /// or written by the Settings UI once `targets` is populated.
    #[serde(default)]
    pub mattermost: Option<MattermostConfig>,
    #[serde(default)]
    pub discord: Option<DiscordConfig>,
    #[serde(default)]
    pub generic_webhook: Option<GenericWebhookConfig>,

    /// Independently configured notification destinations — the current model. Each target
    /// picks its own channel, which event categories it receives, and an optional zone scope.
    /// Purely additive: empty by default, populated once by the legacy-field migration above on
    /// first load of a pre-0.11 config.
    #[serde(default)]
    pub targets: Vec<NotificationTarget>,
}

/// One notification destination: a channel, which event categories it receives (empty = every
/// category), and an optional zone scope (`None` = global, fires for every event regardless of
/// zone). See `notify::CATEGORY_KEYS` for the valid category strings and
/// `notify::target_applies` for the selection logic.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct NotificationTarget {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub channel: NotificationChannel,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub zone_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NotificationChannel {
    Mattermost(MattermostConfig),
    Discord(DiscordConfig),
    Pushover(PushoverConfig),
    Webhook(GenericWebhookConfig),
}

/// Pushover (https://pushover.net) — a simple mobile-push channel, useful for a narrow
/// high-signal category (e.g. only `health`) rather than a full team chat integration.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PushoverConfig {
    pub user_key: String,
    pub api_token: String,
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default)]
    pub priority: Option<i8>,
    #[serde(default)]
    pub sound: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MattermostConfig {
    pub enabled: bool,
    #[serde(default)]
    pub webhook_url: String,
    #[serde(default = "default_bot_name")]
    pub bot_name: String,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub server_url: Option<String>,
    #[serde(default)]
    pub bot_token: Option<String>,
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default = "default_true")]
    pub use_living_cards: bool,
    #[serde(default = "default_true")]
    pub use_threading: bool,
}

fn default_bot_name() -> String { "Conduit".to_string() }

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DiscordConfig {
    pub enabled: bool,
    pub webhook_url: String,
    #[serde(default = "default_bot_name")]
    pub username: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GenericWebhookConfig {
    pub enabled: bool,
    pub url: String,
    #[serde(default)]
    pub secret: Option<String>,
    /// `Summary` (default) sends today's minimal `{event, title, message, timestamp}` body.
    /// `Full` additionally includes whatever richer detail (overview, poster, fields) the
    /// dispatching call site has on hand, for an external system that wants to ingest Conduit's
    /// event stream rather than just get a human-readable blurb.
    #[serde(default)]
    pub payload_mode: PayloadMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PayloadMode {
    #[default]
    Summary,
    Full,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct InfluxConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_influx_host")]
    pub host: String,
    #[serde(default = "default_influx_port")]
    pub port: u16,
    #[serde(default)]
    pub org: String,
    #[serde(default)]
    pub bucket: String,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub use_ssl: bool,
}

/// Opt-in peer IP enrichment (country + AS description) via iptoasn.com's free, license-free
/// IP-to-ASN database — deliberately not MaxMind GeoLite2, which requires an account/license.
/// Off by default since the parsed database is ~50-60MB resident in memory.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct IpAsnConfig {
    #[serde(default)]
    pub enabled: bool,
}

fn default_influx_host() -> String { "localhost".to_string() }
fn default_influx_port() -> u16 { 8086 }

impl Default for InfluxConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: default_influx_host(),
            port: default_influx_port(),
            org: String::new(),
            bucket: String::new(),
            token: String::new(),
            use_ssl: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SpaceManagerConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_check_interval")]
    pub check_interval_secs: u64,
    #[serde(default = "default_min_space_gb")]
    pub global_min_space_gb: u64,
    #[serde(default = "default_max_purges")]
    pub max_purges_per_cycle: usize,
    /// Torrents that have seeded for less than this are never purged.
    #[serde(default = "default_min_seed_days", alias = "default_target_age_days")]
    pub min_seed_days: u64,
    /// Torrents below this ratio are never purged. 0 means no minimum.
    #[serde(default)]
    pub min_seed_ratio: f64,
}

fn default_check_interval() -> u64 { 300 }
fn default_min_space_gb() -> u64 { 50 }
fn default_max_purges() -> usize { 5 }
fn default_min_seed_days() -> u64 { 14 }

impl Default for SpaceManagerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            check_interval_secs: default_check_interval(),
            global_min_space_gb: default_min_space_gb(),
            max_purges_per_cycle: default_max_purges(),
            min_seed_days: default_min_seed_days(),
            min_seed_ratio: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RemoteSyncFolderMapping {
    pub id: String,
    pub name: String,
    pub watch_dir: String,
    pub post_dir: String,
    pub media_type: String,
    #[serde(default = "default_settle_time")]
    pub settle_time_secs: u64,
    #[serde(default)]
    pub delete_source_after_move: bool,
}

fn default_settle_time() -> u64 { 10 }
fn default_clean_queue_days() -> Option<u64> { Some(30) }

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FileSyncConfig {
    #[serde(default = "default_false")]
    pub enabled: bool,
    #[serde(default = "default_file_sync_interval")]
    pub interval_secs: u64,
    #[serde(default = "default_sync_cmd")]
    pub sync_cmd: String,
    #[serde(default)]
    pub mappings: Vec<RemoteSyncFolderMapping>,
    #[serde(default)]
    pub tv_post: Option<String>,
    #[serde(default)]
    pub movie_post: Option<String>,
    #[serde(default)]
    pub music_post: Option<String>,
    /// Same default whether the key is missing or the config is new.
    #[serde(default = "default_clean_queue_days")]
    pub clean_queue_days: Option<u64>,
}

fn default_file_sync_interval() -> u64 { 30 }
fn default_sync_cmd() -> String { "cp -al".to_string() }

impl Default for FileSyncConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_secs: default_file_sync_interval(),
            sync_cmd: default_sync_cmd(),
            mappings: Vec::new(),
            tv_post: None,
            movie_post: None,
            music_post: None,
            clean_queue_days: Some(30),
        }
    }
}

fn default_zero() -> i32 { 0 }

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MediaTypeDefinition {
    pub id: String,                    // "tv", "movie", "music", "anime", "books", "misc"
    pub name: String,                  // "Television Series"
    pub default_queue_dir: String,     // "/media/queue/tvQueue/"
    #[serde(default)]
    pub uhd_queue_dir: Option<String>, // "/media/queue/tvUHDqueue/"
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TrackerMappingRule {
    pub id: String,
    pub pattern: String,               // e.g. "*broadcasthe.net*", "*ptp*", "*redacted.ch*"
    pub media_type: String,            // "tv", "movie", "music", etc.
    #[serde(default = "default_zero")]
    pub priority: i32,
    #[serde(default)]
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QueueTargetConfig {
    pub directory: String,
    #[serde(default = "default_true")]
    pub notify: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QueueRoutingConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_post_cmd")]
    pub post_cmd: String,
    #[serde(default = "default_media_type")]
    pub default_media_type: String,
    #[serde(default = "default_uhd_markers")]
    pub uhd_markers: Vec<String>,
    #[serde(default = "default_media_types")]
    pub media_types: Vec<MediaTypeDefinition>,
    #[serde(default = "default_tracker_mappings")]
    pub tracker_mappings: Vec<TrackerMappingRule>,
    #[serde(default = "default_queues")]
    pub queues: HashMap<String, QueueTargetConfig>,
    #[serde(default = "default_filename_rules")]
    pub filename_rules: HashMap<String, Vec<String>>,
    #[serde(default = "default_tracker_rules")]
    pub tracker_rules: HashMap<String, Vec<String>>,
    /// Copy command for one fetcher (keyed by node key), instead of `post_cmd`. Used for
    /// hard links (`cp -alv`) on a fetcher whose downloads and queue folders share a disk.
    #[serde(default)]
    pub node_post_cmd: HashMap<String, String>,
}

fn default_post_cmd() -> String { "cp -av".to_string() }
fn default_media_type() -> String { "misc".to_string() }

fn default_uhd_markers() -> Vec<String> {
    vec!["UHD".to_string(), "2160p".to_string(), "4K".to_string(), "REMUX-2160p".to_string()]
}

fn default_media_types() -> Vec<MediaTypeDefinition> {
    vec![
        MediaTypeDefinition {
            id: "tv".to_string(),
            name: "Television Series".to_string(),
            default_queue_dir: "/media/queue/tvQueue/".to_string(),
            uhd_queue_dir: Some("/media/queue/tvUHDqueue/".to_string()),
            description: Some("Episodes, season packs, and daily releases".to_string()),
        },
        MediaTypeDefinition {
            id: "movie".to_string(),
            name: "Feature Films".to_string(),
            default_queue_dir: "/media/queue/movieQueue/".to_string(),
            uhd_queue_dir: Some("/media/queue/movieUHDqueue/".to_string()),
            description: Some("Theatrical, WEB-DL, and Blu-ray movies".to_string()),
        },
        MediaTypeDefinition {
            id: "music".to_string(),
            name: "Music & Audio".to_string(),
            default_queue_dir: "/media/queue/musicQueue/".to_string(),
            uhd_queue_dir: None,
            description: Some("Lossless FLAC, MP3, and discographies".to_string()),
        },
        MediaTypeDefinition {
            id: "anime".to_string(),
            name: "Anime".to_string(),
            default_queue_dir: "/media/queue/animeQueue/".to_string(),
            uhd_queue_dir: None,
            description: Some("Japanese anime episodes, movies, and BDs".to_string()),
        },
        MediaTypeDefinition {
            id: "books".to_string(),
            name: "E-Books & Audiobooks".to_string(),
            default_queue_dir: "/media/queue/booksQueue/".to_string(),
            uhd_queue_dir: None,
            description: Some("EPUB, PDF, and M4B audiobooks".to_string()),
        },
        MediaTypeDefinition {
            id: "misc".to_string(),
            name: "Miscellaneous / Unclassified".to_string(),
            default_queue_dir: "/media/queue/miscQueue/".to_string(),
            uhd_queue_dir: None,
            description: Some("Default fallback queue for unmatched media".to_string()),
        },
    ]
}

fn default_tracker_mappings() -> Vec<TrackerMappingRule> {
    vec![
        TrackerMappingRule {
            id: "rule_lotv".to_string(),
            pattern: "*landof.tv*".to_string(),
            media_type: "tv".to_string(),
            priority: 15,
            comment: Some("LandOf.tv TV Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_bitmetv".to_string(),
            pattern: "*bitmetv*".to_string(),
            media_type: "tv".to_string(),
            priority: 10,
            comment: Some("BitMeTV Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_btn".to_string(),
            pattern: "*broadcasthe*".to_string(),
            media_type: "tv".to_string(),
            priority: 10,
            comment: Some("BroadcastTheNet TV Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_mttv".to_string(),
            pattern: "*morethantv*".to_string(),
            media_type: "tv".to_string(),
            priority: 10,
            comment: Some("MoreThanTV Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_ptp".to_string(),
            pattern: "*passthepopcorn*".to_string(),
            media_type: "movie".to_string(),
            priority: 10,
            comment: Some("PassThePopcorn Movie Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_hdb".to_string(),
            pattern: "*hdbits*".to_string(),
            media_type: "movie".to_string(),
            priority: 10,
            comment: Some("HDBits HD/UHD Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_ahd".to_string(),
            pattern: "*awesome-hd*".to_string(),
            media_type: "movie".to_string(),
            priority: 10,
            comment: Some("Awesome-HD Movie Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_red".to_string(),
            pattern: "*redacted*".to_string(),
            media_type: "music".to_string(),
            priority: 10,
            comment: Some("Redacted Music Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_ops".to_string(),
            pattern: "*orpheus*".to_string(),
            media_type: "music".to_string(),
            priority: 10,
            comment: Some("Orpheus Music Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_ops2".to_string(),
            pattern: "*opsfet*".to_string(),
            media_type: "music".to_string(),
            priority: 10,
            comment: Some("OPS Music Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_flacs".to_string(),
            pattern: "*flacsfor.me*".to_string(),
            media_type: "music".to_string(),
            priority: 10,
            comment: Some("Redacted Announce Host".to_string()),
        },
        TrackerMappingRule {
            id: "rule_tmb".to_string(),
            pattern: "*themixingbowl*".to_string(),
            media_type: "music".to_string(),
            priority: 10,
            comment: Some("TheMixingBowl Music Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_waffles".to_string(),
            pattern: "*waffles*".to_string(),
            media_type: "music".to_string(),
            priority: 10,
            comment: Some("Waffles Music Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_rutracker".to_string(),
            pattern: "*rutracker*".to_string(),
            media_type: "music".to_string(),
            priority: 5,
            comment: Some("RuTracker Music/Audio".to_string()),
        },
        TrackerMappingRule {
            id: "rule_ab".to_string(),
            pattern: "*animebytes*".to_string(),
            media_type: "anime".to_string(),
            priority: 10,
            comment: Some("AnimeBytes Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_nyaa".to_string(),
            pattern: "*nyaa*".to_string(),
            media_type: "anime".to_string(),
            priority: 10,
            comment: Some("Nyaa Anime Tracker".to_string()),
        },
        TrackerMappingRule {
            id: "rule_mam".to_string(),
            pattern: "*myanonamouse*".to_string(),
            media_type: "books".to_string(),
            priority: 10,
            comment: Some("MyAnonaMouse E-Book Tracker".to_string()),
        },
    ]
}

fn default_queues() -> HashMap<String, QueueTargetConfig> {
    let mut map = HashMap::new();
    map.insert("tv".to_string(), QueueTargetConfig { directory: "/media/queue/tvQueue/".to_string(), notify: true });
    map.insert("tvUHD".to_string(), QueueTargetConfig { directory: "/media/queue/tvUHDqueue/".to_string(), notify: true });
    map.insert("movie".to_string(), QueueTargetConfig { directory: "/media/queue/movieQueue/".to_string(), notify: true });
    map.insert("movieUHD".to_string(), QueueTargetConfig { directory: "/media/queue/movieUHDqueue/".to_string(), notify: true });
    map.insert("music".to_string(), QueueTargetConfig { directory: "/media/queue/musicQueue/".to_string(), notify: true });
    map.insert("anime".to_string(), QueueTargetConfig { directory: "/media/queue/animeQueue/".to_string(), notify: true });
    map.insert("books".to_string(), QueueTargetConfig { directory: "/media/queue/booksQueue/".to_string(), notify: true });
    map.insert("misc".to_string(), QueueTargetConfig { directory: "/media/queue/miscQueue/".to_string(), notify: true });
    map
}

pub(crate) fn default_filename_rules() -> HashMap<String, Vec<String>> {
    let mut map = HashMap::new();
    map.insert("tv".to_string(), vec![
        r"S\d{2}E\d{2}".to_string(),
        r"\d{1,2}x\d{1,2}".to_string(),
        r"\d{4}\.\d{2}\.\d{2}".to_string(),
    ]);
    map.insert("music".to_string(), vec![
        r"\bFLAC\b".to_string(),
        r"\bMP3\b".to_string(),
        r"320kbps".to_string(),
        r"\bV0\b".to_string(),
        r"\bLossless\b".to_string(),
        r"\b24bit\b".to_string(),
        r"\bALAC\b".to_string(),
        r"\bAAC\b".to_string(),
        r"\bWAV\b".to_string(),
    ]);
    map
}

fn default_tracker_rules() -> HashMap<String, Vec<String>> {
    let mut map = HashMap::new();
    map.insert("tv".to_string(), vec![
        "landof.tv".to_string(),
        "bitmetv.org".to_string(),
        "morethantv.me".to_string(),
        "broadcasthe.net".to_string(),
        "btn".to_string(),
        "lotv".to_string(),
        "mtv".to_string(),
    ]);
    map.insert("movie".to_string(), vec![
        "passthepopcorn.me".to_string(),
        "awesome-hd.me".to_string(),
        "hdbits.org".to_string(),
        "ptp".to_string(),
        "ahd".to_string(),
        "hdb".to_string(),
    ]);
    map.insert("music".to_string(), vec![
        "orpheus.network".to_string(),
        "opsfet.ch".to_string(),
        "themixingbowl.org".to_string(),
        "redacted.ch".to_string(),
        "flacsfor.me".to_string(),
        "red".to_string(),
        "ops".to_string(),
        "orpheus".to_string(),
        "rutracker.org".to_string(),
        "waffles.ch".to_string(),
    ]);
    map.insert("anime".to_string(), vec![
        "animebytes.tv".to_string(),
        "nyaa.si".to_string(),
        "tokyotosho.info".to_string(),
        "ab".to_string(),
    ]);
    map.insert("books".to_string(), vec![
        "myanonamouse.net".to_string(),
        "mam".to_string(),
    ]);
    map.insert("misc".to_string(), vec![
        "alpharatio.cc".to_string(),
        "milkie.cc".to_string(),
    ]);
    map
}

impl Default for QueueRoutingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            post_cmd: default_post_cmd(),
            default_media_type: default_media_type(),
            uhd_markers: default_uhd_markers(),
            media_types: default_media_types(),
            tracker_mappings: default_tracker_mappings(),
            queues: default_queues(),
            filename_rules: default_filename_rules(),
            tracker_rules: default_tracker_rules(),
            node_post_cmd: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RulePipelineConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub auto_delete_unregistered: bool,
    #[serde(default = "default_unregistered_pattern")]
    pub unregistered_pattern: String,
    #[serde(default = "default_true")]
    pub auto_trigger_media_replacer: bool,
    /// Has a fetcher verify a torrent it reports a corrupt piece for, which downloads that again.
    #[serde(default = "default_true")]
    pub auto_verify_corrupt: bool,
}

fn default_unregistered_pattern() -> String {
    r"(?i)unregistered|torrent deleted|torrent not found|torrent not registered|not registered with this tracker".to_string()
}

impl Default for RulePipelineConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_delete_unregistered: true,
            unregistered_pattern: default_unregistered_pattern(),
            auto_trigger_media_replacer: true,
            auto_verify_corrupt: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TrackerCircuitBreakerConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub canary_probe_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_resume_on_recovery: bool,
    /// Minimum percentage (0.0 to 1.0) of a tracker's torrents that must fail before tripping breaker (default: 0.5 = 50%)
    #[serde(default = "default_cb_failure_ratio_threshold")]
    pub failure_ratio_threshold: f64,
    /// Minimum number of torrents failing before tripping breaker (default: 3)
    #[serde(default = "default_cb_min_failures")]
    pub min_failures: usize,
    #[serde(default = "default_cb_error_patterns")]
    pub error_patterns: Vec<String>,
    #[serde(default = "default_cb_check_interval")]
    pub check_interval_secs: u64,
    /// Hard ceiling on how long a breaker can stay tripped before it is force-recovered
    /// regardless of canary announce state — guards against getting stuck open forever if
    /// the canary torrent loses its tracker-stats entry (list edited, stale stat dropped).
    #[serde(default = "default_cb_max_tripped_secs")]
    pub max_tripped_secs: i64,
    /// Initial cooldown after tripping before the canary's recovery announce is even
    /// checked, doubling on relapse (capped at `max_tripped_secs`) — mirrors Synapse's
    /// tracker breaker backoff.
    #[serde(default = "default_cb_initial_backoff_secs")]
    pub initial_backoff_secs: i64,
    /// How long, after a successful canary recovery, to stay in the `Recovering` ramp
    /// phase (staggering resumption of paused torrents) before fully clearing the breaker.
    #[serde(default = "default_cb_recovery_ramp_secs")]
    pub recovery_ramp_secs: u64,
    /// Consecutive successful canary checks required during the ramp window before full
    /// graduation to healthy (in addition to the ramp window itself elapsing).
    #[serde(default = "default_cb_recovery_success_threshold")]
    pub recovery_success_threshold: u32,
}

fn default_cb_check_interval() -> u64 { 20 }
fn default_cb_max_tripped_secs() -> i64 { 6 * 3600 }
fn default_cb_initial_backoff_secs() -> i64 { 30 }
fn default_cb_recovery_ramp_secs() -> u64 { 30 }
fn default_cb_recovery_success_threshold() -> u32 { 5 }
fn default_cb_failure_ratio_threshold() -> f64 { 0.50 }
fn default_cb_min_failures() -> usize { 3 }
fn default_cb_error_patterns() -> Vec<String> {
    vec![
        "530".to_string(),
        "502".to_string(),
        "503".to_string(),
        "504".to_string(),
        "403".to_string(),
        "429".to_string(),
        "The tracker is down".to_string(),
        "tracker is down".to_string(),
        "Connection refused".to_string(),
        "Could not connect".to_string(),
        "Timed out".to_string(),
        "Host not found".to_string(),
        "unreachable".to_string(),
        "Unknown Error".to_string(),
    ]
}

impl Default for TrackerCircuitBreakerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            canary_probe_enabled: true,
            auto_resume_on_recovery: true,
            failure_ratio_threshold: default_cb_failure_ratio_threshold(),
            min_failures: default_cb_min_failures(),
            error_patterns: default_cb_error_patterns(),
            check_interval_secs: default_cb_check_interval(),
            max_tripped_secs: default_cb_max_tripped_secs(),
            initial_backoff_secs: default_cb_initial_backoff_secs(),
            recovery_ramp_secs: default_cb_recovery_ramp_secs(),
            recovery_success_threshold: default_cb_recovery_success_threshold(),
        }
    }
}

pub const SECRET_MASK: &str = "••••••••";

fn mask_str(s: &mut String) {
    if !s.is_empty() {
        *s = SECRET_MASK.to_string();
    }
}

fn mask_opt(opt: &mut Option<String>) {
    if let Some(ref mut s) = opt {
        if !s.is_empty() {
            *s = SECRET_MASK.to_string();
        }
    }
}

fn restore_str(curr: &mut String, prev: &str) {
    if curr == SECRET_MASK {
        *curr = prev.to_string();
    }
}

fn restore_opt(curr: &mut Option<String>, prev: &Option<String>) {
    if curr.as_deref() == Some(SECRET_MASK) {
        *curr = prev.clone();
    }
}

fn mask_notification_channel(ch: &mut NotificationChannel) {
    match ch {
        NotificationChannel::Mattermost(m) => {
            mask_opt(&mut m.bot_token);
            mask_str(&mut m.webhook_url);
        }
        NotificationChannel::Discord(d) => {
            mask_str(&mut d.webhook_url);
        }
        NotificationChannel::Pushover(p) => {
            mask_str(&mut p.api_token);
            mask_str(&mut p.user_key);
        }
        NotificationChannel::Webhook(w) => {
            mask_opt(&mut w.secret);
            // Webhook URLs often carry their own key.
            mask_str(&mut w.url);
        }
    }
}

fn restore_notification_channel(curr: &mut NotificationChannel, prev: &NotificationChannel) {
    match (curr, prev) {
        (NotificationChannel::Mattermost(c), NotificationChannel::Mattermost(p)) => {
            restore_opt(&mut c.bot_token, &p.bot_token);
            restore_str(&mut c.webhook_url, &p.webhook_url);
        }
        (NotificationChannel::Discord(c), NotificationChannel::Discord(p)) => {
            restore_str(&mut c.webhook_url, &p.webhook_url);
        }
        (NotificationChannel::Pushover(c), NotificationChannel::Pushover(p)) => {
            restore_str(&mut c.api_token, &p.api_token);
            restore_str(&mut c.user_key, &p.user_key);
        }
        (NotificationChannel::Webhook(c), NotificationChannel::Webhook(p)) => {
            restore_opt(&mut c.secret, &p.secret);
            restore_str(&mut c.url, &p.url);
        }
        _ => {}
    }
}

impl AppConfig {
    /// The download-client settings for one Arr instance.
    pub fn download_client(&self, app: ArrApp, zone: Option<&str>) -> Option<&DownloadClientConfig> {
        self.download_clients.iter().find(|d| d.app == app.key() && d.zone.as_deref() == zone)
    }

    /// Checks the settings that could run commands or lock Conduit out, so a bad value is
    /// refused when it's saved or restored instead of failing later. Returns every problem found.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut problems = Vec::new();
        if let Err(e) = crate::engines::file_sync::validate_sync_cmd(&self.file_sync.sync_cmd) {
            problems.push(format!("File sync command: {e}"));
        }
        // The fetcher done hook runs this; it only ever copies or links into a queue folder.
        if let Err(e) = crate::engines::file_sync::validate_copy_command(&self.queue_routing.post_cmd, &["cp", "ln", "rsync", "mv"]) {
            problems.push(format!("Queue routing copy command: {e}"));
        }
        for (node, cmd) in &self.queue_routing.node_post_cmd {
            if let Err(e) = crate::engines::file_sync::validate_copy_command(cmd, &["cp", "ln", "rsync", "mv"]) {
                problems.push(format!("Copy command for fetcher {node}: {e}"));
            }
        }
        let w = &self.grab_watch;
        if [w.start_mins, w.gone_mins, w.had_mins, w.copy_mins].iter().any(|m| !(5..=10_080).contains(m)) || [w.stalled_hours, w.replace_hours, w.import_hours, w.plex_hours].iter().any(|h| !(1..=720).contains(h)) {
            problems.push("Following grabs: minutes must be 5 to 10080 (a week), and hours 1 to 720 (30 days).".into());
        }
        let factor = self.quality_watch.size_factor;
        if factor != 0.0 && !(1.2..=20.0).contains(&factor) {
            problems.push("Quality surprises: the size must be 1.2 to 20 times the usual, or 0 to turn it off.".into());
        }
        if self.weekly_summary.weekday > 6 || self.weekly_summary.hour > 23 {
            problems.push("Weekly summary: pick a day of the week and an hour from 0 to 23.".into());
        }
        let c = &self.data_check;
        if c.from_hour > 23 || c.to_hour > 23 || !(1..=100_000).contains(&c.max_gb_per_day) || !(7..=730).contains(&c.every_days) {
            problems.push("Scheduled data check: hours go from 0 to 23, the limit from 1 to 100000 GB a day, and each torrent's turn comes every 7 to 730 days.".into());
        }
        let b = &self.blocklists;
        if !(1..=720).contains(&b.refresh_hours) {
            problems.push("Blocklists: update them every 1 to 720 hours (30 days).".into());
        }
        let web = |u: &str| reqwest::Url::parse(u.trim()).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some());
        for s in &b.sources {
            if !web(&s.url) {
                problems.push(format!("Blocklists: the address of \"{}\" must start with http:// or https://.", s.name));
            }
        }
        let mut ids: Vec<&str> = b.sources.iter().map(|s| s.id.as_str()).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) || ids.iter().any(|i| i.is_empty() || matches!(*i, "own" | "allowed")) {
            problems.push("Blocklists: every list needs its own id.".into());
        }
        if !b.conduit_url.trim().is_empty() && !web(&b.conduit_url) {
            problems.push("Blocklists: the address where fetchers reach Conduit must start with http:// or https://.".into());
        }
        let secret = self.system.jwt_secret.trim();
        if secret.is_empty() || secret == SECRET_MASK {
            problems.push("The sign-in secret (system.jwt_secret) is missing.".to_string());
        } else if secret.len() < 16 {
            problems.push("The sign-in secret (system.jwt_secret) must be at least 16 characters.".to_string());
        }
        if problems.is_empty() { Ok(()) } else { Err(problems) }
    }

    pub fn arr_enabled(&self, app: ArrApp) -> bool {
        match app {
            ArrApp::Sonarr => self.sonarr.enabled,
            ArrApp::Radarr => self.radarr.enabled,
            ArrApp::Lidarr => self.lidarr.enabled,
        }
    }

    pub fn arr_sync_interval_mins(&self, app: ArrApp) -> u64 {
        match app {
            ArrApp::Sonarr => self.sonarr.sync_interval_mins,
            ArrApp::Radarr => self.radarr.sync_interval_mins,
            ArrApp::Lidarr => self.lidarr.sync_interval_mins,
        }
    }

    pub fn arr_primary(&self, app: ArrApp) -> Option<&ArrNodeConfig> {
        match app {
            ArrApp::Sonarr => self.sonarr.primary.as_ref(),
            ArrApp::Radarr => self.radarr.primary.as_ref(),
            ArrApp::Lidarr => self.lidarr.primary.as_ref(),
        }
    }

    fn arr_primary_replicas(&self, app: ArrApp) -> &[ArrNodeConfig] {
        match app {
            ArrApp::Sonarr => &self.sonarr.replicas,
            ArrApp::Radarr => &self.radarr.replicas,
            ArrApp::Lidarr => &self.lidarr.replicas,
        }
    }

    fn arr_primary_nodes_mut(&mut self, app: ArrApp) -> (Option<&mut ArrNodeConfig>, &mut Vec<ArrNodeConfig>) {
        match app {
            ArrApp::Sonarr => (self.sonarr.primary.as_mut(), &mut self.sonarr.replicas),
            ArrApp::Radarr => (self.radarr.primary.as_mut(), &mut self.radarr.replicas),
            ArrApp::Lidarr => (self.lidarr.primary.as_mut(), &mut self.lidarr.replicas),
        }
    }

    /// The instance that owns items tagged with `zone_id`. Movie, series and album IDs only mean
    /// something to the instance that issued them, so this must be used (never the global
    /// instance directly) whenever a stored ID is sent back. A zone without its own instance uses
    /// the global one; an unknown zone has no instance, because the global one would treat the ID
    /// as some other item.
    pub fn arr_for_zone(&self, app: ArrApp, zone_id: Option<&str>) -> Option<&ArrNodeConfig> {
        match zone_id {
            None => self.arr_primary(app),
            Some(id) => self.zones.iter().find(|z| z.id == id)?.arr(app).or_else(|| self.arr_primary(app)),
        }
    }

    /// Every active instance of `app`: the global one (when enabled), then one per zone.
    pub fn arr_instances(&self, app: ArrApp) -> Vec<ArrInstance<'_>> {
        let global = self
            .arr_primary(app)
            .filter(|_| self.arr_enabled(app))
            .map(|node| ArrInstance { zone: None, node, replicas: self.arr_primary_replicas(app) });
        global
            .into_iter()
            .chain(self.zones.iter().filter_map(|z| {
                z.arr(app).map(|node| ArrInstance { zone: Some(z), node, replicas: z.arr_replicas(app) })
            }))
            .collect()
    }

    /// `arr_instances`, with the zone(s) containing `fetcher` first, so a torrent is looked up in
    /// the instance most likely to have grabbed it.
    pub fn arr_instances_for_fetcher(&self, app: ArrApp, fetcher: &str) -> Vec<ArrInstance<'_>> {
        let mut instances = self.arr_instances(app);
        instances.sort_by_key(|i| !i.zone.is_some_and(|z| z.fetcher_node_names.iter().any(|n| n == fetcher)));
        instances
    }

    /// Every configured node of `app`, replicas and disabled instances included.
    pub fn all_arr_nodes(&self, app: ArrApp) -> Vec<&ArrNodeConfig> {
        self.arr_primary(app)
            .into_iter()
            .chain(self.arr_primary_replicas(app))
            .chain(self.zones.iter().flat_map(|z| z.arr(app).into_iter().chain(z.arr_replicas(app))))
            .collect()
    }

    /// The saved API key for `base_url`, for requests from a UI that only has the masked one.
    pub fn saved_arr_key(&self, app: ArrApp, base_url: &str) -> Option<String> {
        self.all_arr_nodes(app)
            .into_iter()
            .find(|n| !n.base_url.trim().is_empty() && same_base_url(&n.base_url, base_url))
            .map(|n| n.api_key.clone())
    }

    /// Put back a masked API key. The address is the best identity (instances can be renamed or
    /// moved to another zone), then the same slot (address edited), then the name.
    fn restore_arr_key(node: &mut ArrNodeConfig, slot: Option<&ArrNodeConfig>, saved: &[&ArrNodeConfig]) {
        if node.api_key != SECRET_MASK {
            return;
        }
        let found = saved
            .iter()
            .copied()
            .find(|p| !p.base_url.trim().is_empty() && same_base_url(&p.base_url, &node.base_url))
            .or(slot)
            .or_else(|| saved.iter().copied().find(|p| p.name == node.name));
        node.api_key = found.map(|p| p.api_key.clone()).unwrap_or_default();
    }

    /// Return a clone with all secret/credential fields replaced by [`SECRET_MASK`]
    /// for safe exposure over `GET /api/settings`.
    pub fn redacted(&self) -> Self {
        let mut out = self.clone();
        mask_str(&mut out.system.jwt_secret);
        for node in out.nodes.values_mut() {
            mask_opt(&mut node.password);
        }
        for zone in &mut out.zones {
            mask_opt(&mut zone.webhook_secret);
        }
        for app in ArrApp::ALL {
            let (primary, replicas) = out.arr_primary_nodes_mut(app);
            primary.into_iter().chain(replicas).for_each(|n| mask_str(&mut n.api_key));
            for zone in &mut out.zones {
                let (node, replicas) = zone.arr_nodes_mut(app);
                node.into_iter().chain(replicas).for_each(|n| mask_str(&mut n.api_key));
            }
        }
        mask_opt(&mut out.sonarr.webhook_secret);
        mask_opt(&mut out.radarr.webhook_secret);
        mask_opt(&mut out.lidarr.webhook_secret);
        mask_str(&mut out.plex.token);
        mask_opt(&mut out.plex.webhook_secret);
        for n in &mut out.plex.nodes {
            mask_opt(&mut n.token_override);
        }
        mask_opt(&mut out.ombi.webhook_secret);
        mask_opt(&mut out.bazarr.webhook_secret);
        mask_opt(&mut out.overseerr.webhook_secret);
        mask_opt(&mut out.jellyfin.webhook_secret);
        mask_str(&mut out.trakt.client_secret);
        mask_opt(&mut out.trakt.access_token);
        mask_opt(&mut out.trakt.refresh_token);
        mask_str(&mut out.influx.token);
        if let Some(ref mut m) = out.notifications.mattermost {
            mask_opt(&mut m.bot_token);
            mask_str(&mut m.webhook_url);
        }
        if let Some(ref mut d) = out.notifications.discord {
            mask_str(&mut d.webhook_url);
        }
        if let Some(ref mut w) = out.notifications.generic_webhook {
            mask_opt(&mut w.secret);
            mask_str(&mut w.url);
        }
        for t in &mut out.notifications.targets {
            mask_notification_channel(&mut t.channel);
        }
        mask_str(&mut out.oidc.client_secret);
        mask_str(&mut out.offsite_backup.passphrase);
        mask_str(&mut out.offsite_backup.auth_secret);
        // A presigned upload URL is a credential in itself.
        if out.offsite_backup.destination.contains('?') {
            mask_str(&mut out.offsite_backup.destination);
        }
        out
    }

    /// Restore any secret fields that still carry [`SECRET_MASK`] (or empty `jwt_secret`)
    /// from `prev` when saving settings from the UI.
    pub fn restore_redacted_secrets(&mut self, prev: &Self) {
        if self.system.jwt_secret.is_empty() || self.system.jwt_secret == SECRET_MASK {
            self.system.jwt_secret = prev.system.jwt_secret.clone();
        }
        for (id, node) in &mut self.nodes {
            // By name, then (for a renamed node) by address.
            let prev_node = prev.nodes.get(id).or_else(|| {
                prev.nodes.values().find(|p| p.host.eq_ignore_ascii_case(&node.host) && p.port == node.port && p.client_type == node.client_type)
            });
            if let Some(prev_node) = prev_node {
                restore_opt(&mut node.password, &prev_node.password);
            }
        }
        for zone in &mut self.zones {
            if let Some(prev_zone) = prev.zones.iter().find(|z| z.id == zone.id) {
                restore_opt(&mut zone.webhook_secret, &prev_zone.webhook_secret);
            }
        }
        for app in ArrApp::ALL {
            let saved = prev.all_arr_nodes(app);
            let (primary, replicas) = self.arr_primary_nodes_mut(app);
            if let Some(node) = primary {
                Self::restore_arr_key(node, prev.arr_primary(app), &saved);
            }
            for (i, node) in replicas.iter_mut().enumerate() {
                Self::restore_arr_key(node, prev.arr_primary_replicas(app).get(i), &saved);
            }
            for zone in &mut self.zones {
                let prev_zone = prev.zones.iter().find(|z| z.id == zone.id);
                let (node, replicas) = zone.arr_nodes_mut(app);
                if let Some(node) = node {
                    Self::restore_arr_key(node, prev_zone.and_then(|z| z.arr(app)), &saved);
                }
                for (i, node) in replicas.iter_mut().enumerate() {
                    Self::restore_arr_key(node, prev_zone.and_then(|z| z.arr_replicas(app).get(i)), &saved);
                }
            }
        }
        restore_opt(&mut self.sonarr.webhook_secret, &prev.sonarr.webhook_secret);
        restore_opt(&mut self.radarr.webhook_secret, &prev.radarr.webhook_secret);
        restore_opt(&mut self.lidarr.webhook_secret, &prev.lidarr.webhook_secret);
        restore_str(&mut self.plex.token, &prev.plex.token);
        restore_opt(&mut self.plex.webhook_secret, &prev.plex.webhook_secret);
        for n in &mut self.plex.nodes {
            let pn = prev.plex.nodes.iter().find(|p| p.name == n.name).or_else(|| {
                prev.plex.nodes.iter().find(|p| same_base_url(&p.url, &n.url))
            });
            if let Some(pn) = pn {
                restore_opt(&mut n.token_override, &pn.token_override);
            }
        }
        restore_opt(&mut self.ombi.webhook_secret, &prev.ombi.webhook_secret);
        restore_opt(&mut self.bazarr.webhook_secret, &prev.bazarr.webhook_secret);
        restore_opt(&mut self.overseerr.webhook_secret, &prev.overseerr.webhook_secret);
        restore_opt(&mut self.jellyfin.webhook_secret, &prev.jellyfin.webhook_secret);
        restore_str(&mut self.trakt.client_secret, &prev.trakt.client_secret);
        restore_opt(&mut self.trakt.access_token, &prev.trakt.access_token);
        restore_opt(&mut self.trakt.refresh_token, &prev.trakt.refresh_token);
        restore_str(&mut self.influx.token, &prev.influx.token);
        if let (Some(c), Some(p)) = (&mut self.notifications.mattermost, &prev.notifications.mattermost) {
            restore_opt(&mut c.bot_token, &p.bot_token);
            restore_str(&mut c.webhook_url, &p.webhook_url);
        }
        if let (Some(c), Some(p)) = (&mut self.notifications.discord, &prev.notifications.discord) {
            restore_str(&mut c.webhook_url, &p.webhook_url);
        }
        if let (Some(c), Some(p)) = (&mut self.notifications.generic_webhook, &prev.notifications.generic_webhook) {
            restore_opt(&mut c.secret, &p.secret);
            restore_str(&mut c.url, &p.url);
        }
        for t in &mut self.notifications.targets {
            if let Some(pt) = prev.notifications.targets.iter().find(|p| p.id == t.id) {
                restore_notification_channel(&mut t.channel, &pt.channel);
            }
        }
        restore_str(&mut self.oidc.client_secret, &prev.oidc.client_secret);
        restore_str(&mut self.offsite_backup.passphrase, &prev.offsite_backup.passphrase);
        restore_str(&mut self.offsite_backup.auth_secret, &prev.offsite_backup.auth_secret);
        restore_str(&mut self.offsite_backup.destination, &prev.offsite_backup.destination);
        self.clear_leftover_masks();
    }

    /// Any mask still left (for example on an item renamed in the same save, with nothing
    /// saved to match it to) becomes empty, so the mask text is never stored as a real secret.
    fn clear_leftover_masks(&mut self) {
        fn walk(v: &mut serde_json::Value) -> bool {
            match v {
                serde_json::Value::String(s) if s == SECRET_MASK => {
                    s.clear();
                    true
                }
                serde_json::Value::Array(a) => a.iter_mut().fold(false, |acc, x| walk(x) | acc),
                serde_json::Value::Object(o) => o.values_mut().fold(false, |acc, x| walk(x) | acc),
                _ => false,
            }
        }
        let Ok(mut value) = serde_json::to_value(&*self) else { return };
        if walk(&mut value) {
            match serde_json::from_value::<AppConfig>(value) {
                Ok(cleaned) => *self = cleaned,
                Err(e) => tracing::warn!("Could not clear leftover secret masks: {e}"),
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HardlinkPairConfig {
    pub name: String,
    pub source_dir: String,
    pub dest_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HardlinkCheckerConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_hardlink_interval")]
    pub check_interval_secs: u64,
    #[serde(default = "default_hardlink_alert_mb")]
    pub alert_wasted_mb_threshold: u64,
    #[serde(default)]
    pub extra_pairs: Vec<HardlinkPairConfig>,
}

fn default_hardlink_interval() -> u64 { 3600 }
fn default_hardlink_alert_mb() -> u64 { 1024 }

impl Default for HardlinkCheckerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            check_interval_secs: default_hardlink_interval(),
            alert_wasted_mb_threshold: default_hardlink_alert_mb(),
            extra_pairs: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OidcConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_oidc_provider_name")]
    pub provider_name: String,
    #[serde(default)]
    pub issuer_url: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub redirect_url: String,
    #[serde(default = "default_oidc_scopes")]
    pub scopes: String,
    #[serde(default = "default_true")]
    pub auto_provision_users: bool,
    #[serde(default = "default_oidc_default_role")]
    pub default_role: String,
    #[serde(default)]
    pub admin_groups: Vec<String>,
    /// Allow an `http://` provider. Off by default: tokens would cross the network unencrypted.
    #[serde(default)]
    pub allow_http: bool,
    /// On first SSO sign-in, attach to an existing local account with the same username.
    /// Off by default, because anyone who can choose their username at the provider could then
    /// take over that account (skipping its password and 2FA).
    #[serde(default)]
    pub link_local_accounts: bool,
}

fn default_oidc_provider_name() -> String { "SSO".to_string() }
fn default_oidc_scopes() -> String { "openid profile email".to_string() }
fn default_oidc_default_role() -> String { "viewer".to_string() }

impl Default for OidcConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider_name: default_oidc_provider_name(),
            issuer_url: String::new(),
            client_id: String::new(),
            client_secret: String::new(),
            redirect_url: String::new(),
            scopes: default_oidc_scopes(),
            auto_provision_users: true,
            default_role: default_oidc_default_role(),
            admin_groups: Vec::new(),
            allow_http: false,
            link_local_accounts: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OffsiteBackupConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_backup_interval_hours")]
    pub interval_hours: u64,
    #[serde(default = "default_backup_retain_count")]
    pub retain_count: usize,
    /// `"local"`, `"webdav"`, or `"s3_http"` (presigned/HTTP PUT endpoint)
    #[serde(default = "default_backup_target_type")]
    pub target_type: String,
    /// Local directory path (for `"local"`) or base HTTP/WebDAV URL (for `"webdav"`/`"s3_http"`)
    #[serde(default)]
    pub destination: String,
    /// Passphrase used to encrypt backups with AES-256-GCM. Required when enabled.
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub auth_username: String,
    /// Basic password or Bearer token depending on target_type / auth_username presence
    #[serde(default)]
    pub auth_secret: String,
}

fn default_backup_interval_hours() -> u64 { 24 }
fn default_backup_retain_count() -> usize { 7 }
fn default_backup_target_type() -> String { "local".to_string() }

impl Default for OffsiteBackupConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_hours: default_backup_interval_hours(),
            retain_count: default_backup_retain_count(),
            target_type: default_backup_target_type(),
            destination: String::new(),
            passphrase: String::new(),
            auth_username: String::new(),
            auth_secret: String::new(),
        }
    }
}
