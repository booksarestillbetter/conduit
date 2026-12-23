import React, { useState } from 'react';
import { CheckCircle2, Loader2, Route } from 'lucide-react';
import type { AppConfig, GrabWatchConfig } from '../types';

const DEFAULTS: GrabWatchConfig = { enabled: true, start_mins: 30, stalled_hours: 24, gone_mins: 15, replace_hours: 6, had_mins: 15, copy_mins: 60, import_hours: 6, plex_hours: 2 };

const STEPS: { key: Exclude<keyof GrabWatchConfig, 'enabled'>; label: string; unit: string; help: string }[] = [
  { key: 'start_mins', label: 'Reach a fetcher', unit: 'minutes', help: 'From the grab.' },
  { key: 'stalled_hours', label: 'Download without progress', unit: 'hours', help: 'Any progress starts the clock again.' },
  { key: 'gone_mins', label: 'Missing before it counts as vanished', unit: 'minutes', help: 'It was on a fetcher, and now it\'s on none.' },
  { key: 'replace_hours', label: 'Replacement grabbed', unit: 'hours', help: 'After Conduit removed an unregistered torrent and searched again.' },
  { key: 'had_mins', label: 'Already finished before the grab', unit: 'minutes', help: 'Its done-hook won\'t run again, so it usually needs you.' },
  { key: 'copy_mins', label: 'Copied to the queue folder', unit: 'minutes', help: 'Only for fetchers whose done-hook reports to Conduit.' },
  { key: 'import_hours', label: 'Imported', unit: 'hours', help: 'Leave room for a sync from a remote fetcher.' },
  { key: 'plex_hours', label: 'Show up in Plex', unit: 'hours', help: 'From the import.' },
];

/** Settings → Arr Stack: how long a grab may take at each step before the bell says so. */
export const GrabWatchPanel: React.FC<{
  config: AppConfig;
  setConfig: (c: AppConfig) => void;
  onSave: () => Promise<boolean>;
  saving: boolean;
}> = ({ config, setConfig, onSave, saving }) => {
  const c = config.grab_watch ?? DEFAULTS;
  const [state, setState] = useState<'' | 'dirty' | 'saved' | 'failed'>('');
  const set = (patch: Partial<GrabWatchConfig>) => {
    setConfig({ ...config, grab_watch: { ...c, ...patch } });
    setState('dirty');
  };

  return (
    <section className="max-w-5xl space-y-5 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
      <div className="flex items-center space-x-2.5">
        <div className="rounded-lg border border-sky-500/20 bg-sky-500/10 p-2 text-sky-400"><Route className="h-5 w-5" /></div>
        <div>
          <h3 className="text-base font-bold text-slate-100">Grabs that don't make it</h3>
          <p className="text-xs text-slate-400">Conduit follows every new grab until it's imported and in Plex. If one stops on the way, the bell says where. It only tells you; it doesn't change anything.</p>
        </div>
      </div>

      <label className="flex items-center space-x-3">
        <input type="checkbox" checked={c.enabled} onChange={(e) => set({ enabled: e.target.checked })} />
        <span className="text-sm font-semibold text-slate-200">Follow every grab</span>
      </label>

      {c.enabled && (
        <div className="grid gap-4 pl-7 sm:grid-cols-2">
          {STEPS.map((s) => (
            <label key={s.key} className="block space-y-1 text-xs text-slate-400">
              <span className="block text-sm text-slate-200">{s.label}</span>
              <span className="flex items-center space-x-2">
                <input
                  type="number"
                  min={s.unit === 'minutes' ? 5 : 1}
                  max={s.unit === 'minutes' ? 10080 : 720}
                  value={c[s.key] || ''}
                  onChange={(e) => set({ [s.key]: Math.round(Number(e.target.value)) })}
                  className="w-24 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-200 focus:border-sky-500 focus:outline-none"
                />
                <span>{s.unit}</span>
              </span>
              <span className="block">{s.help}</span>
            </label>
          ))}
        </div>
      )}

      <div className="flex items-center space-x-3">
        <button
          type="button"
          onClick={async () => setState((await onSave()) ? 'saved' : 'failed')}
          disabled={state === '' || state === 'saved' || saving}
          className="flex items-center space-x-2 rounded-lg bg-sky-600 px-4 py-2 text-sm font-semibold text-white hover:bg-sky-500 disabled:opacity-50"
        >
          {saving && <Loader2 className="h-4 w-4 animate-spin" />}<span>Save</span>
        </button>
        {state === 'saved' && <span className="flex items-center space-x-1 text-xs text-emerald-300"><CheckCircle2 className="h-4 w-4" /><span>Saved</span></span>}
        {state === 'failed' && <span className="text-xs text-rose-300">Couldn't save. The reason is at the top of the page.</span>}
      </div>
    </section>
  );
};
