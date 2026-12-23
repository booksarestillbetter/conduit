import React, { useEffect, useState } from 'react';
import { CalendarDays } from 'lucide-react';
import type { WeeklySummary } from '../types';
import { fetchSummary } from '../services/api';
import { formatBytes } from '../utils/format';

const change = (now: number, before: number) => {
  if (now <= 0 || before <= 0) return null;
  const p = Math.round(((now - before) / before) * 100);
  return p === 0 ? 'same as the week before' : `${Math.abs(p)}% ${p > 0 ? 'more' : 'less'} than the week before`;
};

/** Stats: how the last seven days went, like the weekly message. */
export const WeekCard: React.FC = () => {
  const [s, setS] = useState<WeeklySummary | null>(null);
  const [error, setError] = useState('');
  useEffect(() => {
    let gone = false;
    fetchSummary().then((v) => { if (!gone) setS(v); }).catch((e) => { if (!gone) setError(e instanceof Error ? e.message : 'Could not load the summary'); });
    return () => { gone = true; };
  }, []);

  const trouble = s?.indexers.filter((i) => i.failed > 0).slice(0, 4) ?? [];
  const heading = (text: string) => <h3 className="mb-2 text-xs font-semibold uppercase tracking-wider text-slate-400">{text}</h3>;

  return (
    <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
      <h2 className="mb-4 flex items-center space-x-2 text-sm font-bold text-slate-100"><CalendarDays className="h-4 w-4 text-sky-400" /><span>The last 7 days</span></h2>
      {!s && <p className="text-sm text-slate-400">{error || 'Asking your apps…'}</p>}
      {s && (
        <div className="grid gap-6 md:grid-cols-3">
          <div>
            {heading('Added')}
            <ul className="space-y-2 text-sm text-slate-300">
              {s.added.map((a) => (
                <li key={a.instance}>
                  <span className="font-semibold text-slate-100">{a.instance}</span>{' '}
                  {a.no_answer ? <span className="text-amber-300">didn't answer</span> : <>{a.count} {a.count === 1 ? a.what.replace(/s$/, '') : a.what}{a.failed > 0 && <span className="text-rose-300">, {a.failed} failed</span>}</>}
                  {a.titles.length > 0 && <span className="block text-xs text-slate-400">{a.titles.slice(0, 5).join(', ')}{a.titles.length > 5 && ` and ${a.titles.length - 5} more`}</span>}
                </li>
              ))}
            </ul>
          </div>
          <div>
            {heading('Trouble')}
            <ul className="space-y-2 text-sm text-slate-300">
              <li>{s.problems === 0 ? 'Nothing needed you' : `${s.problems} ${s.problems === 1 ? 'thing' : 'things'} needed someone`}{s.still_open > 0 && <span className="text-amber-300">, {s.still_open} still open</span>}</li>
              {s.replaced > 0 && <li>{s.replaced} {s.replaced === 1 ? 'torrent' : 'torrents'} dropped by a tracker and searched again</li>}
              {trouble.map((i) => <li key={i.name}><span className="font-semibold text-slate-100">{i.name}</span> {i.failed} failed <span className="text-xs text-slate-400">({i.grabbed} grabbed)</span></li>)}
            </ul>
          </div>
          <div>
            {heading('Traffic and disks')}
            <ul className="space-y-2 text-sm text-slate-300">
              {([['Downloaded', s.downloaded_bytes, s.downloaded_before], ['Uploaded', s.uploaded_bytes, s.uploaded_before]] as const).map(([label, now, before]) => (
                <li key={label}>{label} <span className="font-semibold text-slate-100">{formatBytes(now)}</span>{change(now, before) && <span className="block text-xs text-slate-400">{change(now, before)}</span>}</li>
              ))}
              {s.disks.map((d) => (
                <li key={d.node}><span className="font-semibold text-slate-100">{d.node}</span> {formatBytes(d.free_bytes)} free{d.full_in_days !== null && <span className="text-amber-300">, full in about {d.full_in_days} {d.full_in_days === 1 ? 'day' : 'days'}</span>}</li>
              ))}
            </ul>
          </div>
        </div>
      )}
    </section>
  );
};
