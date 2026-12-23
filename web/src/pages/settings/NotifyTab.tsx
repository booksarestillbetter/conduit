import {   Plus, Trash2,  Send } from 'lucide-react';
import { WeeklySummaryPanel } from '../../components/WeeklySummaryPanel';
import { NotificationChannel, NotificationTarget, NOTIFICATION_CATEGORIES } from '../../types';
import type { AppConfig } from '../../types';
import type { SettingsState } from './state';

/** Settings → the "notify" tab. */
export default function NotifyTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const {
    setConfig,
    testingChannel,
    notifyStatus,
    handleTestNotification,
    defaultChannelFor,
    CHANNEL_LABELS,
    CATEGORY_LABELS,
    handleSave,
    saving,
  } = s;
  return (
    <>
      <div className="space-y-6 max-w-5xl">
        {notifyStatus && (
          <div className="rounded-xl bg-sky-500/10 border border-sky-500/20 p-3 text-xs font-semibold text-sky-400">
            {notifyStatus}
          </div>
        )}

        <div className="rounded-xl border border-sky-500/20 bg-sky-500/10 p-4 text-xs text-sky-300 leading-relaxed">
          Each <strong>target</strong> is an independent destination — pick a channel, choose which event categories it receives (leave all unchecked for "every category"), and optionally scope it to one zone. Run as many targets as you want, including multiple of the same channel type (e.g. one Mattermost feed for everything, another scoped to just one zone).
        </div>

        <div className="flex items-center justify-between">
          <h2 className="text-lg font-bold text-slate-200">Notification Targets</h2>
          <div className="flex items-center space-x-2">
            {(['mattermost', 'discord', 'pushover', 'webhook'] as const).map((chType) => (
              <button
                key={chType}
                onClick={() => {
                  const name = prompt(`Name for this ${CHANNEL_LABELS[chType].label} target:`, CHANNEL_LABELS[chType].label);
                  if (!name) return;
                  const id = `${chType}-${Date.now()}`;
                  const newTarget: NotificationTarget = {
                    id,
                    name,
                    enabled: true,
                    channel: defaultChannelFor(chType),
                    categories: [],
                  };
                  setConfig({ ...config, notifications: { ...config.notifications, targets: [...config.notifications.targets, newTarget] } });
                }}
                className="flex items-center space-x-1.5 rounded-lg bg-slate-800 px-3 py-1.5 text-xs font-semibold text-brand-400 hover:bg-slate-700"
              >
                <Plus className="h-3.5 w-3.5" />
                <span>{CHANNEL_LABELS[chType].icon} {CHANNEL_LABELS[chType].label}</span>
              </button>
            ))}
          </div>
        </div>

        {config.notifications.targets.length === 0 && (
          <div className="rounded-xl border border-slate-800 bg-slate-900/40 p-8 text-center text-sm text-slate-500">
            No notification targets configured yet — add one above.
          </div>
        )}

        {config.notifications.targets.map((target, tIdx) => {
          const updateTarget = (patch: Partial<NotificationTarget>) => {
            const targets = [...config.notifications.targets];
            targets[tIdx] = { ...targets[tIdx], ...patch };
            setConfig({ ...config, notifications: { ...config.notifications, targets } });
          };
          const updateChannel = (patch: Partial<NotificationChannel>) => {
            updateTarget({ channel: { ...target.channel, ...patch } as NotificationChannel });
          };
          const toggleCategory = (cat: string) => {
            const cats = target.categories.includes(cat)
              ? target.categories.filter((c) => c !== cat)
              : [...target.categories, cat];
            updateTarget({ categories: cats });
          };

          return (
            <div key={target.id} className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <div className="flex items-center justify-between border-b border-slate-800 pb-3">
                <div className="flex items-center space-x-2.5">
                  <span className="text-xl">{CHANNEL_LABELS[target.channel.type].icon}</span>
                  <div>
                    <input
                      type="text"
                      value={target.name}
                      onChange={(e) => updateTarget({ name: e.target.value })}
                      className="bg-transparent text-base font-bold text-slate-100 focus:outline-none focus:border-b focus:border-brand-500"
                    />
                    <p className="text-xs text-slate-400">{CHANNEL_LABELS[target.channel.type].label}</p>
                  </div>
                </div>
                <div className="flex items-center space-x-3">
                  <button
                    type="button"
                    onClick={() => handleTestNotification(target.id)}
                    disabled={testingChannel === target.id}
                    className="flex items-center space-x-1.5 rounded-lg bg-slate-800 px-3 py-1.5 text-xs font-semibold text-sky-400 hover:bg-slate-700 disabled:opacity-50"
                  >
                    <Send className="h-3 w-3" />
                    <span>{testingChannel === target.id ? 'Sending...' : 'Send Test'}</span>
                  </button>
                  <label className="flex items-center space-x-1.5 text-sm text-slate-300">
                    <input
                      type="checkbox"
                      checked={target.enabled}
                      onChange={(e) => updateTarget({ enabled: e.target.checked })}
                      className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <span>Enabled</span>
                  </label>
                  <button
                    onClick={() => {
                      if (!window.confirm(`Delete notification target '${target.name}'?`)) return;
                      setConfig({ ...config, notifications: { ...config.notifications, targets: config.notifications.targets.filter((_, i) => i !== tIdx) } });
                    }}
                    className="text-rose-400 hover:text-rose-300"
                  >
                    <Trash2 className="h-4 w-4" />
                  </button>
                </div>
              </div>

              {/* Channel-specific fields */}
              {target.channel.type === 'mattermost' && (
                <div className="space-y-4">
                  <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
                    <div>
                      <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Server URL</label>
                      <input
                        type="text"
                        value={target.channel.server_url || ''}
                        placeholder="https://mattermost.domain.com"
                        onChange={(e) => updateChannel({ server_url: e.target.value })}
                        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Bot Access Token</label>
                      <input
                        type="password"
                        value={target.channel.bot_token || ''}
                        placeholder="e.g. 1f85xcsdibri9qks7sczk76nxc"
                        onChange={(e) => updateChannel({ bot_token: e.target.value })}
                        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Target Channel ID</label>
                      <input
                        type="text"
                        value={target.channel.channel_id || ''}
                        placeholder="26-character Channel ID"
                        onChange={(e) => updateChannel({ channel_id: e.target.value })}
                        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                      />
                    </div>
                  </div>
                  <div className="grid grid-cols-1 md:grid-cols-2 gap-4 rounded-xl border border-slate-800/80 bg-slate-950/40 p-4">
                    <label className="flex items-start space-x-3 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={target.channel.use_living_cards}
                        onChange={(e) => updateChannel({ use_living_cards: e.target.checked })}
                        className="mt-0.5 rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                      />
                      <div>
                        <span className="block text-sm font-semibold text-slate-200">Evolving Living Cards</span>
                        <span className="block text-xs text-slate-400">Edits the card in-place as media transitions stages. Only the first enabled Mattermost target gets this — additional ones post independently.</span>
                      </div>
                    </label>
                    <label className="flex items-start space-x-3 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={target.channel.use_threading}
                        onChange={(e) => updateChannel({ use_threading: e.target.checked })}
                        className="mt-0.5 rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                      />
                      <div>
                        <span className="block text-sm font-semibold text-slate-200">Thread Activity Updates</span>
                        <span className="block text-xs text-slate-400">Replies in the parent card's thread for stage logs and re-searches.</span>
                      </div>
                    </label>
                  </div>
                  <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
                    <div className="md:col-span-2">
                      <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                        Incoming Webhook URL <span className="text-slate-500 font-normal">(fallback if bot token unset)</span>
                      </label>
                      <input
                        type="text"
                        value={target.channel.webhook_url}
                        placeholder="https://mattermost.example.com/hooks/xxx..."
                        onChange={(e) => updateChannel({ webhook_url: e.target.value })}
                        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Bot Name</label>
                      <input
                        type="text"
                        value={target.channel.bot_name}
                        placeholder="Conduit"
                        onChange={(e) => updateChannel({ bot_name: e.target.value })}
                        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                      />
                    </div>
                  </div>
                </div>
              )}

              {target.channel.type === 'discord' && (
                <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
                  <div className="md:col-span-2">
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Webhook URL</label>
                    <input
                      type="text"
                      value={target.channel.webhook_url}
                      placeholder="https://discord.com/api/webhooks/xxx/yyy"
                      onChange={(e) => updateChannel({ webhook_url: e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                  <div>
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Username</label>
                    <input
                      type="text"
                      value={target.channel.username}
                      placeholder="Conduit"
                      onChange={(e) => updateChannel({ username: e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                </div>
              )}

              {target.channel.type === 'pushover' && (
                <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                  <div>
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">User Key</label>
                    <input
                      type="password"
                      value={target.channel.user_key}
                      onChange={(e) => updateChannel({ user_key: e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                  <div>
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">API/App Token</label>
                    <input
                      type="password"
                      value={target.channel.api_token}
                      onChange={(e) => updateChannel({ api_token: e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                  <div>
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Device (optional)</label>
                    <input
                      type="text"
                      value={target.channel.device || ''}
                      onChange={(e) => updateChannel({ device: e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                  <div>
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Sound (optional)</label>
                    <input
                      type="text"
                      value={target.channel.sound || ''}
                      onChange={(e) => updateChannel({ sound: e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                </div>
              )}

              {target.channel.type === 'webhook' && (
                <div className="space-y-3">
                  <div>
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Webhook URL</label>
                    <input
                      type="text"
                      value={target.channel.url}
                      placeholder="https://example.com/ingest/conduit"
                      onChange={(e) => updateChannel({ url: e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                  <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                    <div>
                      <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Shared Secret (optional)</label>
                      <input
                        type="password"
                        value={target.channel.secret || ''}
                        onChange={(e) => updateChannel({ secret: e.target.value })}
                        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                      />
                      <span className="text-[11px] text-slate-500 mt-1 block">Sent as the X-Conduit-Secret header.</span>
                    </div>
                    <div>
                      <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Payload</label>
                      <select
                        value={target.channel.payload_mode}
                        onChange={(e) => updateChannel({ payload_mode: e.target.value as 'summary' | 'full' })}
                        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                      >
                        <option value="summary">Summary (event, title, message)</option>
                        <option value="full">Full (adds structured fields/overview)</option>
                      </select>
                    </div>
                  </div>
                </div>
              )}

              {/* Event categories */}
              <div>
                <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-2">
                  Event Categories <span className="text-slate-500 font-normal normal-case">(none checked = every category)</span>
                </label>
                <div className="grid grid-cols-2 md:grid-cols-4 gap-2">
                  {NOTIFICATION_CATEGORIES.map((cat) => (
                    <label
                      key={cat}
                      className={`flex items-center space-x-1.5 rounded-lg border px-2.5 py-1.5 text-xs cursor-pointer transition-colors ${
                        target.categories.includes(cat)
                          ? 'border-brand-500/40 bg-brand-500/10 text-brand-300'
                          : 'border-slate-700 bg-slate-800 text-slate-400 hover:text-slate-200'
                      }`}
                    >
                      <input
                        type="checkbox"
                        checked={target.categories.includes(cat)}
                        onChange={() => toggleCategory(cat)}
                        className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                      />
                      <span>{CATEGORY_LABELS[cat] || cat}</span>
                    </label>
                  ))}
                </div>
              </div>

              {/* Zone scope */}
              {(config.zones?.length || 0) > 0 && (
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Zone Scope</label>
                  <select
                    value={target.zone_id || ''}
                    onChange={(e) => updateTarget({ zone_id: e.target.value || undefined })}
                    className="w-full md:w-64 rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  >
                    <option value="">All Zones (Global)</option>
                    {config.zones!.map((z) => (
                      <option key={z.id} value={z.id}>{z.name}</option>
                    ))}
                  </select>
                </div>
              )}
            </div>
          );
        })}
      </div>
      <div className="mt-6"><WeeklySummaryPanel config={config} setConfig={setConfig} onSave={handleSave} saving={saving} /></div>
    </>
  );
}
