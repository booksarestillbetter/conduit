import React from 'react';
import { ShieldCheck } from 'lucide-react';
import type { AppConfig, DataCheckConfig } from '../types';

const DEFAULTS: DataCheckConfig = { enabled: false, from_hour: 1, to_hour: 7, max_gb_per_day: 200, every_days: 90 };
const field = 'rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-200 focus:border-sky-500 focus:outline-none';
const HOURS = Array.from({ length: 24 }, (_, h) => h);

/** Settings → Rules: verifying finished torrents on clients that don't notice damage themselves. */
export const DataCheckPanel: React.FC<{ config: AppConfig; setConfig: (c: AppConfig) => void }> = ({ config, setConfig }) => {
  const c = config.data_check ?? DEFAULTS;
  const set = (patch: Partial<DataCheckConfig>) => setConfig({ ...config, data_check: { ...c, ...patch } });
  const covered = Object.values(config.nodes ?? {}).filter((n) => n.enabled && ['qbittorrent', 'deluge'].includes(String(n.client_type).toLowerCase()));
  const hour = (label: string, value: number, key: 'from_hour' | 'to_hour') => (
    <select aria-label={label} value={value} onChange={(e) => set({ [key]: Number(e.target.value) })} className={field}>
      {HOURS.map((h) => <option key={h} value={h}>{`${String(h).padStart(2, '0')}:00`}</option>)}
    </select>
  );
  const number = (label: string, value: number, key: 'max_gb_per_day' | 'every_days', min: number, max: number) => (
    <input type="number" aria-label={label} min={min} max={max} value={value || ''} onChange={(e) => set({ [key]: Number(e.target.value) })} className={`${field} w-24`} />
  );

  return (
    <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
      <div className="flex items-center space-x-2.5">
        <div className="rounded-lg border border-sky-500/20 bg-sky-500/10 p-2 text-sky-400"><ShieldCheck className="h-5 w-5" /></div>
        <div>
          <h3 className="text-base font-bold text-slate-100">Scheduled data check</h3>
          <p className="text-xs text-slate-400">For qBittorrent and Deluge, which don't notice when a finished download's data goes bad. Transmission and Synapse report it themselves.</p>
        </div>
      </div>

      <label className="flex items-center space-x-3">
        <input type="checkbox" checked={c.enabled} onChange={(e) => set({ enabled: e.target.checked })} />
        <span className="text-sm font-semibold text-slate-200">Verify finished torrents, and repair what's damaged</span>
      </label>
      {c.enabled && (
        <div className="space-y-3 pl-7 text-xs text-slate-400">
          <div className="flex flex-wrap items-center gap-2">
            <span>Between</span>{hour('From', c.from_hour, 'from_hour')}<span>and</span>{hour('Until', c.to_hour, 'to_hour')}
            <span>in the server's time zone{c.from_hour === c.to_hour ? ' (all day)' : ''}</span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <span>At most</span>{number('GB a day', c.max_gb_per_day, 'max_gb_per_day', 1, 100000)}<span>GB a day on each fetcher, and each torrent every</span>
            {number('Days', c.every_days, 'every_days', 7, 730)}<span>days</span>
          </div>
          <p>One torrent at a time. Its files are read in full, and it doesn't seed until that's done. Paused torrents are left alone.</p>
          {covered.length === 0 && <p className="text-amber-300">You have no qBittorrent or Deluge fetcher, so there's nothing to check.</p>}
        </div>
      )}
    </section>
  );
};
