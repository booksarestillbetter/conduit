import React, { useEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, FolderInput, Loader2, Plus, Trash2 } from 'lucide-react';
import type { AppConfig, IntakeConfig, WatchFolder } from '../types';
import { fetchIntake, saveIntake } from '../services/api';

const field = 'rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-200 placeholder-slate-500 focus:border-sky-500 focus:outline-none';

/** Settings → Arr Stack: torrents that don't come from an Arr app. Saves on its own. */
export const WatchFolders: React.FC<{ config: AppConfig }> = ({ config }) => {
  const [c, setC] = useState<IntakeConfig | null>(null);
  const [saved, setSaved] = useState('');
  const [problems, setProblems] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const zones = config.zones ?? [];

  useEffect(() => {
    let gone = false;
    fetchIntake()
      .then((v) => { if (!gone) { setC(v.config); setSaved(JSON.stringify(v.config)); setProblems(v.problems); } })
      .catch((e) => { if (!gone) setNote({ ok: false, text: e instanceof Error ? e.message : 'Could not load the watch folders' }); });
    return () => { gone = true; };
  }, []);

  if (!c) return note ? <p className="text-sm text-rose-300">{note.text}</p> : null;

  const setFolder = (i: number, patch: Partial<WatchFolder>) => setC({ ...c, folders: c.folders.map((f, n) => (n === i ? { ...f, ...patch } : f)) });
  // Turning it on suggests one folder per zone.
  const turnOn = (on: boolean) => setC({
    ...c,
    watch_enabled: on,
    folders: on && c.folders.length === 0 ? [{ path: 'general', zone: null, app: null }, ...zones.map((z) => ({ path: z.id.toLowerCase(), zone: z.id, app: null }))] : c.folders,
  });
  const save = async () => {
    setBusy(true);
    setNote(null);
    try {
      const v = await saveIntake(c);
      setC(v.config);
      setSaved(JSON.stringify(v.config));
      setProblems(v.problems);
      setNote({ ok: true, text: 'Saved' });
    } catch (e) {
      setNote({ ok: false, text: e instanceof Error ? e.message : 'Could not save' });
    } finally {
      setBusy(false);
    }
  };
  const dirty = JSON.stringify(c) !== saved;

  return (
    <section className="max-w-5xl space-y-5 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
      <div className="flex items-center space-x-2.5">
        <div className="rounded-lg border border-emerald-500/20 bg-emerald-500/10 p-2 text-emerald-400"><FolderInput className="h-5 w-5" /></div>
        <div>
          <h3 className="text-base font-bold text-slate-100">Torrents you add yourself</h3>
          <p className="text-xs text-slate-400">Conduit asks the Arr app what each one is and puts it in that app's queue. If the app doesn't recognise it, it still downloads, and the bell asks you to pick.</p>
        </div>
      </div>

      <label className="flex items-start space-x-3">
        <input type="checkbox" checked={c.watch_enabled} onChange={(e) => turnOn(e.target.checked)} className="mt-1" />
        <span>
          <span className="block text-sm font-semibold text-slate-200">Watch folders</span>
          <span className="block text-xs text-slate-400">Drop a .torrent or .magnet file in one of these. Files Conduit has taken move to <code>added</code>, and ones it can't read to <code>failed</code>.</span>
        </span>
      </label>

      {c.watch_enabled && (
        <div className="space-y-3 pl-7">
          <label className="block space-y-1 text-xs text-slate-400">
            <span>Main folder, as Conduit sees it. Don't use a folder a fetcher already watches.</span>
            <input value={c.root} onChange={(e) => setC({ ...c, root: e.target.value })} placeholder="/queue/watch" className={`${field} w-full font-mono`} />
          </label>
          {c.folders.map((f, i) => (
            <div key={i} className="flex flex-wrap items-center gap-2">
              <input aria-label="Folder" value={f.path} onChange={(e) => setFolder(i, { path: e.target.value })} placeholder="general" className={`${field} min-w-32 flex-1 font-mono`} />
              <select aria-label="Zone" value={f.zone ?? ''} onChange={(e) => setFolder(i, { zone: e.target.value || null })} className={field}>
                <option value="">Global</option>
                {zones.map((z) => <option key={z.id} value={z.id}>{z.name}</option>)}
              </select>
              <select aria-label="App" value={f.app ?? ''} onChange={(e) => setFolder(i, { app: e.target.value || null })} className={field}>
                <option value="">Work it out from the name</option>
                <option value="radarr">Radarr (movies)</option>
                <option value="sonarr">Sonarr (TV)</option>
                <option value="lidarr">Lidarr (music)</option>
              </select>
              <button type="button" aria-label="Remove this folder" onClick={() => setC({ ...c, folders: c.folders.filter((_, n) => n !== i) })} className="rounded-lg p-2 text-slate-400 hover:bg-slate-800 hover:text-rose-400"><Trash2 className="h-4 w-4" /></button>
            </div>
          ))}
          <button type="button" onClick={() => setC({ ...c, folders: [...c.folders, { path: '', zone: null, app: null }] })} className="flex items-center space-x-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700"><Plus className="h-3.5 w-3.5" /><span>Add a folder</span></button>
        </div>
      )}

      <label className="flex items-start space-x-3">
        <input type="checkbox" checked={c.adopt} onChange={(e) => setC({ ...c, adopt: e.target.checked })} className="mt-1" />
        <span>
          <span className="block text-sm font-semibold text-slate-200">Also pick up torrents added straight on a fetcher</span>
          <span className="block text-xs text-slate-400">Only ones added from now on, and only on fetchers an Arr app sends its downloads to. Removing one from the Arr app's queue never deletes the torrent you added.</span>
        </span>
      </label>

      {problems.map((p) => <p key={p} className="flex items-start space-x-2 text-xs text-amber-300"><AlertTriangle className="h-4 w-4 shrink-0" /><span>{p}</span></p>)}
      <div className="flex items-center space-x-3">
        <button type="button" onClick={save} disabled={!dirty || busy} className="flex items-center space-x-2 rounded-lg bg-sky-600 px-4 py-2 text-sm font-semibold text-white hover:bg-sky-500 disabled:opacity-50">{busy && <Loader2 className="h-4 w-4 animate-spin" />}<span>Save watch folders</span></button>
        {note && !dirty && note.ok && <span className="flex items-center space-x-1 text-xs text-emerald-300"><CheckCircle2 className="h-4 w-4" /><span>{note.text}</span></span>}
        {note && !note.ok && <span className="text-xs text-rose-300">{note.text}</span>}
      </div>
    </section>
  );
};
