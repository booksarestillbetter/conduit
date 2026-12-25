import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { Check, ChevronDown, ChevronRight, CircleDashed, Copy, KeyRound, Plug, RefreshCw, TriangleAlert, X } from 'lucide-react';
import type { TransmissionNodeConfig, UnifiedTorrent } from '../types';
import {
  classifyDryRun,
  createToken,
  fetchFetcherSetup,
  fetchTorrents,
  setFetcherHook,
  setFetcherQueueFolders,
  type ClassifyResult,
  type FetcherSetupStatus,
} from '../services/api';

type StepState = 'done' | 'todo' | 'warn' | 'fail';

const STATE_STYLE: Record<StepState, { ring: string; icon: React.ReactNode }> = {
  done: { ring: 'border-emerald-500/40 bg-emerald-500/10 text-emerald-300', icon: <Check className="h-4 w-4" /> },
  todo: { ring: 'border-slate-700 bg-slate-800 text-slate-400', icon: <CircleDashed className="h-4 w-4" /> },
  warn: { ring: 'border-amber-500/40 bg-amber-500/10 text-amber-300', icon: <TriangleAlert className="h-4 w-4" /> },
  fail: { ring: 'border-rose-500/40 bg-rose-500/10 text-rose-300', icon: <X className="h-4 w-4" /> },
};

const Step: React.FC<{ n: number; title: string; state: StepState; children: React.ReactNode }> = ({ n, title, state, children }) => (
  <li className="flex gap-4">
    <div className={`mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-full border ${STATE_STYLE[state].ring}`}>
      {STATE_STYLE[state].icon}
    </div>
    <div className="min-w-0 flex-1 space-y-2 pb-5">
      <h4 className="text-sm font-semibold text-slate-100">
        {n}. {title}
      </h4>
      <div className="space-y-2 text-xs text-slate-400">{children}</div>
    </div>
  </li>
);

function ago(iso?: string | null): string {
  if (!iso) return '';
  const s = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 1000));
  if (s < 60) return 'just now';
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  return new Date(iso).toLocaleString();
}

const btn = 'inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold transition-colors disabled:opacity-40 disabled:cursor-not-allowed';
const primaryBtn = `${btn} bg-brand-600 text-white hover:bg-brand-500`;
const plainBtn = `${btn} bg-slate-800 text-slate-200 hover:bg-slate-700`;
const input = 'rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-mono text-slate-200 focus:border-brand-500 focus:outline-none';

/** Shell-safe for the parts of the install command we fill in. */
const plain = (v: string) => /^[A-Za-z0-9_.-]+$/.test(v);

// The container name typed for each fetcher, kept in this browser.
const CONTAINERS_KEY = 'conduit.fetcherSetup.containers';
function savedContainers(): Record<string, string> {
  try {
    const v = JSON.parse(localStorage.getItem(CONTAINERS_KEY) || '{}');
    return v && typeof v === 'object' ? v : {};
  } catch {
    return {};
  }
}

/** The container name to start with for a fetcher: the one used for it last time, else the
 *  fetcher's own name when it could be a container name (so a fetcher named after its
 *  container needs nothing typed), else what the image is called. */
function guessContainer(key: string, name: string, type = 'transmission', saved: Record<string, string> = savedContainers()): string {
  const last = saved[key];
  if (last && plain(last)) return last;
  if (/^[A-Za-z0-9][A-Za-z0-9_.-]*$/.test(name)) return name;
  return type;
}

/**
 * "Connect a fetcher": a numbered checklist for the done-hook that routes finished downloads into
 * the queue folders Sonarr/Radarr's Torrent Blackhole imports from. Each step checks itself
 * against the live fetcher and Arr apps, so someone new can follow it without knowing the parts.
 * Works for Transmission, qBittorrent and Deluge, written for Docker (linuxserver images).
 */
const FetcherSetupGuide: React.FC<{ nodes: Record<string, TransmissionNodeConfig> }> = ({ nodes }) => {
  const choices = useMemo(
    () =>
      Object.entries(nodes)
        .filter(([, n]) => n.enabled && (n.client_type ?? 'transmission') !== 'synapse')
        .map(([key, n]) => ({ key, name: n.name || key, type: n.client_type ?? 'transmission' })),
    [nodes],
  );
  const [node, setNode] = useState(choices[0]?.key ?? '');
  const [status, setStatus] = useState<FetcherSetupStatus | null>(null);
  const [loading, setLoading] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [token, setToken] = useState<string | null>(null);
  const [tokenError, setTokenError] = useState<string | null>(null);
  const [container, setContainerState] = useState(() =>
    choices[0] ? guessContainer(choices[0].key, choices[0].name, choices[0].type) : 'transmission',
  );
  // Each fetcher has its own container: switching fetchers never carries the last one over.
  useEffect(() => {
    const c = choices.find((x) => x.key === node);
    if (c) setContainerState(guessContainer(c.key, c.name, c.type));
  }, [node, choices]);
  const setContainer = (value: string) => {
    setContainerState(value);
    if (!node) return;
    const all = savedContainers();
    if (value && plain(value)) all[node] = value;
    else delete all[node];
    localStorage.setItem(CONTAINERS_KEY, JSON.stringify(all));
  };
  const [conduitUrl, setConduitUrl] = useState(window.location.origin);
  const [insecure, setInsecure] = useState(false);
  const [copied, setCopied] = useState(false);
  const [waitingForCheck, setWaitingForCheck] = useState(false);
  const [hookBusy, setHookBusy] = useState(false);
  const [hookError, setHookError] = useState<string | null>(null);
  const [torrents, setTorrents] = useState<UnifiedTorrent[] | null>(null);
  const [tryId, setTryId] = useState('');
  const [tryResult, setTryResult] = useState<ClassifyResult | null>(null);
  const [tryError, setTryError] = useState<string | null>(null);
  const [showTrace, setShowTrace] = useState(false);
  const [queueRoot, setQueueRoot] = useState('');
  const [hardlink, setHardlink] = useState(true);
  const [queueBusy, setQueueBusy] = useState(false);
  const [queueDone, setQueueDone] = useState<string[] | null>(null);
  const [queueError, setQueueError] = useState<string | null>(null);

  useEffect(() => {
    if (!node && choices[0]) setNode(choices[0].key);
  }, [choices, node]);

  const load = useCallback(async () => {
    if (!node) return;
    setLoading(true);
    try {
      setStatus(await fetchFetcherSetup(node));
      setLoadError(null);
    } catch (e) {
      setLoadError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, [node]);

  useEffect(() => {
    setStatus(null);
    setToken(null);
    setTorrents(null);
    setTryId('');
    setTryResult(null);
    setQueueRoot('');
    setQueueDone(null);
    void load();
  }, [load]);

  useEffect(() => {
    if (status?.suggested_queue_root && !queueRoot) setQueueRoot(status.suggested_queue_root);
  }, [status, queueRoot]);

  // After the install command is copied, look for the script's check every few seconds.
  useEffect(() => {
    if (!waitingForCheck) return;
    const started = Date.now();
    const timer = window.setInterval(() => {
      if (Date.now() - started > 10 * 60 * 1000) setWaitingForCheck(false);
      else void load();
    }, 5000);
    return () => window.clearInterval(timer);
  }, [waitingForCheck, load]);

  const check = status?.last_check ?? null;
  useEffect(() => {
    if (waitingForCheck && check?.at && Date.now() - new Date(check.at).getTime() < 10 * 60 * 1000) setWaitingForCheck(false);
  }, [check, waitingForCheck]);

  if (choices.length === 0) {
    return (
      <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 text-sm text-slate-400">
        Add a fetcher under <strong>Fetcher Nodes</strong> first. This checklist then walks you through connecting it.
      </div>
    );
  }

  const scriptPath = status?.suggested_script_path ?? '/config/conduit-fetch-hook.sh';
  const urlLooksLocal = /^https?:\/\/(localhost|127\.|\[::1\])/i.test(conduitUrl);
  const urlOk = /^https?:\/\/[A-Za-z0-9.:[\]_-]+(\/[A-Za-z0-9._~/-]*)?$/.test(conduitUrl.trim());
  const commandReady = !!token && plain(token) && plain(container) && urlOk;
  const base = conduitUrl.trim().replace(/\/+$/, '');
  const query = `node=${encodeURIComponent(node)}&url=${encodeURIComponent(base)}${insecure ? '&insecure=true' : ''}`;
  const installCmd =
    `docker exec -u abc ${plain(container) ? container : '<container>'} sh -c 'curl -fsS ${insecure ? '-k ' : ''}` +
    `-H "Authorization: Bearer ${token ?? '<token from step 2>'}" "${base}/api/sync/hook-script/install?${query}" ` +
    `-o ${scriptPath} && chmod 755 ${scriptPath} && ${scriptPath} --check'`;

  // Step states
  const reachState: StepState = !status ? 'todo' : status.reachable ? 'done' : 'fail';
  const tokenState: StepState = token || check ? 'done' : 'todo';
  const checkFailed = check?.dirs.some((d) => !d.writable) ?? false;
  const installState: StepState = check ? 'done' : 'todo';
  const outside = status?.queue_outside_downloads ?? false;
  const checkState: StepState = !check ? (outside ? 'warn' : 'todo') : checkFailed ? 'fail' : 'done';
  const queueTop = status?.queue_dirs[0]?.dir.split('/').filter(Boolean)[0];
  const hookOn = status?.hook_enabled === true;
  const hookOurs = hookOn && status?.hook_filename === scriptPath;
  const hookState: StepState = hookOurs ? 'done' : hookOn ? 'warn' : 'todo';
  const bh = status?.blackhole ?? [];
  const folderState: StepState = !status
    ? 'todo'
    : bh.some((b) => b.error || b.watch_folder_ok === false || b.torrent_folder_ok === false)
      ? 'fail'
      : bh.some((b) => b.watch_folder_ok === true)
        ? bh.some((b) => b.torrent_folder_ok == null && b.watch_folder_ok != null)
          ? 'warn'
          : 'done'
        : 'warn';
  const run = status?.last_run ?? null;
  const runState: StepState = !run ? 'todo' : run.staged && !run.copy_ok ? 'fail' : run.staged ? 'done' : 'warn';

  const makeToken = async () => {
    setTokenError(null);
    try {
      const res = await createToken(`Media routing hook: ${status?.name ?? node}`, ['sync']);
      setToken(res.raw_token);
    } catch (e) {
      setTokenError(e instanceof Error ? e.message : String(e));
    }
  };

  const copyCommand = () => {
    void navigator.clipboard.writeText(installCmd);
    setCopied(true);
    setWaitingForCheck(true);
    window.setTimeout(() => setCopied(false), 2500);
  };

  const turnOn = async (enabled: boolean) => {
    setHookBusy(true);
    setHookError(null);
    try {
      await setFetcherHook(node, enabled, scriptPath);
      await load();
    } catch (e) {
      setHookError(e instanceof Error ? e.message : String(e));
    } finally {
      setHookBusy(false);
    }
  };

  const moveQueue = async () => {
    setQueueBusy(true);
    setQueueError(null);
    try {
      const res = await setFetcherQueueFolders(node, queueRoot.trim(), hardlink);
      setQueueDone(res.folders);
      await load();
    } catch (e) {
      setQueueError(e instanceof Error ? e.message : String(e));
    } finally {
      setQueueBusy(false);
    }
  };

  const loadTorrents = async () => {
    try {
      const all = await fetchTorrents(node);
      setTorrents(all.filter((t) => t.percent_done >= 1).sort((a, b) => a.name.localeCompare(b.name)).slice(0, 500));
    } catch (e) {
      setTryError(e instanceof Error ? e.message : String(e));
    }
  };

  const tryIt = async () => {
    const t = torrents?.find((x) => x.compound_id === tryId);
    if (!t) return;
    setTryError(null);
    setTryResult(null);
    try {
      setTryResult(
        await classifyDryRun({ name: t.name, hash: t.hash_string, node, trackers: (t.tracker_stats ?? []).map((s) => s.announce) }),
      );
    } catch (e) {
      setTryError(e instanceof Error ? e.message : String(e));
    }
  };

  const type = choices.find((c) => c.key === node)?.type ?? 'transmission';
  const client = { transmission: 'Transmission', qbittorrent: 'qBittorrent', deluge: 'Deluge', synapse: 'Synapse' }[type];

  return (
    <div className="rounded-2xl border border-brand-500/30 bg-slate-900/60 p-6 space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-3 border-b border-slate-800 pb-3">
        <div className="flex items-center gap-2.5">
          <div className="rounded-lg border border-brand-500/20 bg-brand-500/10 p-2 text-brand-300">
            <Plug className="h-5 w-5" />
          </div>
          <div>
            <h3 className="text-base font-bold text-slate-100">Connect a fetcher, step by step</h3>
            <p className="text-xs text-slate-400">
              When a download finishes, the fetcher runs a small script that asks Conduit where it belongs and copies it into
              the folder Sonarr or Radarr imports from. Do these steps in order; each one turns green when Conduit can see it
              worked.
            </p>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <select value={node} onChange={(e) => setNode(e.target.value)} className={input} aria-label="Fetcher">
            {choices.map((c) => (
              <option key={c.key} value={c.key}>
                {c.name}
              </option>
            ))}
          </select>
          <button type="button" onClick={() => void load()} className={plainBtn} disabled={loading}>
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} /> Check again
          </button>
        </div>
      </div>

      {loadError && <p className="rounded-lg border border-rose-500/30 bg-rose-500/10 p-3 text-xs text-rose-300">{loadError}</p>}

      <ol>
        <Step n={1} title="Conduit can reach the fetcher" state={reachState}>
          {!status && <p>Checking…</p>}
          {status?.reachable && (
            <p>
              Connected to {status.name}
              {status.version ? ` (${client} ${status.version})` : ''}. Downloads go to <code>{status.download_dir ?? '?'}</code>.
            </p>
          )}
          {status && !status.reachable && (
            <p className="text-rose-300">
              {status.error ?? 'Not connected.'} Check its address, port and password under <strong>Fetcher Nodes</strong>.
            </p>
          )}
        </Step>

        <Step n={2} title="Make a key for the script" state={tokenState}>
          <p>The script uses its own key, which can only ask where downloads go and report back.</p>
          {token ? (
            <p className="text-emerald-300">
              <KeyRound className="mr-1 inline h-3.5 w-3.5" />
              Key made. It's already in the command below; Conduit won't show it again.
            </p>
          ) : (
            <button type="button" onClick={() => void makeToken()} className={primaryBtn}>
              <KeyRound className="h-3.5 w-3.5" /> Make a key for this fetcher
            </button>
          )}
          {check && !token && <p>The script is already installed. Make a new key only to reinstall it.</p>}
          {tokenError && <p className="text-rose-300">{tokenError}</p>}
        </Step>

        <Step n={3} title="Install the script on the fetcher" state={installState}>
          <div className="grid gap-2 sm:grid-cols-2">
            <label className="space-y-1">
              <span className="block font-semibold text-slate-300">{client}'s container name</span>
              <input value={container} onChange={(e) => setContainer(e.target.value.trim())} className={`${input} w-full`} />
              <span className="block text-[11px] text-slate-500">
                The name <code>docker ps</code> shows for this fetcher's {client}. It starts as the fetcher's name, so a fetcher
                named after its container is filled in for you, and what you type is remembered for this fetcher.{' '}
                {plain(container) ? '' : 'Letters, numbers, dots, dashes and underscores only.'}
              </span>
            </label>
            <label className="space-y-1">
              <span className="block font-semibold text-slate-300">Conduit's address, as the fetcher reaches it</span>
              <input value={conduitUrl} onChange={(e) => setConduitUrl(e.target.value)} className={`${input} w-full`} />
              <span className="block text-[11px] text-slate-500">
                {urlLooksLocal
                  ? `Inside the ${client} container, localhost is the container itself. Use this computer's network name or IP address.`
                  : 'Usually the address in your browser right now.'}
              </span>
            </label>
          </div>
          {base.startsWith('https://') && (
            <label className="flex items-center gap-2">
              <input type="checkbox" checked={insecure} onChange={(e) => setInsecure(e.target.checked)} />
              <span>Conduit's certificate is self-signed (skip the certificate check)</span>
            </label>
          )}
          <p>
            Copy this, then paste it into a terminal on the computer that runs Docker. It downloads the script into {client}'s
            config folder, so it survives updates, and runs its self-check as the user {client} runs as (<code>abc</code> in the
            linuxserver image).
          </p>
          <div className="flex items-start gap-2 rounded-xl border border-slate-800 bg-slate-950 p-2.5">
            <pre className="flex-1 overflow-x-auto whitespace-pre-wrap break-all font-mono text-[11px] text-sky-300">{installCmd}</pre>
            <button type="button" onClick={copyCommand} className={plainBtn} disabled={!commandReady}>
              {copied ? <Check className="h-3.5 w-3.5 text-emerald-400" /> : <Copy className="h-3.5 w-3.5" />}
              {copied ? 'Copied' : 'Copy'}
            </button>
          </div>
          {!token && <p className="text-amber-300">Make the key in step 2 first.</p>}
          {waitingForCheck && !check && <p className="text-sky-300">Waiting for the script to report back…</p>}
          <p className="text-[11px] text-slate-500">
            Not using Docker? Run the part between the single quotes on the {client} computer, as the user {client} runs as,
            and change <code>{scriptPath}</code> to a folder that user owns.
          </p>
        </Step>

        <Step n={4} title="The script can reach Conduit and write to the queue folders" state={checkState}>
          {!check && <p>Nothing yet. The command in step 3 runs this check and reports here.</p>}
          {check && (
            <>
              <p>
                Checked {ago(check.at)} as <code>{check.user ?? '?'}</code> from <code>{check.script_path ?? '?'}</code>.
              </p>
              <ul className="space-y-0.5 font-mono text-[11px]">
                {check.dirs.map((d) => (
                  <li key={d.dir} className={d.writable ? 'text-emerald-300' : 'text-rose-300'}>
                    {d.writable ? '✓' : '✗'} {d.dir}
                    {d.exists === false && <span className="text-slate-500"> (not there yet; made when first needed)</span>}
                  </li>
                ))}
              </ul>
              {checkFailed && !outside && (
                <p className="text-rose-300">
                  The ✗ folders must exist inside the {client} container and belong to its user. Usually the container is missing a
                  volume for the queue folder: add it to its docker-compose file (the same host folder Sonarr/Radarr use), recreate the
                  container, and run the step 3 command again.
                </p>
              )}
            </>
          )}
          {status && outside && !queueDone && (
            <div className="space-y-2 rounded-lg border border-amber-500/30 bg-amber-500/5 p-3">
              <p className="text-amber-200">
                {client} saves downloads in <code>{status.download_dir}</code>, but the queue folders are under{' '}
                <code>/{queueTop}</code>. A {client} container only sees the folders mapped into it (in the linuxserver image
                usually <code>/downloads</code> and <code>/watch</code>), so the script can't reach them. Put this fetcher's queue
                folders inside the download folder instead:
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <input value={queueRoot} onChange={(e) => setQueueRoot(e.target.value)} className={`${input} w-64`} aria-label="Queue folder" />
                <button type="button" onClick={() => void moveQueue()} className={primaryBtn} disabled={queueBusy || !queueRoot.trim().startsWith('/')}>
                  Use these folders for {status.name}
                </button>
              </div>
              <label className="flex items-start gap-2">
                <input type="checkbox" checked={hardlink} onChange={(e) => setHardlink(e.target.checked)} className="mt-0.5" />
                <span>
                  Hard-link instead of copying: instant and takes no extra space, because the download and the queue are on the same
                  disk. If a link can't be made, the script copies instead.
                </span>
              </label>
              <p className="text-[11px] text-slate-500">Only this fetcher changes; other fetchers keep their folders.</p>
              {queueError && <p className="text-rose-300">{queueError}</p>}
            </div>
          )}
          {queueDone && (
            <div className="space-y-1 rounded-lg border border-emerald-500/30 bg-emerald-500/5 p-3">
              <p className="text-emerald-300">Saved. {status?.name} now copies into:</p>
              <ul className="font-mono text-[11px]">
                {queueDone.map((f) => (
                  <li key={f}>{f}</li>
                ))}
              </ul>
              <p>
                Next, in Sonarr and Radarr set the Torrent Blackhole client's <strong>Watch Folder</strong> to the matching folder on
                the shared disk (for example the host folder behind <code>{queueDone.find((f) => /tvqueue/i.test(f)) ?? queueDone[0]}</code>
                ), then run the check again:
              </p>
              <pre className="overflow-x-auto rounded bg-slate-950 p-2 font-mono text-[11px] text-sky-300">{`docker exec -u abc ${plain(container) ? container : '<container>'} ${scriptPath} --check`}</pre>
            </div>
          )}
          {status && <p className="text-[11px] text-slate-500">Copies with <code>{status.copy_cmd}</code>{status.copy_cmd.includes('l') && status.copy_cmd.startsWith('cp') ? ' (hard links)' : ''}.</p>}
        </Step>

        <Step n={5} title={`Tell ${client} to run the script`} state={hookState}>
          <>
              {hookOurs && (
                <p className="text-emerald-300">
                  On: {client} runs <code>{scriptPath}</code> when a download finishes.
                </p>
              )}
              {hookOn && !hookOurs && (
                <p className="text-amber-300">
                  {client} runs a different script now (<code>{status?.hook_filename}</code>). Turning this on replaces it with Conduit's.
                </p>
              )}
              {!hookOn && (
                <p>
                  Off. Conduit changes the setting for you, so there's nothing to edit.
                  {type === 'qbittorrent' && ' It sets "Run external program on torrent finished", with the details the script needs.'}
                  {type === 'deluge' && ' It turns on the Execute plugin that comes with Deluge and adds the script to it.'}
                </p>
              )}
              <div className="flex gap-2">
                {!hookOurs && (
                  <button type="button" onClick={() => void turnOn(true)} className={primaryBtn} disabled={hookBusy || !status?.reachable || !check}>
                    Turn it on
                  </button>
                )}
                {hookOn && (
                  <button type="button" onClick={() => void turnOn(false)} className={plainBtn} disabled={hookBusy}>
                    Turn it off
                  </button>
                )}
              </div>
              {!check && !hookOurs && <p className="text-[11px] text-slate-500">Finish step 4 first, so {client} doesn't run a script that isn't there.</p>}
              {hookError && <p className="text-rose-300">{hookError}</p>}
          </>
        </Step>

        <Step n={6} title="Sonarr and Radarr use the same folders" state={folderState}>
          <p>
            With a Torrent Blackhole download client, Sonarr/Radarr save <code>.torrent</code> files into a folder {client} watches,
            then import from the folder the script copies into. The names below are compared by their last folder, because each app sees
            the shared disk under its own path.
          </p>
          {status && bh.length === 0 && <p className="text-amber-300">No Sonarr, Radarr or Lidarr is set up for this fetcher yet (Settings → Arr Stack).</p>}
          {bh.map((b, i) => {
            const bad = b.error || b.watch_folder_ok === false || b.torrent_folder_ok === false;
            const tone = bad ? 'border-rose-500/30' : b.watch_folder_ok ? 'border-emerald-500/30' : 'border-slate-700';
            return (
              <div key={`${b.app}-${b.instance}-${b.client}-${i}`} className={`rounded-lg border ${tone} bg-slate-950/60 p-3 space-y-1`}>
                <div className="font-semibold text-slate-200">
                  {b.instance}
                  {b.zone_name ? ` (${b.zone_name})` : ''}
                  {b.client ? ` → download client "${b.client}"` : ''}
                </div>
                {b.error && <p className="text-rose-300">{b.error}</p>}
                {b.notes.map((n) => (
                  <p key={n}>{n}</p>
                ))}
              </div>
            );
          })}
          {status && status.queue_dirs.length > 0 && (
            <details className="text-[11px]">
              <summary className="cursor-pointer text-slate-500">Conduit's queue folders (as the fetcher sees them)</summary>
              <ul className="mt-1 font-mono">
                {status.queue_dirs.map((d) => (
                  <li key={d.dir}>
                    {d.media_type}
                    {d.kind !== 'standard' ? ` (${d.kind})` : ''}: {d.dir}
                  </li>
                ))}
              </ul>
              <p className="mt-1">Change them in the routing settings below.</p>
            </details>
          )}
        </Step>

        <Step n={7} title="Try it on a finished download" state={tryResult ? 'done' : 'todo'}>
          <p>Pick something this fetcher already finished to see where Conduit would send it. Nothing is copied or changed.</p>
          {torrents === null ? (
            <button type="button" onClick={() => void loadTorrents()} className={plainBtn} disabled={!status?.reachable}>
              Load finished downloads
            </button>
          ) : torrents.length === 0 ? (
            <p>This fetcher has no finished downloads yet.</p>
          ) : (
            <div className="flex flex-wrap gap-2">
              <select value={tryId} onChange={(e) => setTryId(e.target.value)} className={`${input} max-w-full flex-1`}>
                <option value="">Choose a download…</option>
                {torrents.map((t) => (
                  <option key={t.compound_id} value={t.compound_id}>
                    {t.name}
                  </option>
                ))}
              </select>
              <button type="button" onClick={() => void tryIt()} className={primaryBtn} disabled={!tryId}>
                Show where it goes
              </button>
            </div>
          )}
          {tryError && <p className="text-rose-300">{tryError}</p>}
          {tryResult && (
            <div className="rounded-lg border border-slate-700 bg-slate-950/60 p-3 space-y-1">
              <p>
                It's <strong className="text-slate-200">{tryResult.media_type}</strong>, so it would be copied to{' '}
                <code className="text-sky-300">{tryResult.target_dir}</code>.
              </p>
              <button type="button" onClick={() => setShowTrace(!showTrace)} className="inline-flex items-center gap-1 text-[11px] text-slate-500 hover:text-slate-300">
                {showTrace ? <ChevronDown className="h-3 w-3" /> : <ChevronRight className="h-3 w-3" />} Why
              </button>
              {showTrace && (
                <ul className="list-disc pl-5 text-[11px]">
                  {tryResult.decision_trace.map((line, i) => (
                    <li key={i}>{line}</li>
                  ))}
                </ul>
              )}
            </div>
          )}
        </Step>

        <Step n={8} title="It works on its own" state={runState}>
          {!run && <p>Waiting for the next download to finish. When it does, the result shows here.</p>}
          {run && (
            <p className={run.staged && !run.copy_ok ? 'text-rose-300' : undefined}>
              Last run {ago(run.at)}: <code>{run.name}</code>
              {run.target_dir ? (
                <>
                  {' '}
                  → <code>{run.target_dir}</code>
                </>
              ) : null}
              .{' '}
              {!run.staged
                ? 'Conduit told the script where it goes; it hasn’t reported the copy yet.'
                : run.copy_ok
                  ? 'Copied.'
                  : 'The copy failed. The System Log has the details.'}
            </p>
          )}
        </Step>
      </ol>
    </div>
  );
};

export default FetcherSetupGuide;
