import React, { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { Loader2, X } from 'lucide-react';
import type { AddTarget } from '../types';
import { addTitle, fetchAddTargets } from '../services/api';
import { getEffectivePoster } from '../utils/mediaParser';

const inputCls = 'w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-200 focus:border-sky-500 focus:outline-none disabled:opacity-60';
const EPISODES = [
  { value: 'future', text: 'Future episodes only', note: 'Episodes are grabbed as they air. Nothing older is downloaded.' },
  { value: 'latest_season', text: 'The latest season', note: 'Only its latest season, and new episodes as they air.' },
  { value: 'first_season', text: 'The first season', note: 'Only its first season, to try it out.' },
  { value: 'all', text: 'Every episode', note: 'Searching looks for every season at once, which can be a lot of downloads.' },
];

export interface NewTitle {
  app: 'radarr' | 'sonarr';
  /** TMDB id for a movie, TVDB id for a show. */
  id: number;
  title: string;
  year?: number | null;
  overview?: string | null;
  poster_url?: string | null;
}

/** Adds a movie to Radarr or a show to Sonarr. `zone` picks a library to start with. */
export const AddTitleDialog: React.FC<{ item: NewTitle; zone?: string | null; onClose: () => void; onAdded: () => void }> = ({ item, zone, onClose, onAdded }) => {
  const [targets, setTargets] = useState<AddTarget[] | null>(null);
  const [chosen, setChosen] = useState(-1);
  const [profile, setProfile] = useState<number | null>(null);
  const [root, setRoot] = useState('');
  const [episodes, setEpisodes] = useState('future');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const show = item.app === 'sonarr';
  const target = targets?.[chosen];

  const choose = (list: AddTarget[], i: number) => {
    setChosen(i);
    setProfile(list[i]?.default_profile ?? null);
    setRoot(list[i]?.default_root ?? '');
  };

  useEffect(() => {
    let stale = false;
    fetchAddTargets(item.app, item.id)
      .then((list) => {
        if (stale) return;
        setTargets(list);
        const free = (t: AddTarget) => !t.in_library && !t.problem;
        const asked = zone === undefined ? -1 : list.findIndex((t) => t.zone_id === zone && free(t));
        choose(list, asked >= 0 ? asked : list.findIndex(free));
      })
      .catch((e) => { if (!stale) { setTargets([]); setError(e instanceof Error ? e.message : 'Could not ask where it can be added'); } });
    return () => { stale = true; };
  }, [item.app, item.id, zone]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape' && !busy) onClose(); };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [busy, onClose]);

  const submit = async (search: boolean) => {
    if (!target || !profile || !root) return;
    setBusy(true);
    setError('');
    try {
      const r = await addTitle({ app: item.app, zone_id: target.zone_id, catalog_id: item.id, quality_profile_id: profile, root_folder: root, search, ...(show ? { episodes } : {}) });
      if (!r.success) throw new Error(r.message);
      onAdded();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Could not add it');
      setBusy(false);
    }
  };

  const ready = !!target && !!profile && !!root && !busy;
  const upcoming = show && episodes === 'future';
  const button = 'flex items-center space-x-2 rounded-lg px-4 py-2 text-sm disabled:opacity-50';
  const primary = `${button} bg-sky-600 font-semibold text-white hover:bg-sky-500`;
  const spinner = busy && <Loader2 className="h-4 w-4 animate-spin" />;

  return createPortal(
    <div className="fixed inset-0 z-[60] flex items-center justify-center bg-slate-950/80 p-4" role="dialog" aria-modal="true" aria-label={`Add ${item.title}`}>
      <div className="flex max-h-[85vh] w-full max-w-lg flex-col space-y-4 overflow-y-auto rounded-2xl border border-slate-700 bg-slate-900 p-5 shadow-2xl">
        <div className="flex items-start space-x-4">
          <img src={getEffectivePoster(item.poster_url ?? undefined, item.title)} alt="" className="h-32 w-[5.5rem] shrink-0 rounded-lg bg-slate-800 object-cover" />
          <div className="min-w-0 flex-1">
            <h2 className="text-base font-bold text-slate-100">{item.title}{item.year ? <span className="font-normal text-slate-500"> ({item.year})</span> : null}</h2>
            {item.overview && <p className="mt-1 line-clamp-5 text-xs text-slate-400">{item.overview}</p>}
          </div>
          <button type="button" onClick={onClose} disabled={busy} aria-label="Close" className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800"><X className="h-4 w-4" /></button>
        </div>
        {targets === null && <p className="flex items-center space-x-2 text-sm text-slate-400"><Loader2 className="h-4 w-4 animate-spin" /><span>Asking {show ? 'Sonarr' : 'Radarr'}…</span></p>}
        {targets && targets.length > 0 && (
          <>
            {(targets.length > 1 || !target) && (
              <label className="block space-y-1 text-xs text-slate-400"><span>Add it to</span>
                <select value={chosen} disabled={busy} onChange={(e) => choose(targets, Number(e.target.value))} className={inputCls}>
                  {!target && <option value={-1}>Nowhere to add it</option>}
                  {targets.map((t, i) => <option key={t.zone_id ?? ''} value={i} disabled={t.in_library || !!t.problem}>{t.instance}{t.in_library ? ' (has it already)' : t.problem ? " (didn't answer)" : ''}</option>)}
                </select>
              </label>
            )}
            {target && (
              <div className="grid grid-cols-2 gap-3">
                <label className="block space-y-1 text-xs text-slate-400"><span>Quality profile</span>
                  <select value={profile ?? ''} disabled={busy} onChange={(e) => setProfile(Number(e.target.value))} className={inputCls}>{target.profiles.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</select>
                </label>
                <label className="block space-y-1 text-xs text-slate-400"><span>Library folder</span>
                  <select value={root} disabled={busy} onChange={(e) => setRoot(e.target.value)} className={inputCls}>{target.root_folders.map((r) => <option key={r} value={r}>{r}</option>)}</select>
                </label>
              </div>
            )}
            {target && show && (
              <label className="block space-y-1 text-xs text-slate-400"><span>Episodes to get</span>
                <select value={episodes} disabled={busy} onChange={(e) => setEpisodes(e.target.value)} className={inputCls}>{EPISODES.map((o) => <option key={o.value} value={o.value}>{o.text}</option>)}</select>
                <span className="block pt-1 text-slate-500">{EPISODES.find((o) => o.value === episodes)?.note}</span>
              </label>
            )}
          </>
        )}
        {targets?.filter((t) => t.problem).map((t) => <p key={t.zone_id ?? ''} className="text-xs text-amber-300">{t.instance}: {t.problem}</p>)}
        {error && <p className="text-xs text-rose-300">{error}</p>}
        <div className="flex justify-end space-x-2">
          {upcoming ? (
            <button type="button" onClick={() => submit(false)} disabled={!ready} className={primary}>{spinner}<span>Add it</span></button>
          ) : (
            <>
              <button type="button" onClick={() => submit(false)} disabled={!ready} className={`${button} border border-slate-700 text-slate-300 hover:bg-slate-800`}>Add only</button>
              <button type="button" onClick={() => submit(true)} disabled={!ready} className={primary}>{spinner}<span>Add and search now</span></button>
            </>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
};
