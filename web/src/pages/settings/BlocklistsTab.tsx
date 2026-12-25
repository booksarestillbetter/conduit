import { useCallback, useEffect, useRef, useState } from 'react';
import { ListPlus, RefreshCw, Search, ShieldBan, Trash2 } from 'lucide-react';
import { fetchBlocklists, refreshBlocklists, searchBlocklists } from '../../services/api';
import { notify } from '../../context/ToastContext';
import type { AppConfig, BlocklistsConfig, BlocklistSearch, BlocklistsStatus } from '../../types';
import type { SettingsState } from './state';

const EMPTY: BlocklistsConfig = { enabled: false, sources: [], blocked: '', allowed: '', refresh_hours: 24, conduit_url: '', skip_nodes: [] };

/** Public lists that are kept up to date and need no account. */
const KNOWN = [
  { name: 'BT BlockLists', url: 'https://github.com/Naunter/BT_BlockLists/raw/master/bt_blocklists.gz', about: 'The usual peer-to-peer lists in one, about 690,000 entries' },
  { name: 'I-Blocklist Level 1', url: 'http://list.iblocklist.com/?list=ydxerpxkpcfqjaybcssw&fileformat=p2p&archiveformat=gz', about: 'The classic peer-to-peer list, about 236,000 entries' },
  { name: 'Spamhaus DROP', url: 'https://www.spamhaus.org/drop/drop.txt', about: 'Networks run by criminals. Small and very cautious' },
  { name: 'FireHOL Level 1', url: 'https://raw.githubusercontent.com/firehol/blocklist-ipsets/master/firehol_level1.netset', about: 'Known attackers, with few false alarms' },
];

const card = 'rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4';
const input = 'w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none';
const label = 'mb-1 block text-xs font-semibold text-slate-300';
const btn = 'inline-flex items-center gap-2 rounded-lg border border-slate-700 px-3 py-2 text-xs font-semibold text-slate-200 hover:bg-slate-800 disabled:opacity-50';

const count = (n: number) => n.toLocaleString();
function ago(iso: string | null | undefined): string {
  if (!iso) return 'never';
  const mins = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 60_000));
  if (mins < 2) return 'just now';
  if (mins < 60) return `${mins} min ago`;
  if (mins < 48 * 60) return `${Math.round(mins / 60)} h ago`;
  return `${Math.round(mins / 1440)} days ago`;
}

/** Whether an address is blocked, and which lists say so. Searches what was last saved and downloaded. */
function BlocklistSearchCard({ nameOf }: { nameOf: (id: string) => string }) {
  const [q, setQ] = useState('');
  const [result, setResult] = useState<BlocklistSearch | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const run = async (e: React.FormEvent) => {
    e.preventDefault();
    setSearching(true);
    setError(null);
    try {
      setResult(await searchBlocklists(q.trim()));
    } catch (err: any) {
      setResult(null);
      setError(err.message);
    } finally {
      setSearching(false);
    }
  };
  return (
    <div className={card}>
      <h2 className="flex items-center gap-2 text-base font-bold text-slate-200"><Search className="h-5 w-5 text-brand-400" /> Search the blocklists</h2>
      <form onSubmit={run} className="flex gap-2">
        <input aria-label="Search the blocklists" value={q} onChange={(e) => setQ(e.target.value)} placeholder="An address, a range such as 1.2.3.0/24, a host name, or a word" className={input} />
        <button type="submit" disabled={searching || q.trim().length < 2} className={btn}>{searching ? 'Searching…' : 'Search'}</button>
      </form>
      {error && <p role="alert" className="text-xs text-rose-300">{error}</p>}
      {result && (
        <div className="space-y-3" aria-live="polite">
          {result.addresses.map((a) => (
            <p key={a.address} className="flex items-center gap-2 text-sm text-slate-200">
              <span className={`rounded-md px-2 py-0.5 text-xs font-bold ${a.blocked ? 'bg-rose-500/15 text-rose-300' : 'bg-emerald-500/15 text-emerald-300'}`}>{a.blocked ? 'Blocked' : 'Not blocked'}</span>
              <span className="font-mono">{a.address}</span>
              {!a.blocked && result.total > 0 && <span className="text-xs text-slate-400">It's in a list below, but you allow it or it's a home address.</span>}
            </p>
          ))}
          {result.total === 0 ? (
            <p className="text-xs text-slate-400">None of your lists have it.</p>
          ) : (
            <>
              <p className="text-xs text-slate-400">{result.total > result.matches.length ? `${count(result.total)} entries. The first ${result.matches.length}:` : `${count(result.total)} ${result.total === 1 ? 'entry' : 'entries'}:`}</p>
              <ul className="max-h-80 divide-y divide-slate-800 overflow-y-auto rounded-xl border border-slate-800">
                {result.matches.map((m, i) => {
                  const [a, b] = m.range.split('-');
                  return (
                    <li key={i} className="flex flex-wrap items-baseline justify-between gap-x-4 px-3 py-2 text-xs">
                      <span className="font-mono text-slate-200">{!m.range ? 'No address right now' : a === b ? a : `${a} – ${b}`}</span>
                      <span className="min-w-0 truncate text-slate-400">{[m.name, nameOf(m.source)].filter(Boolean).join(' • ')}</span>
                    </li>
                  );
                })}
              </ul>
            </>
          )}
        </div>
      )}
    </div>
  );
}

/** Settings → the "blocklists" tab. */
export default function BlocklistsTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const cfg = { ...EMPTY, ...config.blocklists };
  const set = (patch: Partial<BlocklistsConfig>) => s.setConfig({ ...config, blocklists: { ...cfg, ...patch } });
  const [status, setStatus] = useState<BlocklistsStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [adding, setAdding] = useState({ name: '', url: '' });
  const quick = useRef(0);

  const load = useCallback(() => fetchBlocklists().then((d) => { setStatus(d); setError(null); }).catch((e) => setError(e.message)), []);
  // Often while something is going on, which includes the moment after a save.
  useEffect(() => {
    load();
    const t = setInterval(() => {
      quick.current += 1;
      if (status?.busy || quick.current % 5 === 0) load();
    }, 2000);
    return () => clearInterval(t);
  }, [load, status?.busy]);

  const add = (name: string, url: string) => {
    let id = '';
    do id = Math.random().toString(36).slice(2, 10); while (!id || cfg.sources.some((x) => x.id === id));
    set({ sources: [...cfg.sources, { id, name: name.trim() || new URL(url.trim()).hostname, url: url.trim(), enabled: true }] });
  };
  const validUrl = /^https?:\/\/[^\s/]+/i.test(adding.url.trim());
  const nameOf = (id: string) => (id === 'own' ? 'Your own entries' : cfg.sources.find((x) => x.id === id)?.name ?? 'A removed list');
  const nodes = Object.keys(config.nodes ?? {}).sort();
  const own = status?.sources.own;

  return (
    <div className="max-w-4xl space-y-6">
      <div className={card}>
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div>
            <h2 className="flex items-center gap-2 text-base font-bold text-slate-200"><ShieldBan className="h-5 w-5 text-brand-400" /> Blocklists</h2>
            <p className="mt-1 text-xs text-slate-400">
              Conduit downloads the lists below, merges them into one without duplicates, and gives that to your fetchers, which then refuse those peers. Home network and Tailscale addresses are never blocked.
            </p>
          </div>
          <label className="flex items-center gap-2 text-sm font-semibold text-slate-200">
            <input type="checkbox" checked={cfg.enabled} onChange={(e) => set({ enabled: e.target.checked, conduit_url: cfg.conduit_url || window.location.origin })} className="h-4 w-4 accent-brand-500" />
            Use blocklists
          </label>
        </div>
        <div className="grid gap-4 sm:grid-cols-[1fr_10rem]">
          <div>
            <label className={label} htmlFor="bl-url">Where fetchers reach Conduit</label>
            <input id="bl-url" value={cfg.conduit_url} onChange={(e) => set({ conduit_url: e.target.value })} placeholder={window.location.origin} className={input} />
            <p className="mt-1 text-[11px] text-slate-500">Transmission and Deluge download the list from here, so it has to work from where they run.</p>
          </div>
          <div>
            <label className={label} htmlFor="bl-hours">Update every (hours)</label>
            <input id="bl-hours" type="number" min={1} max={720} value={cfg.refresh_hours} onChange={(e) => set({ refresh_hours: Number(e.target.value) })} className={input} />
          </div>
        </div>
        {error && <p role="alert" className="text-xs text-rose-300">{error}</p>}
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-800 bg-slate-950/40 px-4 py-3">
          <p className="text-xs text-slate-300" aria-live="polite">
            {status?.busy ? 'Updating the lists and fetchers…' : status?.updated_at ? (
              <><strong className="text-slate-100">{count(status.ranges)}</strong> ranges, {status.v4_percent < 0.1 ? 'less than 0.1' : status.v4_percent.toFixed(status.v4_percent < 10 ? 1 : 0)}% of public IPv4 addresses. Last changed {ago(status.updated_at)}.</>
            ) : 'Nothing has been downloaded yet. Add a list, turn blocklists on and save.'}
          </p>
          <div className="flex gap-2">
            {status?.url && !!status.ranges && cfg.enabled && <button type="button" className={btn} onClick={() => navigator.clipboard.writeText(status.url!).then(() => notify('Address copied'), () => notify('Could not copy it'))}>Copy the list's address</button>}
            <button type="button" disabled={!!status?.busy || !cfg.enabled} className={btn} onClick={() => refreshBlocklists().then(load).catch((e) => notify(e.message))}><RefreshCw className={`h-3.5 w-3.5 ${status?.busy ? 'animate-spin' : ''}`} /> Update now</button>
          </div>
        </div>
      </div>

      {cfg.enabled && (status?.v4_percent ?? 0) >= 20 && (
        <p className="rounded-xl border border-amber-500/30 bg-amber-500/10 px-4 py-3 text-xs text-amber-200">
          Your lists cover {status!.v4_percent.toFixed(0)}% of the public IPv4 internet, so your fetchers will turn away many ordinary peers too. Downloads can be slower, and you may upload less. If that shows, turn off the biggest list first.
        </p>
      )}

      <BlocklistSearchCard nameOf={nameOf} />

      <div className={card}>
        <h2 className="flex items-center gap-2 text-base font-bold text-slate-200"><ListPlus className="h-5 w-5 text-brand-400" /> Lists</h2>
        {!!cfg.sources.length && (
          <ul className="divide-y divide-slate-800 rounded-xl border border-slate-800">
            {cfg.sources.map((x) => {
              const st = status?.sources[x.id];
              return (
                <li key={x.id} className="flex items-center gap-3 px-4 py-3">
                  <input type="checkbox" aria-label={`Use ${x.name}`} checked={x.enabled} onChange={(e) => set({ sources: cfg.sources.map((o) => (o.id === x.id ? { ...o, enabled: e.target.checked } : o)) })} className="h-4 w-4 accent-brand-500" />
                  <div className="min-w-0 flex-1">
                    <p className="text-sm font-semibold text-slate-200">{x.name}</p>
                    <p className="truncate font-mono text-[11px] text-slate-500" title={x.url}>{x.url}</p>
                    {st?.fetched_at && <p className="text-[11px] text-slate-400">{count(st.entries)} entries, downloaded {ago(st.fetched_at)}{st.hosts > 0 && `. ${count(st.hosts)} host names looked up${st.hosts_without_address ? `, ${count(st.hosts_without_address)} without an address` : ''}`}{st.unreadable > 0 && `. ${count(st.unreadable)} ${st.unreadable === 1 ? 'line' : 'lines'} couldn't be read`}</p>}
                    {!!st?.hosts_skipped && <p className="text-[11px] text-amber-300">{count(st.hosts_skipped)} more host names were left out. Fetchers block addresses, so each name has to be looked up, and lists for ad blockers have too many.</p>}
                    {st?.error && <p className="text-[11px] text-rose-300">{st.error}{st.fetched_at && ' The copy from before is still used.'}</p>}
                    {!st && x.enabled && <p className="text-[11px] text-slate-500">Downloaded after you save.</p>}
                  </div>
                  <button type="button" aria-label={`Remove ${x.name}`} onClick={() => set({ sources: cfg.sources.filter((o) => o.id !== x.id) })} className="rounded-lg p-2 text-slate-500 hover:bg-slate-800 hover:text-rose-300"><Trash2 className="h-4 w-4" /></button>
                </li>
              );
            })}
          </ul>
        )}
        <form className="flex flex-wrap items-end gap-2" onSubmit={(e) => { e.preventDefault(); if (validUrl) { add(adding.name, adding.url); setAdding({ name: '', url: '' }); } }}>
          <div className="w-44"><label className={label} htmlFor="bl-name">Name</label><input id="bl-name" value={adding.name} onChange={(e) => setAdding({ ...adding, name: e.target.value })} placeholder="My list" className={input} /></div>
          <div className="min-w-[14rem] flex-1"><label className={label} htmlFor="bl-add">Address</label><input id="bl-add" value={adding.url} onChange={(e) => setAdding({ ...adding, url: e.target.value })} placeholder="https://example.com/blocklist.gz" className={input} /></div>
          <button type="submit" disabled={!validUrl} className={btn}>Add list</button>
        </form>
        <p className="text-[11px] text-slate-500">Reads PeerGuardian (P2P), eMule (DAT), CIDR, plain addresses, hosts files and host names, as text, gzip or zip.</p>
        {KNOWN.some((k) => !cfg.sources.some((x) => x.url === k.url)) && (
          <div className="space-y-2">
            <p className="text-xs font-semibold text-slate-300">Well-known lists</p>
            <div className="grid gap-2 sm:grid-cols-2">
              {KNOWN.filter((k) => !cfg.sources.some((x) => x.url === k.url)).map((k) => (
                <button key={k.url} type="button" onClick={() => add(k.name, k.url)} className="rounded-xl border border-slate-800 px-3 py-2 text-left hover:border-brand-500/50 hover:bg-slate-800/50">
                  <span className="block text-xs font-semibold text-slate-200">+ {k.name}</span>
                  <span className="block text-[11px] text-slate-400">{k.about}</span>
                </button>
              ))}
            </div>
          </div>
        )}
        <div className="grid gap-4 sm:grid-cols-2">
          <div>
            <label className={label} htmlFor="bl-own">Also block</label>
            <textarea id="bl-own" rows={5} value={cfg.blocked} onChange={(e) => set({ blocked: e.target.value })} placeholder={'203.0.113.7\n198.51.100.0/24\npeer.example.com'} className={`${input} font-mono text-xs`} />
            {!!own?.unreadable && <p className="text-[11px] text-amber-300">{own.unreadable} {own.unreadable === 1 ? "line isn't an address or host name" : "lines aren't addresses or host names"}.</p>}
          </div>
          <div>
            <label className={label} htmlFor="bl-allow">Never block</label>
            <textarea id="bl-allow" rows={5} value={cfg.allowed} onChange={(e) => set({ allowed: e.target.value })} placeholder={'192.0.2.10\nseedbox.example.com'} className={`${input} font-mono text-xs`} />
            <p className="text-[11px] text-slate-500">Wins over every list. One address, range or host name per line.</p>
          </div>
        </div>
      </div>

      <div className={card}>
        <h2 className="text-base font-bold text-slate-200">Fetchers</h2>
        <p className="text-xs text-slate-400">It takes the place of the fetcher's own blocklist address. New fetchers get it by themselves.</p>
        <ul className="divide-y divide-slate-800 rounded-xl border border-slate-800">
          {nodes.map((n) => {
            const st = status?.nodes[n];
            const on = !cfg.skip_nodes.includes(n);
            return (
              <li key={n} className="flex items-center gap-3 px-4 py-3">
                <input type="checkbox" aria-label={`Give ${n} the blocklist`} checked={on} onChange={(e) => set({ skip_nodes: e.target.checked ? cfg.skip_nodes.filter((x) => x !== n) : [...cfg.skip_nodes, n] })} className="h-4 w-4 accent-brand-500" />
                <div className="min-w-0 flex-1">
                  <p className="text-sm font-semibold text-slate-200">{n}</p>
                  {st?.error ? <p className={`text-[11px] ${st.unsupported ? 'text-amber-300' : 'text-rose-300'}`}>{st.error}</p>
                    : <p className="text-[11px] text-slate-400">{st?.applied_at ? `Blocking ${count(st.rules)} ranges, updated ${ago(st.applied_at)}` : on && cfg.enabled ? 'Not given the list yet' : 'Off'}</p>}
                </div>
              </li>
            );
          })}
        </ul>
      </div>
    </div>
  );
}
