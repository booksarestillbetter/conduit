import { useState } from 'react';
import { AlertTriangle, ShieldCheck } from 'lucide-react';
import { executeBulkAction } from '../services/api';
import { notify } from '../context/ToastContext';

interface Props {
  torrent: { compound_id: string; node: string; error: number; error_string: string; raw_status: number };
  onChanged: () => void;
}

/** What's wrong with a torrent, in the fetcher's own words, and what to do about it. */
export function TorrentErrorBanner({ torrent, onChanged }: Props) {
  const [busy, setBusy] = useState(false);
  const { error, error_string: message, node } = torrent;
  if (!error && !message) return null;

  const checking = torrent.raw_status === 1 || torrent.raw_status === 2;
  const local = error === 3;
  const corrupt = local && /piece.*corrupt/i.test(message);

  let help = `This comes from the tracker, not from ${node} or your files.`;
  if (checking) help = `${node} is checking the data now. Bad pieces are downloaded again afterwards.`;
  else if (corrupt) help = `Part of the download on ${node} is damaged. Verifying finds every bad piece and downloads it again.`;
  else if (local) help = `This is a problem on ${node}, often a missing file, a full disk or a permission.`;

  const verify = async () => {
    setBusy(true);
    try {
      const result = (await executeBulkAction({ compound_ids: [torrent.compound_id], action: 'verify' }))[torrent.compound_id];
      if (result && result.status !== 'success') throw new Error(result.message);
      notify(`${node} is checking the data`);
      onChanged();
    } catch (e) {
      notify(e instanceof Error ? e.message : "Couldn't start the check");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div role="alert" className="flex flex-wrap items-center gap-3 border-b border-rose-500/30 bg-rose-500/10 px-6 py-3">
      <AlertTriangle className="h-5 w-5 shrink-0 text-rose-400" />
      <div className="min-w-0 flex-1">
        <p className="break-words text-sm font-semibold text-rose-200">{message || 'The fetcher reports an error without saying what it is.'}</p>
        <p className="mt-0.5 text-xs text-rose-200/70">{help}</p>
      </div>
      {local && !checking && (
        <button
          onClick={verify}
          disabled={busy}
          className="flex items-center space-x-1.5 rounded-lg border border-rose-500/40 bg-rose-500/20 px-3 py-1.5 text-xs font-semibold text-rose-100 transition-colors hover:bg-rose-500/30 disabled:opacity-50"
        >
          <ShieldCheck className="h-3.5 w-3.5" />
          <span>{busy ? 'Starting…' : 'Verify data'}</span>
        </button>
      )}
    </div>
  );
}
