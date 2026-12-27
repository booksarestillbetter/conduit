// web/src/utils/pendingFetches.ts
import type { UnifiedTorrent } from '../types';

export type PendingState = 'downloading' | 'stalled' | 'queued' | 'checking' | 'paused' | 'error';

export interface PendingFetches {
  total: number;
  bytesLeft: number;
  counts: Record<PendingState, number>;
  /** Every torrent with an error, finished ones included. */
  errors: number;
}

/** Where an unfinished fetch stands, or null once it has finished downloading. */
export function pendingState(t: UnifiedTorrent): PendingState | null {
  switch (t.status) {
    case 'downloading':
      return 'downloading';
    // The backend reports a download that no peer is sending data to as idle.
    case 'idle':
      return 'stalled';
    // Waiting to download; finished torrents waiting to seed are 'queuedseed'.
    case 'queued':
      return 'queued';
  }
  if (t.percent_done >= 1) return null;
  switch (t.status) {
    case 'checking':
    case 'checkwait':
      return 'checking';
    case 'stopped':
      return 'paused';
    case 'error':
      return 'error';
    default:
      return null;
  }
}

export function summarizePending(torrents: UnifiedTorrent[]): PendingFetches {
  const counts: Record<PendingState, number> = { downloading: 0, stalled: 0, queued: 0, checking: 0, paused: 0, error: 0 };
  let total = 0;
  let bytesLeft = 0;
  let errors = 0;
  for (const t of torrents) {
    if (t.status === 'error' || t.error > 0) errors += 1;
    const state = pendingState(t);
    if (!state) continue;
    counts[state] += 1;
    total += 1;
    bytesLeft += Math.max(t.left_until_done || 0, 0);
  }
  return { total, bytesLeft, counts, errors };
}
