import React, { useState } from 'react';
import { CheckCircle2, Loader2, Sparkles } from 'lucide-react';
import type { AppConfig, QualityWatchConfig } from '../types';

const DEFAULTS: QualityWatchConfig = { enabled: true, uhd_in_regular: true, odd_profile: true, size_factor: 2.5 };

/** Settings → Arr Stack: which grabs count as a surprise. */
export const QualityWatchPanel: React.FC<{
  config: AppConfig;
  setConfig: (c: AppConfig) => void;
  onSave: () => Promise<boolean>;
  saving: boolean;
}> = ({ config, setConfig, onSave, saving }) => {
  const c = config.quality_watch ?? DEFAULTS;
  const [state, setState] = useState<'' | 'dirty' | 'saved' | 'failed'>('');
  const set = (patch: Partial<QualityWatchConfig>) => {
    setConfig({ ...config, quality_watch: { ...c, ...patch } });
    setState('dirty');
  };
  const check = (label: string, help: string, on: boolean, change: (on: boolean) => void) => (
    <label className="flex items-start space-x-3">
      <input type="checkbox" checked={on} onChange={(e) => change(e.target.checked)} className="mt-1" />
      <span>
        <span className="block text-sm text-slate-200">{label}</span>
        <span className="block text-xs text-slate-400">{help}</span>
      </span>
    </label>
  );

  return (
    <section className="max-w-5xl space-y-5 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
      <div className="flex items-center space-x-2.5">
        <div className="rounded-lg border border-amber-500/20 bg-amber-500/10 p-2 text-amber-400"><Sparkles className="h-5 w-5" /></div>
        <div>
          <h3 className="text-base font-bold text-slate-100">Quality surprises</h3>
          <p className="text-xs text-slate-400">The bell says so right away when a movie or episode is grabbed in a quality you probably didn't mean, while you can still stop it. Conduit never stops one itself.</p>
        </div>
      </div>

      {check('Tell me about surprises', 'Movies and shows only.', c.enabled, (enabled) => set({ enabled }))}
      {c.enabled && (
        <div className="space-y-4 pl-7">
          {check('4K for the regular library', "When a zone with 4K or UHD in its name has its own Radarr or Sonarr. A title that already got 4K here isn't reported again.", c.uhd_in_regular, (uhd_in_regular) => set({ uhd_in_regular }))}
          {check('Another quality profile than most of the library', 'Only the first time a title is grabbed.', c.odd_profile, (odd_profile) => set({ odd_profile }))}
          {check('Much bigger than usual', 'Compared with earlier grabs of the same resolution, for its length. Files under 4 GB never count.', c.size_factor > 0, (on) => set({ size_factor: on ? DEFAULTS.size_factor : 0 }))}
          {c.size_factor > 0 && (
            <label className="flex items-center space-x-2 pl-7 text-xs text-slate-400">
              <span>At least</span>
              <input
                type="number"
                min={1.2}
                max={20}
                step={0.1}
                value={c.size_factor}
                onChange={(e) => { if (Number(e.target.value) > 0) set({ size_factor: Number(e.target.value) }); }}
                className="w-20 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-200 focus:border-sky-500 focus:outline-none"
              />
              <span>times the usual size</span>
            </label>
          )}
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
