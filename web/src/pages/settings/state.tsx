import { useState, useEffect } from 'react';
import { fetchSettings, saveSettings, exportBackup, restoreBackup, fetchTokens, createToken, deleteToken, fetchNodeSession, updateNodeSession, testNodePort, testPlexConnection, refreshPlexSections, createPlexOAuthPin, pollPlexOAuthPin, addOAuthPlexServer, PlexDiscoveredServer, testTraktConnection, startTraktDeviceLogin, pollTraktDeviceLogin, type TraktDeviceLogin, sendTestNotification, testPipelineRegex, classifyFile, fetchHookScript, fetchPlexScrobbles, fetchOmbiRequests, sendPlexWebhookTest, sendOmbiWebhookTest, RetentionPurgeSummary, listUsers } from '../../services/api';
import { arrSettingsKey, type AddArrRequest } from '../../components/ArrInstances';
import { useNodeCapabilities } from '../../hooks/useNodeCapabilities';
import { useServerVersion } from '../../hooks/useServerVersion';
import { AppConfig, ApiTokenRecord, ClassifyFileResponse, PlexScrobbleRecord, OmbiRequestRecord, NotificationChannel, TrackerCircuitBreakerConfig, UserRecord } from '../../types';
import { notify } from '../../context/ToastContext';

export const DEFAULT_TRACKER_CB_CONFIG: TrackerCircuitBreakerConfig = {
  enabled: true,
  canary_probe_enabled: true,
  auto_resume_on_recovery: true,
  failure_ratio_threshold: 0.5,
  min_failures: 3,
  error_patterns: ['530', '502', '503', '504', '403', '429', 'The tracker is down', 'tracker is down', 'Connection refused', 'Could not connect', 'Timed out', 'Host not found', 'unreachable'],
  check_interval_secs: 20,
  max_tripped_secs: 21600,
  initial_backoff_secs: 30,
  recovery_ramp_secs: 30,
  recovery_success_threshold: 5,
};

export type SettingsTab = 'nodes' | 'arr' | 'zones' | 'sync' | 'plex_trakt' | 'notify' | 'rules' | 'blocklists' | 'system' | 'tokens' | 'users_sso' | 'backup';

/** Shows one tab with Back / Skip / Save & continue instead of the full page (the setup guide). */
export interface SettingsGuide {
  tab: SettingsTab;
  onBack?: () => void;
  onNext: () => void;
}

/** Everything the Settings page keeps: its state, loaders and handlers. Each tab gets this
 * object (`SettingsState`) and takes what it needs. */
export function useSettingsState(guide?: SettingsGuide) {
  const [tab, setTab] = useState<SettingsTab>(guide?.tab ?? 'nodes');
  const [copiedZoneWebhook, setCopiedZoneWebhook] = useState<string | null>(null);
  const [newNodeName, setNewNodeName] = useState('');
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [tokens, setTokens] = useState<ApiTokenRecord[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [statusMsg, setStatusMsg] = useState('');

  // Arr tab: last saved state (to flag unsaved edits) and the "Add Instance" box.
  const [savedArr, setSavedArr] = useState('');
  const [addingArr, setAddingArr] = useState<AddArrRequest | null>(null);

  // Plex & Trakt States
  const [testingPlexIdx, setTestingPlexIdx] = useState<number | null>(null);
  const [plexStatusMap, setPlexStatusMap] = useState<Record<number, string>>({});
  const [refreshingPlexIdx, setRefreshingPlexIdx] = useState<number | null>(null);
  const [plexOAuthState, setPlexOAuthState] = useState<'idle' | 'waiting' | 'error'>('idle');
  const [plexOAuthError, setPlexOAuthError] = useState<string | null>(null);
  const [plexDiscoveredServers, setPlexDiscoveredServers] = useState<PlexDiscoveredServer[]>([]);
  const [plexAccountToken, setPlexAccountToken] = useState<string | null>(null);
  const [addingPlexServerIdx, setAddingPlexServerIdx] = useState<number | null>(null);
  // Plex advertises every network interface/relay it knows about per server (LAN IP, other
  // local NICs, plex.direct remote relay) — which one is actually reachable from wherever Conduit
  // runs is environment-specific, so the "local" one it marks isn't a safe default to commit to
  // silently. Keyed by discovered-server index; falls back to the local-or-first heuristic below.
  const [selectedConnectionUri, setSelectedConnectionUri] = useState<Record<number, string>>({});
  const [testingTrakt, setTestingTrakt] = useState(false);
  const [traktStatus, setTraktStatus] = useState<string | null>(null);
  const [traktLogin, setTraktLogin] = useState<TraktDeviceLogin | null>(null);

  // Plex & Ombi Inbound Webhook States
  const [scrobbles, setScrobbles] = useState<PlexScrobbleRecord[]>([]);
  const [ombiRequests, setOmbiRequests] = useState<OmbiRequestRecord[]>([]);
  const [loadingScrobbles, setLoadingScrobbles] = useState(false);
  const [loadingOmbi, setLoadingOmbi] = useState(false);
  const [testingPlexWebhook, setTestingPlexWebhook] = useState(false);
  const [testingOmbiWebhook, setTestingOmbiWebhook] = useState(false);
  const [copiedPlexWebhook, setCopiedPlexWebhook] = useState(false);
  const [copiedOmbiWebhook, setCopiedOmbiWebhook] = useState(false);

  // Notification Testing States
  const [testingChannel, setTestingChannel] = useState<string | null>(null);
  const [notifyStatus, setNotifyStatus] = useState<string | null>(null);

  // Pipeline Regex Simulator States
  const [regexTestStr, setRegexTestStr] = useState('Torrent not registered with this tracker');
  const [regexResult, setRegexResult] = useState<{ matched: boolean; pattern_valid: boolean; error?: string } | null>(null);
  const [evaluatingRegex, setEvaluatingRegex] = useState(false);

  // Staging Classifier Simulator States
  const [testClassifyName, setTestClassifyName] = useState('Severance.S02E01.2160p.WEB-DL.DDP5.1.Atmos.H.265-FLUX.mkv');
  const [testClassifyTracker, setTestClassifyTracker] = useState('landof.tv');
  const [testClassifyNode, setTestClassifyNode] = useState('');
  const [testClassifyHash, setTestClassifyHash] = useState('');
  const [classifyResult, setClassifyResult] = useState<ClassifyFileResponse | null>(null);
  const [testingClassify, setTestingClassify] = useState(false);
  const [nodeForMediaOverride, setNodeForMediaOverride] = useState<string>('');

  // Hook Script Generator & Remote Ingestion States
  const [scriptFormat, setScriptFormat] = useState<'sh' | 'py' | 'pl'>('sh');
  const [copiedCurl, setCopiedCurl] = useState(false);
  const [embedApiKey, setEmbedApiKey] = useState('');
  const [embedNode, setEmbedNode] = useState('');
  const [embedInsecure, setEmbedInsecure] = useState(false);
  const [copiedScript, setCopiedScript] = useState(false);
  const [scriptContent, setScriptContent] = useState<string>('');
  const [loadingScript, setLoadingScript] = useState(false);
  const [showAddMappingModal, setShowAddMappingModal] = useState(false);
  const [newMappingName, setNewMappingName] = useState('');
  const [newMappingWatch, setNewMappingWatch] = useState('');
  const [newMappingPost, setNewMappingPost] = useState('');
  const [newMappingMediaType, setNewMappingMediaType] = useState('tv');
  const [newMappingSettle, setNewMappingSettle] = useState(10);
  const [newMappingDeleteSource, setNewMappingDeleteSource] = useState(false);

  // Embedded Node Transmission RPC Modal
  const { can } = useNodeCapabilities();
  const appVersion = useServerVersion();
  const [editingDaemonNode, setEditingDaemonNode] = useState<string | null>(null);
  const [daemonSession, setDaemonSession] = useState<any>(null);
  const [loadingSession, setLoadingSession] = useState(false);
  const [savingSession, setSavingSession] = useState(false);
  const [testingPort, setTestingPort] = useState(false);
  const [portStatus, setPortStatus] = useState<boolean | null>(null);
  const [purging, setPurging] = useState(false);
  const [lastPurge, setLastPurge] = useState<RetentionPurgeSummary | null>(null);

  // Token creation
  const [newTokenName, setNewTokenName] = useState('');
  const [newTokenScope, setNewTokenScope] = useState<'fetcher' | '*' | 'read'>('fetcher');
  const [newRawToken, setNewRawToken] = useState<string | null>(null);

  // Backup
  const [backupPass, setBackupPass] = useState('');
  const [restoreBundle, setRestoreBundle] = useState('');
  const [restorePass, setRestorePass] = useState('');
  const [offsiteBackupRunning, setOffsiteBackupRunning] = useState(false);

  // Users & RBAC
  const [usersList, setUsersList] = useState<UserRecord[]>([]);
  const [newUserUsername, setNewUserUsername] = useState('');
  const [newUserPassword, setNewUserPassword] = useState('');
  const [newUserRole, setNewUserRole] = useState<'admin' | 'operator' | 'requester' | 'viewer'>('viewer');

  useEffect(() => {
    if (tab === 'users_sso') {
      listUsers().then(setUsersList).catch(() => {});
    }
  }, [tab]);

  const loadHookScript = async (fmt: string) => {
    setLoadingScript(true);
    try {
      const text = await fetchHookScript(fmt, window.location.origin, embedApiKey, embedNode, embedInsecure);
      setScriptContent(text);
    } catch (e) {
      console.error('Failed to load hook script:', e);
    } finally {
      setLoadingScript(false);
    }
  };

  useEffect(() => {
    if (tab === 'sync') {
      loadHookScript(scriptFormat);
    }
  }, [tab, scriptFormat, embedApiKey, embedNode, embedInsecure]);

  useEffect(() => {
    loadData();
  }, []);

  const loadData = async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const [cfg, toks] = await Promise.all([fetchSettings(), fetchTokens().catch(() => [])]);
      setConfig(cfg);
      setSavedArr(arrSettingsKey(cfg));
      setTokens(toks);
    } catch (e: any) {
      // Previously uncaught: a failed fetchSettings() left config as null forever with the
      // "Loading settings..." message stuck on screen and no way to retry short of a full reload.
      setLoadError(e?.message || 'Failed to load settings');
    } finally {
      setLoading(false);
    }
  };

  const handleSave = async (): Promise<boolean> => {
    if (!config) return false;
    setSaving(true);
    setStatusMsg('');
    try {
      await saveSettings(config);
      setSavedArr(arrSettingsKey(config));
      window.dispatchEvent(new Event('settings-saved'));
      setStatusMsg('Configuration saved successfully!');
      setTimeout(() => setStatusMsg(''), 3000);
      return true;
    } catch (e: any) {
      setStatusMsg(`Error: ${e.message}`);
      return false;
    } finally {
      setSaving(false);
    }
  };

  // Plex & Trakt Handlers
  const handleTestPlex = async (idx: number, url: string, tokenOverride?: string) => {
    const token = tokenOverride || config?.plex.token || '';
    if (!url || !token) {
      notify('Plex URL and Token are required.');
      return;
    }
    setTestingPlexIdx(idx);
    try {
      const res = await testPlexConnection(url, token);
      setPlexStatusMap((prev) => ({
        ...prev,
        [idx]: res.success ? `Connected: ${res.server_name || 'Plex'} (v${res.version || '1.x'})` : `Error: ${res.message}`,
      }));
    } catch (e: any) {
      setPlexStatusMap((prev) => ({ ...prev, [idx]: `Error: ${e.message}` }));
    } finally {
      setTestingPlexIdx(null);
    }
  };

  const handleRefreshPlex = async (idx: number, url: string, tokenOverride?: string) => {
    const token = tokenOverride || config?.plex.token || '';
    setRefreshingPlexIdx(idx);
    try {
      await refreshPlexSections(url, token);
      notify('Library sections refresh command sent to Plex!');
    } catch (e: any) {
      notify(`Refresh failed: ${e.message}`);
    } finally {
      setRefreshingPlexIdx(null);
    }
  };

  const handleConnectPlexAccount = async () => {
    setPlexOAuthState('waiting');
    setPlexOAuthError(null);
    setPlexDiscoveredServers([]);
    setPlexAccountToken(null);

    // Open the popup synchronously on the click (before any await) so browsers don't block it.
    const popup = window.open('', 'conduit-plex-oauth', 'width=500,height=700');

    try {
      const pin = await createPlexOAuthPin();
      if (popup) {
        popup.location.href = pin.signin_url;
      } else {
        window.open(pin.signin_url, '_blank', 'noopener,noreferrer');
      }

      const deadline = Date.now() + 5 * 60 * 1000; // give up after 5 minutes
      while (Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, 2000));
        const result = await pollPlexOAuthPin(pin.pin_id);
        if (result.authenticated) {
          setPlexDiscoveredServers(result.servers || []);
          setPlexAccountToken(result.account_token || null);
          setPlexOAuthState('idle');
          popup?.close();
          return;
        }
        if (popup && popup.closed) {
          // User closed the popup without approving — stop polling.
          setPlexOAuthState('idle');
          return;
        }
      }
      setPlexOAuthError('Timed out waiting for Plex account approval. Please try again.');
      setPlexOAuthState('error');
      popup?.close();
    } catch (e: any) {
      setPlexOAuthError(e.message || 'Failed to connect Plex account');
      setPlexOAuthState('error');
      popup?.close();
    }
  };

  const handleAddDiscoveredServer = async (server: PlexDiscoveredServer, idx: number) => {
    if (!plexAccountToken) return;
    const defaultConnection = server.connections.find((c) => c.local) || server.connections[0];
    const uri = selectedConnectionUri[idx] || defaultConnection?.uri;
    if (!uri) {
      notify(`No reachable connection found for '${server.name}'.`);
      return;
    }
    setAddingPlexServerIdx(idx);
    try {
      await addOAuthPlexServer(server.name, uri, plexAccountToken);
      const updated = await fetchSettings();
      setConfig(updated);
      setSavedArr(arrSettingsKey(updated));
      setPlexDiscoveredServers((prev) => prev.filter((_, i) => i !== idx));
    } catch (e: any) {
      notify(`Failed to add '${server.name}': ${e.message}`);
    } finally {
      setAddingPlexServerIdx(null);
    }
  };

  const handleTestTrakt = async () => {
    if (!config?.trakt.client_id) {
      notify('Trakt Client ID is required.');
      return;
    }
    setTestingTrakt(true);
    setTraktStatus(null);
    try {
      const res = await testTraktConnection(config.trakt.client_id, config.trakt.access_token);
      setTraktStatus(res.success ? res.message : `Failed: ${res.message}`);
    } catch (e: any) {
      setTraktStatus(`Error: ${e.message}`);
    } finally {
      setTestingTrakt(false);
    }
  };

  const handleConnectTrakt = async () => {
    if (!config?.trakt.client_id?.trim()) {
      notify('Enter your Trakt App Client ID first.');
      return;
    }
    setTraktStatus(null);
    try {
      setTraktLogin(await startTraktDeviceLogin(config.trakt.client_id, config.trakt.client_secret));
    } catch (e: any) {
      setTraktStatus(`Error: ${e.message}`);
    }
  };

  // While a Trakt code is on screen, keep asking whether it has been approved.
  useEffect(() => {
    if (!traktLogin) return;
    let cancelled = false;
    let timer: number;
    const poll = async () => {
      try {
        const res = await pollTraktDeviceLogin(traktLogin.login_id);
        if (cancelled) return;
        if (!res.connected) {
          timer = window.setTimeout(poll, traktLogin.interval * 1000);
          return;
        }
        const fresh = await fetchSettings();
        if (cancelled) return;
        // Only the Trakt part: other unsaved edits on this page stay.
        setConfig((c) => (c ? { ...c, trakt: fresh.trakt } : fresh));
        setTraktStatus(res.message);
      } catch (e: any) {
        if (cancelled) return;
        setTraktStatus(`Error: ${e.message}`);
      }
      setTraktLogin(null);
    };
    timer = window.setTimeout(poll, traktLogin.interval * 1000);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [traktLogin]);

  const loadScrobbles = async () => {
    setLoadingScrobbles(true);
    try {
      const res = await fetchPlexScrobbles({ limit: 10 });
      setScrobbles(res.items);
    } catch (e) {
      console.error('Failed to load scrobbles', e);
    } finally {
      setLoadingScrobbles(false);
    }
  };

  const loadOmbiRequests = async () => {
    setLoadingOmbi(true);
    try {
      const res = await fetchOmbiRequests({ limit: 10 });
      setOmbiRequests(res.items);
    } catch (e) {
      console.error('Failed to load Ombi requests', e);
    } finally {
      setLoadingOmbi(false);
    }
  };

  const handleTestPlexWebhook = async () => {
    setTestingPlexWebhook(true);
    try {
      await sendPlexWebhookTest();
      await loadScrobbles();
      notify('Plex test scrobble webhook dispatched and recorded successfully!');
    } catch (e: any) {
      notify(`Plex webhook test failed: ${e.message}`);
    } finally {
      setTestingPlexWebhook(false);
    }
  };

  const handleTestOmbiWebhook = async () => {
    setTestingOmbiWebhook(true);
    try {
      await sendOmbiWebhookTest();
      await loadOmbiRequests();
      notify('Ombi test request webhook dispatched and recorded successfully!');
    } catch (e: any) {
      notify(`Ombi webhook test failed: ${e.message}`);
    } finally {
      setTestingOmbiWebhook(false);
    }
  };

  // Notification Test Handler
  const handleTestNotification = async (targetId: string) => {
    setTestingChannel(targetId);
    setNotifyStatus(null);
    try {
      const res = await sendTestNotification(targetId);
      setNotifyStatus(res.message);
      setTimeout(() => setNotifyStatus(null), 4000);
    } catch (e: any) {
      setNotifyStatus(`Notification failed: ${e.message}`);
    } finally {
      setTestingChannel(null);
    }
  };

  const defaultChannelFor = (type: NotificationChannel['type']): NotificationChannel => {
    switch (type) {
      case 'mattermost':
        return { type: 'mattermost', enabled: true, webhook_url: '', bot_name: 'Conduit', use_living_cards: true, use_threading: true };
      case 'discord':
        return { type: 'discord', enabled: true, webhook_url: '', username: 'Conduit' };
      case 'pushover':
        return { type: 'pushover', user_key: '', api_token: '' };
      case 'webhook':
        return { type: 'webhook', enabled: true, url: '', payload_mode: 'summary' };
    }
  };

  const CHANNEL_LABELS: Record<NotificationChannel['type'], { label: string; icon: string }> = {
    mattermost: { label: 'Mattermost', icon: '💬' },
    discord: { label: 'Discord', icon: '🎮' },
    pushover: { label: 'Pushover', icon: '🔔' },
    webhook: { label: 'Webhook', icon: '🪝' },
  };

  const CATEGORY_LABELS: Record<string, string> = {
    grab: 'Arr Release Grabs',
    download: 'Downloads Staged',
    replacement: 'MediaReplacer / Self-Heal',
    health: 'Health Alerts',
    error: 'Other Errors',
    autopurge: 'Auto-Purge / Disk Cleanup',
    sync: 'Arr Sync Completed',
    scrobble: 'Plex Playback / Scrobbles',
    summary: 'Weekly Summary',
  };

  // Pipeline Regex Evaluation Simulator
  const handleTestRegex = async () => {
    if (!config) return;
    setEvaluatingRegex(true);
    try {
      const res = await testPipelineRegex(config.rule_pipeline.unregistered_pattern, regexTestStr);
      setRegexResult(res);
    } catch (e: any) {
      setRegexResult({ matched: false, pattern_valid: false, error: e.message });
    } finally {
      setEvaluatingRegex(false);
    }
  };

  // Staging Classifier Simulator Handler
  const handleRunClassifySimulator = async () => {
    if (!testClassifyName.trim()) return;
    setTestingClassify(true);
    try {
      const res = await classifyFile({
        name: testClassifyName.trim(),
        hash: testClassifyHash.trim() || undefined,
        node: testClassifyNode.trim() || undefined,
        tracker: testClassifyTracker.trim() || undefined,
      });
      setClassifyResult(res);
    } catch (e: any) {
      notify(`Classification simulation failed: ${e.message}`);
    } finally {
      setTestingClassify(false);
    }
  };

  // Node Transmission RPC settings modal
  const openDaemonModal = async (nodeName: string) => {
    setEditingDaemonNode(nodeName);
    setLoadingSession(true);
    setPortStatus(null);
    try {
      const sess = await fetchNodeSession(nodeName);
      setDaemonSession(sess);
    } catch (e) {
      setDaemonSession(null);
    } finally {
      setLoadingSession(false);
    }
  };

  const handleSaveDaemonSession = async () => {
    if (!editingDaemonNode || !daemonSession) return;
    setSavingSession(true);
    try {
      await updateNodeSession(editingDaemonNode, {
        'download-dir': daemonSession['download-dir'],
        'speed-limit-down': Number(daemonSession['speed-limit-down']),
        'speed-limit-down-enabled': daemonSession['speed-limit-down-enabled'],
        'speed-limit-up': Number(daemonSession['speed-limit-up']),
        'speed-limit-up-enabled': daemonSession['speed-limit-up-enabled'],
        'alt-speed-down': Number(daemonSession['alt-speed-down']),
        'alt-speed-up': Number(daemonSession['alt-speed-up']),
        'alt-speed-enabled': daemonSession['alt-speed-enabled'],
        'peer-limit-global': Number(daemonSession['peer-limit-global']),
        'peer-limit-per-torrent': Number(daemonSession['peer-limit-per-torrent']),
        'peer-port': Number(daemonSession['peer-port']),
        'dht-enabled': daemonSession['dht-enabled'],
        'pex-enabled': daemonSession['pex-enabled'],
      });
      notify('Fetcher Daemon options applied successfully!');
      setEditingDaemonNode(null);
    } catch (e: any) {
      notify(`Failed to update daemon: ${e.message}`);
    } finally {
      setSavingSession(false);
    }
  };

  const handleTestPort = async () => {
    if (!editingDaemonNode) return;
    setTestingPort(true);
    setPortStatus(null);
    try {
      const open = await testNodePort(editingDaemonNode);
      setPortStatus(open);
    } catch (e) {
      setPortStatus(false);
    } finally {
      setTestingPort(false);
    }
  };

  const handleExportBackup = async () => {
    try {
      const bundle = await exportBackup(backupPass.trim() || undefined);
      const blob = new Blob([JSON.stringify(bundle, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `conduit-backup-${new Date().toISOString().slice(0, 10)}.json`;
      a.click();
    } catch (err: any) {
      notify(`Backup failed: ${err.message}`);
    }
  };

  const handleRestoreBackup = async () => {
    try {
      const parsed = JSON.parse(restoreBundle);
      await restoreBackup(parsed, restorePass.trim() || undefined);
      notify('Backup restored successfully!');
      loadData();
    } catch (err: any) {
      notify(`Restore failed: ${err.message}`);
    }
  };

  const handleCreateToken = async () => {
    if (!newTokenName.trim()) return;
    try {
      const scopes =
        newTokenScope === 'fetcher'
          ? ['fetcher', 'sync']
          : newTokenScope === 'read'
          ? ['torrents:read', 'system:read']
          : ['*'];
      const res = await createToken(newTokenName.trim(), scopes);
      setNewRawToken(res.raw_token);
      if (newTokenScope === 'fetcher') {
        setEmbedApiKey(res.raw_token);
      }
      setNewTokenName('');
      const updated = await fetchTokens();
      setTokens(updated);
    } catch (err: any) {
      notify(`Token creation failed: ${err.message}`);
    }
  };

  const handleDeleteToken = async (id: string) => {
    if (!confirm('Revoke this API token?')) return;
    await deleteToken(id);
    const updated = await fetchTokens();
    setTokens(updated);
  };

  return {
    guide,
    tab,
    setTab,
    copiedZoneWebhook,
    setCopiedZoneWebhook,
    newNodeName,
    setNewNodeName,
    config,
    setConfig,
    tokens,
    setTokens,
    loading,
    setLoading,
    loadError,
    setLoadError,
    saving,
    setSaving,
    statusMsg,
    setStatusMsg,
    savedArr,
    setSavedArr,
    addingArr,
    setAddingArr,
    testingPlexIdx,
    setTestingPlexIdx,
    plexStatusMap,
    setPlexStatusMap,
    refreshingPlexIdx,
    setRefreshingPlexIdx,
    plexOAuthState,
    setPlexOAuthState,
    plexOAuthError,
    setPlexOAuthError,
    plexDiscoveredServers,
    setPlexDiscoveredServers,
    plexAccountToken,
    setPlexAccountToken,
    addingPlexServerIdx,
    setAddingPlexServerIdx,
    selectedConnectionUri,
    setSelectedConnectionUri,
    testingTrakt,
    setTestingTrakt,
    traktStatus,
    setTraktStatus,
    traktLogin,
    setTraktLogin,
    scrobbles,
    setScrobbles,
    ombiRequests,
    setOmbiRequests,
    loadingScrobbles,
    setLoadingScrobbles,
    loadingOmbi,
    setLoadingOmbi,
    testingPlexWebhook,
    setTestingPlexWebhook,
    testingOmbiWebhook,
    setTestingOmbiWebhook,
    copiedPlexWebhook,
    setCopiedPlexWebhook,
    copiedOmbiWebhook,
    setCopiedOmbiWebhook,
    testingChannel,
    setTestingChannel,
    notifyStatus,
    setNotifyStatus,
    regexTestStr,
    setRegexTestStr,
    regexResult,
    setRegexResult,
    evaluatingRegex,
    setEvaluatingRegex,
    testClassifyName,
    setTestClassifyName,
    testClassifyTracker,
    setTestClassifyTracker,
    testClassifyNode,
    setTestClassifyNode,
    testClassifyHash,
    setTestClassifyHash,
    classifyResult,
    setClassifyResult,
    testingClassify,
    setTestingClassify,
    nodeForMediaOverride,
    setNodeForMediaOverride,
    scriptFormat,
    setScriptFormat,
    copiedCurl,
    setCopiedCurl,
    embedApiKey,
    setEmbedApiKey,
    embedNode,
    setEmbedNode,
    embedInsecure,
    setEmbedInsecure,
    copiedScript,
    setCopiedScript,
    scriptContent,
    setScriptContent,
    loadingScript,
    setLoadingScript,
    showAddMappingModal,
    setShowAddMappingModal,
    newMappingName,
    setNewMappingName,
    newMappingWatch,
    setNewMappingWatch,
    newMappingPost,
    setNewMappingPost,
    newMappingMediaType,
    setNewMappingMediaType,
    newMappingSettle,
    setNewMappingSettle,
    newMappingDeleteSource,
    setNewMappingDeleteSource,
    can,
    appVersion,
    editingDaemonNode,
    setEditingDaemonNode,
    daemonSession,
    setDaemonSession,
    loadingSession,
    setLoadingSession,
    savingSession,
    setSavingSession,
    testingPort,
    setTestingPort,
    portStatus,
    setPortStatus,
    purging,
    setPurging,
    lastPurge,
    setLastPurge,
    newTokenName,
    setNewTokenName,
    newTokenScope,
    setNewTokenScope,
    newRawToken,
    setNewRawToken,
    backupPass,
    setBackupPass,
    restoreBundle,
    setRestoreBundle,
    restorePass,
    setRestorePass,
    offsiteBackupRunning,
    setOffsiteBackupRunning,
    usersList,
    setUsersList,
    newUserUsername,
    setNewUserUsername,
    newUserPassword,
    setNewUserPassword,
    newUserRole,
    setNewUserRole,
    loadHookScript,
    loadData,
    handleSave,
    handleTestPlex,
    handleRefreshPlex,
    handleConnectPlexAccount,
    handleAddDiscoveredServer,
    handleTestTrakt,
    handleConnectTrakt,
    loadScrobbles,
    loadOmbiRequests,
    handleTestPlexWebhook,
    handleTestOmbiWebhook,
    handleTestNotification,
    defaultChannelFor,
    CHANNEL_LABELS,
    CATEGORY_LABELS,
    handleTestRegex,
    handleRunClassifySimulator,
    openDaemonModal,
    handleSaveDaemonSession,
    handleTestPort,
    handleExportBackup,
    handleRestoreBackup,
    handleCreateToken,
    handleDeleteToken,
  };
}

export type SettingsState = ReturnType<typeof useSettingsState>;
