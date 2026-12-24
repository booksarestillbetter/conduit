import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { ArrowLeft, Check, CircleDashed, ExternalLink, Loader2, Plus, RefreshCw } from 'lucide-react';
import type { TitleCopy, TitleDownload, TitleEpisode, TitlePage as TitleData, TitleStep } from '../types';
import { fetchTitle } from '../services/api';
import { AddTitleDialog } from '../components/AddTitleDialog';
import { OpenNotices, useNotices } from '../components/Notices';
import { formatBytes, tmdbUrl } from '../utils/format';
import { getEffectivePoster } from '../utils/mediaParser';
import { safeHttpUrl } from '../utils/safeUrl';

const STEP: Record<string, string> = { grabbed: 'Grabbed', fetcher: 'On a fetcher', downloaded: 'Downloaded', queued: 'In the queue folder', imported: 'Imported', plex: 'In Plex' };
const PLEX: Record<string, { text: string; cls: string }> = {
  yes: { text: 'In Plex', cls: 'text-emerald-300' },
  partly: { text: 'Partly in Plex', cls: 'text-amber-300' },
  no: { text: 'Not found in Plex', cls: 'text-amber-300' },
  unknown: { text: "Plex didn't answer", cls: 'text-slate-400' },
};

const when = (iso: string) => new Date(iso).toLocaleString(undefined, { day: 'numeric', month: 'short', year: new Date(iso).getFullYear() === new Date().getFullYear() ? undefined : 'numeric', hour: '2-digit', minute: '2-digit' });

function took(from: string, to: string): string {
  const mins = Math.round((new Date(to).getTime() - new Date(from).getTime()) / 60_000);
  if (mins < 1) return 'under a minute';
  if (mins < 60) return `${mins} min`;
  if (mins < 48 * 60) return `${Math.floor(mins / 60)} h ${mins % 60} min`;
  return `${Math.round(mins / 1440)} days`;
}

/** One step, how long it took, and whether it's where things are now. */
const Step: React.FC<{ step: TitleStep; before?: string; current: boolean; stuck: boolean; percent?: number }> = ({ step, before, current, stuck, percent }) => {
  const tone = step.done ? 'text-emerald-400' : stuck ? 'text-amber-400' : current ? 'text-sky-400' : 'text-slate-600';
  return (
    <li className="flex min-w-[7.5rem] flex-1 items-start space-x-2">
      {step.done ? <Check className={`mt-0.5 h-4 w-4 shrink-0 ${tone}`} /> : <CircleDashed className={`mt-0.5 h-4 w-4 shrink-0 ${tone}`} />}
      <div className="min-w-0 text-xs">
        <div className={step.done ? 'font-semibold text-slate-200' : `font-semibold ${current || stuck ? tone : 'text-slate-500'}`}>{STEP[step.step] ?? step.step}</div>
        {step.at && <div className="text-slate-400">{when(step.at)}</div>}
        {step.at && before && new Date(step.at) > new Date(before) && <div className="text-slate-500">took {took(before, step.at)}</div>}
        {!step.done && current && <div className={tone}>{stuck ? 'Stuck here' : percent !== undefined ? `${Math.floor(percent * 100)}%` : 'Waiting'}</div>}
      </div>
    </li>
  );
};

const Download: React.FC<{ d: TitleDownload; stuck: boolean; onViewTorrent: (id: string) => void }> = ({ d, stuck, onViewTorrent }) => {
  const now = d.steps.findIndex((s) => !s.done);
  return (
    <li className={`space-y-3 rounded-xl border p-4 ${stuck ? 'border-amber-500/40 bg-amber-500/5' : 'border-slate-800 bg-slate-950/40'}`}>
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="break-all text-sm font-medium text-slate-200">{d.release || 'Unknown release'}</div>
          <div className="text-xs text-slate-400">{[d.what, d.quality, d.size_bytes ? formatBytes(d.size_bytes) : '', d.indexer].filter(Boolean).join(' • ')}</div>
        </div>
        {d.torrent && (
          <button type="button" onClick={() => onViewTorrent(d.torrent!.compound_id)} className="shrink-0 rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs font-semibold text-slate-300 hover:bg-slate-700">
            Torrent on {d.torrent.node}
          </button>
        )}
      </div>
      <ol className="flex flex-wrap gap-x-4 gap-y-3">
        {d.steps.map((s, i) => (
          <Step
            key={s.step}
            step={s}
            before={d.steps.slice(0, i).reverse().find((p) => p.at)?.at ?? undefined}
            current={i === now && (d.active || stuck)}
            stuck={i === now && stuck}
            percent={s.step === 'downloaded' ? d.torrent?.percent_done : undefined}
          />
        ))}
      </ol>
      {d.replaced_at && <p className="text-xs text-amber-300">Its tracker dropped it on {when(d.replaced_at)}, so Conduit removed it and searched for another.</p>}
    </li>
  );
};

type EpisodeState = 'plex' | 'file' | 'missing' | 'off' | 'later';
const EPISODE: Record<EpisodeState, { text: string; cls: string }> = {
  plex: { text: 'In the library and in Plex', cls: 'border-emerald-500/40 bg-emerald-500/20 text-emerald-200' },
  file: { text: 'In the library', cls: 'border-sky-500/40 bg-sky-500/15 text-sky-200' },
  missing: { text: 'Missing', cls: 'border-rose-500/50 bg-rose-500/15 text-rose-200' },
  off: { text: 'Missing, not monitored', cls: 'border-slate-700 bg-slate-900 text-slate-500' },
  later: { text: 'Not aired yet', cls: 'border-dashed border-slate-700 text-slate-500' },
};
const episodeState = (e: TitleEpisode): EpisodeState => (e.in_plex && e.has_file ? 'plex' : e.has_file ? 'file' : !e.aired ? 'later' : e.monitored ? 'missing' : 'off');

const Episodes: React.FC<{ episodes: TitleEpisode[] }> = ({ episodes }) => {
  const seasons = useMemo(() => {
    const by = new Map<number, TitleEpisode[]>();
    episodes.forEach((e) => by.set(e.season, [...(by.get(e.season) ?? []), e]));
    // Newest first; specials (season 0) last.
    return [...by.entries()].sort(([a], [b]) => (a === 0 ? 1 : b === 0 ? -1 : b - a));
  }, [episodes]);
  const used = useMemo(() => (Object.keys(EPISODE) as EpisodeState[]).filter((s) => episodes.some((e) => episodeState(e) === s)), [episodes]);
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap gap-3 text-xs text-slate-400">
        {used.map((s) => <span key={s} className="flex items-center space-x-1.5"><span className={`h-3 w-3 rounded border ${EPISODE[s].cls}`} /><span>{EPISODE[s].text}</span></span>)}
      </div>
      {seasons.map(([season, list]) => (
        <div key={season} className="flex items-start space-x-3">
          <div className="w-20 shrink-0 pt-1 text-xs font-semibold text-slate-300">
            {season === 0 ? 'Specials' : `Season ${season}`}
            <div className="font-normal text-slate-500">{list.filter((e) => e.has_file).length} of {list.length}</div>
          </div>
          <ul className="flex flex-wrap gap-1">
            {list.map((e) => {
              const s = EPISODE[episodeState(e)];
              const label = `Episode ${e.episode}${e.title ? `, ${e.title}` : ''}: ${s.text}${e.air_date ? ` (${new Date(e.air_date).toLocaleDateString()})` : ''}`;
              return <li key={e.episode} title={label} aria-label={label} className={`flex h-7 min-w-7 items-center justify-center rounded border px-1 font-mono text-[11px] ${s.cls}`}>{e.episode}</li>;
            })}
          </ul>
        </div>
      ))}
    </div>
  );
};

const Copy: React.FC<{ c: TitleCopy; movie: boolean; stuck: Set<string>; onViewTorrent: (id: string) => void }> = ({ c, movie, stuck, onViewTorrent }) => {
  const [all, setAll] = useState(false);
  const shown = all ? c.downloads : c.downloads.slice(0, 5);
  const link = safeHttpUrl(c.open_url ?? undefined);
  const have = c.episodes.filter((e) => e.has_file).length;
  const state = !c.answered
    ? { text: "Didn't answer, so this is only what Conduit remembers", cls: 'text-amber-300' }
    : !c.in_library
      ? { text: 'Not in this library', cls: 'text-slate-400' }
      : c.has_file
        ? { text: movie ? 'In the library' : `${have} ${have === 1 ? 'episode' : 'episodes'} in the library`, cls: 'text-emerald-300' }
        : { text: c.monitored ? 'Added, but no file yet' : 'Added, but not monitored', cls: 'text-amber-300' };
  const plex = PLEX[c.plex];
  return (
    <section className="min-w-0 space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 className="text-base font-bold text-slate-100">{c.instance}</h2>
          <p className="text-sm"><span className={state.cls}>{state.text}</span>{plex && <><span className="text-slate-600"> • </span><span className={plex.cls}>{plex.text}</span></>}</p>
          {c.in_library && <p className="text-xs text-slate-400">{[c.quality, c.size_bytes > 0 ? formatBytes(c.size_bytes) : '', c.quality_profile && `Profile: ${c.quality_profile}`].filter(Boolean).join(' • ')}</p>}
        </div>
        {link && (
          <a href={link} target="_blank" rel="noopener noreferrer" className="inline-flex items-center space-x-1 rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs font-semibold text-slate-300 hover:bg-slate-700">
            <ExternalLink className="h-3 w-3" /><span>Open in {movie ? 'Radarr' : 'Sonarr'}</span>
          </a>
        )}
      </div>
      {c.episodes.length > 0 && <Episodes episodes={c.episodes} />}
      {(c.downloads.length > 0 || c.in_library) && <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400">Downloads</h3>}
      {c.downloads.length === 0 && c.in_library && <p className="text-sm text-slate-400">Conduit hasn't seen a download for it.</p>}
      {shown.length > 0 && <ul className="space-y-3">{shown.map((d, i) => <Download key={d.download_id ?? i} d={d} stuck={!!d.download_id && stuck.has(d.download_id.toLowerCase())} onViewTorrent={onViewTorrent} />)}</ul>}
      {!all && c.downloads.length > shown.length && <button type="button" onClick={() => setAll(true)} className="text-xs font-semibold text-sky-300 hover:text-sky-200">Show {c.downloads.length - shown.length} more</button>}
      {all && c.older_downloads > 0 && <p className="text-xs text-slate-500">{c.older_downloads} older ones aren't listed.</p>}
    </section>
  );
};

/** Everything about one movie or show, from the request to Plex. */
export const TitlePage: React.FC<{ query: string; onViewTorrent: (compoundId: string) => void }> = ({ query, onViewTorrent }) => {
  const [data, setData] = useState<TitleData | null>(null);
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(true);
  const [addTo, setAddTo] = useState<{ zone: string | null } | null>(null);
  const { data: notices, isAdmin } = useNotices();

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setData(await fetchTitle(query));
      setError('');
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Could not load this title');
    } finally {
      setLoading(false);
    }
  }, [query]);
  useEffect(() => { load(); }, [load]);
  const moving = data?.copies.some((c) => c.downloads.some((d) => d.active)) ?? false;
  useEffect(() => {
    if (!moving) return;
    const t = setInterval(load, 30_000);
    return () => clearInterval(t);
  }, [moving, load]);

  const mine = useMemo(() => {
    const hashes = new Set(data?.copies.flatMap((c) => c.downloads.map((d) => d.download_id?.toLowerCase())).filter(Boolean));
    return notices.open.filter((n) => n.target && hashes.has(n.target.toLowerCase()));
  }, [data, notices.open]);
  // A surprising quality needs a look, but nothing has stopped.
  const stuck = useMemo(() => new Set(mine.filter((n) => n.kind !== 'quality').map((n) => n.target!.toLowerCase())), [mine]);

  const back = (
    <button type="button" onClick={() => window.history.back()} className="inline-flex items-center space-x-1.5 text-xs font-semibold text-slate-400 hover:text-slate-200">
      <ArrowLeft className="h-3.5 w-3.5" /><span>Back</span>
    </button>
  );
  if (!data) {
    return (
      <div className="space-y-6">
        {back}
        <p className="flex items-center space-x-2 text-sm text-slate-400">{loading && <Loader2 className="h-4 w-4 animate-spin" />}<span>{error || 'Asking your apps and Plex…'}</span></p>
      </div>
    );
  }
  const movie = data.kind === 'movie';
  // Libraries that have it come first, side by side.
  const used = data.copies.filter((c) => c.in_library || c.downloads.length > 0 || !c.answered);
  const without = data.copies.filter((c) => !used.includes(c));
  const id = movie ? data.tmdb_id : data.tvdb_id;
  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        {back}
        <button type="button" onClick={load} disabled={loading} className="inline-flex items-center space-x-1.5 text-xs font-semibold text-slate-400 hover:text-slate-200 disabled:opacity-50">
          <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} /><span>Refresh</span>
        </button>
      </div>
      {error && <p className="text-xs text-amber-300">{error}. This is from before.</p>}

      <header className="flex items-start space-x-5">
        <img src={getEffectivePoster(data.poster_url, data.title)} alt="" className="h-48 w-32 shrink-0 rounded-xl bg-slate-800 object-cover shadow-lg" />
        <div className="min-w-0 space-y-2">
          <h1 className="text-2xl font-bold text-slate-100">{data.title}{data.year ? <span className="font-normal text-slate-500"> ({data.year})</span> : null}</h1>
          {data.overview && <p className="line-clamp-4 max-w-3xl text-sm text-slate-400">{data.overview}</p>}
          {data.tmdb_id && <a href={tmdbUrl(data.tmdb_id, data.kind)} target="_blank" rel="noopener noreferrer" className="inline-flex items-center space-x-1 text-xs text-sky-300 hover:text-sky-200"><ExternalLink className="h-3 w-3" /><span>TMDB</span></a>}
          {data.requests.length > 0 && (
            <ul className="text-xs text-slate-400">
              {data.requests.map((r) => <li key={r.by}>Requested by <span className="font-semibold text-slate-200">{r.by}</span> on {when(r.at)}{r.status && ` (${r.status.toLowerCase()})`}</li>)}
            </ul>
          )}
        </div>
      </header>

      {mine.length > 0 && <OpenNotices items={mine} />}

      <div className={`grid gap-6 ${used.length > 1 ? 'xl:grid-cols-2' : ''}`}>
        {used.map((c) => <Copy key={c.zone_id ?? ''} c={c} movie={movie} stuck={stuck} onViewTorrent={onViewTorrent} />)}
      </div>
      {without.length > 0 && (
        <div className="flex flex-wrap items-center gap-3 text-xs text-slate-500">
          <span>Not in {without.map((c) => c.instance).join(' or ')}.</span>
          {isAdmin && id && without.map((c) => (
            <button key={c.zone_id ?? ''} type="button" onClick={() => setAddTo({ zone: c.zone_id })} className="inline-flex items-center space-x-1 rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1 font-semibold text-slate-300 hover:bg-slate-700">
              <Plus className="h-3 w-3" /><span>Add to {c.instance}</span>
            </button>
          ))}
        </div>
      )}
      {addTo && id && (
        <AddTitleDialog
          item={{ app: movie ? 'radarr' : 'sonarr', id, title: data.title, year: data.year, overview: data.overview, poster_url: data.poster_url }}
          zone={addTo.zone}
          onClose={() => setAddTo(null)}
          onAdded={() => { setAddTo(null); load(); }}
        />
      )}
    </div>
  );
};
