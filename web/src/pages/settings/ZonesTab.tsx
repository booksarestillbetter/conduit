import { Plus, Trash2, Copy, Check, Boxes } from 'lucide-react';
import { ARR_APPS, removeArrInstance } from '../../components/ArrInstances';
import { ZoneConfig } from '../../types';
import { notify } from '../../context/ToastContext';
import type { AppConfig } from '../../types';
import type { SettingsState } from './state';

/** Settings → the "zones" tab. */
export default function ZonesTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const {
    setTab,
    copiedZoneWebhook,
    setCopiedZoneWebhook,
    setConfig,
    setAddingArr,
  } = s;
  return (
    <>
      <div className="space-y-6 max-w-5xl">
        <div className="rounded-xl border border-purple-500/20 bg-purple-500/10 p-4 text-xs text-purple-300 leading-relaxed">
          <strong>Zones</strong> let you run fully independent stacks (e.g. a "General Library" and a "4K Library"), each with its own Sonarr/Radarr/Lidarr instance and a subset of your Plex servers and fetcher nodes. Point each zone's Sonarr/Radarr/Lidarr webhook at the zone-specific URL below — Conduit tags every grab with its zone, and the sidebar zone switcher filters the Dashboard, Pipeline, and Fetchers views. Leave this empty if you only run one stack; nothing here is required.
        </div>

        <div className="flex items-center justify-between">
          <h2 className="text-lg font-bold text-slate-200">Configured Zones</h2>
          <button
            onClick={() => {
              const id = prompt('Enter a stable zone slug (used in webhook URLs, e.g. "4k"):');
              if (!id) return;
              const zones = config.zones || [];
              if (zones.some((z) => z.id === id)) {
                notify(`A zone with id '${id}' already exists.`);
                return;
              }
              const name = prompt('Enter a display name (e.g. "4K Library"):', id) || id;
              const newZone: ZoneConfig = {
                id,
                name,
                plex_node_names: [],
                fetcher_node_names: [],
              };
              setConfig({ ...config, zones: [...zones, newZone] });
            }}
            className="flex items-center space-x-1.5 rounded-lg bg-slate-800 px-3 py-1.5 text-xs font-semibold text-purple-400 hover:bg-slate-700"
          >
            <Plus className="h-4 w-4" />
            <span>Add Zone</span>
          </button>
        </div>

        {(config.zones || []).length === 0 && (
          <div className="rounded-xl border border-slate-800 bg-slate-900/40 p-8 text-center text-sm text-slate-500">
            No zones configured — Conduit behaves as a single combined stack.
          </div>
        )}

        {(config.zones || []).map((zone, zIdx) => {
          const updateZone = (patch: Partial<ZoneConfig>) => {
            const zones = [...(config.zones || [])];
            zones[zIdx] = { ...zones[zIdx], ...patch };
            setConfig({ ...config, zones });
          };
          const toggleZoneList = (field: 'plex_node_names' | 'fetcher_node_names', name: string) => {
            const list = zone[field] || [];
            const next = list.includes(name) ? list.filter((n) => n !== name) : [...list, name];
            updateZone({ [field]: next });
          };

          return (
            <div key={zone.id} className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-5">
              <div className="flex items-center justify-between border-b border-slate-800 pb-3">
                <div className="flex items-center space-x-2.5">
                  <div className="rounded-lg bg-purple-500/10 p-2 text-purple-400 border border-purple-500/20">
                    <Boxes className="h-5 w-5" />
                  </div>
                  <div>
                    <input
                      type="text"
                      value={zone.name}
                      onChange={(e) => updateZone({ name: e.target.value })}
                      className="bg-transparent text-base font-bold text-slate-100 focus:outline-none focus:border-b focus:border-purple-500"
                    />
                    <p className="text-xs text-slate-400 font-mono">id: {zone.id}</p>
                  </div>
                </div>
                <button
                  onClick={() => {
                    if (!window.confirm(`Delete zone '${zone.name}'? Existing tagged grabs keep their zone_id but the zone filter will no longer match it.`)) return;
                    const cleaned = ARR_APPS.reduce((c, app) => removeArrInstance(c, app, zone.id), config);
                    setConfig({ ...cleaned, zones: (cleaned.zones || []).filter((z) => z.id !== zone.id) });
                  }}
                  className="text-rose-400 hover:text-rose-300"
                >
                  <Trash2 className="h-4 w-4" />
                </button>
              </div>

              {/* Instances assigned to this zone (managed on the Arr tab) */}
              <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
                {(['sonarr', 'radarr', 'lidarr'] as const).map((app) => (
                  <div key={app} className="space-y-1 rounded-xl border border-slate-800 bg-slate-800/40 p-3.5">
                    <span className="text-xs font-bold uppercase tracking-wider text-slate-400 capitalize">{app}</span>
                    {zone[app] ? (
                      <>
                        <p className="text-xs text-slate-200 truncate">{zone[app]!.name}</p>
                        <p className="truncate font-mono text-[10px] text-slate-500" title={zone[app]!.base_url}>{zone[app]!.base_url || 'No URL set'}</p>
                      </>
                    ) : (
                      <p className="text-[11px] text-slate-500">None. Uses the global {app}.</p>
                    )}
                    <button
                      type="button"
                      onClick={() => {
                        if (!zone[app]) setAddingArr({ app, scope: zone.id });
                        setTab('arr');
                      }}
                      className="text-xs font-semibold text-purple-400 hover:text-purple-300"
                    >
                      {zone[app] ? 'Edit on the Arr Stack tab →' : `+ Add ${app[0].toUpperCase()}${app.slice(1)} to this zone`}
                    </button>
                  </div>
                ))}
              </div>

              {/* Webhook secret + zone-scoped webhook URLs */}
              <div className="space-y-2">
                <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider">Zone Webhook Secret (optional)</label>
                <input
                  type="password"
                  value={zone.webhook_secret || ''}
                  placeholder="Shared secret for this zone's Sonarr/Radarr/Lidarr inbound webhooks"
                  onChange={(e) => updateZone({ webhook_secret: e.target.value })}
                  className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                />
              </div>

              <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
                {(['sonarr', 'radarr', 'lidarr'] as const).map((app) => {
                  const url = `${window.location.origin}/api/${app}/inbound?zone=${encodeURIComponent(zone.id)}`;
                  const key = `${zone.id}:${app}`;
                  return (
                    <div key={app} className="rounded-xl border border-purple-500/20 bg-purple-500/5 p-3 space-y-1.5">
                      <div className="flex items-center justify-between">
                        <span className="text-[10px] font-bold uppercase tracking-wider text-purple-300 capitalize">{app} Webhook</span>
                        <button
                          type="button"
                          onClick={() => {
                            navigator.clipboard.writeText(url);
                            setCopiedZoneWebhook(key);
                            setTimeout(() => setCopiedZoneWebhook((cur) => (cur === key ? null : cur)), 2000);
                          }}
                          className="rounded-lg bg-slate-800 border border-slate-700 px-2 py-0.5 text-[10px] font-semibold text-slate-200 hover:bg-slate-700 flex items-center space-x-1"
                        >
                          {copiedZoneWebhook === key ? <Check className="h-3 w-3 text-emerald-400" /> : <Copy className="h-3 w-3" />}
                          <span>{copiedZoneWebhook === key ? 'Copied' : 'Copy'}</span>
                        </button>
                      </div>
                      <input
                        type="text"
                        readOnly
                        value={url}
                        className="w-full rounded border border-purple-500/30 bg-slate-900 px-2 py-1 font-mono text-[10px] text-purple-300 focus:outline-none"
                      />
                    </div>
                  );
                })}
              </div>

              {/* Plex node multi-select */}
              <div className="space-y-2">
                <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider">Plex Servers in this Zone</label>
                {(config.plex.nodes || []).length === 0 ? (
                  <p className="text-xs text-slate-500">No Plex servers configured yet — add one in the Plex & Trakt tab.</p>
                ) : (
                  <div className="flex flex-wrap gap-2">
                    {config.plex.nodes.map((node) => (
                      <label
                        key={node.name}
                        className={`flex items-center space-x-1.5 rounded-lg border px-2.5 py-1 text-xs cursor-pointer transition-colors ${
                          zone.plex_node_names.includes(node.name)
                            ? 'border-purple-500/40 bg-purple-500/10 text-purple-300'
                            : 'border-slate-700 bg-slate-800 text-slate-400 hover:text-slate-200'
                        }`}
                      >
                        <input
                          type="checkbox"
                          checked={zone.plex_node_names.includes(node.name)}
                          onChange={() => toggleZoneList('plex_node_names', node.name)}
                          className="rounded border-slate-700 bg-slate-800 text-purple-600 focus:ring-purple-500"
                        />
                        <span>{node.name}</span>
                      </label>
                    ))}
                  </div>
                )}
              </div>

              {/* Fetcher node multi-select */}
              <div>
                <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider">Fetcher Nodes in this Zone</label>
                {Object.keys(config.nodes).length === 0 ? (
                  <p className="text-xs text-slate-500">No fetcher nodes configured yet.</p>
                ) : (
                  <div className="mt-2 grid grid-cols-2 gap-2 sm:grid-cols-3 md:grid-cols-4">
                    {Object.keys(config.nodes).map((nodeName) => {
                      const isChecked =
                        zone.fetcher_node_names.includes(nodeName) ||
                        (zone.transmission_node_names?.includes(nodeName) ?? false);
                      return (
                        <label
                          key={nodeName}
                          className={`flex items-center gap-2 rounded-lg border px-3 py-2 text-xs transition-colors cursor-pointer ${
                            isChecked
                              ? 'border-brand-500/60 bg-brand-500/10 text-brand-300 font-medium'
                              : 'border-slate-800 bg-slate-900/60 text-slate-400 hover:border-slate-700'
                          }`}
                        >
                          <input
                            type="checkbox"
                            className="rounded border-slate-700 bg-slate-800 text-brand-500 focus:ring-0"
                            checked={!!isChecked}
                            onChange={() => toggleZoneList('fetcher_node_names', nodeName)}
                          />
                          <span className="truncate font-mono">{nodeName}</span>
                        </label>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </>
  );
}
