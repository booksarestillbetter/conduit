// web/src/services/api.ts
import { AddTarget, Catalog, IntakeConfig, WeeklySummary, TitlePage, LibraryItem, NoticeList, ReplacePreview,
  AggregateStats,
  AppConfig,
  ApiTokenRecord,
  ArrGrabRecord,
  ArrStats,
  ArrTestConnectionResponse,
  DetailedTorrent,
  EventLogRecord,
  UnifiedTorrent,
  UniversalSearchResponse,
  UserRecord,
  PairedDevice,
  BlocklistsStatus,
  BlocklistSearch,
} from '../types';

const API_BASE = '';

// The session lives in an HttpOnly cookie the server sets at sign-in, so page scripts never
// hold the token. Only a "signed in" marker is kept, to tell an expired session from a failed
// sign-in. (Older versions kept the token itself in localStorage; it is removed on load.)
const SIGNED_IN_KEY = 'conduit_signed_in';
localStorage.removeItem('conduit_jwt');

function markSignedIn(on: boolean) {
  // Someone signed in or out: settings cached for the previous user don't apply.
  if (on !== (localStorage.getItem(SIGNED_IN_KEY) === '1')) invalidateUiConfig();
  if (on) localStorage.setItem(SIGNED_IN_KEY, '1');
  else localStorage.removeItem(SIGNED_IN_KEY);
}

function getAuthHeaders(): HeadersInit {
  return { 'Content-Type': 'application/json' };
}

/**
 * Central fetch wrapper. Every request in this module goes through here so a 401 is handled
 * once, consistently, instead of each of ~50 call sites silently leaving the UI in a stuck
 * state when a session expires. Only fires the session-expired flow when we actually had a
 * token to begin with — an anonymous 401 (e.g. a failed login attempt) is a normal, expected
 * response the caller already handles, not an expired session.
 */
async function apiFetch(input: string, init?: RequestInit): Promise<Response> {
  const hadToken = localStorage.getItem(SIGNED_IN_KEY) === '1';
  const res = await fetch(input, { credentials: 'same-origin', ...init });
  if (res.status === 401 && hadToken) {
    markSignedIn(false);
    window.dispatchEvent(new CustomEvent('conduit:session-expired'));
  }
  return res;
}

export async function fetchSetupStatus(): Promise<{ setup_needed: boolean }> {
  const res = await apiFetch(`${API_BASE}/api/auth/setup-status`);
  if (!res.ok) throw new Error('Failed to fetch setup status');
  return res.json();
}

export async function completeSetup(data: any): Promise<{ token: string; user: UserRecord }> {
  const res = await apiFetch(`${API_BASE}/api/auth/setup`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || 'Setup failed');
  }
  const result = await res.json();
  markSignedIn(true);
  return result;
}

export async function login(
  username: string,
  password: string,
  totp_code?: string
): Promise<{ token?: string; user?: UserRecord; requires_2fa?: boolean; message?: string }> {
  const res = await apiFetch(`${API_BASE}/api/auth/login`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ username, password, totp_code: totp_code || undefined }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || 'Login failed');
  }
  const result = await res.json();
  if (result.token) {
    markSignedIn(true);
  }
  return result;
}

export async function logout(): Promise<void> {
  await apiFetch(`${API_BASE}/api/auth/logout`, { method: 'POST', headers: getAuthHeaders() }).catch(() => {});
  markSignedIn(false);
}

export async function fetchMe(): Promise<UserRecord> {
  const res = await apiFetch(`${API_BASE}/api/auth/me`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Not authenticated');
  markSignedIn(true);
  return res.json();
}

/** One-time, 30s-lived ticket for the /api/ws upgrade — see apiFetch's docs for why. */
export async function fetchWsTicket(): Promise<string> {
  const res = await apiFetch(`${API_BASE}/api/auth/ws-ticket`, { method: 'POST', headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to obtain WebSocket ticket');
  const data = await res.json();
  return data.ticket;
}

export async function updateProfile(username: string): Promise<{ success: boolean; message: string }> {
  const res = await apiFetch(`${API_BASE}/api/auth/profile`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ username }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || 'Failed to update profile');
  }
  return res.json();
}

export async function changePassword(
  current_password: string,
  new_password: string
): Promise<{ success: boolean; message: string }> {
  const res = await apiFetch(`${API_BASE}/api/auth/change-password`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ current_password, new_password }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || 'Failed to change password');
  }
  return res.json();
}

export async function setup2Fa(): Promise<{ secret: string; otpauth_url: string }> {
  const res = await apiFetch(`${API_BASE}/api/auth/2fa/setup`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || 'Failed to initialize 2FA setup');
  }
  return res.json();
}

export async function verify2Fa(code: string): Promise<{ success: boolean; message: string }> {
  const res = await apiFetch(`${API_BASE}/api/auth/2fa/verify`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ code }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || 'Invalid 2FA verification code');
  }
  return res.json();
}

export async function disable2Fa(password: string): Promise<{ success: boolean; message: string }> {
  const res = await apiFetch(`${API_BASE}/api/auth/2fa/disable`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ password }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || 'Failed to disable 2FA');
  }
  return res.json();
}

export async function fetchTorrents(node?: string, search?: string, status?: string): Promise<UnifiedTorrent[]> {
  const params = new URLSearchParams();
  if (node && node !== 'all') params.append('node', node);
  if (search) params.append('search', search);
  if (status && status !== 'all') params.append('status', status);

  const res = await apiFetch(`${API_BASE}/api/torrents?${params.toString()}`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch torrents');
  return res.json();
}

export async function fetchStats(): Promise<AggregateStats> {
  const res = await apiFetch(`${API_BASE}/api/torrents/stats`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch statistics');
  return res.json();
}

/** Long-range (up to 72h) one-minute-averaged bandwidth history, distinct from the live 5-minute
 * 1s-resolution `AggregateStats.bandwidth_history`. See `Database::insert_bandwidth_point`. */
export async function fetchBandwidthHistory(hours: number): Promise<import('../types').BandwidthDataPoint[]> {
  const res = await apiFetch(`${API_BASE}/api/torrents/bandwidth-history?hours=${hours}`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch bandwidth history');
  return res.json();
}

/** Live cluster stats totals + breakdowns (fetcher node, tracker, media type) — computed
 * fresh from whatever the poller already has cached, no extra network cost. */
export async function fetchCurrentStats(): Promise<import('../types').StatsSnapshot> {
  const res = await apiFetch(`${API_BASE}/api/stats/current`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch current stats');
  return res.json();
}

/** Historical stats snapshots (one every ~5 minutes) for up to the last 30 days. */
export async function fetchStatsHistory(hours: number): Promise<import('../types').StatsSnapshot[]> {
  const res = await apiFetch(`${API_BASE}/api/stats/history?hours=${hours}`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch stats history');
  return res.json();
}

/** Historical remote peer-client breakdown samples (one every ~15 minutes) — there's no live
 * variant; treat the last element as "current" (see `stats::sample_peer_clients`). */
export async function fetchPeerClientHistory(hours: number): Promise<import('../types').PeerClientSnapshot[]> {
  const res = await apiFetch(`${API_BASE}/api/stats/peer-clients/history?hours=${hours}`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch peer client history');
  return res.json();
}

/** Top torrents over a timeframe (`day`, `week`, `month`, `all`) sorted by uploaded, downloaded, or ratio. */
export async function fetchTopTorrents(
  period: import('../types').TopTorrentsPeriod,
  sort: import('../types').TopTorrentsSort = 'uploaded',
  limit = 15,
): Promise<import('../types').TopTorrentEntry[]> {
  const params = new URLSearchParams({ period, sort, limit: String(limit) });
  const res = await apiFetch(`${API_BASE}/api/stats/top-torrents?${params.toString()}`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch top torrents');
  return res.json();
}

export async function addTorrent(payload: {
  node: string;
  magnet_or_url?: string;
  metainfo_base64?: string;
  download_dir?: string;
  paused: boolean;
}): Promise<any> {
  const res = await apiFetch(`${API_BASE}/api/torrents`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify(payload),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || 'Failed to add torrent');
  }
  return res.json();
}

export async function migrateTorrent(payload: {
  source_node: string;
  target_node: string;
  hash: string;
  target_download_dir?: string;
  delete_source_torrent?: boolean;
  delete_source_data?: boolean;
}): Promise<any> {
  const res = await apiFetch(`${API_BASE}/api/torrents/migrate`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify(payload),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || 'Failed to migrate torrent');
  }
  return res.json();
}

export interface BulkItemResult {
  status: 'success' | 'error' | string;
  message: string;
}

export async function executeBulkAction(payload: {
  compound_ids: string[];
  action: string;
  delete_local_data?: boolean;
  target_directory?: string;
}): Promise<Record<string, BulkItemResult>> {
  const res = await apiFetch(`${API_BASE}/api/torrents/bulk`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify(payload),
  });
  if (!res.ok) throw new Error('Bulk action failed');
  return res.json();
}

export async function startTorrent(compoundId: string): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/torrents/${encodeURIComponent(compoundId)}/start`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to start torrent');
}

export async function stopTorrent(compoundId: string): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/torrents/${encodeURIComponent(compoundId)}/stop`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to pause torrent');
}

export async function deleteTorrent(compoundId: string, deleteData: boolean = false): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/torrents/${encodeURIComponent(compoundId)}?delete_data=${deleteData}`, {
    method: 'DELETE',
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to delete torrent');
}

export async function enrichTorrent(compoundId: string): Promise<DetailedTorrent> {
  const res = await apiFetch(`${API_BASE}/api/torrents/${encodeURIComponent(compoundId)}/enrich`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || err.message || `Failed to enrich torrent (HTTP ${res.status})`);
  }
  return res.json();
}

export async function enrichAllTorrents(): Promise<{ status: string; total_scanned: number; processed_this_call: number; enriched_count: number; remaining_unenriched: number }> {
  const res = await apiFetch(`${API_BASE}/api/torrents/enrich-all`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || err.message || `Failed to batch enrich torrents (HTTP ${res.status})`);
  }
  return res.json();
}

export interface HealthStatus {
  status: string;
  service: string;
  dashboard_title?: string;
  version: string;
  greeting: string;
}

export async function fetchHealth(): Promise<HealthStatus> {
  const res = await apiFetch(`${API_BASE}/api/health`);
  if (!res.ok) throw new Error('Failed to fetch health status');
  return res.json();
}

export async function fetchSettings(): Promise<AppConfig> {
  const res = await apiFetch(`${API_BASE}/api/settings`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch settings');
  return res.json();
}

/**
 * The settings the dashboard, sidebar and zone switcher show (names, links, zones), for any
 * signed-in user. Same shape as AppConfig but partial, with no keys; /api/settings is admin-only.
 */
export async function fetchUiConfig(): Promise<AppConfig> {
  // The app shell, sidebar and dashboard all want this on first load: share one request, and
  // reuse the answer for a short while. Saving settings or signing in/out clears it.
  const now = Date.now();
  if (uiConfigCache && now - uiConfigCache.at < UI_CONFIG_TTL_MS) return uiConfigCache.value;
  const value = (async () => {
    const res = await apiFetch(`${API_BASE}/api/ui/bootstrap`, { headers: getAuthHeaders() });
    if (!res.ok) throw new Error('Failed to load settings');
    return (await res.json()) as AppConfig;
  })();
  uiConfigCache = { at: now, value };
  // A failure isn't kept: the next caller asks again.
  value.catch(() => {
    if (uiConfigCache?.value === value) uiConfigCache = null;
  });
  return value;
}

const UI_CONFIG_TTL_MS = 30_000;
let uiConfigCache: { at: number; value: Promise<AppConfig> } | null = null;

/** Forget the cached UI settings (after a save, or when the signed-in user changes). */
export function invalidateUiConfig(): void {
  uiConfigCache = null;
}

export async function saveSettings(config: AppConfig): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/settings`, {
    method: 'PUT',
    headers: getAuthHeaders(),
    body: JSON.stringify(config),
  });
  invalidateUiConfig();
  if (!res.ok) throw new Error('Failed to save settings');
}

export async function exportBackup(passphrase?: string): Promise<any> {
  const res = await apiFetch(`${API_BASE}/api/settings/backup`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ passphrase }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || 'Failed to export backup');
  }
  return res.json();
}

export async function restoreBackup(bundle: any, passphrase?: string): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/settings/restore`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ bundle, passphrase }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.error || 'Failed to restore backup');
  }
}

export async function fetchNodes(): Promise<any[]> {
  const res = await apiFetch(`${API_BASE}/api/nodes`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch nodes');
  return res.json();
}

export async function fetchNodeSession(nodeName: string): Promise<any> {
  const res = await apiFetch(`${API_BASE}/api/nodes/${encodeURIComponent(nodeName)}/session`, {
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to fetch node daemon session');
  return res.json();
}

export async function updateNodeSession(nodeName: string, settings: any): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/nodes/${encodeURIComponent(nodeName)}/session`, {
    method: 'PUT',
    headers: getAuthHeaders(),
    body: JSON.stringify(settings),
  });
  if (!res.ok) throw new Error('Failed to update node daemon session');
}

/** What a node's daemon can do; mirrors `NodeCapabilities` in fetcher-core. */
export interface NodeCapabilities {
  native_tracker_circuit_breaker: boolean;
  queue_move: boolean;
  sequential_download: boolean;
  reannounce: boolean;
  replace_trackers: boolean;
  blocklist_update: boolean;
  rename_path: boolean;
  test_port: boolean;
  turtle_mode: boolean;
}

export async function fetchNodeCapabilities(): Promise<Record<string, NodeCapabilities>> {
  const res = await apiFetch(`${API_BASE}/api/nodes/capabilities`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch node capabilities');
  return res.json();
}

/** The daemon behind a node cannot do what was asked (HTTP 501); the message says why. */
export class UnsupportedError extends Error {}

/** Throws for a failed response: an `UnsupportedError` for 501, otherwise an `Error` carrying
 *  the server's own message when it sent one, else `fallback`. */
async function failWith(res: Response, fallback: string): Promise<never> {
  let message = fallback;
  try {
    const body = await res.clone().json();
    if (body && typeof body.error === 'string' && body.error) message = body.error;
  } catch {
    // Not JSON: keep the fallback.
  }
  throw res.status === 501 ? new UnsupportedError(message) : new Error(message);
}

export async function testNodePort(nodeName: string): Promise<boolean> {
  const res = await apiFetch(`${API_BASE}/api/nodes/${encodeURIComponent(nodeName)}/test-port`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) return failWith(res, 'Port test failed');
  const data = await res.json();
  return data.port_is_open;
}

export async function fetchTokens(): Promise<ApiTokenRecord[]> {
  const res = await apiFetch(`${API_BASE}/api/auth/tokens`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch API tokens');
  return res.json();
}

export async function createToken(name: string, scopes: string[], expiresDays?: number): Promise<{ token_record: ApiTokenRecord; raw_token: string }> {
  const res = await apiFetch(`${API_BASE}/api/auth/tokens`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ name, scopes, expires_days: expiresDays }),
  });
  if (!res.ok) throw new Error('Failed to generate token');
  return res.json();
}

export async function deleteToken(id: string): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/auth/tokens/${id}`, {
    method: 'DELETE',
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to revoke token');
}

export async function fetchEvents(params?: {
  limit?: number;
  level?: string;
  event_type?: string;
  q?: string;
}, signal?: AbortSignal): Promise<EventLogRecord[]> {
  const query = new URLSearchParams();
  if (params?.limit) query.set('limit', params.limit.toString());
  if (params?.level) query.set('level', params.level);
  if (params?.event_type) query.set('event_type', params.event_type);
  if (params?.q) query.set('q', params.q);

  const res = await apiFetch(`${API_BASE}/api/events?${query.toString()}`, { headers: getAuthHeaders(), signal });
  if (!res.ok) throw new Error('Failed to fetch event logs');
  return res.json();
}

export async function fetchArrGrabs(params?: {
  q?: string;
  status?: string;
  limit?: number;
  zone?: string;
}): Promise<import('../types').ArrGrabRecord[]> {
  const query = new URLSearchParams();
  if (params?.q) query.set('q', params.q);
  if (params?.status) query.set('status', params.status);
  if (params?.limit) query.set('limit', params.limit.toString());
  if (params?.zone) query.set('zone', params.zone);

  const res = await apiFetch(`${API_BASE}/api/arr/grabs?${query.toString()}`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch arr grabs');
  return res.json();
}

export async function fetchPipelineItems(params?: {
  app?: string;
  status?: string;
  q?: string;
  limit?: number;
  zone?: string;
}, signal?: AbortSignal): Promise<import('../types').ArrGrabRecord[]> {
  const query = new URLSearchParams();
  if (params?.app) query.set('app', params.app);
  if (params?.status) query.set('status', params.status);
  if (params?.q) query.set('q', params.q);
  if (params?.limit) query.set('limit', params.limit.toString());
  if (params?.zone) query.set('zone', params.zone);

  const res = await apiFetch(`${API_BASE}/api/arr/pipeline?${query.toString()}`, { headers: getAuthHeaders(), signal });
  if (!res.ok) throw new Error('Failed to fetch pipeline items');
  return res.json();
}

export async function deletePipelineItem(id: string): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/arr/pipeline/${encodeURIComponent(id)}`, {
    method: 'DELETE',
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to delete pipeline item');
}

export async function purgePipelineArchive(filters: {
  app?: string;
  status?: string;
  q?: string;
  zone?: string;
} = {}): Promise<{ status: string; purged: number }> {
  const query = new URLSearchParams();
  if (filters.app && filters.app !== 'all') query.set('app', filters.app);
  if (filters.status && filters.status !== 'all') query.set('status', filters.status);
  if (filters.q && filters.q.trim()) query.set('q', filters.q.trim());
  if (filters.zone && filters.zone !== 'all') query.set('zone', filters.zone);

  const res = await apiFetch(`${API_BASE}/api/arr/pipeline?${query.toString()}`, {
    method: 'DELETE',
    headers: getAuthHeaders(),
  });
  if (res.status === 403) throw new Error('Only admins can purge the pipeline archive');
  if (!res.ok) throw new Error('Failed to purge pipeline archive');
  return res.json();
}

export async function reSearchPipelineItem(id: string): Promise<{ status: string; executed: boolean; details: string }> {
  const res = await apiFetch(`${API_BASE}/api/arr/pipeline/${encodeURIComponent(id)}/re-search`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to trigger re-search');
  return res.json();
}

export async function fetchGrabHistory(id: string): Promise<import('../types').ArrGrabHistoryEntry[]> {
  const res = await apiFetch(`${API_BASE}/api/arr/pipeline/${encodeURIComponent(id)}/history`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch grab history');
  return res.json();
}

export async function fetchHookScript(format = 'sh', url?: string, apiKey?: string, node?: string, insecure?: boolean): Promise<string> {
  // POST so an embedded key never appears in a URL (proxy logs, history).
  const body: Record<string, unknown> = { format };
  if (url) body.url = url;
  if (apiKey) body.api_key = apiKey;
  if (node) body.node = node;
  if (insecure) body.insecure = true;

  const res = await apiFetch(`${API_BASE}/api/sync/hook-script`, {
    method: 'POST',
    headers: { ...getAuthHeaders(), 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => null);
    throw new Error(err?.error || 'Failed to fetch hook script');
  }
  return res.text();
}

export async function testArrConnection(appType: string, baseUrl: string, apiKey: string): Promise<ArrTestConnectionResponse> {
  const res = await apiFetch(`${API_BASE}/api/arr/test-connection`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ app_type: appType, base_url: baseUrl, api_key: apiKey }),
  });
  if (!res.ok) throw new Error('Failed to perform connection test');
  return res.json();
}

export interface ArrCallbackStatus {
  app: 'sonarr' | 'radarr' | 'lidarr';
  zone_id?: string | null;
  zone_name?: string | null;
  instance_name: string;
  /** connected | needs_fix | missing | unreachable */
  state: 'connected' | 'needs_fix' | 'missing' | 'unreachable';
  problems: string[];
  webhook_name?: string | null;
  webhook_url?: string | null;
  last_received_at?: string | null;
}

export interface ArrCallbackActionResult {
  success: boolean;
  message: string;
  status?: ArrCallbackStatus | null;
}

/** Whether each Sonarr/Radarr/Lidarr sends its webhooks to Conduit. */
export async function fetchArrCallbacks(): Promise<ArrCallbackStatus[]> {
  const res = await apiFetch(`${API_BASE}/api/arr/callbacks`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not check the Arr webhooks');
  return res.json();
}

/** Create or fix the instance's webhook to Conduit (the Arr app tests it before saving). */
export async function setupArrCallback(app: string, zoneId: string | null, conduitUrl: string): Promise<ArrCallbackActionResult> {
  const res = await apiFetch(`${API_BASE}/api/arr/callbacks/setup`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ app, zone_id: zoneId, conduit_url: conduitUrl }),
  });
  if (!res.ok) return failWith(res, 'Could not set up the webhook');
  return res.json();
}

/** One Arr instance's use of Conduit as its download client. */
export interface DownloadClientConfig {
  app: string;
  zone?: string | null;
  fetchers: string[];
  fallback: boolean;
  category: string;
  path_from: string;
  path_to: string;
  token_id?: string | null;
  arr_client_id?: number | null;
  /** Blackhole clients Conduit turns off once the downloads they started are imported. */
  blackhole_handover?: number[];
}

export interface DownloadClientInstance {
  app: 'sonarr' | 'radarr' | 'lidarr';
  zone_id?: string | null;
  zone_name?: string | null;
  name: string;
  url_base: string;
  config: DownloadClientConfig;
  fetcher_options: string[];
  routes_to: string[];
  route_problem?: string | null;
  connected: boolean;
  last_call?: string | null;
  counts: Record<string, number>;
}

export interface ArrDownloadClient {
  id: number;
  name: string;
  implementation: string;
  enable: boolean;
  priority: number;
  watch_folder?: string | null;
  url_base?: string | null;
  is_conduit: boolean;
}

export interface DownloadClientInspect {
  clients: ArrDownloadClient[];
  completed_download_handling?: boolean | null;
  suggested_path_from?: string | null;
  suggested_path_to?: string | null;
  folder_checks: { path: string; visible: boolean }[];
}

export interface DownloadClientActionResult {
  success: boolean;
  message: string;
  steps: string[];
  warnings: string[];
}

export async function fetchDownloadClients(): Promise<DownloadClientInstance[]> {
  const res = await apiFetch(`${API_BASE}/api/dlclient/instances`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not load the download client settings');
  return res.json();
}

export async function inspectDownloadClients(app: string, zoneId: string | null): Promise<DownloadClientInspect> {
  const res = await apiFetch(`${API_BASE}/api/dlclient/instances/inspect`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ app, zone_id: zoneId }),
  });
  if (!res.ok) return failWith(res, 'Could not read its download clients');
  return res.json();
}

export async function saveDownloadClientRouting(
  app: string,
  zoneId: string | null,
  routing: { fetchers: string[]; fallback: boolean; category: string; path_from: string; path_to: string },
): Promise<DownloadClientInstance> {
  const res = await apiFetch(`${API_BASE}/api/dlclient/instances/routing`, {
    method: 'PUT',
    headers: getAuthHeaders(),
    body: JSON.stringify({ app, zone_id: zoneId, ...routing }),
  });
  if (!res.ok) return failWith(res, 'Could not save the download client settings');
  return res.json();
}

export async function connectDownloadClient(app: string, zoneId: string | null, conduitUrl: string, blackhole: 'handover' | 'keep' | 'disable' | 'leave'): Promise<DownloadClientActionResult> {
  const res = await apiFetch(`${API_BASE}/api/dlclient/instances/connect`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ app, zone_id: zoneId, conduit_url: conduitUrl, blackhole }),
  });
  if (!res.ok) return failWith(res, 'Could not set up the download client');
  return res.json();
}

export async function disconnectDownloadClient(app: string, zoneId: string | null, restoreBlackhole: boolean): Promise<DownloadClientActionResult> {
  const res = await apiFetch(`${API_BASE}/api/dlclient/instances/disconnect`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ app, zone_id: zoneId, restore_blackhole: restoreBlackhole }),
  });
  if (!res.ok) return failWith(res, 'Could not remove the download client');
  return res.json();
}

/** Has the Arr app import a download as the item Conduit recorded for its infohash. */
export async function importGrab(id: string): Promise<DownloadClientActionResult> {
  const res = await apiFetch(`${API_BASE}/api/arr/pipeline/${encodeURIComponent(id)}/import`, { method: 'POST', headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not import it');
  return res.json();
}

/** Have the instance send Conduit a test webhook. */
export async function testArrCallback(app: string, zoneId: string | null): Promise<ArrCallbackActionResult> {
  const res = await apiFetch(`${API_BASE}/api/arr/callbacks/test`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ app, zone_id: zoneId }),
  });
  if (!res.ok) return failWith(res, 'Could not test the webhook');
  return res.json();
}

export async function triggerArrSyncNow(appType: string): Promise<any> {
  const res = await apiFetch(`${API_BASE}/api/arr/sync-now`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ app_type: appType }),
  });
  if (!res.ok) throw new Error('Failed to trigger synchronization');
  return res.json();
}

export async function fetchArrStats(zone?: string): Promise<ArrStats> {
  const query = zone ? `?zone=${encodeURIComponent(zone)}` : '';
  const res = await apiFetch(`${API_BASE}/api/arr/stats${query}`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch Arr stats');
  return res.json();
}

export async function testPlexConnection(url: string, token: string): Promise<{ success: boolean; message: string; server_name?: string; version?: string }> {
  const res = await apiFetch(`${API_BASE}/api/plex/test-connection`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ url, token }),
  });
  if (!res.ok) throw new Error('Failed to test Plex connection');
  return res.json();
}

export async function refreshPlexSections(url: string, token: string): Promise<any> {
  const res = await apiFetch(`${API_BASE}/api/plex/refresh`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ url, token }),
  });
  if (!res.ok) throw new Error('Failed to trigger Plex refresh');
  return res.json();
}

export interface PlexOAuthPin {
  pin_id: number;
  code: string;
  signin_url: string;
}

export async function createPlexOAuthPin(): Promise<PlexOAuthPin> {
  const res = await apiFetch(`${API_BASE}/api/plex/oauth/pin`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to start Plex account linking');
  return res.json();
}

export interface PlexDiscoveredServer {
  name: string;
  connections: { uri: string; local: boolean }[];
}

export interface PlexOAuthPollResult {
  authenticated: boolean;
  account_token?: string;
  servers?: PlexDiscoveredServer[];
}

export async function pollPlexOAuthPin(pinId: number): Promise<PlexOAuthPollResult> {
  const res = await apiFetch(`${API_BASE}/api/plex/oauth/poll/${pinId}`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to poll Plex account linking status');
  return res.json();
}

export async function addOAuthPlexServer(name: string, url: string, token: string): Promise<any> {
  const res = await apiFetch(`${API_BASE}/api/plex/oauth/add-server`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ name, url, token }),
  });
  if (!res.ok) throw new Error('Failed to add Plex server');
  return res.json();
}

export async function testTraktConnection(clientId: string, accessToken?: string): Promise<{ success: boolean; message: string }> {
  const res = await apiFetch(`${API_BASE}/api/trakt/test-connection`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ client_id: clientId, access_token: accessToken }),
  });
  if (!res.ok) throw new Error('Failed to test Trakt credentials');
  return res.json();
}

export interface TraktDeviceLogin {
  login_id: string;
  user_code: string;
  verification_url: string;
  expires_in: number;
  interval: number;
}

export async function startTraktDeviceLogin(clientId: string, clientSecret?: string): Promise<TraktDeviceLogin> {
  const res = await apiFetch(`${API_BASE}/api/trakt/device/start`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ client_id: clientId, client_secret: clientSecret || '' }),
  });
  if (!res.ok) return failWith(res, 'Failed to start the Trakt sign-in');
  return res.json();
}

export async function pollTraktDeviceLogin(loginId: string): Promise<{ connected: boolean; message: string }> {
  const res = await apiFetch(`${API_BASE}/api/trakt/device/poll`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ login_id: loginId }),
  });
  if (!res.ok) return failWith(res, 'The Trakt sign-in failed');
  return res.json();
}

export async function sendTestNotification(targetId: string): Promise<{ status: string; message: string }> {
  const res = await apiFetch(`${API_BASE}/api/notifications/test`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ target_id: targetId }),
  });
  if (!res.ok) {
    const body = await res.json().catch(() => null);
    throw new Error(body?.message || 'Failed to dispatch test notification');
  }
  return res.json();
}

export async function testPipelineRegex(pattern: string, testString: string): Promise<{ matched: boolean; pattern_valid: boolean; error?: string }> {
  const res = await apiFetch(`${API_BASE}/api/pipeline/test-regex`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ pattern, test_string: testString }),
  });
  if (!res.ok) throw new Error('Failed to test regex pattern');
  return res.json();
}

export async function fetchTorrentDetails(compoundId: string): Promise<import('../types').DetailedTorrent> {
  const res = await apiFetch(`${API_BASE}/api/torrents/${encodeURIComponent(compoundId)}`, {
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to fetch torrent details');
  return res.json();
}

export async function fetchQueueRoutes(): Promise<import('../types').QueueRoutingConfig> {
  const res = await apiFetch(`${API_BASE}/api/sync/routes`, {
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to fetch queue routes');
  return res.json();
}

export async function classifyFile(payload: {
  name: string;
  hash?: string;
  node?: string;
  tracker?: string;
  trackers?: string[];
  dir?: string;
}): Promise<import('../types').ClassifyFileResponse> {
  const res = await apiFetch(`${API_BASE}/api/sync/classify`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify(payload),
  });
  if (!res.ok) throw new Error('Failed to classify file');
  return res.json();
}

export async function fetchTrackerMappings(): Promise<import('../types').TrackerMappingRule[]> {
  const res = await apiFetch(`${API_BASE}/api/sync/trackers`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch tracker mappings');
  return res.json();
}

export async function saveTrackerMappings(rules: import('../types').TrackerMappingRule[]): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/sync/trackers`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify(rules),
  });
  if (!res.ok) throw new Error('Failed to save tracker mappings');
}

export async function fetchMediaTypes(): Promise<import('../types').MediaTypeDefinition[]> {
  const res = await apiFetch(`${API_BASE}/api/sync/media-types`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch media types');
  return res.json();
}

export async function saveMediaTypes(types: import('../types').MediaTypeDefinition[]): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/sync/media-types`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify(types),
  });
  if (!res.ok) throw new Error('Failed to save media types');
}

export async function updateNodeMediaOverrides(nodeName: string, overrides: Record<string, string>): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/nodes/${encodeURIComponent(nodeName)}/media-overrides`, {
    method: 'PUT',
    headers: getAuthHeaders(),
    body: JSON.stringify(overrides),
  });
  if (!res.ok) throw new Error('Failed to update node media overrides');
}

export async function notifyDownload(payload: {
  hash: string;
  name: string;
  node?: string;
  path?: string;
  queue?: string;
  target_dir?: string;
}): Promise<{ status: string; message: string }> {
  const res = await apiFetch(`${API_BASE}/api/sync/notify-download`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify(payload),
  });
  if (!res.ok) throw new Error('Failed to notify download');
  return res.json();
}

export async function fetchSystemHealth(): Promise<import('../types').SystemHealthOverview> {
  const res = await apiFetch(`${API_BASE}/api/system/health`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch system health');
  return res.json();
}

export async function fetchEngineHealth(): Promise<import('../types').EngineStatus[]> {
  const res = await apiFetch(`${API_BASE}/api/system/engines`, { headers: getAuthHeaders() });
  if (!res.ok) throw new Error('Failed to fetch engine health');
  return res.json();
}

export async function forceTripCircuitBreaker(host: string): Promise<{ message: string }> {
  const res = await apiFetch(`${API_BASE}/api/system/circuit-breakers/${encodeURIComponent(host)}/trip`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to force-trip circuit breaker');
  return res.json();
}

export async function forceResetCircuitBreaker(host: string): Promise<{ message: string }> {
  const res = await apiFetch(`${API_BASE}/api/system/circuit-breakers/${encodeURIComponent(host)}/reset`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to force-reset circuit breaker');
  return res.json();
}

export async function fetchPlexScrobbles(params?: {
  limit?: number;
  offset?: number;
  event?: string;
  user?: string;
}): Promise<{ items: import('../types').PlexScrobbleRecord[]; total: number; limit: number; offset: number }> {
  const query = new URLSearchParams();
  if (params?.limit) query.set('limit', params.limit.toString());
  if (params?.offset) query.set('offset', params.offset.toString());
  if (params?.event) query.set('event', params.event);
  if (params?.user) query.set('user', params.user);

  const res = await apiFetch(`${API_BASE}/api/plex/scrobbles?${query.toString()}`, {
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to fetch Plex scrobbles');
  return res.json();
}

export async function fetchOmbiRequests(params?: {
  limit?: number;
  offset?: number;
  media_type?: string;
  status?: string;
}): Promise<{ items: import('../types').OmbiRequestRecord[]; total: number; limit: number; offset: number }> {
  const query = new URLSearchParams();
  if (params?.limit) query.set('limit', params.limit.toString());
  if (params?.offset) query.set('offset', params.offset.toString());
  if (params?.media_type) query.set('media_type', params.media_type);
  if (params?.status) query.set('status', params.status);

  const res = await apiFetch(`${API_BASE}/api/ombi/requests?${query.toString()}`, {
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to fetch Ombi requests');
  return res.json();
}

export async function sendPlexWebhookTest(): Promise<any> {
  const res = await apiFetch(`${API_BASE}/api/plex/inbound`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      event: 'media.scrobble',
      user: { title: 'TestUser' },
      Account: { title: 'TestUser' },
      Metadata: {
        type: 'episode',
        title: 'Pilot Test',
        grandparentTitle: 'Conduit Test Series',
        parentIndex: 1,
        index: 1,
        year: 2026,
        duration: 3600000,
        viewOffset: 3500000,
        Guid: [{ id: 'imdb://tt9999999' }],
      },
    }),
  });
  if (!res.ok) throw new Error('Plex test webhook failed');
  return res.json();
}

export async function sendOmbiWebhookTest(): Promise<any> {
  const res = await apiFetch(`${API_BASE}/api/ombi/inbound`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      notificationType: 'NewRequest',
      requestedUser: 'TestUser',
      title: 'Conduit Test Movie',
      type: 'Movie',
      year: 2026,
      overview: 'A thrilling test request ingested into the Conduit pipeline.',
      theMovieDbId: 999999,
      status: 'pending',
    }),
  });
  if (!res.ok) throw new Error('Ombi test webhook failed');
  return res.json();
}

export async function moveTorrentQueue(compoundId: string, direction: 'top' | 'up' | 'down' | 'bottom'): Promise<{ status: string; direction: string }> {
  const res = await apiFetch(`${API_BASE}/api/torrents/${encodeURIComponent(compoundId)}/queue-move`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ direction }),
  });
  if (!res.ok) return failWith(res, `Failed to move torrent queue (${direction})`);
  return res.json();
}

export async function moveBulkQueue(compoundIds: string[], direction: 'top' | 'up' | 'down' | 'bottom'): Promise<{ moved_torrents: number }> {
  const res = await apiFetch(`${API_BASE}/api/torrents/queue-move`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ compound_ids: compoundIds, direction }),
  });
  if (!res.ok) return failWith(res, `Failed to execute bulk queue move (${direction})`);
  return res.json();
}

export async function setSequentialDownload(compoundId: string, enabled: boolean): Promise<{ sequential_download: boolean }> {
  const res = await apiFetch(`${API_BASE}/api/torrents/${encodeURIComponent(compoundId)}/sequential-download`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ enabled }),
  });
  if (!res.ok) return failWith(res, 'Failed to update sequential download');
  return res.json();
}

export async function renameTorrentPath(compoundId: string, path: string, newName: string): Promise<{ path: string; new_name: string }> {
  const res = await apiFetch(`${API_BASE}/api/torrents/${encodeURIComponent(compoundId)}/rename-path`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ path, new_name: newName }),
  });
  if (!res.ok) return failWith(res, 'Failed to rename torrent path');
  return res.json();
}

export async function batchReplaceTrackers(payload: { node?: string; compound_ids?: string[]; old_url: string; new_url: string }): Promise<{ replaced_torrents: number }> {
  const res = await apiFetch(`${API_BASE}/api/torrents/batch-replace-trackers`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify(payload),
  });
  if (!res.ok) return failWith(res, 'Failed to replace trackers');
  return res.json();
}

export async function toggleTurtleMode(nodeName: string, enabled: boolean): Promise<{ alt_speed_enabled: boolean }> {
  const res = await apiFetch(`${API_BASE}/api/nodes/${encodeURIComponent(nodeName)}/turtle-mode`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ enabled }),
  });
  if (!res.ok) return failWith(res, 'Failed to toggle turtle mode');
  return res.json();
}

export async function toggleTurtleModeAll(enabled: boolean): Promise<{ alt_speed_enabled: boolean; updated_nodes: string[] }> {
  const res = await apiFetch(`${API_BASE}/api/nodes/turtle-mode`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ enabled }),
  });
  if (!res.ok) throw new Error('Failed to toggle global turtle mode');
  return res.json();
}

export async function updateNodeBlocklist(nodeName: string): Promise<{ blocklist_size: number; message: string }> {
  const res = await apiFetch(`${API_BASE}/api/nodes/${encodeURIComponent(nodeName)}/blocklist-update`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) return failWith(res, 'Failed to update node blocklist');
  return res.json();
}

export async function createMobilePairToken(): Promise<{
  pair_code: string;
  qr_payload: string;
  server_url?: string;
  expires_in_secs: number;
}> {
  const res = await apiFetch(`${API_BASE}/api/auth/mobile/pair-token`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) throw new Error('Failed to generate mobile pairing token');
  return res.json();
}

export async function fetchBlocklists(): Promise<BlocklistsStatus> {
  const res = await apiFetch(`${API_BASE}/api/blocklists`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not load the blocklists');
  return res.json();
}

export async function refreshBlocklists(): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/blocklists/refresh`, { method: 'POST', headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not update the blocklists');
}

export async function searchBlocklists(q: string): Promise<BlocklistSearch> {
  const res = await apiFetch(`${API_BASE}/api/blocklists/search?q=${encodeURIComponent(q)}`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'The search failed');
  return res.json();
}

/** Your paired phones and tablets, or everyone's for an admin. */
export async function fetchDevices(all: boolean): Promise<PairedDevice[]> {
  const res = await apiFetch(`${API_BASE}/api/auth/devices${all ? '?all=true' : ''}`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not load the paired devices');
  return res.json();
}

export async function renameDevice(id: string, name: string): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/auth/devices/${encodeURIComponent(id)}`, { method: 'PUT', headers: getAuthHeaders(), body: JSON.stringify({ name }) });
  if (!res.ok) return failWith(res, 'Could not rename the device');
}

export async function revokeDevice(id: string): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/auth/devices/${encodeURIComponent(id)}`, { method: 'DELETE', headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not revoke the device');
}




// --- Universal Search & Data Retention ---

export async function universalSearch(q: string, signal?: AbortSignal): Promise<UniversalSearchResponse> {
  const res = await apiFetch(`${API_BASE}/api/search?q=${encodeURIComponent(q)}`, {
    headers: getAuthHeaders(),
    signal,
  });
  if (!res.ok) return failWith(res, 'Search failed');
  return res.json();
}

export interface RetentionPurgeSummary {
  event_logs: number;
  plex_scrobbles: number;
  ombi_requests: number;
  arr_grab_history: number;
}

export async function purgeHistoryNow(): Promise<RetentionPurgeSummary> {
  const res = await apiFetch(`${API_BASE}/api/settings/purge-history`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) return failWith(res, 'Failed to purge history');
  return res.json();
}

// --- Hardlink Health Checker ---

export async function getHardlinkHealth(): Promise<import('../types').HardlinkHealthReport> {
  const res = await apiFetch(`${API_BASE}/api/system/hardlinks`, {
    headers: getAuthHeaders(),
  });
  if (!res.ok) return failWith(res, 'Failed to fetch hardlink health');
  return res.json();
}

export async function scanHardlinksNow(): Promise<import('../types').HardlinkHealthReport> {
  const res = await apiFetch(`${API_BASE}/api/system/hardlinks/scan`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) return failWith(res, 'Failed to scan hardlinks');
  return res.json();
}

// --- RBAC Users & OIDC ---

export async function getOidcPublicConfig(): Promise<{ enabled: boolean; provider_name: string }> {
  const res = await apiFetch(`${API_BASE}/api/auth/oidc/config`);
  if (!res.ok) return { enabled: false, provider_name: 'SSO' };
  return res.json();
}

export async function listUsers(): Promise<import('../types').UserRecord[]> {
  const res = await apiFetch(`${API_BASE}/api/auth/users`, {
    headers: getAuthHeaders(),
  });
  if (!res.ok) return failWith(res, 'Failed to load users');
  return res.json();
}

export async function createUserAccount(payload: {
  username: string;
  password: string;
  role: string;
}): Promise<import('../types').UserRecord> {
  const res = await apiFetch(`${API_BASE}/api/auth/users`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify(payload),
  });
  if (!res.ok) return failWith(res, 'Failed to create user');
  return res.json();
}

export async function updateUserRole(id: string, role: string): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/auth/users/${encodeURIComponent(id)}/role`, {
    method: 'PUT',
    headers: getAuthHeaders(),
    body: JSON.stringify({ role }),
  });
  if (!res.ok) return failWith(res, 'Failed to update user role');
}

export async function deleteUserAccount(id: string): Promise<void> {
  const res = await apiFetch(`${API_BASE}/api/auth/users/${encodeURIComponent(id)}`, {
    method: 'DELETE',
    headers: getAuthHeaders(),
  });
  if (!res.ok) return failWith(res, 'Failed to delete user');
}

// --- Off-Site Backup ---

export async function runOffsiteBackupNow(): Promise<{
  target_type: string;
  location: string;
  bytes: number;
  pruned_files: number;
  timestamp: string;
}> {
  const res = await apiFetch(`${API_BASE}/api/settings/backup/offsite`, {
    method: 'POST',
    headers: getAuthHeaders(),
  });
  if (!res.ok) return failWith(res, 'Off-site backup failed');
  return res.json();
}

// ── Connect a fetcher: media-routing setup checklist ─────────────────────────

export interface HookDirResult { dir: string; writable: boolean; exists?: boolean }

export interface HookCheckReport {
  node: string;
  script_path?: string | null;
  user?: string | null;
  dirs: HookDirResult[];
  watch_dir?: string | null;
  watch_dir_enabled?: boolean | null;
  at?: string | null;
}

export interface HookRunInfo {
  at: string;
  name: string;
  queue: string;
  target_dir: string;
  staged: boolean;
  copy_ok: boolean;
}

export interface QueueDirInfo { media_type: string; kind: string; dir: string }

export interface BlackholeCheck {
  app: string;
  instance: string;
  zone_name?: string | null;
  client: string;
  torrent_folder?: string | null;
  watch_folder?: string | null;
  torrent_folder_ok?: boolean | null;
  watch_folder_ok?: boolean | null;
  notes: string[];
  error?: string | null;
}

export interface FetcherSetupStatus {
  node: string;
  name: string;
  client_type: string;
  hook_switch_supported: boolean;
  reachable: boolean;
  error?: string | null;
  version?: string | null;
  config_dir?: string | null;
  download_dir?: string | null;
  hook_enabled?: boolean | null;
  hook_filename?: string | null;
  suggested_script_path: string;
  queue_dirs: QueueDirInfo[];
  last_check?: HookCheckReport | null;
  last_run?: HookRunInfo | null;
  blackhole: BlackholeCheck[];
  /** The command the hook copies with on this fetcher (`cp -alv` = hard links). */
  copy_cmd: string;
  /** Some queue folders aren't under the same top folder as Transmission's downloads. */
  queue_outside_downloads: boolean;
  /** Where the queue folders would go inside the download folder's mount, e.g. /downloads/queue. */
  suggested_queue_root?: string | null;
}

/** Everything the "Connect a fetcher" checklist shows for one fetcher. */
export async function fetchFetcherSetup(node: string): Promise<FetcherSetupStatus> {
  const res = await apiFetch(`${API_BASE}/api/fetchers/${encodeURIComponent(node)}/setup`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not check this fetcher');
  return res.json();
}

/** Put this fetcher's queue folders under `root` (per-fetcher overrides), with hard links or copies. */
export async function setFetcherQueueFolders(node: string, root: string, hardlink: boolean): Promise<{ ok: boolean; folders: string[] }> {
  const res = await apiFetch(`${API_BASE}/api/fetchers/${encodeURIComponent(node)}/queue-folders`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ root, hardlink }),
  });
  if (!res.ok) return failWith(res, 'Could not change the queue folders');
  return res.json();
}

/** Turn Transmission's done-script on (pointing at `filename`) or off, over its RPC. */
export async function setFetcherHook(node: string, enabled: boolean, filename?: string): Promise<{ ok: boolean; filename: string }> {
  const res = await apiFetch(`${API_BASE}/api/fetchers/${encodeURIComponent(node)}/hook`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ enabled, filename }),
  });
  if (!res.ok) return failWith(res, 'Could not change the Transmission setting');
  return res.json();
}

export interface ClassifyResult {
  media_type: string;
  queue: string;
  target_dir: string;
  match_source: string;
  decision_trace: string[];
}

/** Where Conduit would send this download, without changing anything. */
export async function classifyDryRun(body: { name: string; hash?: string; node: string; trackers?: string[] }): Promise<ClassifyResult> {
  const res = await apiFetch(`${API_BASE}/api/sync/classify`, {
    method: 'POST',
    headers: getAuthHeaders(),
    body: JSON.stringify({ ...body, dry_run: true }),
  });
  if (!res.ok) return failWith(res, 'Could not work out where it goes');
  return res.json();
}

// ── Notices (the bell) and watch folders ──

export async function fetchNotices(): Promise<NoticeList> {
  const res = await apiFetch(`${API_BASE}/api/notices`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not load notifications');
  return res.json();
}

export async function markNoticesRead(): Promise<DownloadClientActionResult> {
  const res = await apiFetch(`${API_BASE}/api/notices/read`, { method: 'POST', headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not mark them as seen');
  return res.json();
}

export async function dismissNotice(id: number): Promise<DownloadClientActionResult> {
  const res = await apiFetch(`${API_BASE}/api/notices/${id}/dismiss`, { method: 'POST', headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not dismiss it');
  return res.json();
}

export async function retryNoticeImport(id: number): Promise<DownloadClientActionResult> {
  const res = await apiFetch(`${API_BASE}/api/notices/${id}/import`, { method: 'POST', headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not import it');
  return res.json();
}

export async function fetchReplacePreview(id: number): Promise<ReplacePreview> {
  const res = await apiFetch(`${API_BASE}/api/notices/${id}/replace`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not compare the two files');
  return res.json();
}

export async function replaceLibraryCopy(id: number): Promise<DownloadClientActionResult> {
  const res = await apiFetch(`${API_BASE}/api/notices/${id}/replace`, { method: 'POST', headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not replace it');
  return res.json();
}

export async function matchNotice(id: number, pick: { app: string; zone_id: string | null; id?: number; add?: { catalog_id: number; quality_profile_id: number; root_folder: string }; season: number | null; episodes: number[]; replace?: boolean }): Promise<DownloadClientActionResult & { can_replace?: boolean }> {
  const res = await apiFetch(`${API_BASE}/api/notices/${id}/match`, { method: 'POST', headers: getAuthHeaders(), body: JSON.stringify(pick) });
  if (!res.ok) return failWith(res, 'Could not match it');
  return res.json();
}

export async function searchArrLibrary(app: string, zone: string | null, q: string): Promise<LibraryItem[]> {
  const res = await apiFetch(`${API_BASE}/api/dlclient/library?${new URLSearchParams({ app, zone: zone ?? '', q })}`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not search the library');
  return res.json();
}

export async function searchArrCatalog(app: string, zone: string | null, q: string): Promise<Catalog> {
  const res = await apiFetch(`${API_BASE}/api/dlclient/catalog?${new URLSearchParams({ app, zone: zone ?? '', q })}`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not search for new titles');
  return res.json();
}

/** Where a movie (TMDB id) or show (TVDB id) can be added, and with what. */
export async function fetchAddTargets(app: string, id: number): Promise<AddTarget[]> {
  const res = await apiFetch(`${API_BASE}/api/search/add?${new URLSearchParams({ app, id: String(id) })}`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not ask where it can be added');
  return res.json();
}

export async function addTitle(req: { app: string; zone_id: string | null; catalog_id: number; quality_profile_id: number; root_folder: string; search: boolean; episodes?: string }): Promise<DownloadClientActionResult> {
  const res = await apiFetch(`${API_BASE}/api/search/add`, { method: 'POST', headers: getAuthHeaders(), body: JSON.stringify(req) });
  if (!res.ok) return failWith(res, 'Could not add it');
  return res.json();
}

export async function fetchIntake(): Promise<{ config: IntakeConfig; problems: string[] }> {
  const res = await apiFetch(`${API_BASE}/api/dlclient/intake`, { headers: getAuthHeaders() });
  if (!res.ok) return failWith(res, 'Could not load the watch folders');
  return res.json();
}

export async function saveIntake(config: IntakeConfig): Promise<{ config: IntakeConfig; problems: string[] }> {
  const res = await apiFetch(`${API_BASE}/api/dlclient/intake`, { method: 'PUT', headers: getAuthHeaders(), body: JSON.stringify(config) });
  if (!res.ok) return failWith(res, 'Could not save the watch folders');
  return res.json();
}

/** How the last days went. `send` also sends it to the notification targets. */
export async function fetchSummary(send = false): Promise<WeeklySummary> {
  const res = await apiFetch(`${API_BASE}/api/stats/summary${send ? '/send' : ''}`, { method: send ? 'POST' : 'GET', headers: getAuthHeaders() });
  if (!res.ok) throw new Error(send ? 'Could not send the summary' : 'Could not load the summary');
  return res.json();
}

/** Everything about one movie or show. `query` is the page's own, like `?tmdb=1`. */
export async function fetchTitle(query: string): Promise<TitlePage> {
  const res = await apiFetch(`${API_BASE}/api/title${query}`, { headers: getAuthHeaders() });
  if (res.status === 404) throw new Error("Conduit doesn't know this title");
  if (!res.ok) throw new Error('Could not load this title');
  return res.json();
}
