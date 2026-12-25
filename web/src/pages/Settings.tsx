import React from 'react';
import { ShieldBan, Server, FolderSync, Tv, Film, Bell, Sliders, Key, Shield, Save,   CheckCircle2, XCircle, X, Cpu, Boxes, Users } from 'lucide-react';
import { updateNodeBlocklist } from '../services/api';
import { notify } from '../context/ToastContext';
import { useSettingsState, type SettingsGuide } from './settings/state';
export type { SettingsTab, SettingsGuide } from './settings/state';

// One file per tab, loaded when the tab is first opened.
const NodesTab = React.lazy(() => import('./settings/NodesTab'));
const ArrTab = React.lazy(() => import('./settings/ArrTab'));
const ZonesTab = React.lazy(() => import('./settings/ZonesTab'));
const SyncTab = React.lazy(() => import('./settings/SyncTab'));
const PlexTraktTab = React.lazy(() => import('./settings/PlexTraktTab'));
const NotifyTab = React.lazy(() => import('./settings/NotifyTab'));
const RulesTab = React.lazy(() => import('./settings/RulesTab'));
const SystemTab = React.lazy(() => import('./settings/SystemTab'));
const TokensTab = React.lazy(() => import('./settings/TokensTab'));
const UsersSsoTab = React.lazy(() => import('./settings/UsersSsoTab'));
const BlocklistsTab = React.lazy(() => import('./settings/BlocklistsTab'));
const BackupTab = React.lazy(() => import('./settings/BackupTab'));

const TabLoading: React.FC = () => <div className="p-6 text-sm text-slate-500">Loading…</div>;

export const Settings: React.FC<{ guide?: SettingsGuide }> = ({ guide }) => {
  const s = useSettingsState(guide);
  const {
    tab,
    setTab,
    config,
    loading,
    loadError,
    saving,
    statusMsg,
    can,
    appVersion,
    editingDaemonNode,
    setEditingDaemonNode,
    daemonSession,
    setDaemonSession,
    loadingSession,
    savingSession,
    testingPort,
    portStatus,
    loadData,
    handleSave,
    handleSaveDaemonSession,
    handleTestPort,
  } = s;

  if (loading) {
    return <div className="p-8 text-slate-400">Loading settings...</div>;
  }

  if (loadError || !config) {
    return (
      <div className="p-8">
        <div className="max-w-md rounded-xl border border-rose-800/50 bg-rose-950/30 p-6">
          <p className="text-sm font-semibold text-rose-300">Couldn't load settings</p>
          <p className="mt-1 text-sm text-rose-400/90">{loadError || 'Unknown error'}</p>
          <button
            onClick={loadData}
            className="mt-4 rounded-lg bg-rose-600 px-4 py-2 text-sm font-semibold text-white hover:bg-rose-500"
          >
            Retry
          </button>
        </div>
      </div>
    );
  }

  return (
    <div className={guide ? 'space-y-6' : 'flex-1 overflow-auto p-8 space-y-6'}>
      {!guide && (
      <div className="flex items-center justify-between">
        <div>
          <div className="flex items-center space-x-2.5">
            <h1 className="text-2xl font-bold text-slate-100">Conduit Application Settings</h1>
            <span className="rounded bg-slate-800 px-2 py-0.5 text-xs font-bold font-mono text-sky-400 border border-slate-700">
              v{appVersion}
            </span>
          </div>
          <p className="text-sm text-slate-400 mt-1">Manage ecosystem nodes, media sync paths, automation pipelines, and vault.</p>
        </div>
        <div className="flex items-center space-x-2">
        <button
          onClick={() => {
            window.history.pushState(null, '', '/setup');
            window.dispatchEvent(new PopStateEvent('popstate'));
          }}
          className="rounded-xl border border-slate-700 px-4 py-2 text-sm font-semibold text-slate-300 hover:bg-slate-800 transition-colors"
          title="Walk through fetchers, Arr apps, routing, Plex, notifications and webhook addresses step by step"
        >
          Setup guide
        </button>
        <button
          onClick={handleSave}
          disabled={saving}
          className="flex items-center space-x-2 rounded-xl bg-brand-600 px-5 py-2 text-sm font-semibold text-white shadow-lg shadow-brand-500/20 hover:bg-brand-500 disabled:opacity-50 transition-colors"
        >
          <Save className="h-4 w-4" />
          <span>{saving ? 'Saving...' : 'Save Changes'}</span>
        </button>
        </div>
      </div>
      )}

      {statusMsg && (
        <div className="rounded-xl bg-emerald-500/10 border border-emerald-500/20 p-3 text-sm text-emerald-400">
          {statusMsg}
        </div>
      )}

      {/* Tabs */}
      {!guide && (
      <div className="flex space-x-2 border-b border-slate-800 pb-2 overflow-x-auto">
        {[
          { id: 'nodes', label: 'Retrievers', icon: Server },
          { id: 'arr', label: 'Arr Stack', icon: Tv },
          { id: 'zones', label: 'Zones', icon: Boxes },
          { id: 'sync', label: 'Node Media Routing', icon: FolderSync },
          { id: 'plex_trakt', label: 'Plex & Trakt', icon: Film },
          { id: 'notify', label: 'Notifications', icon: Bell },
          { id: 'rules', label: 'Rules & Pipeline', icon: Sliders },
          { id: 'blocklists', label: 'Blocklists', icon: ShieldBan },
          { id: 'system', label: 'System & Network', icon: Cpu },
          { id: 'tokens', label: 'API Tokens', icon: Key },
          { id: 'users_sso', label: 'Users & SSO', icon: Users },
          { id: 'backup', label: 'Vault & Backup', icon: Shield },
        ].map((t) => {
          const Icon = t.icon;
          const active = tab === t.id;
          return (
            <button
              key={t.id}
              onClick={() => setTab(t.id as any)}
              className={`flex items-center space-x-2 rounded-lg px-3.5 py-2 text-sm font-semibold transition-colors shrink-0 ${
                active ? 'bg-brand-600 text-white' : 'text-slate-400 hover:bg-slate-800 hover:text-slate-200'
              }`}
            >
              <Icon className="h-4 w-4" />
              <span>{t.label}</span>
            </button>
          );
        })}
      </div>
      )}

      {/* Tab 1: Retrievers */}
      {tab === 'nodes' && (
        <React.Suspense fallback={<TabLoading />}>
          <NodesTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Tab 2: Arr Stack (Sonarr / Radarr / Lidarr instances) */}
      {tab === 'arr' && (
        <React.Suspense fallback={<TabLoading />}>
          <ArrTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Tab: Multi-Tenant Zones (independent Sonarr/Radarr/Lidarr + Plex/fetcher groupings) */}
      {tab === 'zones' && (
        <React.Suspense fallback={<TabLoading />}>
          <ZonesTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Tab 3: File Sync & Media Routing Hub */}
      {tab === 'sync' && (
        <React.Suspense fallback={<TabLoading />}>
          <SyncTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Tab 4: Plex & Trakt Integrations */}
      {tab === 'plex_trakt' && (
        <React.Suspense fallback={<TabLoading />}>
          <PlexTraktTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Tab 5: Notifications */}
      {tab === 'notify' && (
        <React.Suspense fallback={<TabLoading />}>
          <NotifyTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Tab 6: Rules & Pipeline */}
      {tab === 'rules' && (
        <React.Suspense fallback={<TabLoading />}>
          <RulesTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Blocklists for every fetcher */}
      {tab === 'blocklists' && (
        <React.Suspense fallback={<TabLoading />}>
          <BlocklistsTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Tab 7: System & Networking */}
      {tab === 'system' && (
        <React.Suspense fallback={<TabLoading />}>
          <SystemTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Tab 8: API Tokens */}
      {tab === 'tokens' && (
        <React.Suspense fallback={<TabLoading />}>
          <TokensTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Tab 8b: Users & OIDC/SSO */}
      {tab === 'users_sso' && (
        <React.Suspense fallback={<TabLoading />}>
          <UsersSsoTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Tab 9: Backup & Vault */}
      {tab === 'backup' && (
        <React.Suspense fallback={<TabLoading />}>
          <BackupTab s={s} config={config} />
        </React.Suspense>
      )}

      {/* Embedded Transmission Daemon Options Modal */}
      {editingDaemonNode && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 backdrop-blur-sm p-4">
          <div className="w-full max-w-2xl rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl space-y-5 animate-in zoom-in-95">
            <div className="flex items-center justify-between border-b border-slate-800 pb-3">
              <h3 className="text-base font-bold text-slate-100 flex items-center space-x-2">
                <Sliders className="h-5 w-5 text-brand-400" />
                <span>Fetcher Daemon RPC Options: {editingDaemonNode}</span>
              </h3>
              <button
                onClick={() => setEditingDaemonNode(null)}
                className="rounded p-1 text-slate-400 hover:text-white"
              >
                <X className="h-5 w-5" />
              </button>
            </div>

            {loadingSession ? (
              <div className="py-8 text-center text-slate-400">Loading daemon settings...</div>
            ) : !daemonSession ? (
              <div className="rounded-xl bg-rose-500/10 border border-rose-500/20 p-4 text-sm text-rose-400">
                Could not connect to fetcher daemon on "{editingDaemonNode}". Verify host and port.
              </div>
            ) : (
              <div className="space-y-4 max-h-[70vh] overflow-y-auto pr-1">
                {/* Download Directory */}
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Default Download Directory
                  </label>
                  <input
                    type="text"
                    value={daemonSession['download-dir']}
                    onChange={(e) => setDaemonSession({ ...daemonSession, 'download-dir': e.target.value })}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  />
                </div>

                {/* Speed limits */}
                <div className="grid grid-cols-2 gap-4 rounded-xl border border-slate-800 bg-slate-800/30 p-4">
                  <div className="space-y-2">
                    <label className="flex items-center space-x-2 text-xs font-semibold text-slate-300">
                      <input
                        type="checkbox"
                        checked={daemonSession['speed-limit-down-enabled']}
                        onChange={(e) => setDaemonSession({ ...daemonSession, 'speed-limit-down-enabled': e.target.checked })}
                        className="rounded border-slate-700 bg-slate-800 text-brand-600"
                      />
                      <span>Limit Download (KB/s)</span>
                    </label>
                    <input
                      type="number"
                      value={daemonSession['speed-limit-down']}
                      onChange={(e) => setDaemonSession({ ...daemonSession, 'speed-limit-down': e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-3 text-sm text-slate-200"
                    />
                  </div>

                  <div className="space-y-2">
                    <label className="flex items-center space-x-2 text-xs font-semibold text-slate-300">
                      <input
                        type="checkbox"
                        checked={daemonSession['speed-limit-up-enabled']}
                        onChange={(e) => setDaemonSession({ ...daemonSession, 'speed-limit-up-enabled': e.target.checked })}
                        className="rounded border-slate-700 bg-slate-800 text-brand-600"
                      />
                      <span>Limit Upload (KB/s)</span>
                    </label>
                    <input
                      type="number"
                      value={daemonSession['speed-limit-up']}
                      onChange={(e) => setDaemonSession({ ...daemonSession, 'speed-limit-up': e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-3 text-sm text-slate-200"
                    />
                  </div>
                </div>

                {/* Alternate Speed Limits */}
                <div className="rounded-xl border border-slate-800 bg-slate-800/30 p-4 space-y-3">
                  <label className="flex items-center space-x-2 text-xs font-semibold text-amber-400">
                    <input
                      type="checkbox"
                      checked={daemonSession['alt-speed-enabled']}
                      onChange={(e) => setDaemonSession({ ...daemonSession, 'alt-speed-enabled': e.target.checked })}
                      className="rounded border-slate-700 bg-slate-800 text-brand-600"
                    />
                    <span>Alternate Speed Limits (Turtle Mode)</span>
                  </label>

                  <div className="grid grid-cols-2 gap-4">
                    <div>
                      <label className="block text-[11px] text-slate-400 mb-1">Alt Down (KB/s)</label>
                      <input
                        type="number"
                        value={daemonSession['alt-speed-down']}
                        onChange={(e) => setDaemonSession({ ...daemonSession, 'alt-speed-down': e.target.value })}
                        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-3 text-sm text-slate-200"
                      />
                    </div>
                    <div>
                      <label className="block text-[11px] text-slate-400 mb-1">Alt Up (KB/s)</label>
                      <input
                        type="number"
                        value={daemonSession['alt-speed-up']}
                        onChange={(e) => setDaemonSession({ ...daemonSession, 'alt-speed-up': e.target.value })}
                        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-3 text-sm text-slate-200"
                      />
                    </div>
                  </div>
                </div>

                {/* Peer Port & Test */}
                <div className="rounded-xl border border-slate-800 bg-slate-800/30 p-4 space-y-3">
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider">
                    Peer Listening Port
                  </label>
                  <div className="flex items-center space-x-3">
                    <input
                      type="number"
                      value={daemonSession['peer-port']}
                      onChange={(e) => setDaemonSession({ ...daemonSession, 'peer-port': e.target.value })}
                      className="w-32 rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200"
                    />
                    <button
                      type="button"
                      onClick={handleTestPort}
                      disabled={testingPort || !can(editingDaemonNode, 'test_port')}
                      title={can(editingDaemonNode, 'test_port') ? undefined : "This node's daemon cannot test its port"}
                      className="rounded-lg bg-slate-800 px-4 py-1.5 text-xs font-semibold text-sky-400 hover:bg-slate-700 disabled:opacity-40 disabled:cursor-not-allowed"
                    >
                      {testingPort ? 'Testing...' : 'Test Peer Port'}
                    </button>
                    {portStatus !== null && (
                      <div className="flex items-center space-x-1.5 text-xs font-semibold">
                        {portStatus ? (
                          <span className="text-emerald-400 flex items-center space-x-1">
                            <CheckCircle2 className="h-4 w-4" />
                            <span>Port Open</span>
                          </span>
                        ) : (
                          <span className="text-rose-400 flex items-center space-x-1">
                            <XCircle className="h-4 w-4" />
                            <span>Port Closed</span>
                          </span>
                        )}
                      </div>
                    )}
                  </div>
                </div>

                {/* IP Blocklist Settings */}
                <div className="rounded-xl border border-slate-800 bg-slate-800/30 p-4 space-y-3">
                  <div className="flex items-center justify-between">
                    <label className="flex items-center space-x-2 text-xs font-semibold text-sky-400">
                      <input
                        type="checkbox"
                        checked={daemonSession['blocklist-enabled']}
                        onChange={(e) => setDaemonSession({ ...daemonSession, 'blocklist-enabled': e.target.checked })}
                        className="rounded border-slate-700 bg-slate-800 text-brand-600"
                      />
                      <span>Enable IP Blocklist</span>
                    </label>
                    <button
                      type="button"
                      onClick={async () => {
                        if (!editingDaemonNode) return;
                        try {
                          const res = await updateNodeBlocklist(editingDaemonNode);
                          notify(`🛡️ ${res.message}`);
                        } catch (err: any) {
                          notify(`Blocklist update failed: ${err.message}`);
                        }
                      }}
                      disabled={!can(editingDaemonNode, 'blocklist_update')}
                      title={can(editingDaemonNode, 'blocklist_update') ? undefined : "This node's daemon has no blocklist to update"}
                      className="px-3 py-1 rounded bg-slate-800 text-xs font-semibold text-slate-200 hover:bg-slate-700 hover:text-brand-400 transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
                    >
                      Update Blocklist Now
                    </button>
                  </div>

                  <div>
                    <label className="block text-[11px] text-slate-400 mb-1">Blocklist URL (.bin or .gz list)</label>
                    <input
                      type="text"
                      placeholder="e.g. http://list.iblocklist.com/?list=bt_level1&fileformat=p2p&archiveformat=gz"
                      value={daemonSession['blocklist-url'] || ''}
                      onChange={(e) => setDaemonSession({ ...daemonSession, 'blocklist-url': e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-xs text-slate-200 font-mono focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                </div>

                {/* Modal Footer */}
                <div className="flex items-center justify-end space-x-3 pt-3 border-t border-slate-800">
                  <button
                    type="button"
                    onClick={() => setEditingDaemonNode(null)}
                    className="rounded-lg px-4 py-2 text-sm text-slate-400 hover:bg-slate-800"
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    onClick={handleSaveDaemonSession}
                    disabled={savingSession}
                    className="rounded-lg bg-brand-600 px-5 py-2 text-sm font-semibold text-white hover:bg-brand-500 disabled:opacity-50"
                  >
                    {savingSession ? 'Applying...' : 'Apply Changes'}
                  </button>
                </div>
              </div>
            )}
          </div>
        </div>
      )}

      {guide && (
        <div className="sticky bottom-0 flex items-center justify-between rounded-xl border border-slate-800 bg-slate-900/95 p-3 backdrop-blur">
          <button
            type="button"
            onClick={guide.onBack}
            disabled={!guide.onBack}
            className="rounded-lg px-4 py-2 text-sm font-semibold text-slate-400 hover:bg-slate-800 hover:text-slate-200 disabled:invisible"
          >
            Back
          </button>
          <div className="flex items-center space-x-2">
            <button type="button" onClick={guide.onNext} className="rounded-lg px-4 py-2 text-sm font-semibold text-slate-400 hover:bg-slate-800 hover:text-slate-200">
              Skip
            </button>
            <button
              type="button"
              disabled={saving}
              onClick={async () => {
                if (await handleSave()) guide.onNext();
              }}
              className="flex items-center space-x-2 rounded-lg bg-brand-600 px-4 py-2 text-sm font-semibold text-white hover:bg-brand-500 disabled:opacity-50"
            >
              <Save className="h-4 w-4" />
              <span>{saving ? 'Saving...' : 'Save & continue'}</span>
            </button>
          </div>
        </div>
      )}
    </div>
  );
};
