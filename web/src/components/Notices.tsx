import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { AlertTriangle, Bell, CheckCircle2, ArrowRight, ExternalLink, Info, Loader2, PackageCheck, Replace, Search, X } from 'lucide-react';
import type { Catalog, CatalogItem, LibraryItem, Notice, NoticeList as NoticeListData, ReplacePreview } from '../types';
import { dismissNotice, fetchDownloadClients, fetchNotices, fetchReplacePreview, markNoticesRead, matchNotice, replaceLibraryCopy, retryNoticeImport, searchArrCatalog, searchArrLibrary } from '../services/api';
import { getEffectivePoster } from '../utils/mediaParser';
import { openTitle } from '../utils/openTitle';
import { safeHttpUrl } from '../utils/safeUrl';

interface NoticesState {
  data: NoticeListData;
  /** False for roles that don't get notices. */
  enabled: boolean;
  isAdmin: boolean;
  reload: () => void;
}

const EMPTY: NoticeListData = { open: [], history: [], unread: 0 };
const NoticesContext = createContext<NoticesState>({ data: EMPTY, enabled: false, isAdmin: false, reload: () => {} });
// eslint-disable-next-line react-refresh/only-export-components
export const useNotices = () => useContext(NoticesContext);

/** Loads the notices once for the whole app, and again whenever the server says they changed. */
export const NoticesProvider: React.FC<{ enabled: boolean; isAdmin: boolean; tick: number; children: React.ReactNode }> = ({ enabled, isAdmin, tick, children }) => {
  const [data, setData] = useState<NoticeListData>(EMPTY);
  const newest = useRef(0);
  const reload = useCallback(() => {
    const mine = ++newest.current;
    if (!enabled) {
      setData(EMPTY);
      return;
    }
    fetchNotices()
      .then((d) => { if (mine === newest.current) setData(d); })
      .catch(() => { /* the next change or minute tries again */ });
  }, [enabled]);
  useEffect(() => {
    const t = setTimeout(reload, 200);
    return () => clearTimeout(t);
  }, [reload, tick]);
  // In case the live connection is down.
  useEffect(() => {
    const t = setInterval(reload, 60_000);
    return () => clearInterval(t);
  }, [reload]);
  const value = useMemo(() => ({ data, enabled, isAdmin, reload }), [data, enabled, isAdmin, reload]);
  return <NoticesContext.Provider value={value}>{children}</NoticesContext.Provider>;
};

function ago(iso: string): string {
  const mins = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 60_000));
  if (mins < 1) return 'just now';
  if (mins < 60) return `${mins} min ago`;
  if (mins < 48 * 60) return `${Math.round(mins / 60)} h ago`;
  return `${Math.round(mins / 1440)} days ago`;
}

const btn = 'inline-flex items-center space-x-1 rounded-lg border px-2.5 py-1 text-xs font-semibold transition-colors disabled:opacity-50';

/** One thing that needs attention, with what can be done about it. */
const OpenNotice: React.FC<{ n: Notice; onMatch: (n: Notice) => void; onReplace: (n: Notice) => void }> = ({ n, onMatch, onReplace }) => {
  const { isAdmin, reload } = useNotices();
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  const run = async (action: () => Promise<{ success: boolean; message: string }>) => {
    setBusy(true);
    setResult(null);
    try {
      const r = await action();
      setResult({ ok: r.success, text: r.message });
      reload();
    } catch (e) {
      setResult({ ok: false, text: e instanceof Error ? e.message : 'That failed' });
    } finally {
      setBusy(false);
    }
  };
  const canMatch = isAdmin && ['match', 'import', 'file'].includes(n.kind) && n.app !== 'lidarr';
  const link = safeHttpUrl(n.link ?? undefined);
  // Only once it's known what it is; on the title's own page there's nowhere to go.
  const about = ['incomplete', 'quality', 'import'].includes(n.kind) && n.app !== 'lidarr' && /^[0-9a-f]{40}$/i.test(n.target ?? '') && !window.location.pathname.startsWith('/title');
  return (
    <li className="space-y-2 rounded-xl border border-amber-500/30 bg-amber-500/5 p-3">
      <div className="flex items-start space-x-2.5">
        <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
        <div className="min-w-0 flex-1">
          <div className="break-words text-sm font-semibold text-slate-100">{n.title}</div>
          <p className="mt-0.5 break-words text-xs text-slate-300">{n.message}</p>
          <p className="mt-1 text-[11px] text-slate-500">{[n.instance, ago(n.opened_at)].filter(Boolean).join(' • ')}</p>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2 pl-6">
        {isAdmin && n.can_replace && (
          <button type="button" disabled={busy} onClick={() => onReplace(n)} className={`${btn} border-amber-500/40 bg-amber-500/10 text-amber-300 hover:bg-amber-500/20`}>
            <Replace className="h-3 w-3" /><span>Replace the library's copy…</span>
          </button>
        )}
        {canMatch && (
          <button type="button" disabled={busy} onClick={() => onMatch(n)} className={`${btn} border-sky-500/30 bg-sky-500/10 text-sky-300 hover:bg-sky-500/20`}>
            <Search className="h-3 w-3" /><span>{n.kind === 'file' ? 'Import as…' : 'Pick what it is'}</span>
          </button>
        )}
        {isAdmin && n.kind === 'import' && !n.can_replace && (
          <button type="button" disabled={busy} onClick={() => run(() => retryNoticeImport(n.id))} className={`${btn} border-emerald-500/30 bg-emerald-500/10 text-emerald-300 hover:bg-emerald-500/20`}>
            <PackageCheck className="h-3 w-3" /><span>Try importing again</span>
          </button>
        )}
        {about && (
          <button type="button" onClick={() => openTitle({ download: n.target })} className={`${btn} border-sky-500/30 bg-sky-500/10 text-sky-300 hover:bg-sky-500/20`}>
            <Info className="h-3 w-3" /><span>See the whole story</span>
          </button>
        )}
        {link && (
          <a href={link} target="_blank" rel="noopener noreferrer" className={`${btn} border-sky-500/30 bg-sky-500/10 text-sky-300 hover:bg-sky-500/20`}>
            <ExternalLink className="h-3 w-3" /><span>Open its queue</span>
          </a>
        )}
        <button type="button" disabled={busy} onClick={() => run(() => dismissNotice(n.id))} className={`${btn} border-slate-700 bg-slate-800 text-slate-300 hover:bg-slate-700`}>
          {busy ? <Loader2 className="h-3 w-3 animate-spin" /> : <X className="h-3 w-3" />}<span>{n.can_replace ? 'Keep what I have' : 'Dismiss'}</span>
        </button>
      </div>
      {result && <p className={`pl-6 text-xs ${result.ok ? 'text-emerald-300' : 'text-rose-300'}`}>{result.text}</p>}
    </li>
  );
};

/** Everything unresolved. Used behind the bell, and on the pipeline page. */
export const OpenNotices: React.FC<{ items: Notice[] }> = ({ items }) => {
  const [matching, setMatching] = useState<Notice | null>(null);
  const [replacing, setReplacing] = useState<Notice | null>(null);
  return (
    <>
      <ul className="space-y-2">{items.map((n) => <OpenNotice key={n.id} n={n} onMatch={setMatching} onReplace={setReplacing} />)}</ul>
      {matching && <MatchDialog notice={matching} onClose={() => setMatching(null)} />}
      {replacing && <ReplaceDialog notice={replacing} onClose={() => setReplacing(null)} />}
    </>
  );
};

const size = (bytes: number | null) => (bytes == null ? null : bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(bytes / 1e6))} MB`);
const SHOWN_FILES = 6;

/** Both files, and what happens to the old one, before anything is replaced. */
const ReplaceDialog: React.FC<{ notice: Notice; onClose: () => void }> = ({ notice, onClose }) => {
  const { reload } = useNotices();
  const [preview, setPreview] = useState<ReplacePreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let stale = false;
    fetchReplacePreview(notice.id)
      .then((p) => { if (!stale) setPreview(p); })
      .catch((e) => { if (!stale) setError(e instanceof Error ? e.message : 'Could not compare the two files'); });
    return () => { stale = true; };
  }, [notice.id]);
  const app = notice.instance ?? (notice.app === 'sonarr' ? 'Sonarr' : 'Radarr');
  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      const r = await replaceLibraryCopy(notice.id);
      if (!r.success) throw new Error(r.message);
      reload();
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'That failed');
      setBusy(false);
    }
  };
  const many = (preview?.files.length ?? 0) > 1;
  return createPortal(
    <div data-notice-dialog className="fixed inset-0 z-[60] flex items-center justify-center bg-slate-950/80 p-4" role="dialog" aria-modal="true" aria-label="Replace the library's copy">
      <div className="flex max-h-[85vh] w-full max-w-lg flex-col space-y-4 overflow-y-auto rounded-2xl border border-slate-700 bg-slate-900 p-5 shadow-2xl">
        <div className="flex items-start justify-between space-x-3">
          <div className="min-w-0">
            <h2 className="text-base font-bold text-slate-100">Replace the library's copy?</h2>
            <p className="mt-1 break-words text-xs text-slate-400">{preview?.title ?? notice.title}</p>
          </div>
          <button type="button" onClick={onClose} aria-label="Close" className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800"><X className="h-4 w-4" /></button>
        </div>
        {!preview && !error && <Loader2 className="h-4 w-4 animate-spin text-slate-500" />}
        {preview && (
          <>
            <ul className="space-y-2">
              {preview.files.slice(0, SHOWN_FILES).map((f, i) => (
                <li key={i} className="grid grid-cols-[1fr_auto_1fr] items-center gap-3 rounded-xl border border-slate-800 bg-slate-950/50 p-3 text-xs">
                  <div className="min-w-0">
                    <div className="text-slate-500">In your library now</div>
                    <div className="font-semibold text-slate-200">{[f.old_quality ?? 'Unknown quality', size(f.old_size)].filter(Boolean).join(' • ')}</div>
                    {f.old_name && <div className="break-words text-slate-500">{f.old_name}</div>}
                  </div>
                  <ArrowRight className="h-4 w-4 text-amber-400" />
                  <div className="min-w-0">
                    <div className="text-slate-500">This download</div>
                    <div className="font-semibold text-slate-200">{[f.new_quality ?? 'Unknown quality', size(f.new_size)].filter(Boolean).join(' • ')}</div>
                    <div className="break-words text-slate-500">{f.new_name}</div>
                  </div>
                </li>
              ))}
            </ul>
            {preview.files.length > SHOWN_FILES && <p className="text-xs text-slate-500">…and {preview.files.length - SHOWN_FILES} more files.</p>}
            {!/existing quality:/i.test(preview.files[0]?.reason ?? '') && <p className="text-xs text-slate-400">{app} says: {preview.files[0]?.reason}</p>}
            <p className={`text-xs ${preview.recycle_bin ? 'text-slate-300' : 'text-amber-300'}`}>
              {preview.recycle_bin
                ? `${app} moves the old file${many ? 's' : ''} to its recycling bin.`
                : `${app} deletes the old file${many ? 's' : ''} for good: it has no recycling bin set up.`}
            </p>
            {preview.may_upgrade_again && (
              <p className="text-xs text-amber-300">Its quality profile still wants something better than this, so {app} may download a better copy later and replace it again.</p>
            )}
          </>
        )}
        {error && <p className="text-xs text-rose-300">{error}</p>}
        <div className="flex justify-end space-x-2">
          <button type="button" onClick={onClose} className="rounded-lg border border-slate-700 px-4 py-2 text-sm text-slate-300 hover:bg-slate-800">Cancel</button>
          <button type="button" onClick={submit} disabled={!preview || busy} className="flex items-center space-x-2 rounded-lg bg-amber-600 px-4 py-2 text-sm font-semibold text-white hover:bg-amber-500 disabled:opacity-50">
            {busy && <Loader2 className="h-4 w-4 animate-spin" />}<span>Replace it</span>
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
};

const HISTORY_ICON = {
  info: { Icon: Info, cls: 'text-sky-400', note: '' },
  resolved: { Icon: CheckCircle2, cls: 'text-emerald-400', note: 'Resolved' },
  dismissed: { Icon: X, cls: 'text-slate-500', note: 'Dismissed' },
} as const;

/** The bell in the top bar. */
export const NotificationBell: React.FC = () => {
  const { data, enabled, reload } = useNotices();
  const [shown, setShown] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!shown) return;
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') setShown(false); };
    const onClick = (e: MouseEvent) => {
      // The match dialog is drawn elsewhere on the page but belongs to this panel.
      const t = e.target as Element;
      if (!box.current?.contains(t) && t.isConnected && !t.closest?.('[data-notice-dialog]')) setShown(false);
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('mousedown', onClick);
    const onLeave = () => setShown(false);
    window.addEventListener('popstate', onLeave);
    return () => { window.removeEventListener('popstate', onLeave); window.removeEventListener('keydown', onKey); window.removeEventListener('mousedown', onClick); };
  }, [shown]);
  if (!enabled) return null;
  const count = data.open.length;
  const toggle = () => {
    if (!shown && (data.unread > 0 || data.history.some((h) => !h.read))) markNoticesRead().then(reload).catch(() => {});
    setShown(!shown);
  };
  return (
    <div ref={box} className="relative">
      <button
        type="button"
        onClick={toggle}
        aria-expanded={shown}
        aria-label={count ? `Notifications: ${count} need attention` : 'Notifications'}
        title={count ? `${count} need attention` : 'Notifications'}
        className={`relative cursor-pointer rounded-lg p-2 transition-colors hover:bg-slate-800 ${count ? 'text-amber-400' : 'text-slate-400 hover:text-slate-200'}`}
      >
        <Bell className={`h-4 w-4 ${data.unread ? 'animate-pulse' : ''}`} />
        {count > 0 && (
          <span className="absolute -right-0.5 -top-0.5 min-w-4 rounded-full bg-amber-500 px-1 text-center text-[10px] font-bold leading-4 text-slate-950">{count > 99 ? '99+' : count}</span>
        )}
      </button>
      {shown && (
        <div className="absolute right-0 top-full z-50 mt-2 max-h-[75vh] w-[min(28rem,90vw)] overflow-y-auto rounded-2xl border border-slate-700 bg-slate-900 p-4 text-left shadow-2xl">
          <h2 className="mb-2 text-xs font-semibold uppercase tracking-wider text-slate-400">Needs attention{count ? ` (${count})` : ''}</h2>
          {count ? <OpenNotices items={data.open} /> : (
            <p className="flex items-center space-x-2 text-sm text-slate-300"><CheckCircle2 className="h-4 w-4 text-emerald-400" /><span>Nothing needs you right now.</span></p>
          )}
          <h2 className="mb-2 mt-5 text-xs font-semibold uppercase tracking-wider text-slate-400">History</h2>
          {data.history.length === 0 && <p className="text-sm text-slate-500">Nothing yet.</p>}
          <ul className="space-y-2.5">
            {data.history.map((n) => {
              const st = HISTORY_ICON[n.status as keyof typeof HISTORY_ICON] ?? HISTORY_ICON.info;
              return (
                <li key={n.id} className="flex items-start space-x-2.5">
                  <st.Icon className={`mt-0.5 h-3.5 w-3.5 shrink-0 ${st.cls}`} />
                  <div className="min-w-0">
                    <div className="break-words text-xs font-semibold text-slate-300">{n.title}</div>
                    <p className="break-words text-xs text-slate-500">{n.message}</p>
                    <p className="text-[11px] text-slate-600">{[st.note, ago(n.closed_at ?? n.opened_at)].filter(Boolean).join(' ')}</p>
                  </div>
                </li>
              );
            })}
          </ul>
        </div>
      )}
    </div>
  );
};

const APP_LABEL: Record<string, string> = { radarr: 'a movie', sonarr: 'a show' };
const inputCls = 'w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-200 placeholder-slate-500 focus:border-sky-500 focus:outline-none';

/** A first search from a release name: the words before the year, season or quality. */
function searchFrom(name: string): string {
  const words = name.replace(/\.(mkv|mp4|avi|m4v|ts|wmv)$/i, '').split(/[._\s-]+/);
  const end = words.findIndex((w, i) => i > 0 && /^((19|20)\d{2}|s\d{1,2}(e\d+)*|\d{3,4}[pi]|uhd|web|bluray|hdtv)$/i.test(w.replace(/[()[\]]/g, '')));
  return (end > 0 ? words.slice(0, end) : words.slice(0, 4)).join(' ');
}

const ChoiceButton: React.FC<{ item: LibraryItem | CatalogItem; on: boolean; onClick: () => void }> = ({ item, on, onClick }) => (
  <button type="button" onClick={onClick} aria-pressed={on} className={`flex w-full items-start space-x-2.5 rounded-lg border px-3 py-1.5 text-left text-sm ${on ? 'border-sky-500 bg-sky-500/15 text-sky-200' : 'border-slate-800 text-slate-300 hover:bg-slate-800'}`}>
    {'poster_url' in item && <img src={getEffectivePoster(item.poster_url ?? undefined, item.title)} alt="" loading="lazy" className="h-12 w-8 shrink-0 rounded bg-slate-800 object-cover" />}
    <span className="min-w-0">
      <span className="block">{item.title}{item.year ? <span className="text-slate-500"> ({item.year})</span> : null}</span>
      {'overview' in item && item.overview && <span className="line-clamp-2 text-xs text-slate-500">{item.overview}</span>}
    </span>
  </button>
);

type Choice = { id: number; title: string; year: number | null; isNew: boolean };

const plain = (s: string) => s.toLowerCase().replace(/['’]/g, '').replace(/&/g, ' and ').replace(/[^\p{L}\p{N}]+/gu, ' ').trim();

/** The one a release name clearly means: the same title, and the same year when the name has one. */
function bestMatch<T extends { title: string; year: number | null }>(items: T[], name: string): T | undefined {
  const title = plain(searchFrom(name));
  // A year at the very start is part of the title.
  const year = Number(name.slice(1).match(/(?:^|[^\d])((?:19|20)\d{2})(?!\d)/)?.[1]) || null;
  const same = items.filter((i) => plain(i.title.replace(/\s*\(\d{4}\)$/, '')) === title);
  return year ? same.find((i) => i.year === year) : same.length === 1 ? same[0] : undefined;
}

/** Pick the movie or show a download or file is. */
const MatchDialog: React.FC<{ notice: Notice; onClose: () => void }> = ({ notice, onClose }) => {
  const { reload } = useNotices();
  const fixed = notice.kind === 'file';
  const [targets, setTargets] = useState<Array<{ app: string; zone: string | null; name: string }>>([]);
  const [target, setTarget] = useState(`${notice.app}|${notice.zone_id ?? ''}`);
  const [query, setQuery] = useState(() => searchFrom(notice.title));
  const [hits, setHits] = useState<LibraryItem[] | null>(null);
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  const [picked, setPicked] = useState<Choice | null>(null);
  const [profile, setProfile] = useState<number | null>(null);
  const [root, setRoot] = useState('');
  const [season, setSeason] = useState(() => notice.title.match(/\bS(\d{1,2})/i)?.[1] ?? '');
  const [episodes, setEpisodes] = useState(() => (notice.title.match(/\bS\d{1,2}((?:[ .]?E\d{1,3})+)/i)?.[1].match(/\d+/g) ?? []).map(Number).join(', '));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** A file that was turned down only because the library has a better copy. */
  const [worse, setWorse] = useState(false);
  const [app, zone] = target.split('|');
  const appName = app === 'sonarr' ? 'Sonarr' : 'Radarr';

  useEffect(() => {
    if (fixed) return;
    fetchDownloadClients()
      .then((list) => setTargets(list.filter((i) => i.app !== 'lidarr' && i.config.arr_client_id != null).map((i) => ({ app: i.app, zone: i.zone_id ?? null, name: i.name }))))
      .catch(() => {});
  }, [fixed]);

  useEffect(() => {
    let stale = false;
    const t = setTimeout(async () => {
      setHits(null);
      setCatalog(null);
      setError(null);
      const words = query.trim();
      const why = (e: unknown) => { if (!stale) setError(e instanceof Error ? e.message : 'The search failed'); };
      const inLibrary = searchArrLibrary(app, zone || null, query).catch((e): LibraryItem[] => { why(e); return []; });
      const canAdd = words ? searchArrCatalog(app, zone || null, words).catch((e) => { why(e); return null; }) : Promise.resolve(null);
      const found = await inLibrary;
      if (stale) return;
      setHits(found);
      const known = bestMatch(found, notice.title);
      if (known) setPicked((p) => p ?? { ...known, isNew: false });
      const more = await canAdd;
      if (stale) return;
      setCatalog(more ?? { items: [], profiles: [], root_folders: [], default_profile: null, default_root: null });
      if (!more) return;
      setProfile((p) => (more.profiles.some((x) => x.id === p) ? p : more.default_profile));
      setRoot((r) => (more.root_folders.includes(r) ? r : more.default_root ?? ''));
      const guess = known ? undefined : bestMatch(more.items, notice.title);
      if (guess) setPicked((p) => p ?? { id: guess.catalog_id, title: guess.title, year: guess.year, isNew: true });
    }, 300);
    return () => { stale = true; clearTimeout(t); };
  }, [app, zone, query, notice.title]);

  useEffect(() => setWorse(false), [picked, season, episodes]);

  const submit = async (replace: boolean) => {
    if (!picked) return;
    setBusy(true);
    setError(null);
    setWorse(false);
    try {
      const isShow = app === 'sonarr';
      const r = await matchNotice(notice.id, {
        app,
        zone_id: zone || null,
        ...(picked.isNew
          ? { add: { catalog_id: picked.id, quality_profile_id: profile ?? 0, root_folder: root } }
          : { id: picked.id }),
        season: isShow && season.trim() !== '' ? Number(season) : null,
        episodes: isShow ? (episodes.match(/\d+/g) ?? []).map(Number) : [],
        replace,
      });
      if (!r.success) {
        setWorse(!!r.can_replace);
        throw new Error(r.message);
      }
      reload();
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'That failed');
    } finally {
      setBusy(false);
    }
  };

  return createPortal(
    <div data-notice-dialog className="fixed inset-0 z-[60] flex items-center justify-center bg-slate-950/80 p-4" role="dialog" aria-modal="true" aria-label="Pick what this is">
      <div className="flex max-h-[85vh] w-full max-w-lg flex-col space-y-4 overflow-y-auto rounded-2xl border border-slate-700 bg-slate-900 p-5 shadow-2xl">
        <div className="flex items-start justify-between space-x-3">
          <div className="min-w-0">
            <h2 className="text-base font-bold text-slate-100">What is this?</h2>
            <p className="mt-1 break-words text-xs text-slate-400">{notice.title}</p>
          </div>
          <button type="button" onClick={onClose} aria-label="Close" className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800"><X className="h-4 w-4" /></button>
        </div>
        {!fixed && targets.length > 1 && (
          <label className="block space-y-1 text-xs text-slate-400">
            <span>Send it to</span>
            <select value={target} onChange={(e) => { setTarget(e.target.value); setPicked(null); }} className={inputCls}>
              {targets.map((t) => <option key={`${t.app}|${t.zone ?? ''}`} value={`${t.app}|${t.zone ?? ''}`}>{t.name} ({APP_LABEL[t.app]})</option>)}
            </select>
          </label>
        )}
        <label className="block space-y-1 text-xs text-slate-400">
          <span>Search</span>
          <input value={query} onChange={(e) => { setQuery(e.target.value); setPicked(null); }} className={inputCls} autoFocus />
        </label>
        <div className="min-h-24 space-y-3">
          <div className="space-y-1">
            <h3 className="text-xs font-semibold text-slate-400">In {appName}</h3>
            {hits === null && <Loader2 className="h-4 w-4 animate-spin text-slate-500" />}
            {hits?.length === 0 && <p className="text-xs text-slate-500">Nothing by that name.</p>}
            {hits?.map((h) => <ChoiceButton key={h.id} item={h} on={!!picked && !picked.isNew && picked.id === h.id} onClick={() => setPicked({ ...h, isNew: false })} />)}
          </div>
          <div className="space-y-1">
            <h3 className="text-xs font-semibold text-slate-400">Not in {appName} yet</h3>
            {catalog === null && <Loader2 className="h-4 w-4 animate-spin text-slate-500" />}
            {catalog?.items.length === 0 && <p className="text-xs text-slate-500">Nothing by that name.</p>}
            {catalog?.items.map((h) => <ChoiceButton key={h.catalog_id} item={h} on={!!picked && picked.isNew && picked.id === h.catalog_id} onClick={() => setPicked({ id: h.catalog_id, title: h.title, year: h.year, isNew: true })} />)}
          </div>
        </div>
        {picked?.isNew && catalog && (
          <div className="grid grid-cols-2 gap-3">
            <label className="block space-y-1 text-xs text-slate-400"><span>Quality profile</span>
              <select value={profile ?? ''} onChange={(e) => setProfile(Number(e.target.value))} className={inputCls}>{catalog.profiles.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</select>
            </label>
            <label className="block space-y-1 text-xs text-slate-400"><span>Library folder</span>
              <select value={root} onChange={(e) => setRoot(e.target.value)} className={inputCls}>{catalog.root_folders.map((r) => <option key={r} value={r}>{r}</option>)}</select>
            </label>
          </div>
        )}
        {app === 'sonarr' && (
          <div className="grid grid-cols-2 gap-3">
            <label className="block space-y-1 text-xs text-slate-400"><span>Season</span><input inputMode="numeric" value={season} onChange={(e) => setSeason(e.target.value)} className={inputCls} /></label>
            <label className="block space-y-1 text-xs text-slate-400"><span>Episodes (empty for the whole season)</span><input value={episodes} onChange={(e) => setEpisodes(e.target.value)} placeholder="3, 4" className={inputCls} /></label>
          </div>
        )}
        <p className="text-xs text-slate-500">
          {picked?.isNew
            ? `${appName} adds ${picked.title} without searching for it${app === 'sonarr' ? ', and watches for future episodes only' : ''}.`
            : `If the library already has a file for it, ${appName} decides whether this one replaces it, as with any download.`}
        </p>
        {error && <p className="text-xs text-rose-300">{error}</p>}
        {worse && (
          <p className="text-xs text-amber-300">You can use this file anyway. {appName} then deletes the library's copy, or moves it to its recycling bin if it has one.</p>
        )}
        <div className="flex justify-end space-x-2">
          <button type="button" onClick={onClose} className="rounded-lg border border-slate-700 px-4 py-2 text-sm text-slate-300 hover:bg-slate-800">Cancel</button>
          {worse && (
            <button type="button" onClick={() => submit(true)} disabled={!picked || busy} className="rounded-lg bg-amber-600 px-4 py-2 text-sm font-semibold text-white hover:bg-amber-500 disabled:opacity-50">Replace the library's copy</button>
          )}
          <button type="button" onClick={() => submit(false)} disabled={!picked || busy || (picked.isNew && (!profile || !root)) || (app === 'sonarr' && season.trim() === '')} className="flex items-center space-x-2 rounded-lg bg-sky-600 px-4 py-2 text-sm font-semibold text-white hover:bg-sky-500 disabled:opacity-50">
            {busy && <Loader2 className="h-4 w-4 animate-spin" />}<span>{picked?.isNew ? `Add to ${appName} and use it` : fixed ? 'Import it' : 'Use this'}</span>
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
};
