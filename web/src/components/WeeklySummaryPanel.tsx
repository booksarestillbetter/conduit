import React, { useState } from 'react';
import { CalendarDays, CheckCircle2, Loader2 } from 'lucide-react';
import type { AppConfig, WeeklySummaryConfig } from '../types';
import { fetchSummary } from '../services/api';

const DEFAULTS: WeeklySummaryConfig = { enabled: true, weekday: 0, hour: 9 };
const DAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];
const field = 'rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-200 focus:border-sky-500 focus:outline-none';

/** Settings → Notifications: when the weekly summary goes out. */
export const WeeklySummaryPanel: React.FC<{
  config: AppConfig;
  setConfig: (c: AppConfig) => void;
  onSave: () => Promise<boolean>;
  saving: boolean;
}> = ({ config, setConfig, onSave, saving }) => {
  const c = config.weekly_summary ?? DEFAULTS;
  const [state, setState] = useState<'' | 'dirty' | 'saved' | 'failed'>('');
  const [sending, setSending] = useState(false);
  const [note, setNote] = useState('');
  const set = (patch: Partial<WeeklySummaryConfig>) => {
    setConfig({ ...config, weekly_summary: { ...c, ...patch } });
    setState('dirty');
  };
  // A target with no categories ticked gets everything.
  const receivers = (config.notifications.targets ?? []).filter((t) => t.enabled && !t.zone_id && (t.categories.length === 0 || t.categories.includes('summary')));
  const sendNow = async () => {
    setSending(true);
    setNote('');
    try {
      await fetchSummary(true);
      setNote(receivers.length ? "Sent. It's also in the bell's history." : "It's in the bell's history.");
    } catch (e) {
      setNote(e instanceof Error ? e.message : 'Could not send it');
    } finally {
      setSending(false);
    }
  };

  return (
    <section className="max-w-5xl space-y-5 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
      <div className="flex items-center space-x-2.5">
        <div className="rounded-lg border border-sky-500/20 bg-sky-500/10 p-2 text-sky-400"><CalendarDays className="h-5 w-5" /></div>
        <div>
          <h3 className="text-base font-bold text-slate-100">Weekly summary</h3>
          <p className="text-xs text-slate-400">What was added, what went wrong, which indexers gave trouble, and how full the fetchers' disks are. It's also on the Stats page.</p>
        </div>
      </div>

      <label className="flex items-center space-x-3">
        <input type="checkbox" checked={c.enabled} onChange={(e) => set({ enabled: e.target.checked })} />
        <span className="text-sm font-semibold text-slate-200">Send it every week</span>
      </label>
      {c.enabled && (
        <div className="flex flex-wrap items-center gap-2 pl-7 text-xs text-slate-400">
          <select aria-label="Day" value={c.weekday} onChange={(e) => set({ weekday: Number(e.target.value) })} className={field}>
            {DAYS.map((d, i) => <option key={d} value={i}>{d}</option>)}
          </select>
          <span>at</span>
          <select aria-label="Hour" value={c.hour} onChange={(e) => set({ hour: Number(e.target.value) })} className={field}>
            {Array.from({ length: 24 }, (_, h) => <option key={h} value={h}>{`${String(h).padStart(2, '0')}:00`}</option>)}
          </select>
          <span>in the server's time zone</span>
        </div>
      )}
      {c.enabled && receivers.length === 0 && (
        <p className="text-xs text-amber-300">No notification target gets it yet, so it will only be in the bell's history. Tick <strong>Weekly Summary</strong> on a target above.</p>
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
        <button type="button" onClick={sendNow} disabled={sending || state === 'dirty'} className="rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-sm font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50">{sending ? 'Sending…' : 'Send one now'}</button>
        {note && <span className="text-xs text-slate-300">{note}</span>}
        {state === 'saved' && <span className="flex items-center space-x-1 text-xs text-emerald-300"><CheckCircle2 className="h-4 w-4" /><span>Saved</span></span>}
        {state === 'failed' && <span className="text-xs text-rose-300">Couldn't save. The reason is at the top of the page.</span>}
      </div>
    </section>
  );
};
