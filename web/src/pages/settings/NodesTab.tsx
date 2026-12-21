import { Sliders, Plus, Trash2,  Zap } from 'lucide-react';
import type { AppConfig } from '../../types';
import type { SettingsState } from './state';
import { DEFAULT_TRACKER_CB_CONFIG } from './state';

/** Settings → the "nodes" tab. */
export default function NodesTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const {
    setTab,
    newNodeName,
    setNewNodeName,
    setConfig,
    openDaemonModal,
  } = s;
  return (
    <>
      <div className="space-y-6">
        <div className="flex items-center justify-between">
          <h2 className="text-lg font-bold text-slate-200">Retriever Instances</h2>
          <form
            className="flex items-center space-x-2"
            onSubmit={(e) => {
              e.preventDefault();
              const name = newNodeName.trim();
              if (!name || config.nodes[name]) return;
              setConfig({
                ...config,
                nodes: {
                  ...config.nodes,
                  [name]: {
                    name,
                    host: 'localhost',
                    port: 9091,
                    rpc_path: '/transmission/rpc',
                    use_ssl: false,
                    enabled: true,
                    fetcher_only: false,
                    auto_purge_enabled: true,
                  },
                },
              });
              setNewNodeName('');
            }}
          >
            <input
              value={newNodeName}
              onChange={(e) => setNewNodeName(e.target.value)}
              placeholder="New daemon name, e.g. seedbox"
              aria-label="New daemon name"
              className="w-56 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs text-slate-200 placeholder-slate-500 focus:border-brand-500 focus:outline-none"
            />
            <button
              type="submit"
              disabled={!newNodeName.trim() || !!config.nodes[newNodeName.trim()]}
              title={config.nodes[newNodeName.trim()] ? 'A daemon with that name already exists' : undefined}
              className="flex items-center space-x-1.5 rounded-lg bg-slate-800 px-3 py-1.5 text-xs font-semibold text-brand-400 hover:bg-slate-700 disabled:opacity-50"
            >
              <Plus className="h-4 w-4" />
              <span>Add Node</span>
            </button>
          </form>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
          {Object.entries(config.nodes).map(([name, node]) => (
            <div key={name} className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5 space-y-4">
              <div className="flex items-center justify-between border-b border-slate-800 pb-3">
                <div className="flex items-center space-x-2">
                  <span className="font-bold text-base text-slate-100">{name}</span>
                  <button
                    onClick={() => openDaemonModal(name)}
                    className="rounded-md bg-brand-500/10 px-2 py-0.5 text-xs font-semibold text-brand-400 border border-brand-500/20 hover:bg-brand-500/20 transition-colors flex items-center space-x-1"
                  >
                    <Sliders className="h-3 w-3" />
                    <span>Configure Daemon RPC</span>
                  </button>
                </div>
                <div className="flex items-center space-x-3">
                  <label className="flex items-center space-x-1.5 text-xs text-slate-300">
                    <input
                      type="checkbox"
                      checked={node.enabled}
                      onChange={(e) => {
                        setConfig({
                          ...config,
                          nodes: {
                            ...config.nodes,
                            [name]: { ...node, enabled: e.target.checked },
                          },
                        });
                      }}
                      className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <span>Enabled</span>
                  </label>
                  <button
                    onClick={() => {
                      const next = { ...config.nodes };
                      delete next[name];
                      setConfig({ ...config, nodes: next });
                    }}
                    className="text-rose-400 hover:text-rose-300 p-1"
                  >
                    <Trash2 className="h-4 w-4" />
                  </button>
                </div>
              </div>

              <div className="grid grid-cols-3 gap-3">
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Daemon Type</label>
                  <select
                    value={node.client_type || 'transmission'}
                    onChange={(e) => {
                      const nextType = e.target.value as 'transmission' | 'qbittorrent' | 'deluge' | 'synapse';
                      const knownDefaultPorts = [9091, 8080, 8112, 50051];
                      let defaultPort = node.port;
                      let defaultRpc: string;
                      if (nextType === 'qbittorrent') {
                        if (knownDefaultPorts.includes(defaultPort)) defaultPort = 8080;
                        defaultRpc = '/api/v2';
                      } else if (nextType === 'deluge') {
                        if (knownDefaultPorts.includes(defaultPort)) defaultPort = 8112;
                        defaultRpc = '/json';
                      } else if (nextType === 'synapse') {
                        // gRPC, not a path-addressed HTTP RPC endpoint — rpc_path doesn't apply.
                        if (knownDefaultPorts.includes(defaultPort)) defaultPort = 50051;
                        defaultRpc = '';
                      } else {
                        if (knownDefaultPorts.includes(defaultPort)) defaultPort = 9091;
                        defaultRpc = '/transmission/rpc';
                      }
                      setConfig({
                        ...config,
                        nodes: {
                          ...config.nodes,
                          [name]: { ...node, client_type: nextType, port: defaultPort, rpc_path: defaultRpc },
                        },
                      });
                    }}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  >
                    <option value="transmission">Transmission</option>
                    <option value="qbittorrent">qBittorrent (Web v2)</option>
                    <option value="deluge">Deluge (Web RPC)</option>
                    <option value="synapse">Synapse (gRPC)</option>
                  </select>
                </div>
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Host</label>
                  <input
                    type="text"
                    value={node.host}
                    onChange={(e) => {
                      setConfig({
                        ...config,
                        nodes: { ...config.nodes, [name]: { ...node, host: e.target.value } },
                      });
                    }}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Port</label>
                  <input
                    type="number"
                    value={node.port}
                    onChange={(e) => {
                      setConfig({
                        ...config,
                        nodes: { ...config.nodes, [name]: { ...node, port: Number(e.target.value) } },
                      });
                    }}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  />
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div className={node.client_type === 'synapse' ? 'opacity-40' : ''}>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">RPC Username</label>
                  <input
                    type="text"
                    disabled={node.client_type === 'synapse'}
                    placeholder={node.client_type === 'synapse' ? 'Not used by Synapse' : ''}
                    value={node.username || ''}
                    onChange={(e) => {
                      setConfig({
                        ...config,
                        nodes: { ...config.nodes, [name]: { ...node, username: e.target.value || undefined } },
                      });
                    }}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none disabled:cursor-not-allowed"
                  />
                </div>
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    {node.client_type === 'synapse' ? 'Auth Token (optional)' : 'RPC Password'}
                  </label>
                  <input
                    type="password"
                    placeholder={node.client_type === 'synapse' ? 'Matches [rpc].auth_token in synapse.toml, if set' : ''}
                    value={node.password || ''}
                    onChange={(e) => {
                      setConfig({
                        ...config,
                        nodes: { ...config.nodes, [name]: { ...node, password: e.target.value || undefined } },
                      });
                    }}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  />
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-x-6 gap-y-2 text-xs text-slate-300">
                <label className="flex items-center space-x-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={!!node.use_ssl}
                    onChange={(e) =>
                      setConfig({ ...config, nodes: { ...config.nodes, [name]: { ...node, use_ssl: e.target.checked } } })
                    }
                    className="rounded border-slate-600 bg-slate-800"
                  />
                  <span>Use HTTPS</span>
                </label>
                {node.use_ssl && (
                  <label
                    className="flex items-center space-x-2 cursor-pointer"
                    title="Turn off only for a self-signed certificate on your own network"
                  >
                    <input
                      type="checkbox"
                      checked={node.verify_tls !== false}
                      onChange={(e) =>
                        setConfig({ ...config, nodes: { ...config.nodes, [name]: { ...node, verify_tls: e.target.checked } } })
                      }
                      className="rounded border-slate-600 bg-slate-800"
                    />
                    <span>Check the certificate</span>
                  </label>
                )}
                {node.use_ssl && node.client_type === 'synapse' && (
                  <span className="text-slate-500">Needs Synapse 2.3 or newer with a TLS certificate set.</span>
                )}
              </div>

              <div className="rounded-xl border border-slate-800/80 bg-slate-800/30 px-3.5 py-2.5 flex items-center justify-between text-xs text-slate-400">
                <div className="flex items-center space-x-2">
                  <span className="text-brand-400 font-semibold">📁 Queue Routing:</span>
                  <span>Intake staging directories for this node are managed centrally under <strong>Media Routing Hub & Overrides</strong>.</span>
                </div>
                <button
                  type="button"
                  onClick={() => setTab('sync')}
                  className="text-brand-400 hover:text-brand-300 font-semibold underline shrink-0 ml-2"
                >
                  Configure Overrides &rarr;
                </button>
              </div>
            </div>
          ))}
        </div>

        {/* Tracker Circuit Breaker Configuration — moved here from System & Network since it's
            specific to Retrievers (Transmission nodes), not general system/networking config. */}
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
          <div className="flex items-center justify-between">
            <div className="space-y-0.5">
              <h3 className="text-sm font-bold text-slate-200 flex items-center space-x-2">
                <Zap className="h-4 w-4 text-amber-400" />
                <span>Tracker Circuit Breaker & Swarm Pressure Relief</span>
              </h3>
              <p className="text-xs text-slate-400">
                Automatically pauses torrent swarms on unreachable trackers while keeping a single active canary probe running to monitor recovery.
              </p>
            </div>
            <label className="relative inline-flex cursor-pointer items-center">
              <input
                type="checkbox"
                checked={config.tracker_circuit_breaker?.enabled ?? true}
                onChange={(e) => {
                  const currentCb = config.tracker_circuit_breaker ?? DEFAULT_TRACKER_CB_CONFIG;
                  setConfig({
                    ...config,
                    tracker_circuit_breaker: { ...currentCb, enabled: e.target.checked },
                  });
                }}
                className="peer sr-only"
              />
              <div className="peer h-6 w-11 rounded-full bg-slate-700 after:absolute after:top-[2px] after:left-[2px] after:h-5 after:w-5 after:rounded-full after:bg-white after:transition-all after:content-[''] peer-checked:bg-amber-600 peer-checked:after:translate-x-full"></div>
            </label>
          </div>

          {(config.tracker_circuit_breaker?.enabled ?? true) && (
            <div className="space-y-4 pt-2">
              <div className="grid grid-cols-2 gap-4">
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Failure Ratio Threshold (%)
                  </label>
                  <div className="flex items-center space-x-3">
                    <input
                      type="range"
                      min="10"
                      max="100"
                      step="5"
                      value={Math.round((config.tracker_circuit_breaker?.failure_ratio_threshold ?? 0.50) * 100)}
                      onChange={(e) => {
                        const currentCb = config.tracker_circuit_breaker ?? DEFAULT_TRACKER_CB_CONFIG;
                        setConfig({
                          ...config,
                          tracker_circuit_breaker: { ...currentCb, failure_ratio_threshold: Number(e.target.value) / 100 },
                        });
                      }}
                      className="w-full h-2 bg-slate-700 rounded-lg appearance-none cursor-pointer accent-amber-500"
                    />
                    <span className="text-sm font-bold font-mono text-amber-400 min-w-[45px]">
                      {Math.round((config.tracker_circuit_breaker?.failure_ratio_threshold ?? 0.50) * 100)}%
                    </span>
                  </div>
                  <span className="text-[11px] text-slate-500 mt-1 block">
                    Percentage of swarms that must fail announce before tripping breaker (e.g. 50%).
                  </span>
                </div>

                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Minimum Failing Swarms
                  </label>
                  <input
                    type="number"
                    min="1"
                    max="100"
                    value={config.tracker_circuit_breaker?.min_failures ?? 3}
                    onChange={(e) => {
                      const currentCb = config.tracker_circuit_breaker ?? DEFAULT_TRACKER_CB_CONFIG;
                      setConfig({
                        ...config,
                        tracker_circuit_breaker: { ...currentCb, min_failures: Math.max(1, Number(e.target.value)) },
                      });
                    }}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-amber-500 focus:outline-none font-mono"
                  />
                  <span className="text-[11px] text-slate-500 mt-1 block">
                    Minimum number of torrents failing before breaker can trip (default: 3).
                  </span>
                </div>
              </div>

              <div className="grid grid-cols-2 gap-4">
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Stuck-Open Timeout Ceiling (Hours)
                  </label>
                  <input
                    type="number"
                    min="1"
                    max="48"
                    value={Math.round((config.tracker_circuit_breaker?.max_tripped_secs ?? 21600) / 3600)}
                    onChange={(e) => {
                      const currentCb = config.tracker_circuit_breaker ?? DEFAULT_TRACKER_CB_CONFIG;
                      setConfig({
                        ...config,
                        tracker_circuit_breaker: { ...currentCb, max_tripped_secs: Math.max(1, Number(e.target.value)) * 3600 },
                      });
                    }}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-amber-500 focus:outline-none font-mono"
                  />
                  <span className="text-[11px] text-slate-500 mt-1 block">
                    Forces breaker recovery if canary announce state is lost (default: 6h).
                  </span>
                </div>

                <div className="flex items-center space-x-4 pt-4">
                  <label className="flex items-center space-x-2 text-xs text-slate-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.tracker_circuit_breaker?.auto_resume_on_recovery ?? true}
                      onChange={(e) => {
                        const currentCb = config.tracker_circuit_breaker ?? DEFAULT_TRACKER_CB_CONFIG;
                        setConfig({
                          ...config,
                          tracker_circuit_breaker: { ...currentCb, auto_resume_on_recovery: e.target.checked },
                        });
                      }}
                      className="rounded border-slate-700 bg-slate-800 text-amber-500 focus:ring-amber-500"
                    />
                    <span>Auto-resume all on recovery</span>
                  </label>
                  <label className="flex items-center space-x-2 text-xs text-slate-300 cursor-pointer" title="When off, a tripped tracker stays tripped until its cooldown fully elapses — no canary probe request is sent to test recovery early.">
                    <input
                      type="checkbox"
                      checked={config.tracker_circuit_breaker?.canary_probe_enabled ?? true}
                      onChange={(e) => {
                        const currentCb = config.tracker_circuit_breaker ?? DEFAULT_TRACKER_CB_CONFIG;
                        setConfig({
                          ...config,
                          tracker_circuit_breaker: { ...currentCb, canary_probe_enabled: e.target.checked },
                        });
                      }}
                      className="rounded border-slate-700 bg-slate-800 text-amber-500 focus:ring-amber-500"
                    />
                    <span>Canary probe recovery</span>
                  </label>
                </div>
              </div>

              <div className="grid grid-cols-3 gap-4 pt-1">
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Initial Backoff (Seconds)
                  </label>
                  <input
                    type="number"
                    min="1"
                    max="3600"
                    value={config.tracker_circuit_breaker?.initial_backoff_secs ?? DEFAULT_TRACKER_CB_CONFIG.initial_backoff_secs}
                    onChange={(e) => {
                      const currentCb = config.tracker_circuit_breaker ?? DEFAULT_TRACKER_CB_CONFIG;
                      setConfig({
                        ...config,
                        tracker_circuit_breaker: { ...currentCb, initial_backoff_secs: Math.max(1, Number(e.target.value)) },
                      });
                    }}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-amber-500 focus:outline-none font-mono"
                  />
                  <span className="text-[11px] text-slate-500 mt-1 block">
                    Cooldown before checking recovery, doubling on relapse (default: 30s).
                  </span>
                </div>

                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Recovery Ramp Window (Seconds)
                  </label>
                  <input
                    type="number"
                    min="1"
                    max="3600"
                    value={config.tracker_circuit_breaker?.recovery_ramp_secs ?? DEFAULT_TRACKER_CB_CONFIG.recovery_ramp_secs}
                    onChange={(e) => {
                      const currentCb = config.tracker_circuit_breaker ?? DEFAULT_TRACKER_CB_CONFIG;
                      setConfig({
                        ...config,
                        tracker_circuit_breaker: { ...currentCb, recovery_ramp_secs: Math.max(1, Number(e.target.value)) },
                      });
                    }}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-amber-500 focus:outline-none font-mono"
                  />
                  <span className="text-[11px] text-slate-500 mt-1 block">
                    How long to stagger resuming paused torrents after a successful canary check (default: 30s).
                  </span>
                </div>

                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Recovery Success Threshold
                  </label>
                  <input
                    type="number"
                    min="1"
                    max="50"
                    value={config.tracker_circuit_breaker?.recovery_success_threshold ?? DEFAULT_TRACKER_CB_CONFIG.recovery_success_threshold}
                    onChange={(e) => {
                      const currentCb = config.tracker_circuit_breaker ?? DEFAULT_TRACKER_CB_CONFIG;
                      setConfig({
                        ...config,
                        tracker_circuit_breaker: { ...currentCb, recovery_success_threshold: Math.max(1, Number(e.target.value)) },
                      });
                    }}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-amber-500 focus:outline-none font-mono"
                  />
                  <span className="text-[11px] text-slate-500 mt-1 block">
                    Consecutive successful canary checks required before declaring healthy (default: 5).
                  </span>
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </>
  );
}
