import React, { useEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, Download, Plug, XCircle } from 'lucide-react';
import {
  connectDownloadClient,
  disconnectDownloadClient,
  DownloadClientActionResult,
  DownloadClientInspect,
  DownloadClientInstance,
  inspectDownloadClients,
  saveDownloadClientRouting,
} from '../services/api';

const inputCls = 'w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none';
const labelCls = 'block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1';
const btn = 'rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50';
const primaryBtn = 'rounded-lg bg-brand-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-brand-500 disabled:opacity-50';

const ago = (iso?: string | null) => {
  if (!iso) return null;
  const secs = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 1000));
  if (secs < 60) return 'just now';
  if (secs < 3600) return `${Math.round(secs / 60)} min ago`;
  if (secs < 86400) return `${Math.round(secs / 3600)} h ago`;
  return `${Math.round(secs / 86400)} d ago`;
};

const STATUS_WORDS: Record<string, string> = {
  held: 'waiting for a fetcher',
  added: 'downloading',
  staged: 'checking',
  ready: 'ready to import',
  imported: 'imported',
};

/**
 * Conduit as this instance's download client: which fetcher gets its downloads, how the queue
 * folder maps to the instance's view, and a button that sets the client up in the Arr app.
 */
export const DownloadClientPanel: React.FC<{
  label: string;
  zoneId: string | null;
  instance?: DownloadClientInstance;
  conduitUrl: string;
  dirty: boolean;
  onChange: (next: DownloadClientInstance) => void;
  onReload: () => void;
}> = ({ label, zoneId, instance, conduitUrl, dirty, onChange, onReload }) => {
  const [primary, setPrimary] = useState('');
  const [backup, setBackup] = useState('');
  const [category, setCategory] = useState('');
  const [pathFrom, setPathFrom] = useState('');
  const [pathTo, setPathTo] = useState('');
  const [busy, setBusy] = useState<null | 'save' | 'inspect' | 'connect' | 'disconnect'>(null);
  const [inspect, setInspect] = useState<DownloadClientInspect | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [blackhole, setBlackhole] = useState<'handover' | 'keep' | 'disable' | 'leave'>('handover');
  const [restoreBlackhole, setRestoreBlackhole] = useState(true);
  const [result, setResult] = useState<{ ok: boolean; text: string; r?: DownloadClientActionResult } | null>(null);

  useEffect(() => {
    if (!instance) return;
    const c = instance.config;
    setPrimary(c.fetchers[0] || '');
    setBackup(c.fallback ? c.fetchers[1] || '' : '');
    setCategory(c.category || '');
    setPathFrom(c.path_from || '');
    setPathTo(c.path_to || '');
  }, [instance]);

  if (!instance) {
    return (
      <div className="rounded-lg border border-slate-800 bg-slate-900/40 p-3 text-xs text-slate-500">
        {dirty ? 'Save to set up the download client.' : 'Loading the download client settings…'}
      </div>
    );
  }

  const app = instance.app;
  const c = instance.config;
  const fetchers = [primary, backup].filter(Boolean);
  const changed =
    (c.fetchers[0] || '') !== primary ||
    (c.fallback ? c.fetchers[1] || '' : '') !== backup ||
    (c.category || '') !== category ||
    (c.path_from || '') !== pathFrom ||
    (c.path_to || '') !== pathTo;

  const save = async () => {
    setBusy('save');
    setResult(null);
    try {
      const next = await saveDownloadClientRouting(app, zoneId, { fetchers, fallback: backup !== '', category, path_from: pathFrom, path_to: pathTo });
      onChange(next);
      setResult({ ok: true, text: 'Saved.' });
    } catch (e) {
      setResult({ ok: false, text: e instanceof Error ? e.message : String(e) });
    }
    setBusy(null);
  };

  const check = async (thenConfirm: boolean) => {
    setBusy('inspect');
    setResult(null);
    try {
      const r = await inspectDownloadClients(app, zoneId);
      setInspect(r);
      if (!pathFrom && !pathTo && r.suggested_path_from && r.suggested_path_to) {
        setPathFrom(r.suggested_path_from);
        setPathTo(r.suggested_path_to);
      }
      if (thenConfirm) setConfirming(true);
    } catch (e) {
      setResult({ ok: false, text: e instanceof Error ? e.message : String(e) });
    }
    setBusy(null);
  };

  const connect = async () => {
    setBusy('connect');
    setResult(null);
    try {
      if (changed) {
        onChange(await saveDownloadClientRouting(app, zoneId, { fetchers, fallback: backup !== '', category, path_from: pathFrom, path_to: pathTo }));
      }
      const r = await connectDownloadClient(app, zoneId, conduitUrl, blackhole);
      setResult({ ok: r.success, text: r.message, r });
      setConfirming(false);
      onReload();
    } catch (e) {
      setResult({ ok: false, text: e instanceof Error ? e.message : String(e) });
    }
    setBusy(null);
  };

  const disconnect = async () => {
    if (!window.confirm(`Stop using Conduit as ${label}'s download client? Downloads already on the fetchers carry on.`)) return;
    setBusy('disconnect');
    setResult(null);
    try {
      const r = await disconnectDownloadClient(app, zoneId, restoreBlackhole);
      setResult({ ok: r.success, text: r.message, r });
      onReload();
    } catch (e) {
      setResult({ ok: false, text: e instanceof Error ? e.message : String(e) });
    }
    setBusy(null);
  };

  const badge = instance.connected
    ? { cls: 'border-emerald-500/30 bg-emerald-500/10 text-emerald-300', Icon: CheckCircle2, text: 'Conduit is the download client' }
    : instance.route_problem
      ? { cls: 'border-amber-500/30 bg-amber-500/10 text-amber-200', Icon: AlertTriangle, text: 'Choose a fetcher' }
      : { cls: 'border-slate-700 bg-slate-800 text-slate-400', Icon: Plug, text: 'Not set up' };
  const blackholes = inspect?.clients.filter((x) => x.implementation === 'TorrentBlackhole') || [];
  const counts = Object.entries(instance.counts || {}).filter(([k]) => STATUS_WORDS[k]);
  const onlyFetcher = instance.fetcher_options.length === 1 ? instance.fetcher_options[0] : null;

  return (
    <div className="space-y-3 rounded-lg border border-slate-800 bg-slate-900/40 p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center space-x-2">
          <Download className="h-3.5 w-3.5 text-slate-400" />
          <span className="text-xs font-semibold uppercase tracking-wider text-slate-400">Download client</span>
          <span className={`flex items-center space-x-1 rounded-full border px-2 py-0.5 text-[11px] font-semibold ${badge.cls}`}>
            <badge.Icon className="h-3 w-3" />
            <span>{badge.text}</span>
          </span>
        </div>
        <div className="flex items-center space-x-2">
          <button type="button" className={btn} disabled={busy !== null || dirty} onClick={() => check(false)}>
            {busy === 'inspect' ? 'Checking…' : `Check ${label}`}
          </button>
          {instance.connected ? (
            <button type="button" className={btn} disabled={busy !== null || dirty} onClick={disconnect}>
              {busy === 'disconnect' ? 'Removing…' : 'Stop using Conduit'}
            </button>
          ) : (
            <button
              type="button"
              className={primaryBtn}
              disabled={busy !== null || dirty || (fetchers.length === 0 && !onlyFetcher)}
              title={dirty ? 'Save your changes first' : `Add Conduit to ${label} as a download client`}
              onClick={() => check(true)}
            >
              Use Conduit as {label}'s download client
            </button>
          )}
        </div>
      </div>

      <p className="text-[11px] text-slate-400">
        {label} hands each download to Conduit, which sends it to the fetcher below and tells {label} when it's ready to import. Downloads are matched by their
        torrent hash, so {label} always knows what each one is for.
      </p>

      <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
        <div>
          <label className={labelCls} htmlFor={`dl-${app}-${zoneId}-primary`}>Send downloads to</label>
          <select id={`dl-${app}-${zoneId}-primary`} value={primary} onChange={(e) => setPrimary(e.target.value)} className={inputCls}>
            <option value="">{onlyFetcher ? `${onlyFetcher} (the only one here)` : 'Choose a fetcher…'}</option>
            {instance.fetcher_options.map((f) => (
              <option key={f} value={f}>{f}</option>
            ))}
          </select>
        </div>
        <div>
          <label className={labelCls} htmlFor={`dl-${app}-${zoneId}-backup`}>If it's offline</label>
          <select id={`dl-${app}-${zoneId}-backup`} value={backup} onChange={(e) => setBackup(e.target.value)} className={inputCls} disabled={!primary}>
            <option value="">Wait for it to come back</option>
            {instance.fetcher_options.filter((f) => f !== primary).map((f) => (
              <option key={f} value={f}>Use {f}</option>
            ))}
          </select>
        </div>
        <div>
          <label className={labelCls} htmlFor={`dl-${app}-${zoneId}-cat`}>Category</label>
          <input id={`dl-${app}-${zoneId}-cat`} value={category} onChange={(e) => setCategory(e.target.value)} className={inputCls} />
        </div>
      </div>

      <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
        <div>
          <label className={labelCls} htmlFor={`dl-${app}-${zoneId}-from`}>Queue folder as the fetcher sees it</label>
          <input id={`dl-${app}-${zoneId}-from`} value={pathFrom} placeholder="/media/queue" onChange={(e) => setPathFrom(e.target.value)} className={`${inputCls} font-mono`} />
        </div>
        <div>
          <label className={labelCls} htmlFor={`dl-${app}-${zoneId}-to`}>Same folder as {label} sees it</label>
          <input id={`dl-${app}-${zoneId}-to`} value={pathTo} placeholder="/queue" onChange={(e) => setPathTo(e.target.value)} className={`${inputCls} font-mono`} />
        </div>
      </div>
      <p className="text-[11px] text-slate-500">
        The fetcher's done-hook copies each finished download into a queue folder. Fill these in when {label} sees that folder at a different path; leave them empty when the paths are the same.
        {inspect?.suggested_path_from && inspect.suggested_path_to && ` From ${label}'s Blackhole settings: ${inspect.suggested_path_from} → ${inspect.suggested_path_to}.`}
      </p>

      {changed && (
        <div className="flex justify-end">
          <button type="button" className={primaryBtn} disabled={busy !== null} onClick={save}>
            {busy === 'save' ? 'Saving…' : 'Save download client settings'}
          </button>
        </div>
      )}

      {instance.route_problem && !changed && <p className="text-xs text-amber-200">{instance.route_problem}</p>}
      {!instance.route_problem && instance.routes_to.length > 0 && (
        <p className="text-[11px] text-slate-400">
          Downloads go to {instance.routes_to.join(', then ')}.
          {instance.last_call ? ` ${label} last called ${ago(instance.last_call)}.` : instance.connected ? ` No calls from ${label} since Conduit started.` : ''}
          {counts.length > 0 && ` Now: ${counts.map(([k, n]) => `${n} ${STATUS_WORDS[k]}`).join(', ')}.`}
        </p>
      )}

      {instance.connected && (c.blackhole_handover?.length ?? 0) > 0 && (
        <p className="text-[11px] text-slate-400">
          {label}'s Blackhole client stays on until the downloads it started are imported; then Conduit turns it off. Until then {label} may list a finished download twice.
        </p>
      )}

      {inspect && (
        <div className="space-y-1 rounded-lg border border-slate-800 bg-slate-950/40 p-2 text-[11px] text-slate-300">
          <p className="font-semibold text-slate-400">{label}'s download clients</p>
          {inspect.clients.length === 0 && <p className="text-slate-500">None.</p>}
          {inspect.clients.map((x) => (
            <p key={x.id}>
              {x.name} ({x.implementation}{x.is_conduit ? ', Conduit' : ''}) · {x.enable ? `on, priority ${x.priority}` : 'off'}
              {x.watch_folder ? ` · imports from ${x.watch_folder}` : ''}
            </p>
          ))}
          {inspect.completed_download_handling === false && (
            <p className="text-amber-200">Completed Download Handling is off in {label}, so it won't import from any download client. Turn it on in {label}: Settings → Download Clients.</p>
          )}
          {inspect.folder_checks.map((f) => (
            <p key={f.path} className={f.visible ? 'text-emerald-400' : 'text-amber-200'}>
              {f.visible ? '✓' : '✗'} {label} {f.visible ? 'can see' : "can't see"} {f.path}
            </p>
          ))}
        </div>
      )}

      {confirming && !instance.connected && (
        <div className="space-y-2 rounded-lg border border-brand-500/30 bg-brand-500/5 p-3 text-xs text-slate-200">
          <p className="font-semibold">This will change {label}:</p>
          <ul className="list-disc space-y-0.5 pl-5 text-slate-300">
            <li>
              Add a qBittorrent download client named "Conduit" at {conduitUrl.replace(/\/+$/, '')}{instance.url_base}, category "{category || c.category}", priority 1. {label} tests it before saving.
            </li>
            <li>Make a key that only works for this download client.</li>
            {blackholes.length > 0 && (
              <li>
                {blackholes.map((b) => `"${b.name}"`).join(', ')}:{' '}
                <select value={blackhole} onChange={(e) => setBlackhole(e.target.value as 'handover' | 'keep' | 'disable' | 'leave')} className="rounded border border-slate-700 bg-slate-800 px-1 py-0.5 text-xs">
                  <option value="handover">turn off once the downloads it started are imported (recommended)</option>
                  <option value="disable">turn off now (kept, so you can turn it back on)</option>
                  <option value="keep">keep on at the lowest priority</option>
                  <option value="leave">leave as it is</option>
                </select>
              </li>
            )}
          </ul>
          {blackholes.length > 0 && blackhole !== 'handover' && blackhole !== 'disable' && (
            <p className="text-amber-200">Blackhole reads the same queue folder, so while it's on {label} lists each finished download twice.</p>
          )}
          {blackholes.length > 0 && blackhole === 'disable' && (
            <p className="text-amber-200">Downloads Blackhole already started won't be imported automatically once it's off.</p>
          )}
          {inspect?.folder_checks.some((f) => !f.visible) && (
            <p className="text-amber-200">{label} can't see every queue folder yet. Downloads will reach the fetcher, but {label} can't import them until the path mapping is right.</p>
          )}
          <div className="flex justify-end space-x-2">
            <button type="button" className={btn} onClick={() => setConfirming(false)} disabled={busy !== null}>Cancel</button>
            <button type="button" className={primaryBtn} onClick={connect} disabled={busy !== null}>
              {busy === 'connect' ? `Setting up ${label}…` : 'Set it up'}
            </button>
          </div>
        </div>
      )}

      {instance.connected && (
        <label className="flex items-center space-x-2 text-[11px] text-slate-400">
          <input type="checkbox" checked={restoreBlackhole} onChange={(e) => setRestoreBlackhole(e.target.checked)} className="rounded border-slate-700 bg-slate-800" />
          <span>When I stop using Conduit, turn {label}'s Blackhole clients back on</span>
        </label>
      )}

      {result && (
        <div className={`space-y-0.5 text-xs ${result.ok ? 'text-emerald-400' : 'text-rose-400'}`}>
          <p className="flex items-center space-x-1">
            {result.ok ? <CheckCircle2 className="h-3.5 w-3.5" /> : <XCircle className="h-3.5 w-3.5" />}
            <span className="whitespace-pre-line">{result.text}</span>
          </p>
          {result.r?.steps.map((s) => <p key={s} className="text-slate-300">· {s}</p>)}
          {result.r?.warnings.map((w) => <p key={w} className="text-amber-200">⚠ {w}</p>)}
        </div>
      )}
    </div>
  );
};
