// web/src/components/ArrInstances.tsx
import React, { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { AlertTriangle, Boxes, Check, CheckCircle2, Copy, Film, Globe, Music, Plug, Plus, RotateCcw, Trash2, Tv, X, XCircle } from 'lucide-react';
import { ArrCallbackStatus, DownloadClientInstance, fetchArrCallbacks, fetchDownloadClients, setupArrCallback, testArrCallback, testArrConnection, triggerArrSyncNow } from '../services/api';
import { DownloadClientPanel } from './DownloadClientPanel';
import { AppConfig, ArrNodeConfig, ArrTestConnectionResponse, ZoneConfig } from '../types';

export type ArrApp = 'sonarr' | 'radarr' | 'lidarr';
export const ARR_APPS: ArrApp[] = ['sonarr', 'radarr', 'lidarr'];

/** Where an instance lives: the single global slot, or one zone's slot. */
type Scope = 'global' | string;
const GLOBAL: Scope = 'global';

export interface AddArrRequest {
  app?: ArrApp;
  scope?: Scope;
}

const APP_INFO: Record<ArrApp, { label: string; media: string; icon: typeof Tv; port: number; version: number; color: string; events: string }> = {
  sonarr: { label: 'Sonarr', media: 'TV shows', icon: Tv, port: 8989, version: 3, color: 'text-sky-400 bg-sky-500/10 border-sky-500/20', events: 'On Grab, Import, Upgrade, Rename, Series Add/Delete and Health Issue' },
  radarr: { label: 'Radarr', media: 'Movies', icon: Film, port: 7878, version: 3, color: 'text-amber-400 bg-amber-500/10 border-amber-500/20', events: 'On Grab, Import, Upgrade, Rename, Movie Added/Delete and Health Issue' },
  lidarr: { label: 'Lidarr', media: 'Music', icon: Music, port: 8686, version: 1, color: 'text-emerald-400 bg-emerald-500/10 border-emerald-500/20', events: 'On Grab, Release Import, Upgrade, Rename, Artist Add/Delete and Health Issue' },
};

const inputCls = 'w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none';
const labelCls = 'block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1';

const replicaKey = (app: ArrApp) => `${app}_replicas` as const;
const linkTo = (scope: Scope) => (scope === GLOBAL ? 'global' : `zone:${scope}`);
const linkedScope = (link: string): Scope => (link.startsWith('zone:') ? link.slice(5) : GLOBAL);

const getNode = (config: AppConfig, app: ArrApp, scope: Scope): ArrNodeConfig | undefined =>
  (scope === GLOBAL ? config[app].primary : config.zones?.find((z) => z.id === scope)?.[app]) || undefined;

const getReplicas = (config: AppConfig, app: ArrApp, scope: Scope): ArrNodeConfig[] =>
  (scope === GLOBAL ? config[app].replicas : config.zones?.find((z) => z.id === scope)?.[replicaKey(app)]) || [];

const patchZone = (config: AppConfig, id: string, patch: Partial<ZoneConfig>): AppConfig => ({
  ...config,
  zones: (config.zones || []).map((z) => (z.id === id ? { ...z, ...patch } : z)),
});

const setNode = (config: AppConfig, app: ArrApp, scope: Scope, node: ArrNodeConfig | undefined): AppConfig =>
  scope === GLOBAL ? { ...config, [app]: { ...config[app], primary: node } } : patchZone(config, scope, { [app]: node });

const setReplicas = (config: AppConfig, app: ArrApp, scope: Scope, replicas: ArrNodeConfig[]): AppConfig =>
  scope === GLOBAL ? { ...config, [app]: { ...config[app], replicas } } : patchZone(config, scope, { [replicaKey(app)]: replicas });

const scopesOf = (config: AppConfig): Scope[] => [GLOBAL, ...(config.zones || []).map((z) => z.id)];
const scopeName = (config: AppConfig, scope: Scope) =>
  scope === GLOBAL ? 'Global' : config.zones?.find((z) => z.id === scope)?.name || scope;

/** Remove an instance, its own copies, and every copy elsewhere that pointed at it. */
export const removeArrInstance = (config: AppConfig, app: ArrApp, scope: Scope): AppConfig => {
  let next = setReplicas(setNode(config, app, scope, undefined), app, scope, []);
  if (scope === GLOBAL) next = { ...next, [app]: { ...next[app], enabled: false } };
  for (const other of scopesOf(next)) {
    const kept = getReplicas(next, app, other).filter((r) => r.instance !== linkTo(scope));
    if (kept.length !== getReplicas(next, app, other).length) next = setReplicas(next, app, other, kept);
  }
  return next;
};

/** The parts of the settings this page edits, for spotting unsaved changes. */
export const arrSettingsKey = (config: AppConfig) =>
  JSON.stringify([config.sonarr, config.radarr, config.lidarr, config.zones || []]);

const newZoneId = (config: AppConfig, name: string) => {
  const base = name.trim().toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '') || 'zone';
  const taken = (id: string) => ['all', 'global'].includes(id) || (config.zones || []).some((z) => z.id.toLowerCase() === id);
  let id = base;
  for (let n = 2; taken(id); n++) id = `${base}-${n}`;
  return id;
};

const ConnectionTest: React.FC<{
  app: ArrApp;
  node: ArrNodeConfig;
  onResult?: (res: ArrTestConnectionResponse) => void;
}> = ({ app, node, onResult }) => {
  const [testing, setTesting] = useState(false);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => setResult(null), [app, node.base_url, node.api_key]);

  const run = async () => {
    setTesting(true);
    setResult(null);
    try {
      const res = await testArrConnection(app, node.base_url, node.api_key);
      setResult({ ok: res.success, text: res.success ? `Connected, v${res.app_version || '?'}` : res.message });
      if (res.success) onResult?.(res);
    } catch (e: any) {
      setResult({ ok: false, text: e.message });
    } finally {
      setTesting(false);
    }
  };

  return (
    <div className="flex min-w-0 items-center space-x-3">
      <button
        type="button"
        onClick={run}
        disabled={testing || !node.base_url || !node.api_key}
        className="shrink-0 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50"
      >
        {testing ? 'Testing...' : 'Test Connection'}
      </button>
      {result && <span className={`text-xs ${result.ok ? 'text-emerald-400' : 'text-rose-400'}`}>{result.text}</span>}
    </div>
  );
};

const AddInstanceModal: React.FC<{
  config: AppConfig;
  request: AddArrRequest;
  onClose: () => void;
  onAdd: (next: AppConfig) => void;
}> = ({ config, request, onClose, onAdd }) => {
  const NEW_ZONE = '\u0000new';
  const firstFree = (app: ArrApp) => scopesOf(config).find((s) => !getNode(config, app, s)) ?? NEW_ZONE;
  const initialApp = request.app ?? 'radarr';

  const [app, setApp] = useState<ArrApp>(initialApp);
  const [scope, setScope] = useState<Scope>(request.scope ?? firstFree(initialApp));
  const [zoneName, setZoneName] = useState('');
  const [name, setName] = useState('');
  const [baseUrl, setBaseUrl] = useState('');
  const [apiKey, setApiKey] = useState('');

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && onClose();
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  const info = APP_INFO[app];
  const where = scope === NEW_ZONE ? zoneName.trim() || 'New zone' : scopeName(config, scope);
  const defaultName = scope === GLOBAL ? info.label : `${info.label} ${where}`;
  const node: ArrNodeConfig = {
    name: name.trim() || defaultName,
    base_url: baseUrl.trim(),
    api_key: apiKey.trim(),
    version: info.version,
  };
  const ready = /^https?:\/\/.+/i.test(node.base_url) && !!node.api_key && (scope !== NEW_ZONE || !!zoneName.trim());

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!ready) return;
    let next = config;
    let target = scope;
    if (scope === NEW_ZONE) {
      target = newZoneId(config, zoneName);
      next = { ...config, zones: [...(config.zones || []), { id: target, name: zoneName.trim(), plex_node_names: [], fetcher_node_names: [] }] };
    }
    next = setNode(next, app, target, node);
    if (target === GLOBAL) next = { ...next, [app]: { ...next[app], enabled: true } };
    onAdd(next);
  };

  const options = [
    ...scopesOf(config).map((s) => ({
      scope: s,
      title: s === GLOBAL ? 'Global' : `Zone: ${scopeName(config, s)}`,
      taken: !!getNode(config, app, s),
      hint: s === GLOBAL ? 'Used for everything outside a zone' : "Only this zone's grabs and webhooks",
    })),
    { scope: NEW_ZONE, title: 'New zone…', taken: false, hint: 'Create a zone for this instance' },
  ];

  return createPortal(
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/80 p-4 backdrop-blur-sm" role="dialog" aria-modal="true" aria-labelledby="add-arr-title">
      <form onSubmit={submit} className="max-h-full w-full max-w-xl space-y-5 overflow-y-auto rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl">
        <div className="flex items-center justify-between">
          <h2 id="add-arr-title" className="text-lg font-bold text-slate-100">Add Instance</h2>
          <button type="button" onClick={onClose} aria-label="Close" className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-200">
            <X className="h-4 w-4" />
          </button>
        </div>

        <div>
          <span className={labelCls}>What are you adding?</span>
          <div className="grid grid-cols-3 gap-2">
            {ARR_APPS.map((a) => {
              const Icon = APP_INFO[a].icon;
              return (
                <button
                  key={a}
                  type="button"
                  aria-pressed={a === app}
                  onClick={() => {
                    setApp(a);
                    if (scope !== NEW_ZONE && getNode(config, a, scope)) setScope(firstFree(a));
                  }}
                  className={`flex flex-col items-center rounded-xl border p-3 transition-colors ${a === app ? 'border-brand-500 bg-brand-500/10 text-slate-100' : 'border-slate-700 bg-slate-800/50 text-slate-400 hover:border-slate-600'}`}
                >
                  <Icon className="h-5 w-5" />
                  <span className="mt-1 text-sm font-semibold">{APP_INFO[a].label}</span>
                  <span className="text-[11px] text-slate-500">{APP_INFO[a].media}</span>
                </button>
              );
            })}
          </div>
        </div>

        <div>
          <span className={labelCls}>Where does it belong?</span>
          <div className="space-y-2">
            {options.map((o) => (
              <label
                key={o.scope}
                className={`flex items-center space-x-3 rounded-xl border px-3 py-2 ${o.taken ? 'cursor-not-allowed border-slate-800 opacity-50' : scope === o.scope ? 'cursor-pointer border-brand-500 bg-brand-500/10' : 'cursor-pointer border-slate-700 bg-slate-800/50 hover:border-slate-600'}`}
              >
                <input type="radio" name="arr-scope" checked={scope === o.scope} disabled={o.taken} onChange={() => setScope(o.scope)} className="text-brand-600 focus:ring-brand-500" />
                <span className="min-w-0">
                  <span className="block text-sm font-semibold text-slate-200">{o.title}</span>
                  <span className="block text-xs text-slate-400">{o.taken ? `Already has a ${info.label}` : o.hint}</span>
                </span>
              </label>
            ))}
          </div>
          {scope === NEW_ZONE && (
            <input autoFocus value={zoneName} onChange={(e) => setZoneName(e.target.value)} placeholder="Zone name, e.g. Anime" aria-label="Zone name" className={`${inputCls} mt-2`} />
          )}
        </div>

        <div className="space-y-3">
          <div>
            <label htmlFor="arr-url" className={labelCls}>Address</label>
            <input id="arr-url" value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} placeholder={`http://192.168.1.50:${info.port}`} className={inputCls} />
          </div>
          <div>
            <label htmlFor="arr-key" className={labelCls}>API Key</label>
            <input id="arr-key" type="password" autoComplete="off" value={apiKey} onChange={(e) => setApiKey(e.target.value)} placeholder={`In ${info.label}: Settings → General`} className={inputCls} />
          </div>
          <div>
            <label htmlFor="arr-name" className={labelCls}>Name (optional)</label>
            <input id="arr-name" value={name} onChange={(e) => setName(e.target.value)} placeholder={defaultName} className={inputCls} />
          </div>
          <ConnectionTest app={app} node={node} />
        </div>

        <div className="flex justify-end space-x-3 border-t border-slate-800 pt-4">
          <button type="button" onClick={onClose} className="rounded-lg px-4 py-2 text-sm font-medium text-slate-400 hover:bg-slate-800 hover:text-white">Cancel</button>
          <button type="submit" disabled={!ready} className="rounded-lg bg-brand-600 px-5 py-2 text-sm font-semibold text-white hover:bg-brand-500 disabled:opacity-50">
            Add {info.label}
          </button>
        </div>
      </form>
    </div>,
    document.body,
  );
};

/** One "copies its library to" row: another server, or a link to an instance configured here. */
const ReplicaRow: React.FC<{
  config: AppConfig;
  app: ArrApp;
  id: string;
  replica: ArrNodeConfig;
  onChange: (r: ArrNodeConfig) => void;
  onRemove: () => void;
}> = ({ config, app, id, replica, onChange, onRemove }) => {
  const [choices, setChoices] = useState<{ folders: string[]; profiles: string[] }>({ folders: [], profiles: [] });
  const linked = replica.instance ? getNode(config, app, linkedScope(replica.instance)) : undefined;
  const target = linked || replica;

  return (
    <div className="space-y-3 rounded-xl border border-slate-800 bg-slate-900/60 p-3.5">
      <div className="flex items-center justify-between">
        <span className="text-sm font-semibold text-slate-200">
          {replica.instance ? `${scopeName(config, linkedScope(replica.instance))}: ${linked?.name ?? 'missing instance'}` : replica.name || 'Another server'}
        </span>
        <button type="button" onClick={onRemove} aria-label="Stop copying to this instance" title="Stop copying to this instance" className="text-rose-400 hover:text-rose-300">
          <Trash2 className="h-4 w-4" />
        </button>
      </div>
      {!replica.instance && (
        <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
          <input value={replica.name} placeholder="Name" aria-label="Replica name" onChange={(e) => onChange({ ...replica, name: e.target.value })} className={inputCls} />
          <input value={replica.base_url} placeholder={`http://host:${APP_INFO[app].port}`} aria-label="Replica address" onChange={(e) => onChange({ ...replica, base_url: e.target.value })} className={inputCls} />
          <input type="password" autoComplete="off" value={replica.api_key} placeholder="API Key" aria-label="Replica API key" onChange={(e) => onChange({ ...replica, api_key: e.target.value })} className={inputCls} />
        </div>
      )}
      <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
        <div>
          <label htmlFor={`${id}-root`} className={labelCls}>Root folder</label>
          <input id={`${id}-root`} list={`${id}-roots`} value={replica.base_path || ''} placeholder="Its first root folder" onChange={(e) => onChange({ ...replica, base_path: e.target.value || undefined })} className={inputCls} />
          <datalist id={`${id}-roots`}>{choices.folders.map((f) => <option key={f} value={f} />)}</datalist>
        </div>
        <div>
          <label htmlFor={`${id}-profile`} className={labelCls}>Quality profile</label>
          <input id={`${id}-profile`} list={`${id}-profiles`} value={replica.quality_profile || ''} placeholder="Same name as the source" onChange={(e) => onChange({ ...replica, quality_profile: e.target.value || undefined })} className={inputCls} />
          <datalist id={`${id}-profiles`}>{choices.profiles.map((p) => <option key={p} value={p} />)}</datalist>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-3">
        <ConnectionTest app={app} node={target} onResult={(r) => setChoices({ folders: r.root_folders || [], profiles: r.quality_profiles || [] })} />
        {choices.profiles.length > 0 && <span className="text-xs text-slate-500">Profiles there: {choices.profiles.join(', ')}</span>}
      </div>
    </div>
  );
};

const timeAgo = (iso: string) => {
  const secs = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 1000));
  if (secs < 60) return 'just now';
  if (secs < 3600) return `${Math.round(secs / 60)} min ago`;
  if (secs < 86400) return `${Math.round(secs / 3600)} h ago`;
  return `${Math.round(secs / 86400)} d ago`;
};

/** Callback status for one instance: is it sending its events to Conduit? With buttons to set it
 * up or fix it through the instance's own API, and to send a test. */
const CallbackPanel: React.FC<{
  app: ArrApp;
  scope: Scope;
  status?: ArrCallbackStatus;
  loading: boolean;
  conduitUrl: string;
  dirty: boolean;
  onStatus: (s: ArrCallbackStatus) => void;
  manualUrl: string;
}> = ({ app, scope, status, loading, conduitUrl, dirty, onStatus, manualUrl }) => {
  const info = APP_INFO[app];
  const [busy, setBusy] = useState<'setup' | 'test' | null>(null);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  const [copied, setCopied] = useState(false);
  const zoneId = scope === GLOBAL ? null : scope;

  const run = async (kind: 'setup' | 'test') => {
    setBusy(kind);
    setResult(null);
    try {
      const r = kind === 'setup' ? await setupArrCallback(app, zoneId, conduitUrl) : await testArrCallback(app, zoneId);
      setResult({ ok: r.success, text: r.message });
      if (r.status) onStatus(r.status);
    } catch (e) {
      setResult({ ok: false, text: e instanceof Error ? e.message : String(e) });
    }
    setBusy(null);
  };

  const state = status?.state;
  const badge =
    state === 'connected'
      ? { cls: 'border-emerald-500/30 bg-emerald-500/10 text-emerald-300', Icon: CheckCircle2, text: 'Sending events to Conduit' }
      : state === 'needs_fix'
        ? { cls: 'border-amber-500/30 bg-amber-500/10 text-amber-200', Icon: AlertTriangle, text: 'Needs fixing' }
        : state === 'missing'
          ? { cls: 'border-rose-500/30 bg-rose-500/10 text-rose-300', Icon: XCircle, text: 'Not set up' }
          : state === 'unreachable'
            ? { cls: 'border-rose-500/30 bg-rose-500/10 text-rose-300', Icon: XCircle, text: "Can't check" }
            : { cls: 'border-slate-700 bg-slate-800 text-slate-400', Icon: Plug, text: loading ? 'Checking…' : dirty ? 'Save to check' : 'Not checked' };
  const originOf = (u?: string | null) => {
    try {
      return u ? new URL(u).origin : null;
    } catch {
      return null;
    }
  };
  // A working webhook only gets a button when the address above is a different one.
  const target = originOf(conduitUrl);
  const switching = state === 'connected' && target !== null && originOf(status?.webhook_url) !== target;
  const showSetup = state === 'missing' || state === 'needs_fix' || switching;

  return (
    <div className="space-y-2 rounded-lg border border-slate-800 bg-slate-900/40 p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center space-x-2">
          <span className="text-xs font-semibold uppercase tracking-wider text-slate-400">Callback to Conduit</span>
          <span className={`flex items-center space-x-1 rounded-full border px-2 py-0.5 text-[11px] font-semibold ${badge.cls}`}>
            <badge.Icon className="h-3 w-3" />
            <span>{badge.text}</span>
          </span>
        </div>
        <div className="flex items-center space-x-2">
          {showSetup && (
            <button
              type="button"
              disabled={busy !== null || dirty}
              onClick={() => run('setup')}
              title={dirty ? 'Save your changes first' : `Write the webhook into ${info.label} for you`}
              className="rounded-lg bg-brand-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-brand-500 disabled:opacity-50"
            >
              {busy === 'setup' ? `Saving in ${info.label}…` : switching ? `Switch to ${target}` : state === 'missing' ? 'Set it up' : 'Fix it'}
            </button>
          )}
          {(state === 'connected' || state === 'needs_fix') && (
            <button
              type="button"
              disabled={busy !== null || dirty}
              onClick={() => run('test')}
              className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50"
            >
              {busy === 'test' ? 'Testing…' : 'Send a test'}
            </button>
          )}
        </div>
      </div>

      {status?.webhook_url && (
        <p className="break-all font-mono text-[11px] text-slate-400">
          {status.webhook_name ? `${status.webhook_name}: ` : ''}
          {status.webhook_url}
        </p>
      )}
      {status?.problems?.map((p) => (
        <p key={p} className={`text-xs ${state === 'unreachable' || state === 'missing' ? 'text-rose-300' : 'text-amber-200'}`}>{p}</p>
      ))}
      <p className="text-[11px] text-slate-500">
        {status?.last_received_at ? `Last event from ${info.label}: ${timeAgo(status.last_received_at)}.` : state ? `No events from ${info.label} since Conduit last started.` : ''}
        {state && state !== 'connected' && state !== 'unreachable' && ` "${state === 'missing' ? 'Set it up' : 'Fix it'}" writes the webhook into ${info.label} using the address above, with every event on, and ${info.label} tests it before saving.`}
      </p>
      {result && <p className={`whitespace-pre-line text-xs ${result.ok ? 'text-emerald-400' : 'text-rose-400'}`}>{result.text}</p>}

      <details>
        <summary className="cursor-pointer text-[11px] text-slate-500 hover:text-slate-300">Set it up by hand</summary>
        <div className="mt-2 flex space-x-2">
          <input readOnly value={manualUrl} aria-label="Webhook URL for this instance" className={`${inputCls} font-mono text-xs`} />
          <button
            type="button"
            onClick={() => {
              navigator.clipboard.writeText(manualUrl);
              setCopied(true);
              setTimeout(() => setCopied(false), 2000);
            }}
            className="flex shrink-0 items-center space-x-1 rounded-lg border border-slate-700 bg-slate-800 px-3 text-xs font-semibold text-slate-200 hover:bg-slate-700"
          >
            {copied ? <Check className="h-3.5 w-3.5 text-emerald-400" /> : <Copy className="h-3.5 w-3.5" />}
            <span>{copied ? 'Copied' : 'Copy'}</span>
          </button>
        </div>
        <p className="mt-1 text-xs text-slate-400">
          In {info.label}: Settings → Connect → Webhook. Tick {info.events}.
          {scope !== GLOBAL && ' Use this exact address: it is how Conduit knows the events belong to this zone.'}
        </p>
      </details>
    </div>
  );
};

const InstanceCard: React.FC<{
  config: AppConfig;
  app: ArrApp;
  scope: Scope;
  node: ArrNodeConfig;
  setConfig: (c: AppConfig) => void;
  callback?: ArrCallbackStatus;
  callbacksLoading: boolean;
  conduitUrl: string;
  dirty: boolean;
  onCallbackStatus: (s: ArrCallbackStatus) => void;
  dlClient?: DownloadClientInstance;
  onDlClient: (next: DownloadClientInstance) => void;
  reloadDlClients: () => void;
}> = ({ config, app, scope, node, setConfig, callback, callbacksLoading, conduitUrl, dirty, onCallbackStatus, dlClient, onDlClient, reloadDlClients }) => {
  const info = APP_INFO[app];
  const id = `${app}-${scope}`;
  const replicas = getReplicas(config, app, scope);
  const update = (patch: Partial<ArrNodeConfig>) => setConfig(setNode(config, app, scope, { ...node, ...patch }));
  const updateReplicas = (next: ArrNodeConfig[]) => setConfig(setReplicas(config, app, scope, next));
  const webhook = `${conduitUrl.replace(/\/+$/, '')}/api/${app}/inbound${scope === GLOBAL ? '' : `?zone=${encodeURIComponent(scope)}`}`;
  const linkable = scopesOf(config).filter(
    (s) => s !== scope && getNode(config, app, s) && !replicas.some((r) => r.instance === linkTo(s)),
  );

  const addReplica = (value: string) => {
    if (!value) return;
    const base = { base_url: '', api_key: '', version: info.version };
    updateReplicas([
      ...replicas,
      value === 'server'
        ? { ...base, name: `${info.label} copy ${replicas.length + 1}` }
        : { ...base, name: getNode(config, app, value.slice(5))?.name || value, instance: linkTo(value.slice(5)) },
    ]);
  };

  return (
    <div className="space-y-4 rounded-xl border border-slate-800 bg-slate-800/40 p-4">
      <div className="flex items-center justify-between">
        <div className="flex min-w-0 items-center space-x-2.5">
          {scope === GLOBAL ? (
            <span className="flex shrink-0 items-center space-x-1 rounded-full border border-slate-600 bg-slate-800 px-2 py-0.5 text-[11px] font-semibold text-slate-300"><Globe className="h-3 w-3" /><span>Global</span></span>
          ) : (
            <span className="flex shrink-0 items-center space-x-1 rounded-full border border-purple-500/30 bg-purple-500/10 px-2 py-0.5 text-[11px] font-semibold text-purple-300"><Boxes className="h-3 w-3" /><span>{scopeName(config, scope)}</span></span>
          )}
          <span className="truncate text-sm font-bold text-slate-100">{node.name || info.label}</span>
        </div>
        <div className="flex shrink-0 items-center space-x-4">
          {scope === GLOBAL && (
            <label className="flex items-center space-x-2 text-xs text-slate-300">
              <input
                type="checkbox"
                checked={config[app].enabled}
                onChange={(e) => setConfig({ ...config, [app]: { ...config[app], enabled: e.target.checked } })}
                className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
              />
              <span>Enabled</span>
            </label>
          )}
          <button
            type="button"
            aria-label={`Remove ${node.name || info.label}`}
            title="Remove from Conduit"
            onClick={() => {
              if (window.confirm(`Remove ${node.name || info.label} from Conduit? ${info.label} itself and its library are not touched.`)) setConfig(removeArrInstance(config, app, scope));
            }}
            className="text-rose-400 hover:text-rose-300"
          >
            <Trash2 className="h-4 w-4" />
          </button>
        </div>
      </div>

      <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
        <div>
          <label htmlFor={`${id}-name`} className={labelCls}>Name</label>
          <input id={`${id}-name`} value={node.name} placeholder={info.label} onChange={(e) => update({ name: e.target.value })} className={inputCls} />
        </div>
        <div>
          <label htmlFor={`${id}-url`} className={labelCls}>Address</label>
          <input id={`${id}-url`} value={node.base_url} placeholder={`http://192.168.1.50:${info.port}`} onChange={(e) => update({ base_url: e.target.value })} className={inputCls} />
        </div>
        <div>
          <label htmlFor={`${id}-key`} className={labelCls}>API Key</label>
          <input id={`${id}-key`} type="password" autoComplete="off" value={node.api_key} onChange={(e) => update({ api_key: e.target.value })} className={inputCls} />
        </div>
      </div>
      <ConnectionTest app={app} node={node} />

      {app !== 'lidarr' && (
        <details className="rounded-lg border border-slate-800 bg-slate-900/40 px-3 py-2">
          <summary className="cursor-pointer text-xs font-semibold text-slate-300">Plex path mapping (optional)</summary>
          <p className="mt-2 text-xs text-slate-400">
            After an import, rename or delete, Conduit asks Plex to rescan just that {app === 'sonarr' ? 'show' : 'movie'}. When this instance and Plex see the library at
            different paths, Conduit asks every Plex {app === 'sonarr' ? 'TV' : 'movie'} library to scan the folder, and Plex skips the ones without it. Fill these in to scan only the right library.
          </p>
          <div className="mt-2 grid grid-cols-1 md:grid-cols-2 gap-3">
            <div>
              <label htmlFor={`${id}-mapfrom`} className={labelCls}>Root folder as {info.label} sees it</label>
              <input id={`${id}-mapfrom`} value={node.plex_map_from || ''} placeholder={app === 'sonarr' ? '/tv' : '/movies'} onChange={(e) => update({ plex_map_from: e.target.value || undefined })} className={inputCls} />
            </div>
            <div>
              <label htmlFor={`${id}-mapto`} className={labelCls}>Same folder as Plex sees it</label>
              <input id={`${id}-mapto`} value={node.plex_map_to || ''} placeholder={app === 'sonarr' ? '/data/TV' : '/data/Movies'} onChange={(e) => update({ plex_map_to: e.target.value || undefined })} className={inputCls} />
            </div>
          </div>
        </details>
      )}

      <CallbackPanel
        app={app}
        scope={scope}
        status={callback}
        loading={callbacksLoading}
        conduitUrl={conduitUrl}
        dirty={dirty}
        onStatus={onCallbackStatus}
        manualUrl={webhook}
      />

      <DownloadClientPanel
        label={node.name || info.label}
        zoneId={scope === GLOBAL ? null : scope}
        instance={dlClient}
        conduitUrl={conduitUrl}
        dirty={dirty}
        onChange={onDlClient}
        onReload={reloadDlClients}
      />

      <div className="space-y-3 border-t border-slate-800 pt-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <span className="text-sm font-semibold text-slate-200">Copy this library to</span>
            <p className="text-xs text-slate-400">Adds anything the other instance is missing. Never removes anything or starts a search.</p>
          </div>
          <select
            value=""
            aria-label={`Add a copy target for ${node.name || info.label}`}
            onChange={(e) => addReplica(e.target.value)}
            className="rounded-lg border border-slate-700 bg-slate-800 px-2 py-1.5 text-xs font-semibold text-slate-200 focus:outline-none"
          >
            <option value="">Add a target…</option>
            {linkable.map((s) => (
              <option key={s} value={`inst:${s}`}>{scopeName(config, s)}: {getNode(config, app, s)?.name}</option>
            ))}
            <option value="server">Another server…</option>
          </select>
        </div>
        {replicas.map((r, i) => (
          <ReplicaRow
            key={i}
            id={`${id}-copy-${i}`}
            config={config}
            app={app}
            replica={r}
            onChange={(next) => updateReplicas(replicas.map((old, j) => (j === i ? next : old)))}
            onRemove={() => updateReplicas(replicas.filter((_, j) => j !== i))}
          />
        ))}
      </div>
    </div>
  );
};

export const ArrInstances: React.FC<{
  config: AppConfig;
  setConfig: (c: AppConfig) => void;
  /** Saves the settings; resolves to whether that worked. */
  onSave: () => Promise<boolean>;
  saving: boolean;
  dirty: boolean;
  /** Non-null while the "Add Instance" box is open, with anything already chosen. */
  adding: AddArrRequest | null;
  setAdding: (r: AddArrRequest | null) => void;
}> = ({ config, setConfig, onSave, saving, dirty, adding, setAdding }) => {
  const [copying, setCopying] = useState<ArrApp | null>(null);
  // Conduit's address as the Arr apps reach it. Defaults to the address this page is open on.
  const [conduitUrl, setConduitUrl] = useState(() => localStorage.getItem('conduit_callback_url') || window.location.origin);
  const [callbacks, setCallbacks] = useState<ArrCallbackStatus[]>([]);
  const [callbacksLoading, setCallbacksLoading] = useState(false);
  const [callbacksError, setCallbacksError] = useState<string | null>(null);

  const loadCallbacks = async () => {
    setCallbacksLoading(true);
    setCallbacksError(null);
    try {
      const list = await fetchArrCallbacks();
      setCallbacks(list);
      // Until the address is changed here, start from the one the existing webhooks use.
      if (!localStorage.getItem('conduit_callback_url')) {
        const existing = list.find((c) => c.webhook_url)?.webhook_url;
        if (existing) {
          try {
            setConduitUrl(new URL(existing).origin);
          } catch {
            // Not a URL: keep the default.
          }
        }
      }
    } catch (e) {
      setCallbacksError(e instanceof Error ? e.message : String(e));
    }
    setCallbacksLoading(false);
  };
  const [dlClients, setDlClients] = useState<DownloadClientInstance[]>([]);
  const loadDlClients = async () => {
    try {
      setDlClients(await fetchDownloadClients());
    } catch {
      // Shown per instance as "loading"; the webhook check above reports connection problems.
    }
  };
  const dlClientFor = (app: ArrApp, scope: Scope) => dlClients.find((d) => d.app === app && (d.zone_id || GLOBAL) === scope);
  const replaceDlClient = (next: DownloadClientInstance) =>
    setDlClients((list) => [...list.filter((d) => !(d.app === next.app && (d.zone_id || null) === (next.zone_id || null))), next]);
  // Check once the saved settings match what's on screen (the check uses the saved ones).
  useEffect(() => {
    if (!dirty) {
      loadCallbacks();
      loadDlClients();
    }
  }, [dirty]);
  const callbackFor = (app: ArrApp, scope: Scope) =>
    callbacks.find((c) => c.app === app && (c.zone_id || GLOBAL) === scope);
  const replaceCallback = (next: ArrCallbackStatus) =>
    setCallbacks((list) => [...list.filter((c) => !(c.app === next.app && (c.zone_id || null) === (next.zone_id || null))), next]);
  const [copyResult, setCopyResult] = useState<Partial<Record<ArrApp, { ok: boolean; text: string }>>>({});

  const copyNow = async (app: ArrApp) => {
    setCopying(app);
    setCopyResult((r) => ({ ...r, [app]: undefined }));
    let outcome: { ok: boolean; text: string };
    try {
      if (dirty && !(await onSave())) throw new Error('Your changes could not be saved, so nothing was copied.');
      const res = await triggerArrSyncNow(app);
      outcome = { ok: res.status !== 'error', text: res.message };
    } catch (e: any) {
      outcome = { ok: false, text: e.message };
    }
    setCopyResult((r) => ({ ...r, [app]: outcome }));
    setCopying(null);
  };

  return (
    <>
    <div className="max-w-5xl space-y-6">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h2 className="text-lg font-bold text-slate-200">Sonarr, Radarr &amp; Lidarr Instances</h2>
          <p className="mt-1 text-sm text-slate-400">
            One global instance of each app, plus one per zone. A zone without its own instance uses the global one.
          </p>
        </div>
        <button
          type="button"
          onClick={() => setAdding({})}
          className="flex shrink-0 items-center space-x-1.5 rounded-xl bg-brand-600 px-4 py-2 text-sm font-semibold text-white hover:bg-brand-500"
        >
          <Plus className="h-4 w-4" />
          <span>Add Instance</span>
        </button>
      </div>

      {dirty && (
        <div className="flex items-center justify-between rounded-xl border border-amber-500/30 bg-amber-500/10 px-4 py-2.5 text-sm text-amber-200">
          <span>These changes aren't saved yet.</span>
          <button type="button" onClick={onSave} disabled={saving} className="rounded-lg bg-amber-500 px-3 py-1.5 text-xs font-bold text-slate-950 hover:bg-amber-400 disabled:opacity-50">
            {saving ? 'Saving...' : 'Save now'}
          </button>
        </div>
      )}

      <div className="space-y-2 rounded-2xl border border-slate-800 bg-slate-900/60 p-4">
        <div className="flex flex-wrap items-end gap-3">
          <div className="min-w-[16rem] flex-1">
            <label htmlFor="conduit-callback-url" className={labelCls}>Conduit's address, as Sonarr, Radarr and Lidarr reach it</label>
            <input
              id="conduit-callback-url"
              value={conduitUrl}
              onChange={(e) => {
                setConduitUrl(e.target.value);
                localStorage.setItem('conduit_callback_url', e.target.value);
              }}
              placeholder="https://conduit.example.com"
              className={`${inputCls} font-mono`}
            />
          </div>
          <button
            type="button"
            onClick={loadCallbacks}
            disabled={callbacksLoading || dirty}
            className="flex items-center space-x-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50"
          >
            <RotateCcw className={`h-3.5 w-3.5 ${callbacksLoading ? 'animate-spin' : ''}`} />
            <span>Check webhooks again</span>
          </button>
        </div>
        <p className="text-xs text-slate-400">
          Each instance below shows whether it sends its events to Conduit, and can set that up for you. An HTTPS address only works if the Arr app trusts Conduit's certificate; plain HTTP is fine on a private network or over a VPN.
        </p>
        {callbacksError && <p className="text-xs text-rose-400">{callbacksError}</p>}
      </div>

      {ARR_APPS.map((app) => {
        const info = APP_INFO[app];
        const Icon = info.icon;
        const scopes = scopesOf(config).filter((s) => getNode(config, app, s));
        const hasReplicas = scopes.some((s) => getReplicas(config, app, s).length > 0);
        const result = copyResult[app];
        return (
          <section key={app} className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
            <div className="flex items-center justify-between">
              <div className="flex items-center space-x-2.5">
                <div className={`rounded-lg border p-2 ${info.color}`}><Icon className="h-5 w-5" /></div>
                <div>
                  <h3 className="text-base font-bold text-slate-100">{info.label}</h3>
                  <p className="text-xs text-slate-400">{info.media}</p>
                </div>
              </div>
              <button type="button" onClick={() => setAdding({ app })} className="flex items-center space-x-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700">
                <Plus className="h-3.5 w-3.5" />
                <span>Add {info.label}</span>
              </button>
            </div>

            {scopes.length === 0 && <p className="rounded-xl border border-dashed border-slate-700 p-6 text-center text-sm text-slate-500">No {info.label} added yet.</p>}
            {scopes.map((s) => (
              <InstanceCard
                key={s}
                config={config}
                app={app}
                scope={s}
                node={getNode(config, app, s)!}
                setConfig={setConfig}
                callback={callbackFor(app, s)}
                callbacksLoading={callbacksLoading}
                conduitUrl={conduitUrl}
                dirty={dirty}
                onCallbackStatus={replaceCallback}
                dlClient={dlClientFor(app, s)}
                onDlClient={replaceDlClient}
                reloadDlClients={loadDlClients}
              />
            ))}

            {hasReplicas && (
              <div className="space-y-2 border-t border-slate-800 pt-4">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <label className="flex items-center space-x-2 text-xs text-slate-400">
                    <span>Copy libraries every</span>
                    <input
                      type="number"
                      min={5}
                      value={config[app].sync_interval_mins}
                      onChange={(e) => setConfig({ ...config, [app]: { ...config[app], sync_interval_mins: Number(e.target.value) } })}
                      className="w-20 rounded border border-slate-700 bg-slate-800 px-2 py-1 text-slate-200"
                    />
                    <span>minutes</span>
                  </label>
                  <button type="button" onClick={() => copyNow(app)} disabled={copying !== null} className="flex items-center space-x-1.5 rounded-lg bg-brand-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-brand-500 disabled:opacity-50">
                    <RotateCcw className={`h-3.5 w-3.5 ${copying === app ? 'animate-spin' : ''}`} />
                    <span>{copying === app ? 'Copying...' : dirty ? 'Save & copy now' : 'Copy now'}</span>
                  </button>
                </div>
                {result && <p className={`whitespace-pre-line text-xs ${result.ok ? 'text-emerald-400' : 'text-rose-400'}`}>{result.text}</p>}
              </div>
            )}
          </section>
        );
      })}
    </div>
    {adding && (
      <AddInstanceModal
        config={config}
        request={adding}
        onClose={() => setAdding(null)}
        onAdd={(next) => {
          setConfig(next);
          setAdding(null);
        }}
      />
    )}
    </>
  );
};
