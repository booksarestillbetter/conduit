import React, { useCallback, useEffect, useState } from 'react';
import { Check, Pencil, Smartphone, Tablet, X } from 'lucide-react';
import { fetchDevices, renameDevice, revokeDevice } from '../services/api';
import type { PairedDevice } from '../types';

function ago(iso: string): string {
  const mins = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 60_000));
  if (mins < 2) return 'just now';
  if (mins < 60) return `${mins} min ago`;
  if (mins < 48 * 60) return `${Math.round(mins / 60)} h ago`;
  return `${Math.round(mins / 1440)} days ago`;
}

const day = (iso: string) => new Date(iso).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
const btn = 'rounded-lg border px-2.5 py-1 text-xs font-semibold transition-colors disabled:opacity-50';
const plain = `${btn} border-slate-700 text-slate-300 hover:bg-slate-800`;

/** Phones and tablets signed in with the mobile app, each of which can be signed out by itself. */
export const PairedDevices: React.FC<{ all?: boolean }> = ({ all = false }) => {
  const [devices, setDevices] = useState<PairedDevice[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<{ id: string; name: string } | null>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(
    () =>
      fetchDevices(all)
        .then((d) => {
          setDevices(d);
          setError(null);
        })
        .catch((e) => setError(e.message)),
    [all],
  );

  // A device that scans the code while this is open shows up by itself.
  useEffect(() => {
    load();
    const t = setInterval(load, 5000);
    return () => clearInterval(t);
  }, [load]);

  const act = async (what: () => Promise<void>) => {
    setBusy(true);
    try {
      await what();
      setEditing(null);
      setAsking(null);
      await load();
    } catch (e: any) {
      setError(e.message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-3">
      {error && <p role="alert" className="text-xs text-rose-300">{error}</p>}
      {devices?.length === 0 && <p className="text-xs text-slate-400">No phones or tablets are paired{all ? '' : ' with your account'}.</p>}
      {!!devices?.length && (
        <ul className="divide-y divide-slate-800 rounded-xl border border-slate-800 bg-slate-950/40">
          {devices.map((d) => {
            const Icon = /tab|pad/i.test(d.name) ? Tablet : Smartphone;
            return (
              <li key={d.id} className="flex flex-wrap items-center gap-3 px-4 py-3">
                <Icon className="h-5 w-5 shrink-0 text-brand-400" />
                <div className="min-w-0 flex-1">
                  {editing?.id === d.id ? (
                    <form
                      className="flex items-center gap-2"
                      onSubmit={(e) => {
                        e.preventDefault();
                        act(() => renameDevice(d.id, editing.name));
                      }}
                    >
                      <input
                        autoFocus
                        aria-label="Device name"
                        maxLength={60}
                        value={editing.name}
                        onChange={(e) => setEditing({ id: d.id, name: e.target.value })}
                        className="min-w-0 flex-1 rounded-lg border border-slate-700 bg-slate-900 px-2 py-1 text-sm text-slate-100 focus:border-brand-500 focus:outline-none"
                      />
                      <button type="submit" disabled={busy || !editing.name.trim()} aria-label="Save name" className={plain}><Check className="h-3.5 w-3.5" /></button>
                      <button type="button" onClick={() => setEditing(null)} aria-label="Cancel" className={plain}><X className="h-3.5 w-3.5" /></button>
                    </form>
                  ) : (
                    <p className="flex items-center gap-2 text-sm font-semibold text-slate-200">
                      <span className="truncate">{d.name}</span>
                      <button type="button" onClick={() => setEditing({ id: d.id, name: d.name })} aria-label={`Rename ${d.name}`} className="text-slate-500 hover:text-slate-200">
                        <Pencil className="h-3.5 w-3.5" />
                      </button>
                    </p>
                  )}
                  <p className="mt-0.5 text-[11px] text-slate-400">
                    {[all && d.username, `Last used ${ago(d.last_used_at)}${d.last_ip ? ` from ${d.last_ip}` : ''}`, d.app_version && `App ${d.app_version}`].filter(Boolean).join(' • ')}
                  </p>
                  <p className="text-[11px] text-slate-500">Paired {day(d.paired_at)}, until {day(d.expires_at)}</p>
                </div>
                {asking === d.id ? (
                  <div className="flex items-center gap-2">
                    <span className="text-xs text-slate-300">Sign it out?</span>
                    <button type="button" disabled={busy} onClick={() => act(() => revokeDevice(d.id))} className={`${btn} border-rose-500/40 bg-rose-600 text-white hover:bg-rose-500`}>Revoke</button>
                    <button type="button" onClick={() => setAsking(null)} className={plain}>Keep</button>
                  </div>
                ) : (
                  <button type="button" onClick={() => setAsking(d.id)} className={`${btn} border-rose-500/30 text-rose-300 hover:bg-rose-500/10`}>Revoke</button>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
};
