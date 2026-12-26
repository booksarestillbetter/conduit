import { FolderSync,  Download, Plus, Trash2, CheckCircle2, X, Sparkles, Terminal, Copy, Check, FileCode, HelpCircle } from 'lucide-react';
import FetcherSetupGuide from '../../components/FetcherSetupGuide';
import { RemoteSyncFolderMapping } from '../../types';
import { notify } from '../../context/ToastContext';
import type { AppConfig } from '../../types';
import type { SettingsState } from './state';

/** Settings → the "sync" tab. */
export default function SyncTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const {
    setConfig,
    testClassifyName,
    setTestClassifyName,
    testClassifyTracker,
    setTestClassifyTracker,
    testClassifyNode,
    setTestClassifyNode,
    classifyResult,
    testingClassify,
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
    loadingScript,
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
    handleRunClassifySimulator,
  } = s;
  return (
    <>
      <div className="space-y-8 max-w-5xl">
        <FetcherSetupGuide nodes={config.nodes} />
        {/* Main Staging & Media Routing Card */}
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-6">
          <div className="flex items-center justify-between border-b border-slate-800 pb-3">
            <div className="flex items-center space-x-2.5">
              <div className="rounded-lg bg-emerald-500/10 p-2 text-emerald-400 border border-emerald-500/20">
                <FolderSync className="h-5 w-5" />
              </div>
              <div>
                <h2 className="text-base font-bold text-slate-100">Media Type Classification & Routing Engine</h2>
                <p className="text-xs text-slate-400">
                  Checked in this order: 1) what Sonarr, Radarr or Lidarr grabbed &rarr; 2) the tracker &rarr; 3) the name &rarr; 4) the default type. A fetcher's own folders apply last.
                </p>
              </div>
            </div>
            <label className="flex items-center space-x-2 text-sm text-slate-300">
              <input
                type="checkbox"
                checked={config.queue_routing?.enabled ?? true}
                onChange={(e) => setConfig({
                  ...config,
                  queue_routing: { ...config.queue_routing, enabled: e.target.checked }
                })}
                className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
              />
              <span>Enable Media Routing</span>
            </label>
          </div>

          {/* Global Routing Parameters */}
          <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Post-Staging Command
              </label>
              <input
                type="text"
                value={config.queue_routing?.post_cmd || 'cp -av'}
                onChange={(e) => setConfig({
                  ...config,
                  queue_routing: { ...config.queue_routing, post_cmd: e.target.value }
                })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none font-mono"
              />
              <p className="text-[11px] text-slate-500 mt-1">
                Default: <code className="text-slate-400">cp -av</code> (safe copy). Use <code className="text-slate-400">cp -alv</code> for zero-copy hardlinking if all nodes share one filesystem — avoid on SMB/CIFS mounts (lease collisions). Read live on every hook execution, so changes here apply immediately without re-installing the hook script on any node.
              </p>
            </div>

            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Default Fallback Media Type
              </label>
              <input
                type="text"
                value={config.queue_routing?.default_media_type || 'misc'}
                onChange={(e) => setConfig({
                  ...config,
                  queue_routing: { ...config.queue_routing, default_media_type: e.target.value }
                })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
              />
              <p className="text-[11px] text-slate-500 mt-1">Used if no Arr grab, tracker rule, or regex matches.</p>
            </div>

            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                UHD / 4K Resolution Markers
              </label>
              <input
                type="text"
                value={(config.queue_routing?.uhd_markers || []).join(', ')}
                onChange={(e) => {
                  const markers = e.target.value.split(',').map((s) => s.trim()).filter(Boolean);
                  setConfig({
                    ...config,
                    queue_routing: { ...config.queue_routing, uhd_markers: markers }
                  });
                }}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
              />
              <p className="text-[11px] text-slate-500 mt-1">Promotes matching files (e.g. tv &rarr; tvUHD, movie &rarr; movieUHD).</p>
            </div>
          </div>

          {/* 1. Registered Media Types Table */}
          <div className="space-y-3 pt-2">
            <div className="flex items-center justify-between">
              <div>
                <span className="text-xs font-bold uppercase tracking-wider text-slate-300">
                  1. Registered Media Types & Intake Directories
                </span>
                <p className="text-[11px] text-slate-400">Media categories and default hardlink staging queues across your cluster.</p>
              </div>
              <button
                type="button"
                onClick={() => {
                  const typeId = prompt('Enter new Media Type ID (e.g. anime or books):');
                  if (!typeId) return;
                  const cleanId = typeId.trim().toLowerCase();
                  const currentTypes = config.queue_routing?.media_types || [];
                  if (currentTypes.some((t) => t.id === cleanId)) {
                    notify('Media type ID already exists.');
                    return;
                  }
                  const name = prompt('Enter display label (e.g. Japanese Anime):', cleanId) || cleanId;
                  setConfig({
                    ...config,
                    queue_routing: {
                      ...config.queue_routing,
                      media_types: [
                        ...currentTypes,
                        {
                          id: cleanId,
                          name,
                          default_queue_dir: `/media/queue/${cleanId}Queue/`,
                          uhd_queue_dir: `/media/queue/${cleanId}UHDqueue/`,
                          description: 'Custom media queue',
                        },
                      ],
                    },
                  });
                }}
                className="flex items-center space-x-1 rounded-lg bg-slate-800 px-3 py-1 text-xs font-semibold text-emerald-400 hover:bg-slate-700"
              >
                <Plus className="h-3.5 w-3.5" />
                <span>Add Media Type</span>
              </button>
            </div>

            <div className="overflow-hidden rounded-xl border border-slate-800 bg-slate-800/30">
              <table className="w-full text-left text-xs">
                <thead className="border-b border-slate-800 bg-slate-950/60 text-slate-400">
                  <tr>
                    <th className="p-3 font-semibold w-24">Type ID</th>
                    <th className="p-3 font-semibold w-40">Label</th>
                    <th className="p-3 font-semibold">Standard Queue Folder</th>
                    <th className="p-3 font-semibold">UHD / 4K Queue Folder</th>
                    <th className="p-3 font-semibold w-16 text-right">Action</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-800/60">
                  {(config.queue_routing?.media_types || []).map((mtype, idx) => (
                    <tr key={mtype.id} className="hover:bg-slate-800/20">
                      <td className="p-3 font-mono font-bold text-slate-200">{mtype.id}</td>
                      <td className="p-3">
                        <input
                          type="text"
                          value={mtype.name}
                          onChange={(e) => {
                            const types = [...(config.queue_routing.media_types || [])];
                            types[idx] = { ...types[idx], name: e.target.value };
                            setConfig({
                              ...config,
                              queue_routing: { ...config.queue_routing, media_types: types },
                            });
                          }}
                          className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-2 text-xs text-slate-200 focus:border-brand-500 focus:outline-none"
                        />
                      </td>
                      <td className="p-3">
                        <input
                          type="text"
                          value={mtype.default_queue_dir}
                          onChange={(e) => {
                            const types = [...(config.queue_routing.media_types || [])];
                            types[idx] = { ...types[idx], default_queue_dir: e.target.value };
                            setConfig({
                              ...config,
                              queue_routing: { ...config.queue_routing, media_types: types },
                            });
                          }}
                          className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-2 text-xs text-slate-200 font-mono focus:border-brand-500 focus:outline-none"
                        />
                      </td>
                      <td className="p-3">
                        <input
                          type="text"
                          value={mtype.uhd_queue_dir || ''}
                          placeholder="Optional 4K queue"
                          onChange={(e) => {
                            const types = [...(config.queue_routing.media_types || [])];
                            types[idx] = { ...types[idx], uhd_queue_dir: e.target.value || undefined };
                            setConfig({
                              ...config,
                              queue_routing: { ...config.queue_routing, media_types: types },
                            });
                          }}
                          className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-2 text-xs text-slate-200 font-mono focus:border-brand-500 focus:outline-none"
                        />
                      </td>
                      <td className="p-3 text-right">
                        <button
                          type="button"
                          onClick={() => {
                            const types = (config.queue_routing.media_types || []).filter((_, i) => i !== idx);
                            setConfig({
                              ...config,
                              queue_routing: { ...config.queue_routing, media_types: types },
                            });
                          }}
                          className="text-rose-400 hover:text-rose-300"
                          title="Delete Media Type"
                        >
                          <Trash2 className="h-4 w-4" />
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>

          {/* 2. Centralized Tracker Mapping Rules Table */}
          <div className="space-y-3 pt-4 border-t border-slate-800/80">
            <div className="flex items-center justify-between">
              <div>
                <span className="text-xs font-bold uppercase tracking-wider text-slate-300">
                  2. Centralized Tracker-to-Media-Type Registry
                </span>
                <p className="text-[11px] text-slate-400">
                  Maps tracker announce host patterns to media types when torrents are downloaded outside Sonarr/Radarr.
                </p>
              </div>
              <button
                type="button"
                onClick={() => {
                  const pattern = prompt('Enter Tracker Domain / Wildcard Pattern (e.g. *broadcasthe.net* or *ptp*):');
                  if (!pattern) return;
                  const mediaType = (config.queue_routing?.media_types?.[0]?.id || 'tv');
                  const currentRules = config.queue_routing?.tracker_mappings || [];
                  setConfig({
                    ...config,
                    queue_routing: {
                      ...config.queue_routing,
                      tracker_mappings: [
                        ...currentRules,
                        {
                          id: `rule_${Date.now()}`,
                          pattern: pattern.trim(),
                          media_type: mediaType,
                          priority: 10,
                          comment: 'Custom tracker rule',
                        },
                      ],
                    },
                  });
                }}
                className="flex items-center space-x-1 rounded-lg bg-slate-800 px-3 py-1 text-xs font-semibold text-sky-400 hover:bg-slate-700"
              >
                <Plus className="h-3.5 w-3.5" />
                <span>Add Tracker Rule</span>
              </button>
            </div>

            <div className="overflow-hidden rounded-xl border border-slate-800 bg-slate-800/30">
              <table className="w-full text-left text-xs">
                <thead className="border-b border-slate-800 bg-slate-950/60 text-slate-400">
                  <tr>
                    <th className="p-3 font-semibold">Tracker Host Pattern</th>
                    <th className="p-3 font-semibold w-44">Target Media Type</th>
                    <th className="p-3 font-semibold w-24 text-center">Priority</th>
                    <th className="p-3 font-semibold">Comment / Note</th>
                    <th className="p-3 font-semibold w-16 text-right">Action</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-800/60">
                  {(config.queue_routing?.tracker_mappings || []).map((rule, idx) => (
                    <tr key={rule.id || idx} className="hover:bg-slate-800/20">
                      <td className="p-3">
                        <input
                          type="text"
                          value={rule.pattern}
                          onChange={(e) => {
                            const rules = [...(config.queue_routing.tracker_mappings || [])];
                            rules[idx] = { ...rules[idx], pattern: e.target.value };
                            setConfig({
                              ...config,
                              queue_routing: { ...config.queue_routing, tracker_mappings: rules },
                            });
                          }}
                          className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-2 text-xs text-slate-200 font-mono focus:border-brand-500 focus:outline-none"
                        />
                      </td>
                      <td className="p-3">
                        <select
                          value={rule.media_type}
                          onChange={(e) => {
                            const rules = [...(config.queue_routing.tracker_mappings || [])];
                            rules[idx] = { ...rules[idx], media_type: e.target.value };
                            setConfig({
                              ...config,
                              queue_routing: { ...config.queue_routing, tracker_mappings: rules },
                            });
                          }}
                          className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-2 text-xs text-slate-200 focus:border-brand-500 focus:outline-none"
                        >
                          {(config.queue_routing?.media_types || []).map((mt) => (
                            <option key={mt.id} value={mt.id}>{mt.name} ({mt.id})</option>
                          ))}
                        </select>
                      </td>
                      <td className="p-3 text-center">
                        <input
                          type="number"
                          value={rule.priority}
                          onChange={(e) => {
                            const rules = [...(config.queue_routing.tracker_mappings || [])];
                            rules[idx] = { ...rules[idx], priority: parseInt(e.target.value, 10) || 0 };
                            setConfig({
                              ...config,
                              queue_routing: { ...config.queue_routing, tracker_mappings: rules },
                            });
                          }}
                          className="w-16 text-center rounded-lg border border-slate-700 bg-slate-800 py-1 px-1 text-xs text-slate-200 font-mono focus:border-brand-500 focus:outline-none"
                        />
                      </td>
                      <td className="p-3">
                        <input
                          type="text"
                          value={rule.comment || ''}
                          placeholder="Optional comment"
                          onChange={(e) => {
                            const rules = [...(config.queue_routing.tracker_mappings || [])];
                            rules[idx] = { ...rules[idx], comment: e.target.value || undefined };
                            setConfig({
                              ...config,
                              queue_routing: { ...config.queue_routing, tracker_mappings: rules },
                            });
                          }}
                          className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-2 text-xs text-slate-400 focus:border-brand-500 focus:outline-none"
                        />
                      </td>
                      <td className="p-3 text-right">
                        <button
                          type="button"
                          onClick={() => {
                            const rules = (config.queue_routing.tracker_mappings || []).filter((_, i) => i !== idx);
                            setConfig({
                              ...config,
                              queue_routing: { ...config.queue_routing, tracker_mappings: rules },
                            });
                          }}
                          className="text-rose-400 hover:text-rose-300"
                          title="Delete Rule"
                        >
                          <Trash2 className="h-4 w-4" />
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>

          {/* 3. Per-Node Intake Directory Overrides */}
          <div className="space-y-3 pt-4 border-t border-slate-800/80">
            <div className="flex items-center justify-between">
              <div>
                <span className="text-xs font-bold uppercase tracking-wider text-slate-300">
                  3. Per-Node Media Folder Overrides
                </span>
                <p className="text-[11px] text-slate-400">
                  Customize directory mount points on specific fetcher nodes if they differ from cluster defaults.
                </p>
              </div>
              <div className="flex items-center space-x-2">
                <span className="text-xs text-slate-400">Select Node:</span>
                <select
                  value={nodeForMediaOverride || Object.keys(config.nodes || {})[0] || ''}
                  onChange={(e) => setNodeForMediaOverride(e.target.value)}
                  className="rounded-lg border border-slate-700 bg-slate-800 py-1 px-3 text-xs font-semibold text-slate-200 focus:border-brand-500 focus:outline-none"
                >
                  {Object.entries(config.nodes || {}).map(([key, n]) => (
                    <option key={key} value={key}>{n.name || key}</option>
                  ))}
                </select>
              </div>
            </div>

            {(() => {
              const targetNodeKey = nodeForMediaOverride || Object.keys(config.nodes || {})[0];
              const activeNodeConfig = targetNodeKey ? config.nodes?.[targetNodeKey] : null;
              if (!activeNodeConfig) {
                return <p className="text-xs text-slate-500 italic p-3">No nodes configured.</p>;
              }
              const overrides = activeNodeConfig.media_dir_overrides || {};

              return (
                <div className="overflow-hidden rounded-xl border border-slate-800 bg-slate-800/30 p-4 space-y-3">
                  <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                    {(config.queue_routing?.media_types || []).map((mt) => {
                      const currentOverride = overrides[mt.id] || '';
                      return (
                        <div key={mt.id} className="space-y-1">
                          <label className="flex items-center justify-between text-xs text-slate-300 font-semibold">
                            <span>{mt.name} (<code className="text-brand-400">{mt.id}</code>)</span>
                            <span className="text-[10px] text-slate-500 font-mono truncate max-w-[200px]">Default: {mt.default_queue_dir}</span>
                          </label>
                          <input
                            type="text"
                            value={currentOverride}
                            placeholder={mt.default_queue_dir}
                            onChange={(e) => {
                              const newOverrides = { ...overrides, [mt.id]: e.target.value };
                              if (!e.target.value) delete newOverrides[mt.id];
                              const updatedNodes = { ...config.nodes };
                              updatedNodes[targetNodeKey] = {
                                ...activeNodeConfig,
                                media_dir_overrides: newOverrides,
                              };
                              setConfig({ ...config, nodes: updatedNodes });
                            }}
                            className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-2.5 text-xs text-slate-200 font-mono focus:border-brand-500 focus:outline-none"
                          />
                        </div>
                      );
                    })}
                  </div>
                </div>
              );
            })()}
          </div>
        </div>

        {/* Interactive 4-Tier Routing Classifier Simulator */}
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
          <div className="flex items-center justify-between border-b border-slate-800 pb-3">
            <div className="flex items-center space-x-2">
              <Sparkles className="h-4 w-4 text-brand-400" />
              <h3 className="text-sm font-bold text-slate-100 uppercase tracking-wider">
                Live 4-Tier Pipeline Classifier Simulator
              </h3>
            </div>
            <span className="text-xs text-slate-400">Inspect the exact decision trace and folder resolution</span>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-3">
            <div className="lg:col-span-2">
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Torrent / Release Name
              </label>
              <input
                type="text"
                value={testClassifyName}
                onChange={(e) => setTestClassifyName(e.target.value)}
                placeholder="e.g. Severance.S02E01.2160p.WEB-DL.mkv"
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-xs text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Tracker Host (Optional)
              </label>
              <input
                type="text"
                value={testClassifyTracker}
                onChange={(e) => setTestClassifyTracker(e.target.value)}
                placeholder="e.g. landof.tv or passthepopcorn.me"
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-xs text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Node (Optional)
              </label>
              <input
                type="text"
                value={testClassifyNode}
                onChange={(e) => setTestClassifyNode(e.target.value)}
                placeholder="e.g. seedbox - 4k"
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-xs text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
          </div>

          <div className="flex items-center justify-between pt-1">
            <button
              type="button"
              onClick={handleRunClassifySimulator}
              disabled={testingClassify}
              className="flex items-center space-x-1.5 rounded-lg bg-brand-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-brand-500 disabled:opacity-50"
            >
              <Sparkles className={`h-3.5 w-3.5 ${testingClassify ? 'animate-spin' : ''}`} />
              <span>Simulate 4-Tier Pipeline</span>
            </button>

            {classifyResult && (
              <div className="flex items-center space-x-2 text-xs">
                <span className="text-slate-400">Match Source:</span>
                <span className="rounded bg-sky-500/10 px-2 py-0.5 text-sky-300 font-mono border border-sky-500/20 font-semibold uppercase">
                  {classifyResult.match_source}
                </span>
              </div>
            )}
          </div>

          {classifyResult && (
            <div className="rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-4 space-y-3 text-xs">
              <div className="flex items-center justify-between">
                <div className="flex items-center space-x-2">
                  <CheckCircle2 className="h-4 w-4 text-emerald-400" />
                  <span className="font-bold text-emerald-300">Resolved Media Type & Queue:</span>
                  <span className="rounded bg-emerald-500/20 px-2 py-0.5 font-bold font-mono text-emerald-200">
                    {classifyResult.queue} ({classifyResult.media_type})
                  </span>
                </div>
                <span className="text-slate-300">Notify: <strong>{classifyResult.notify ? 'Yes' : 'No'}</strong></span>
              </div>
              <div className="grid grid-cols-1 md:grid-cols-2 gap-2 pt-1 font-mono text-[11px] text-slate-300">
                <div><strong>Target Intake Folder:</strong> {classifyResult.target_dir}</div>
                <div><strong>Command:</strong> {classifyResult.post_cmd}</div>
              </div>

              {/* Decision Trace Steps */}
              {classifyResult.decision_trace && classifyResult.decision_trace.length > 0 && (
                <div className="pt-2 border-t border-emerald-500/20 space-y-1">
                  <span className="text-[11px] font-bold text-emerald-400 uppercase tracking-wider">Pipeline Decision Trace:</span>
                  <div className="space-y-1 bg-slate-950/80 rounded-lg p-2.5 font-mono text-[11px] text-slate-300 border border-slate-800">
                    {classifyResult.decision_trace.map((step, sIdx) => (
                      <div key={sIdx} className="flex items-start space-x-1.5">
                        <span className="text-emerald-400 font-bold">&rarr;</span>
                        <span>{step}</span>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}
        </div>

        {/* Remote Sync & Resilio Destination Ingestion Watcher (Disabled by default) */}
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-5">
          <div className="flex items-center justify-between border-b border-slate-800 pb-3">
            <div className="flex items-center space-x-2.5">
              <div className="rounded-lg bg-indigo-500/10 p-2 text-indigo-400 border border-indigo-500/20">
                <FolderSync className="h-5 w-5" />
              </div>
              <div>
                <h3 className="text-base font-bold text-slate-100">Remote Resilio Sync & Destination Folder Ingestion Watcher</h3>
                <p className="text-xs text-slate-400">
                  Monitors local destination directories synced from remote seedboxes/fetchers (e.g. via Resilio Sync or Syncthing) and moves completed files into Arr intake queues.
                </p>
              </div>
            </div>
            <label className="flex items-center space-x-2 text-sm text-slate-300">
              <input
                type="checkbox"
                checked={config.file_sync?.enabled ?? false}
                onChange={(e) => setConfig({
                  ...config,
                  file_sync: { ...config.file_sync, enabled: e.target.checked }
                })}
                className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
              />
              <span className="font-semibold">Enable Ingestion Watcher</span>
            </label>
          </div>

          {/* Explanatory Notice */}
          <div className="rounded-xl border border-indigo-500/20 bg-indigo-500/5 p-3.5 text-xs text-indigo-300 space-y-1">
            <div className="font-bold flex items-center space-x-1.5">
              <HelpCircle className="h-4 w-4" />
              <span>How Remote Ingestion Sync Works:</span>
            </div>
            <p className="text-slate-300 leading-relaxed">
              When a remote fetcher node finishes downloading, it copies to its local Resilio Sync folder. Resilio transfers the files across machines to a destination folder on this server. Conduit monitors that destination directory, waits for file write completion (settle time), and automatically hardlinks/moves it into the final <code className="text-indigo-300">post_dir</code> for Sonarr/Radarr library intake.
            </p>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Ingestion Command
              </label>
              <input
                type="text"
                value={config.file_sync?.sync_cmd || 'cp -al'}
                onChange={(e) => setConfig({
                  ...config,
                  file_sync: { ...config.file_sync, sync_cmd: e.target.value }
                })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none font-mono"
              />
              <p className="text-[11px] text-slate-500 mt-1">e.g. <code className="text-slate-400">cp -al</code> (hardlink) or <code className="text-slate-400">mv</code> (move)</p>
            </div>

            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Directory Scan Interval
              </label>
              <div className="flex items-center space-x-2">
                <input
                  type="number"
                  value={config.file_sync?.interval_secs || 30}
                  onChange={(e) => setConfig({
                    ...config,
                    file_sync: { ...config.file_sync, interval_secs: Math.max(10, Number(e.target.value)) }
                  })}
                  className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                />
                <span className="text-xs text-slate-400">sec</span>
              </div>
            </div>

            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Clean Old Staged Files
              </label>
              <div className="flex items-center space-x-2">
                <input
                  type="number"
                  value={config.file_sync?.clean_queue_days || 30}
                  onChange={(e) => setConfig({
                    ...config,
                    file_sync: { ...config.file_sync, clean_queue_days: Number(e.target.value) }
                  })}
                  className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                />
                <span className="text-xs text-slate-400">days</span>
              </div>
            </div>
          </div>

          {/* Folder Mappings Table */}
          <div className="space-y-3 pt-2">
            <div className="flex items-center justify-between">
              <span className="text-xs font-bold uppercase tracking-wider text-slate-400">
                Watched Remote Sync Folders ({config.file_sync?.mappings?.length || 0})
              </span>
              <button
                type="button"
                onClick={() => setShowAddMappingModal(true)}
                className="flex items-center space-x-1 rounded-lg bg-slate-800 px-3 py-1 text-xs font-semibold text-indigo-400 hover:bg-slate-700"
              >
                <Plus className="h-3.5 w-3.5" />
                <span>Add Ingestion Path</span>
              </button>
            </div>

            {(!config.file_sync?.mappings || config.file_sync.mappings.length === 0) ? (
              <div className="rounded-xl border border-slate-800 bg-slate-950/40 p-4 text-center text-xs text-slate-500">
                No remote sync watch directories configured. Click "Add Ingestion Path" above if you use Resilio Sync or Syncthing.
              </div>
            ) : (
              <div className="rounded-xl border border-slate-800 overflow-hidden">
                <table className="w-full text-left text-xs border-collapse">
                  <thead className="bg-slate-950/80 border-b border-slate-800 text-slate-400 font-bold uppercase tracking-wider text-[10px]">
                    <tr>
                      <th className="py-2.5 px-3">Mapping Name</th>
                      <th className="py-2.5 px-3">Incoming Resilio Sync Folder</th>
                      <th className="py-2.5 px-3">Destination Arr Intake Folder</th>
                      <th className="py-2.5 px-3 w-20">Media</th>
                      <th className="py-2.5 px-3 w-20">Settle</th>
                      <th className="py-2.5 px-3 w-12 text-right">Actions</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-slate-800/60 font-mono text-[11px]">
                    {config.file_sync.mappings.map((m, mIdx) => (
                      <tr key={m.id || mIdx} className="hover:bg-slate-800/30">
                        <td className="py-2.5 px-3 font-sans font-semibold text-slate-200">{m.name}</td>
                        <td className="py-2.5 px-3 text-amber-300 truncate max-w-xs">{m.watch_dir}</td>
                        <td className="py-2.5 px-3 text-emerald-300 truncate max-w-xs">{m.post_dir}</td>
                        <td className="py-2.5 px-3 font-sans text-slate-300">{m.media_type}</td>
                        <td className="py-2.5 px-3 text-slate-400">{m.settle_time_secs}s</td>
                        <td className="py-2.5 px-3 text-right">
                          <button
                            type="button"
                            onClick={() => {
                              const next = (config.file_sync.mappings || []).filter((_, i) => i !== mIdx);
                              setConfig({
                                ...config,
                                file_sync: { ...config.file_sync, mappings: next }
                              });
                            }}
                            className="text-rose-400 hover:text-rose-300"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>

          {/* Modal for adding mapping */}
          {showAddMappingModal && (
            <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 backdrop-blur-sm p-4">
              <div className="w-full max-w-lg rounded-2xl border border-slate-800 bg-slate-900 p-6 space-y-4 shadow-2xl">
                <div className="flex items-center justify-between border-b border-slate-800 pb-3">
                  <h3 className="font-bold text-slate-100 text-base">Add Remote Sync Ingestion Path</h3>
                  <button type="button" onClick={() => setShowAddMappingModal(false)} className="text-slate-400 hover:text-slate-200">
                    <X className="h-5 w-5" />
                  </button>
                </div>

                <div className="space-y-3 text-xs">
                  <div>
                    <label className="block font-semibold text-slate-400 uppercase tracking-wider mb-1">Mapping Label</label>
                    <input
                      type="text"
                      value={newMappingName}
                      onChange={(e) => setNewMappingName(e.target.value)}
                      placeholder="e.g. Remote Seedbox TV Ingestion"
                      className="w-full rounded-xl border border-slate-700 bg-slate-800 p-2.5 text-slate-200 font-sans focus:outline-none focus:border-brand-500"
                    />
                  </div>

                  <div>
                    <label className="block font-semibold text-slate-400 uppercase tracking-wider mb-1">
                      Incoming Watch Directory (Resilio Destination)
                    </label>
                    <input
                      type="text"
                      value={newMappingWatch}
                      onChange={(e) => setNewMappingWatch(e.target.value)}
                      placeholder="/sync/resilio/tv_incoming/"
                      className="w-full rounded-xl border border-slate-700 bg-slate-800 p-2.5 text-slate-200 font-mono focus:outline-none focus:border-brand-500"
                    />
                  </div>

                  <div>
                    <label className="block font-semibold text-slate-400 uppercase tracking-wider mb-1">
                      Post-Media Arr Intake Directory
                    </label>
                    <input
                      type="text"
                      value={newMappingPost}
                      onChange={(e) => setNewMappingPost(e.target.value)}
                      placeholder="/media/tv/intake_queue/"
                      className="w-full rounded-xl border border-slate-700 bg-slate-800 p-2.5 text-slate-200 font-mono focus:outline-none focus:border-brand-500"
                    />
                  </div>

                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <label className="block font-semibold text-slate-400 uppercase tracking-wider mb-1">Media Category</label>
                      <select
                        value={newMappingMediaType}
                        onChange={(e) => setNewMappingMediaType(e.target.value)}
                        className="w-full rounded-xl border border-slate-700 bg-slate-800 p-2.5 text-slate-200 focus:outline-none focus:border-brand-500"
                      >
                        <option value="tv">TV Series</option>
                        <option value="movie">Movies</option>
                        <option value="music">Music</option>
                        <option value="anime">Anime</option>
                        <option value="books">Books</option>
                        <option value="misc">Miscellaneous</option>
                      </select>
                    </div>

                    <div>
                      <label className="block font-semibold text-slate-400 uppercase tracking-wider mb-1">Settle Time (Seconds)</label>
                      <input
                        type="number"
                        value={newMappingSettle}
                        onChange={(e) => setNewMappingSettle(Number(e.target.value))}
                        className="w-full rounded-xl border border-slate-700 bg-slate-800 p-2.5 text-slate-200 focus:outline-none focus:border-brand-500"
                      />
                    </div>
                  </div>

                  <label className="flex items-center space-x-2 pt-2 text-slate-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={newMappingDeleteSource}
                      onChange={(e) => setNewMappingDeleteSource(e.target.checked)}
                      className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <span>Delete source file after move (move instead of hardlink)</span>
                  </label>
                </div>

                <div className="flex items-center justify-end space-x-2 pt-3 border-t border-slate-800">
                  <button
                    type="button"
                    onClick={() => setShowAddMappingModal(false)}
                    className="rounded-xl border border-slate-700 bg-slate-800 px-4 py-2 text-xs font-semibold text-slate-300 hover:bg-slate-700"
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      if (!newMappingWatch.trim() || !newMappingPost.trim()) {
                        notify('Watch Directory and Post Directory are required');
                        return;
                      }
                      const newM: RemoteSyncFolderMapping = {
                        id: `map-${Date.now()}`,
                        name: newMappingName.trim() || 'Custom Remote Sync Ingestion',
                        watch_dir: newMappingWatch.trim(),
                        post_dir: newMappingPost.trim(),
                        media_type: newMappingMediaType,
                        settle_time_secs: newMappingSettle,
                        delete_source_after_move: newMappingDeleteSource,
                      };
                      const current = config.file_sync?.mappings || [];
                      setConfig({
                        ...config,
                        file_sync: { ...config.file_sync, mappings: [...current, newM] }
                      });
                      setShowAddMappingModal(false);
                      setNewMappingName('');
                      setNewMappingWatch('');
                      setNewMappingPost('');
                    }}
                    className="rounded-xl bg-brand-600 px-4 py-2 text-xs font-semibold text-white hover:bg-brand-500"
                  >
                    Add Mapping
                  </button>
                </div>
              </div>
            </div>
          )}
        </div>

        {/* Transmission Client Hook Script Generator & cURL Downloader */}
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-5">
          <div className="flex items-center justify-between border-b border-slate-800 pb-3">
            <div className="flex items-center space-x-2.5">
              <div className="rounded-lg bg-sky-500/10 p-2 text-sky-400 border border-sky-500/20">
                <Terminal className="h-5 w-5" />
              </div>
              <div>
                <h3 className="text-base font-bold text-slate-100">Fetcher Conduit Intake Hook Generator (`conduit-fetch-hook`)</h3>
                <p className="text-xs text-slate-400">
                  Auto-generated intake hook script for fetcher nodes. Communicates exclusively with Conduit's API (no hardcoded directories or third-party webhooks).
                </p>
              </div>
            </div>

            {/* Language Switcher */}
            <div className="flex rounded-xl bg-slate-800/80 p-1 border border-slate-700 text-xs">
              <button
                type="button"
                onClick={() => setScriptFormat('sh')}
                className={`px-3 py-1 rounded-lg font-semibold transition-colors ${
                  scriptFormat === 'sh' ? 'bg-brand-600 text-white' : 'text-slate-400 hover:text-slate-200'
                }`}
              >
                POSIX / Bash (.sh)
              </button>
              <button
                type="button"
                onClick={() => setScriptFormat('py')}
                className={`px-3 py-1 rounded-lg font-semibold transition-colors ${
                  scriptFormat === 'py' ? 'bg-brand-600 text-white' : 'text-slate-400 hover:text-slate-200'
                }`}
              >
                Python (.py)
              </button>
              <button
                type="button"
                onClick={() => setScriptFormat('pl')}
                className={`px-3 py-1 rounded-lg font-semibold transition-colors ${
                  scriptFormat === 'pl' ? 'bg-brand-600 text-white' : 'text-slate-400 hover:text-slate-200'
                }`}
              >
                Perl (.pl)
              </button>
            </div>
          </div>

          {/* Embedded Key/Node — baked into the generated script so it works without the
              fetcher node having CONDUIT_API_KEY/CONDUIT_URL set in its own environment. */}
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label className="text-xs font-bold uppercase tracking-wider text-slate-400 mb-1 block">
                API Key to Embed
              </label>
              <input
                type="text"
                value={embedApiKey}
                onChange={(e) => setEmbedApiKey(e.target.value)}
                placeholder="Generate a Fetcher-scoped token under API Tokens, or paste one here"
                className="w-full rounded-xl border border-slate-700 bg-slate-800 py-2 px-4 text-xs font-mono text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
            <div>
              <label className="text-xs font-bold uppercase tracking-wider text-slate-400 mb-1 block">
                Node Name to Embed
              </label>
              <input
                type="text"
                value={embedNode}
                onChange={(e) => setEmbedNode(e.target.value)}
                placeholder="Transmission"
                className="w-full rounded-xl border border-slate-700 bg-slate-800 py-2 px-4 text-xs font-mono text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
          </div>

          <label className="flex items-center space-x-2 text-xs text-slate-400 cursor-pointer">
            <input
              type="checkbox"
              checked={embedInsecure}
              onChange={(e) => setEmbedInsecure(e.target.checked)}
              className="rounded border-slate-700 bg-slate-800 text-brand-500 focus:ring-brand-500"
            />
            <span>
              Skip TLS certificate verification (self-signed Conduit URL) — only use this if {window.location.origin} is a self-signed/internal cert you trust
            </span>
          </label>

          {/* Quick Install cURL Box */}
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <label className="text-xs font-bold uppercase tracking-wider text-slate-400 flex items-center space-x-1.5">
                <Download className="h-3.5 w-3.5 text-sky-400" />
                <span>One-Liner cURL Download Command for Fetcher Nodes</span>
              </label>
              <span className="text-[11px] text-slate-500 font-mono">
                Key/URL/node above are baked into the downloaded script itself
              </span>
            </div>

            {(() => {
              const host = window.location.origin;
              const ext = scriptFormat === 'py' ? 'py' : scriptFormat === 'pl' ? 'pl' : 'sh';
              const authHeader = embedApiKey ? `Bearer ${embedApiKey}` : 'Bearer $CONDUIT_API_KEY';
              // POST with a JSON body, so an embedded key is never part of a URL.
              const body: Record<string, unknown> = { format: scriptFormat, url: host };
              if (embedApiKey) body.api_key = embedApiKey;
              if (embedNode) body.node = embedNode;
              if (embedInsecure) body.insecure = true;
              const curlInsecureFlag = embedInsecure ? '-k ' : '';
              const curlCmd = `curl -sS ${curlInsecureFlag}-X POST -H "Authorization: ${authHeader}" -H "Content-Type: application/json" -d '${JSON.stringify(body).replace(/'/g, "'\\''")}' "${host}/api/sync/hook-script" -o /config/conduit-fetch-hook.${ext} && chmod +x /config/conduit-fetch-hook.${ext}`;

              return (
                <div className="flex items-center space-x-2 rounded-xl border border-slate-800 bg-slate-950 p-2.5 font-mono text-xs text-sky-300">
                  <pre className="flex-1 overflow-x-auto select-all pr-2">{curlCmd}</pre>
                  <button
                    type="button"
                    onClick={() => {
                      navigator.clipboard.writeText(curlCmd);
                      setCopiedCurl(true);
                      setTimeout(() => setCopiedCurl(false), 2500);
                    }}
                    className="flex items-center space-x-1 rounded-lg bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 shrink-0 transition-colors"
                  >
                    {copiedCurl ? <Check className="h-3.5 w-3.5 text-emerald-400" /> : <Copy className="h-3.5 w-3.5" />}
                    <span>{copiedCurl ? 'Copied!' : 'Copy cURL'}</span>
                  </button>
                </div>
              );
            })()}
          </div>

          {/* How each client runs it */}
          <div className="rounded-xl border border-slate-800 bg-slate-950 p-4 space-y-2 font-mono text-xs text-slate-300">
            <div className="text-slate-400 font-sans font-semibold text-[11px] uppercase tracking-wider mb-1 flex items-center justify-between">
              <span>Transmission <code className="text-sky-300">settings.json</code> Configuration:</span>
              <span className="text-slate-500 font-normal">Reload transmission-daemon after saving</span>
            </div>
            <pre className="text-amber-300 overflow-x-auto">{`"script-torrent-done-enabled": true,
"script-torrent-done-filename": "/config/conduit-fetch-hook.${scriptFormat === 'py' ? 'py' : scriptFormat === 'pl' ? 'pl' : 'sh'}"`}</pre>
            <div className="text-slate-400 font-sans font-semibold text-[11px] uppercase tracking-wider pt-2">qBittorrent: Options → Downloads → Run external program on torrent finished</div>
            <pre className="text-amber-300 overflow-x-auto">{`/config/conduit-fetch-hook.${scriptFormat === 'py' ? 'py' : scriptFormat === 'pl' ? 'pl' : 'sh'} "%N" "%K" "%D" "%T" "%F"`}</pre>
            <div className="text-slate-400 font-sans font-semibold text-[11px] uppercase tracking-wider pt-2">Deluge: Execute plugin → event &quot;Torrent Complete&quot;, then restart Deluge</div>
            <pre className="text-amber-300 overflow-x-auto">{`/config/conduit-fetch-hook.${scriptFormat === 'py' ? 'py' : scriptFormat === 'pl' ? 'pl' : 'sh'}`}</pre>
          </div>

          {/* Live Script Source Code Preview */}
          <div className="space-y-2 pt-2">
            <div className="flex items-center justify-between">
              <span className="text-xs font-bold uppercase tracking-wider text-slate-400 flex items-center space-x-1.5">
                <FileCode className="h-3.5 w-3.5 text-indigo-400" />
                <span>Generated Script Source Code ({scriptFormat.toUpperCase()})</span>
              </span>
              <button
                type="button"
                onClick={() => {
                  if (scriptContent) {
                    navigator.clipboard.writeText(scriptContent);
                    setCopiedScript(true);
                    setTimeout(() => setCopiedScript(false), 2500);
                  }
                }}
                className="flex items-center space-x-1 rounded-lg bg-slate-800 px-3 py-1 text-xs font-semibold text-slate-300 hover:bg-slate-700 transition-colors"
              >
                {copiedScript ? <Check className="h-3 w-3 text-emerald-400" /> : <Copy className="h-3 w-3" />}
                <span>{copiedScript ? 'Copied Source!' : 'Copy Code'}</span>
              </button>
            </div>

            <div className="rounded-xl border border-slate-800 bg-slate-950 p-4 max-h-72 overflow-y-auto font-mono text-[11px] text-slate-300">
              {loadingScript ? (
                <div className="text-slate-500 py-6 text-center">Generating script...</div>
              ) : (
                <pre className="whitespace-pre overflow-x-auto text-sky-200">{scriptContent}</pre>
              )}
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
