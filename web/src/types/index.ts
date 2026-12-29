// web/src/types/index.ts
declare const __APP_VERSION__: string | undefined;
export const APP_VERSION = typeof __APP_VERSION__ !== 'undefined' ? __APP_VERSION__ : '0.4.0';

export type TorrentStatus = 
  | 'stopped'
  | 'checkwait'
  | 'checking'
  | 'queued'
  | 'downloading'
  | 'queuedseed'
  | 'seeding'
  | 'idle'
  | 'error'
  | 'deleted'
  | 'unknown';

export interface TrackerStat {
  announce: string;
  host: string;
  seederCount: number;
  leecherCount: number;
  downloadCount: number;
  lastAnnounceSucceeded: boolean;
  last_announce_result: string;
  isBackup: boolean;
  lastAnnounceTime?: number | null;
  nextAnnounceTime?: number | null;
}

export interface TorrentFile {
  name: string;
  bytesCompleted: number;
  length: number;
}

export interface UnifiedTorrent {
  compound_id: string; // "node:id"
  node: string;
  id: number;
  name: string;
  hash_string: string;
  status: TorrentStatus;
  raw_status: number;
  rate_upload: number;
  rate_download: number;
  uploaded_ever: number;
  downloaded_ever: number;
  upload_ratio: number;
  total_size: number;
  size_when_done: number;
  left_until_done: number;
  percent_done: number;
  eta: number;
  error: number;
  error_string: string;
  peers_connected: number;
  peers_sending_to_us: number;
  peers_getting_from_us: number;
  added_date: number;
  done_date: number;
  download_dir: string;
  tracker_stats: TrackerStat[];
  files?: TorrentFile[];
  queue_position?: number;
  sequential_download?: boolean;
  arr_grab?: ArrGrabRecord;
  is_circuit_broken?: boolean;
  circuit_breaker_reason?: string;
  is_canary_probe?: boolean;
  category?: string;
  tags?: string[];
  seed_ratio_limit?: number;
  seed_time_limit_secs?: number;
  super_seeding?: boolean;
  first_last_piece_priority?: boolean;
}

export interface NodeStats {
  node: string;
  client_type?: 'transmission' | 'qbittorrent' | 'deluge' | 'synapse';
  connected: boolean;
  latency_ms: number;
  free_space_bytes: number;
  free_space_gb: number;
  total_torrents: number;
  active_torrents: number;
  paused_torrents: number;
  error_torrents: number;
  rate_upload: number;
  rate_download: number;
  ratio_0: number;
  ratio_lt1: number;
  ratio_gt1: number;
  ratio_gt2: number;
  alt_speed_enabled?: boolean;
  blocklist_size?: number;
  blocklist_enabled?: boolean;
}

export interface TorrentBandwidthContributor {
  id: string;
  name: string;
  node: string;
  downloadSpeed: number;
  uploadSpeed: number;
}

export interface PeerBandwidthContributor {
  address: string;
  clientName: string;
  flagStr?: string;
  downloadSpeed: number;
  uploadSpeed: number;
  progress?: number;
  isEncrypted?: boolean;
  countryCode?: string;
  asName?: string;
}

export interface BandwidthDataPoint {
  time: number;
  downloadSpeed: number;
  uploadSpeed: number;
  topTorrents?: TorrentBandwidthContributor[];
  topPeers?: PeerBandwidthContributor[];
}

export interface AggregateStats {
  total_nodes: number;
  connected_nodes: number;
  total_torrents: number;
  total_download_speed: number;
  total_upload_speed: number;
  total_size_bytes: number;
  nodes: NodeStats[];
  bandwidth_history?: BandwidthDataPoint[];
}

export interface NodeHealthStatus {
  name: string;
  connected: boolean;
  latency_ms: number;
  status: 'healthy' | 'unreachable' | 'degraded';
  last_error?: string | null;
  total_torrents: number;
  active_torrents: number;
  paused_torrents: number;
  error_torrents: number;
  free_space_gb: number;
}

export interface TrackerHealthStatus {
  host: string;
  status: 'healthy' | 'nominal' | 'warning' | 'critical' | 'circuit_broken';
  total_torrents: number;
  online_torrents?: number;
  error_torrents?: number;
  error_ratio?: number;
  health_tier?: 'healthy' | 'nominal' | 'warning' | 'critical' | 'circuit_broken';
  paused_torrents: number;
  active_probe_id?: string | null;
  active_probe_name?: string | null;
  last_announce_result: string;
  last_announce_succeeded: boolean;
  affected_nodes: string[];
  is_circuit_broken: boolean;
  /** 'active' = Conduit manages this tracker's breaker itself; 'passive' = a node's own
   * native breaker is authoritative and Conduit just mirrors its status. */
  breaker_mode: 'active' | 'passive';
  /** Raw 4-state breaker vocabulary ('healthy' | 'tripped' | 'half_open_canary' |
   * 'recovering'), present in both modes — distinct from `status`/`health_tier`, which
   * stay in the older 5-tier vocabulary for backward compatibility with existing UI. */
  cb_state?: string | null;
  /** 0-100, only set while `cb_state` is 'recovering'. */
  recovery_progress_pct?: number | null;
  consecutive_successes?: number | null;
}

export interface SystemHealthOverview {
  overall_status: 'healthy' | 'warning' | 'degraded';
  total_nodes: number;
  connected_nodes: number;
  total_torrents: number;
  total_trackers: number;
  circuit_broken_trackers: number;
  nodes: NodeHealthStatus[];
  trackers: TrackerHealthStatus[];
}

/** "Platform Health" — Conduit's own internal background engines/pollers/schedulers, distinct
 * from Arr-stack or fetcher-node health above. */
export interface EngineStatus {
  name: string;
  state: 'starting' | 'running' | 'degraded' | 'crashed';
  last_tick_at: string | null;
  last_error: string | null;
  tick_count: number;
  restart_count: number;
}

/** A phone or tablet signed in with the mobile app. */
export interface PairedDevice {
  id: string;
  user_id: string;
  username: string;
  name: string;
  platform: string | null;
  app_version: string | null;
  paired_at: string;
  last_used_at: string;
  last_ip: string | null;
  expires_at: string;
  current: boolean;
}

export interface UserRecord {
  id: string;
  username: string;
  is_admin: boolean;
  role?: 'admin' | 'operator' | 'requester' | 'viewer' | string;
  totp_enabled?: boolean;
  created_at: string;
}

export interface Setup2FaResponse {
  secret: string;
  otpauth_url: string;
}

export interface ApiTokenRecord {
  id: string;
  name: string;
  scopes: string[];
  created_at: string;
  expires_at?: string;
  last_used_at?: string;
}

export interface EventLogRecord {
  id: number;
  event_type: string;
  level: string;
  message: string;
  details_json?: string;
  created_at: string;
}

export interface ArrGrabRecord {
  id: string;
  scene_name: string;
  release_title: string;
  event_type: string;
  item_type: string;
  series_id?: number;
  movie_id?: number;
  artist_id?: number;
  album_id?: number;
  season_number?: number;
  episode_numbers?: string;
  episode_ids?: string;
  indexer?: string;
  download_client?: string;
  download_id?: string;
  status: string;
  re_searched: boolean;
  re_search_count: number;
  title?: string;
  year?: number;
  overview?: string;
  poster_url?: string;
  genres?: string;
  quality?: string;
  size_bytes?: number;
  imdb_id?: string;
  tmdb_id?: number;
  tvdb_id?: number;
  runtime_mins?: number;
  rating?: number;
  mattermost_post_id?: string;
  payload_json?: string;
  created_at: string;
  updated_at: string;
  /** Which ZoneConfig.id this grab was tagged with, if any. Absent for pre-0.8.0 grabs
   * and for grabs that arrived on an un-zoned webhook URL. */
  zone_id?: string;
}

/** One append-only timeline entry for a grab's full history (grabbed, imported, deleted,
 * re-searched, re-imported, etc.) — distinct from ArrGrabRecord, which only ever reflects
 * current state since multiple events for the same media item collapse onto one row there. */
export interface ArrGrabHistoryEntry {
  id: number;
  grab_id: string;
  event_type: string;
  status: string;
  release_title?: string;
  scene_name?: string;
  quality?: string;
  size_bytes?: number;
  indexer?: string;
  download_client?: string;
  download_id?: string;
  payload_json?: string;
  created_at: string;
}

export interface SonarrLiveStats {
  version?: string;
  series_count: number;
  monitored_series_count: number;
  episode_count: number;
  episode_file_count: number;
  missing_episodes_count: number;
  queue_count: number;
  size_on_disk_bytes: number;
  health_issues: string[];
  disk_free_bytes?: number;
  disk_total_bytes?: number;
}

export interface RadarrLiveStats {
  version?: string;
  movie_count: number;
  monitored_movie_count: number;
  movie_file_count: number;
  missing_movies_count: number;
  queue_count: number;
  size_on_disk_bytes: number;
  health_issues: string[];
  disk_free_bytes?: number;
  disk_total_bytes?: number;
}

export interface LidarrLiveStats {
  version?: string;
  artist_count: number;
  monitored_artist_count: number;
  album_count: number;
  track_file_count: number;
  missing_tracks_count: number;
  queue_count: number;
  size_on_disk_bytes: number;
  health_issues: string[];
  disk_free_bytes?: number;
  disk_total_bytes?: number;
}

export interface ArrStats {
  total_grabs: number;
  fetched_count: number;
  imported_count: number;
  replaced_count: number;
  sonarr_series_count: number;
  radarr_movie_count: number;
  lidarr_artist_count: number;
  sonarr_master_online: boolean;
  radarr_master_online: boolean;
  lidarr_master_online: boolean;
  sonarr_live?: SonarrLiveStats;
  radarr_live?: RadarrLiveStats;
  lidarr_live?: LidarrLiveStats;
}

export interface ArrTestConnectionResponse {
  success: boolean;
  message: string;
  app_version?: string;
  root_folders?: string[];
  quality_profiles?: string[];
}

export type FetcherNodeConfig = TransmissionNodeConfig;

export interface TransmissionNodeConfig {
  name: string;
  host: string;
  client_type?: 'transmission' | 'qbittorrent' | 'deluge' | 'synapse';
  port: number;
  rpc_path: string;
  username?: string;
  password?: string;
  use_ssl: boolean;
  /** Check the node's HTTPS certificate (default true). Off for self-signed certificates. */
  verify_tls?: boolean;
  enabled: boolean;
  fetcher_only: boolean;
  tv_pre?: string;
  movie_pre?: string;
  music_pre?: string;
  auto_purge_min_space_gb?: number;
  auto_purge_ratio?: number;
  auto_purge_age_days?: number;
  auto_purge_enabled: boolean;
  media_dir_overrides?: Record<string, string>;
}

export interface ArrNodeConfig {
  name: string;
  base_url: string;
  api_key: string;
  base_path?: string;
  version: number;
  /** Replicas only: link to an instance configured here, "global" or "zone:<id>". */
  instance?: string;
  /** Replicas only: quality profile name for copied items. */
  quality_profile?: string;
  /** Plex path mapping, like Sonarr/Radarr's "Map Paths From / To": the root folder as this
   * instance sees it, and as Plex sees it. Optional. */
  plex_map_from?: string;
  plex_map_to?: string;
}

/** An independent stack (e.g. "General Library" / "4K Library") grouping one Sonarr/Radarr/
 * Lidarr instance with a subset of Plex servers and Fetcher nodes. Distinct from a
 * Sonarr/Radarr/Lidarr "replica," which mirrors the same library rather than being independent. */
export interface ZoneConfig {
  id: string;
  name: string;
  sonarr?: ArrNodeConfig;
  radarr?: ArrNodeConfig;
  lidarr?: ArrNodeConfig;
  sonarr_replicas?: ArrNodeConfig[];
  radarr_replicas?: ArrNodeConfig[];
  lidarr_replicas?: ArrNodeConfig[];
  plex_node_names: string[];
  fetcher_node_names: string[];
  /** @deprecated legacy key name, kept only for reading configs not yet re-saved under `fetcher_node_names` */
  transmission_node_names?: string[];
  webhook_secret?: string;
}

export interface TorrentPeer {
  address: string;
  clientName: string;
  clientIsChoked: boolean;
  clientIsInterested: boolean;
  flagstr: string;
  isDownloadingFrom: boolean;
  isEncrypted: boolean;
  isIncoming: boolean;
  isUploadingTo: boolean;
  isUtp?: boolean;
  peerIsChoked: boolean;
  peerIsInterested: boolean;
  port: number;
  progress: number;
  rateToClient: number;
  rateToPeer: number;
  countryCode?: string;
  /** AS description (ISP/network operator), from iptoasn.com enrichment when enabled. */
  asName?: string;
}

export interface TorrentTimelineEvent {
  stage: 'added' | 'grabbed' | 'downloading' | 'downloaded' | 'staging' | 'seeding' | 'error' | 'healthy' | string;
  title: string;
  description: string;
  timestamp: number;
  formatted_time: string;
  status: 'success' | 'info' | 'warning' | 'error' | 'pending';
}

export interface DetailedTorrent extends UnifiedTorrent {
  comment: string;
  creator: string;
  date_created: number;
  piece_count: number;
  piece_size: number;
  is_private: boolean;
  magnet_link: string;
  corrupt_ever: number;
  seconds_downloading: number;
  seconds_seeding: number;
  activity_date: number;
  queue_position?: number;
  sequential_download?: boolean;
  pieces?: string | null;
  availability?: number[] | null;
  peers: TorrentPeer[];
  timeline: TorrentTimelineEvent[];
  arr_grab?: ArrGrabRecord;
}

export interface QueueMovePayload {
  direction: 'top' | 'up' | 'down' | 'bottom';
}

export interface BulkQueueMovePayload {
  compound_ids: string[];
  direction: 'top' | 'up' | 'down' | 'bottom';
}

export interface SequentialDownloadPayload {
  enabled: boolean;
}

export interface RenamePathPayload {
  path: string;
  new_name: string;
}

export interface BatchReplaceTrackersPayload {
  node?: string;
  compound_ids?: string[];
  old_url: string;
  new_url: string;
}

export interface MediaTypeDefinition {
  id: string;
  name: string;
  default_queue_dir: string;
  uhd_queue_dir?: string;
  description?: string;
}

export interface TrackerMappingRule {
  id: string;
  pattern: string;
  media_type: string;
  priority: number;
  comment?: string;
}

export interface QueueTargetConfig {
  directory: string;
  notify: boolean;
}

export interface QueueRoutingConfig {
  enabled: boolean;
  post_cmd: string;
  default_media_type: string;
  uhd_markers: string[];
  media_types?: MediaTypeDefinition[];
  tracker_mappings?: TrackerMappingRule[];
  queues: Record<string, QueueTargetConfig>;
  filename_rules: Record<string, string[]>;
  tracker_rules: Record<string, string[]>;
}

export interface ClassifyFileResponse {
  media_type: string;
  queue: string;
  target_dir: string;
  post_cmd: string;
  notify: boolean;
  match_source: string;
  decision_trace?: string[];
}

export interface RemoteSyncFolderMapping {
  id: string;
  name: string;
  watch_dir: string;
  post_dir: string;
  media_type: string;
  settle_time_secs: number;
  delete_source_after_move: boolean;
}

export interface AppConfig {
  system: {
    bind_addr: string;
    port: number;
    poll_interval_secs: number;
    jwt_secret: string;
    enable_registration: boolean;
    log_level: string;
    data_dir: string;
    ssl_enabled?: boolean;
    ssl_cert?: string;
    ssl_key?: string;
    dashboard_title?: string;
    request_portal_url?: string;
    request_portal_label?: string;
    media_portal_url?: string;
    media_portal_label?: string;
    /** Keep event logs, Plex watch history, Ombi requests and grab lineage history for this
     * many days; older rows are purged. Unset (the default) keeps everything forever. Never
     * applies to `arr_grabs` (the Ghost Archive) itself. */
    history_retention_days?: number;
  };
  nodes: Record<string, TransmissionNodeConfig>;
  sonarr: {
    enabled: boolean;
    sync_interval_mins: number;
    primary?: ArrNodeConfig;
    master?: ArrNodeConfig;
    replicas: ArrNodeConfig[];
    slaves?: ArrNodeConfig[];
    webhook_secret?: string;
  };
  radarr: {
    enabled: boolean;
    sync_interval_mins: number;
    primary?: ArrNodeConfig;
    master?: ArrNodeConfig;
    replicas: ArrNodeConfig[];
    slaves?: ArrNodeConfig[];
    webhook_secret?: string;
  };
  lidarr: {
    enabled: boolean;
    sync_interval_mins: number;
    primary?: ArrNodeConfig;
    master?: ArrNodeConfig;
    replicas: ArrNodeConfig[];
    slaves?: ArrNodeConfig[];
    webhook_secret?: string;
  };
  plex: {
    enabled: boolean;
    token: string;
    nodes: Array<{
      name: string;
      url: string;
      token_override?: string;
      /** Opts this server into the Trakt-backed multi-server watch-status sync. */
      sync_watch_status?: boolean;
      /** Plex's permanent machine identifier — auto-detected, never user-entered. */
      server_uuid?: string;
    }>;
    refresh_on_sync: boolean;
    digest_scrobbles?: boolean;
    client_identifier?: string;
    notify_on_import?: boolean;
    webhook_secret?: string | null;
  };
  ombi?: { enabled?: boolean; webhook_secret?: string | null };
  overseerr?: { webhook_secret?: string | null };
  jellyfin?: { webhook_secret?: string | null };
  bazarr?: { webhook_secret?: string | null };
  trakt: {
    enabled: boolean;
    client_id: string;
    client_secret: string;
    access_token?: string;
    refresh_token?: string;
    /** Unix seconds; set by Conduit when it refreshes the token. */
    token_expiry?: number;
    sync_interval_mins: number;
    /** Separate, off-by-default opt-in for Conduit writing a "watched" status back onto a live
     * Plex server (vs. just pushing local scrobbles to Trakt, which only needs a participating
     * node's own `sync_watch_status`). */
    sync_watched_back_to_plex?: boolean;
  };
  notifications: {
    /** Deprecated — superseded by `targets` below. The backend migrates these into an
     * equivalent target on first load; the Settings UI no longer reads or writes them. */
    mattermost?: MattermostChannelConfig;
    discord?: DiscordChannelConfig;
    generic_webhook?: GenericWebhookConfig;
    /** Independently configured notification destinations — the current model. Each target
     * picks its own channel, which event categories it receives, and an optional zone scope. */
    targets: NotificationTarget[];
  };
  space_manager: {
    enabled: boolean;
    check_interval_secs: number;
    global_min_space_gb: number;
    max_purges_per_cycle: number;
    min_seed_days: number;
    min_seed_ratio: number;
  };
  file_sync: {
    enabled: boolean;
    interval_secs: number;
    sync_cmd: string;
    mappings?: RemoteSyncFolderMapping[];
    tv_post?: string;
    movie_post?: string;
    music_post?: string;
    clean_queue_days?: number;
  };
  queue_routing: QueueRoutingConfig;
  rule_pipeline: {
    enabled: boolean;
    auto_delete_unregistered: boolean;
    unregistered_pattern: string;
    auto_trigger_media_replacer: boolean;
    auto_verify_corrupt?: boolean;
  };
  tracker_circuit_breaker?: TrackerCircuitBreakerConfig;
  grab_watch?: GrabWatchConfig;
  quality_watch?: QualityWatchConfig;
  weekly_summary?: WeeklySummaryConfig;
  data_check?: DataCheckConfig;
  blocklists?: BlocklistsConfig;
  zones?: ZoneConfig[];
  influx: InfluxConfig;
  ip_asn: IpAsnConfig;
  hardlink_checker?: HardlinkCheckerConfig;
  oidc?: OidcConfig;
  offsite_backup?: OffsiteBackupConfig;
}

export interface HardlinkPairConfig {
  name: string;
  source_dir: string;
  dest_dir: string;
}

export interface HardlinkCheckerConfig {
  enabled: boolean;
  check_interval_secs: number;
  alert_wasted_mb_threshold: number;
  extra_pairs: HardlinkPairConfig[];
}

export interface HardlinkIssue {
  pair_name: string;
  path: string;
  kind: string;
  size_bytes: number;
  detail: string;
}

export interface HardlinkPairStatus {
  name: string;
  source_dir: string;
  dest_dir: string;
  same_filesystem: boolean;
  total_dest_files: number;
  hardlinked_files: number;
  duplicate_copy_files: number;
  broken_symlinks: number;
  wasted_bytes: number;
}

export interface HardlinkHealthReport {
  scanned_at: string | null;
  total_pairs: number;
  total_dest_files: number;
  hardlinked_files: number;
  duplicate_copy_files: number;
  broken_symlinks: number;
  wasted_bytes: number;
  pairs: HardlinkPairStatus[];
  issues: HardlinkIssue[];
}

export interface OidcConfig {
  enabled: boolean;
  provider_name: string;
  issuer_url: string;
  client_id: string;
  client_secret: string;
  redirect_url: string;
  scopes: string;
  auto_provision_users: boolean;
  default_role: string;
  admin_groups: string[];
}

export interface OffsiteBackupConfig {
  enabled: boolean;
  interval_hours: number;
  retain_count: number;
  target_type: 'local' | 'webdav' | 's3_http' | string;
  destination: string;
  passphrase: string;
  auth_username: string;
  auth_secret: string;
}

export interface InfluxConfig {
  enabled: boolean;
  host: string;
  port: number;
  org: string;
  bucket: string;
  token: string;
  use_ssl: boolean;
}

/** Opt-in peer IP enrichment (country + AS description) via iptoasn.com. Off by default —
 * the parsed database is ~50-60MB resident in memory once loaded. */
export interface BlocklistsConfig {
  enabled: boolean;
  sources: { id: string; name: string; url: string; enabled: boolean }[];
  blocked: string;
  allowed: string;
  refresh_hours: number;
  conduit_url: string;
  skip_nodes: string[];
}

export interface BlocklistsStatus {
  busy: boolean;
  url: string | null;
  updated_at: string | null;
  ranges: number;
  v4_percent: number;
  sources: Record<string, {
    fetched_at: string | null;
    entries: number;
    hosts: number;
    hosts_without_address: number;
    hosts_skipped: number;
    unreadable: number;
    error: string | null;
  }>;
  nodes: Record<string, { applied_at: string | null; rules: number; error: string | null; unsupported: boolean }>;
}

export interface BlocklistSearch {
  addresses: { address: string; blocked: boolean }[];
  matches: { source: string; range: string; name: string }[];
  total: number;
}

export interface IpAsnConfig {
  enabled: boolean;
}

/** The fixed set of event categories a NotificationTarget may subscribe to. An empty
 * `categories` array on a target means "every category". */
export const NOTIFICATION_CATEGORIES = ['grab', 'download', 'replacement', 'health', 'error', 'autopurge', 'sync', 'scrobble', 'summary'] as const;
export type NotificationCategory = typeof NOTIFICATION_CATEGORIES[number];

export interface MattermostChannelConfig {
  enabled: boolean;
  webhook_url: string;
  bot_name: string;
  channel?: string;
  icon_url?: string;
  server_url?: string;
  bot_token?: string;
  channel_id?: string;
  use_living_cards: boolean;
  use_threading: boolean;
}

export interface DiscordChannelConfig {
  enabled: boolean;
  webhook_url: string;
  username: string;
  avatar_url?: string;
}

export interface PushoverConfig {
  user_key: string;
  api_token: string;
  device?: string;
  priority?: number;
  sound?: string;
}

export interface GenericWebhookConfig {
  enabled: boolean;
  url: string;
  secret?: string;
  /** `summary` (default) sends `{event, title, message, timestamp}`. `full` additionally
   * includes whatever richer field/overview detail the dispatching event has on hand, for an
   * external system that wants to ingest Conduit's event stream rather than a text blurb. */
  payload_mode: 'summary' | 'full';
}

/** Internally tagged on `type` — the tag sits alongside the channel's own fields in the same
 * JSON object (matches the Rust `#[serde(tag = "type")]` enum), not nested under a sub-key. */
export type NotificationChannel =
  | ({ type: 'mattermost' } & MattermostChannelConfig)
  | ({ type: 'discord' } & DiscordChannelConfig)
  | ({ type: 'pushover' } & PushoverConfig)
  | ({ type: 'webhook' } & GenericWebhookConfig);

/** One notification destination: a channel, which event categories it receives (empty = every
 * category), and an optional zone scope (absent = global, fires for every event regardless of
 * zone). */
export interface NotificationTarget {
  id: string;
  name: string;
  enabled: boolean;
  channel: NotificationChannel;
  categories: string[];
  zone_id?: string;
}

export interface TrackerCircuitBreakerConfig {
  enabled: boolean;
  canary_probe_enabled: boolean;
  auto_resume_on_recovery: boolean;
  failure_ratio_threshold: number;
  min_failures: number;
  error_patterns: string[];
  check_interval_secs: number;
  max_tripped_secs: number;
  /** Initial cooldown (seconds) after tripping before the canary's recovery is checked,
   * doubling on relapse (capped at max_tripped_secs). Active mode only. */
  initial_backoff_secs: number;
  /** How long (seconds), after a successful canary recovery, to stagger resumption of
   * paused torrents before fully clearing the breaker. Active mode only. */
  recovery_ramp_secs: number;
  /** Consecutive successful canary checks required during the ramp window before full
   * graduation to healthy. Active mode only. */
  recovery_success_threshold: number;
}

export interface PlexScrobbleRecord {
  id: string;
  event: string;
  user_name: string;
  media_type: string;
  title: string;
  series_title?: string;
  season_number?: number;
  episode_number?: number;
  year?: number;
  imdb_id?: string;
  tmdb_id?: number;
  tvdb_id?: number;
  rating_key?: string;
  duration_ms?: number;
  view_offset_ms?: number;
  trakt_synced: boolean;
  raw_json: string;
  created_at: string;
}

export interface OmbiRequestRecord {
  id: string;
  event_type: string;
  requested_by: string;
  media_type: string;
  title: string;
  year?: number;
  overview?: string;
  poster_url?: string;
  imdb_id?: string;
  tmdb_id?: number;
  tvdb_id?: number;
  status: string;
  raw_json: string;
  created_at: string;
  updated_at: string;
}


// --- Universal Search ---

/** A Sonarr/Radarr catalog lookup match — the same call their own "Add Series"/"Add Movie"
 * search box makes, so `in_library` and `library_id` come straight from that instance. */
export interface ArrLookupResult {
  source: 'sonarr' | 'radarr';
  node_name: string;
  in_library: boolean;
  library_id?: number;
  title: string;
  year?: number;
  overview?: string;
  poster_url?: string;
  tvdb_id?: number;
  tmdb_id?: number;
  imdb_id?: string;
  status?: string;
  /** Sonarr only. */
  network?: string;
  /** Deep link into that Sonarr/Radarr's own web UI — the library item's page when
   * `in_library`, otherwise its "add new" search prefilled with this title. */
  open_url: string;
}

export interface UniversalSearchHistory {
  grabs: ArrGrabRecord[];
  scrobbles: PlexScrobbleRecord[];
  ombi_requests: OmbiRequestRecord[];
}

export interface UniversalSearchResponse {
  query: string;
  torrents: UnifiedTorrent[];
  history: UniversalSearchHistory;
  sonarr: ArrLookupResult[];
  radarr: ArrLookupResult[];
  /** Non-fatal per-source failures (e.g. a Sonarr instance timed out). */
  warnings: string[];
}

// --- Stats Page ---

export interface NodeBreakdown {
  node: string;
  client_type: 'transmission' | 'qbittorrent' | 'deluge' | 'synapse';
  connected: boolean;
  torrents: number;
  size_bytes: number;
  rate_download: number;
  rate_upload: number;
}

export interface TrackerBreakdown {
  host: string;
  torrents: number;
  seeders: number;
  leechers: number;
}

export interface MediaTypeBreakdown {
  media_type: 'tv' | 'movie' | 'music' | 'unknown';
  torrents: number;
  size_bytes: number;
}

export interface PeerClientBreakdown {
  client_name: string;
  peer_count: number;
  torrents_seen_on: number;
}

export interface StatsSnapshot {
  time: number;
  total_torrents: number;
  total_size_bytes: number;
  total_seeders: number;
  total_leechers: number;
  total_download_speed: number;
  total_upload_speed: number;
  by_node: NodeBreakdown[];
  by_tracker: TrackerBreakdown[];
  by_media_type: MediaTypeBreakdown[];
}

export interface PeerClientSnapshot {
  time: number;
  by_client: PeerClientBreakdown[];
}

export type TopTorrentsPeriod = 'day' | 'week' | 'month' | 'all';
export type TopTorrentsSort = 'uploaded' | 'downloaded' | 'ratio';

export interface TopTorrentEntry {
  hash_string: string;
  node: string;
  name: string;
  total_size: number;
  uploaded_bytes: number;
  downloaded_bytes: number;
  all_time_uploaded: number;
  all_time_downloaded: number;
  upload_ratio: number;
  added_date: number;
  last_seen_ms: number;
  active: boolean;
  compound_id?: string | null;
  rate_upload: number;
  rate_download: number;
  media_type: 'tv' | 'movie' | 'music' | 'unknown';
}

/** Something behind the bell: a problem that needs someone, or something that happened. */
export interface Notice {
  id: number;
  key: string;
  kind: string;
  status: 'open' | 'resolved' | 'dismissed' | 'info';
  title: string;
  message: string;
  target: string | null;
  app: string | null;
  zone_id: string | null;
  opened_at: string;
  closed_at: string | null;
  read: boolean;
  /** Open ones only. */
  instance?: string | null;
  link?: string | null;
  /** Only refused because the library has a better copy. */
  can_replace?: boolean;
}

/** What replacing the library's copy would do. */
export interface ReplacePreview {
  instance: string;
  title: string;
  files: Array<{
    old_name: string | null;
    old_quality: string | null;
    old_size: number | null;
    new_name: string;
    new_quality: string | null;
    new_size: number | null;
    reason: string;
  }>;
  recycle_bin: boolean;
  may_upgrade_again: boolean;
}

export interface NoticeList {
  open: Notice[];
  history: Notice[];
  unread: number;
}

export interface LibraryItem {
  id: number;
  title: string;
  year: number | null;
}

/** A title an Arr app could add. */
export interface CatalogItem {
  /** TMDB id for a movie, TVDB id for a show. */
  catalog_id: number;
  title: string;
  year: number | null;
  overview: string | null;
  poster_url: string | null;
}

export interface Catalog {
  items: CatalogItem[];
  profiles: Array<{ id: number; name: string }>;
  root_folders: string[];
  default_profile: number | null;
  default_root: string | null;
}

/** A Radarr or Sonarr a title could be added to. */
export interface AddTarget {
  zone_id: string | null;
  instance: string;
  in_library: boolean;
  problem: string | null;
  profiles: Array<{ id: number; name: string }>;
  root_folders: string[];
  default_profile: number | null;
  default_root: string | null;
}

export interface WatchFolder {
  path: string;
  zone: string | null;
  app: string | null;
}

/** How long each step of a grab may take before the bell says it stopped there. */
export interface GrabWatchConfig {
  enabled: boolean;
  start_mins: number;
  stalled_hours: number;
  gone_mins: number;
  replace_hours: number;
  had_mins: number;
  copy_mins: number;
  import_hours: number;
  plex_hours: number;
}

export interface QualityWatchConfig {
  enabled: boolean;
  uhd_in_regular: boolean;
  odd_profile: boolean;
  /** Times bigger than usual; 0 is off. */
  size_factor: number;
}

/** When finished torrents on qBittorrent and Deluge are verified. */
export interface DataCheckConfig {
  enabled: boolean;
  /** The same hour twice means all day. */
  from_hour: number;
  to_hour: number;
  max_gb_per_day: number;
  every_days: number;
}

export interface WeeklySummaryConfig {
  enabled: boolean;
  /** 0 is Monday. */
  weekday: number;
  hour: number;
}

export interface WeeklySummary {
  from: string;
  to: string;
  added: { instance: string; what: string; count: number; titles: string[]; failed: number; no_answer: boolean }[];
  replaced: number;
  problems: number;
  still_open: number;
  indexers: { name: string; grabbed: number; failed: number }[];
  downloaded_bytes: number;
  uploaded_bytes: number;
  downloaded_before: number;
  uploaded_before: number;
  disks: { node: string; free_bytes: number; used_more_bytes: number | null; full_in_days: number | null }[];
}

export interface TitleStep {
  step: 'grabbed' | 'fetcher' | 'downloaded' | 'queued' | 'imported' | 'plex';
  done: boolean;
  at: string | null;
}

export interface TitleDownload {
  download_id: string | null;
  release: string;
  what: string;
  quality: string | null;
  size_bytes: number | null;
  indexer: string | null;
  active: boolean;
  replaced_at: string | null;
  steps: TitleStep[];
  torrent: { compound_id: string; node: string; percent_done: number } | null;
}

export interface TitleEpisode {
  season: number;
  episode: number;
  title: string;
  air_date: string | null;
  aired: boolean;
  monitored: boolean;
  has_file: boolean;
  in_plex: boolean;
}

export interface TitleCopy {
  app: string;
  zone_id: string | null;
  instance: string;
  answered: boolean;
  in_library: boolean;
  has_file: boolean;
  monitored: boolean;
  quality: string | null;
  quality_profile: string | null;
  size_bytes: number;
  open_url: string | null;
  plex: 'yes' | 'no' | 'partly' | 'unknown' | 'none';
  episodes: TitleEpisode[];
  downloads: TitleDownload[];
  older_downloads: number;
}

export interface TitlePage {
  kind: 'movie' | 'series';
  title: string;
  year: number | null;
  overview: string | null;
  poster_url: string | null;
  tmdb_id: number | null;
  tvdb_id: number | null;
  requests: { by: string; status: string; at: string }[];
  copies: TitleCopy[];
}

export interface IntakeConfig {
  watch_enabled: boolean;
  root: string;
  folders: WatchFolder[];
  adopt: boolean;
  adopt_since: number;
}
