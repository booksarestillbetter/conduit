// web/src/hooks/useTelemetry.ts
import { pendingState, summarizePending } from '../utils/pendingFetches';
import { useEffect, useState, useRef, useMemo } from 'react';
import { AggregateStats, UnifiedTorrent, ArrGrabRecord, EventLogRecord, ArrStats, EngineStatus } from '../types';
import { fetchStats, fetchTorrents, fetchWsTicket, fetchPipelineItems, fetchEvents, fetchArrStats, fetchEngineHealth } from '../services/api';
import { useToast } from '../context/ToastContext';

// Topics pushed over the same WebSocket connection as telemetry, opted into once on connect —
// see src/api/ws.rs and src/events.rs on the backend. `telemetry` itself (stats + torrents)
// stays unconditional/un-gated for backward compatibility, so it's not in this list.
const CHANNEL_TOPICS = ['pipeline', 'events', 'arr_stats', 'platform_health', 'notices'];
const RECENT_EVENTS_CAP = 300;
const PIPELINE_ITEMS_CAP = 150;

const WS_RECONNECT_MIN_MS = 1000;
const WS_RECONNECT_MAX_MS = 30000;
// True fallback cadence while the WS is down. Once connected, the WS pushes telemetry deltas
// directly, so we stop polling `/api/torrents` entirely until disconnect, resync, or long idle.
const POLL_INTERVAL_DISCONNECTED_MS = 2000;
const VISIBILITY_RESYNC_MS = 5 * 60 * 1000;
// The server sends something every second. Silence this long means the connection is dead even if
// the browser still calls it open (a laptop that slept, a network that changed).
const WS_SILENT_MS = 15000;
const WS_WATCH_MS = 5000;

// Global in-memory cache to eliminate loading flashes on route changes
let globalCachedStats: AggregateStats | null = null;
/** A torrent the fetcher added within this many seconds counts as new content. */
const NEW_TORRENT_WINDOW_SECS = 15 * 60;
let globalCachedTorrents: UnifiedTorrent[] = [];

export function clearTelemetryCache() {
  globalCachedStats = null;
  globalCachedTorrents = [];
}

function arrGrabUnchanged(a?: ArrGrabRecord | null, b?: ArrGrabRecord | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return (
    a.id === b.id &&
    a.title === b.title &&
    a.year === b.year &&
    a.poster_url === b.poster_url &&
    a.indexer === b.indexer &&
    a.quality === b.quality &&
    a.item_type === b.item_type &&
    a.status === b.status &&
    a.re_searched === b.re_searched &&
    a.re_search_count === b.re_search_count &&
    a.updated_at === b.updated_at &&
    a.tmdb_id === b.tmdb_id &&
    a.tvdb_id === b.tvdb_id &&
    a.imdb_id === b.imdb_id &&
    a.series_id === b.series_id &&
    a.movie_id === b.movie_id &&
    a.artist_id === b.artist_id &&
    a.album_id === b.album_id &&
    a.zone_id === b.zone_id &&
    a.season_number === b.season_number &&
    a.episode_numbers === b.episode_numbers &&
    a.release_title === b.release_title &&
    a.scene_name === b.scene_name
  );
}

function torrentRowUnchanged(a: UnifiedTorrent, b: UnifiedTorrent): boolean {
  return (
    a.status === b.status &&
    a.raw_status === b.raw_status &&
    a.rate_download === b.rate_download &&
    a.rate_upload === b.rate_upload &&
    a.percent_done === b.percent_done &&
    a.upload_ratio === b.upload_ratio &&
    a.uploaded_ever === b.uploaded_ever &&
    a.downloaded_ever === b.downloaded_ever &&
    a.peers_connected === b.peers_connected &&
    a.peers_sending_to_us === b.peers_sending_to_us &&
    a.peers_getting_from_us === b.peers_getting_from_us &&
    a.queue_position === b.queue_position &&
    a.eta === b.eta &&
    a.error === b.error &&
    a.error_string === b.error_string &&
    a.is_canary_probe === b.is_canary_probe &&
    a.circuit_breaker_reason === b.circuit_breaker_reason &&
    a.download_dir === b.download_dir &&
    a.name === b.name &&
    a.total_size === b.total_size &&
    a.size_when_done === b.size_when_done &&
    a.left_until_done === b.left_until_done &&
    a.done_date === b.done_date &&
    a.is_circuit_broken === b.is_circuit_broken &&
    a.category === b.category &&
    (a.tags ?? []).join('\u0000') === (b.tags ?? []).join('\u0000') &&
    a.seed_ratio_limit === b.seed_ratio_limit &&
    a.seed_time_limit_secs === b.seed_time_limit_secs &&
    a.sequential_download === b.sequential_download &&
    (a.tracker_stats?.length ?? 0) === (b.tracker_stats?.length ?? 0) &&
    (a.tracker_stats ?? []).every(
      (t, i) => t.last_announce_result === b.tracker_stats?.[i]?.last_announce_result && t.host === b.tracker_stats?.[i]?.host
    ) &&
    // Enrichment fills in titles, posters and IDs after the grab is linked; any change
    // to the linked record must re-render the row.
    arrGrabUnchanged(a.arr_grab, b.arr_grab)
  );
}

function mergeTorrentsPreservingRefs(prev: UnifiedTorrent[], incoming: UnifiedTorrent[]): UnifiedTorrent[] {
  const prevMap = new Map<string, UnifiedTorrent>();
  for (const t of prev) {
    prevMap.set(t.compound_id, t);
  }
  let anyChanged = prev.length !== incoming.length;
  const merged = incoming.map((t, idx) => {
    const old = prevMap.get(t.compound_id);
    const nextGrab = t.arr_grab || old?.arr_grab;
    const candidate = t.arr_grab ? t : (old?.arr_grab ? { ...t, arr_grab: nextGrab } : t);
    if (old && torrentRowUnchanged(old, candidate)) {
      if (prev[idx] !== old) anyChanged = true;
      return old;
    }
    anyChanged = true;
    return candidate;
  });
  return anyChanged ? merged : prev;
}

/// Applies a `telemetry_delta`: changed torrents replace (or join) the list, removed ones leave.
/// Unchanged rows keep their object identity, so memoized rows don't re-render.
function applyTorrentDelta(prev: UnifiedTorrent[], changed: UnifiedTorrent[], removed: string[]): UnifiedTorrent[] {
  if (changed.length === 0 && removed.length === 0) return prev;
  const gone = new Set(removed);
  const updates = new Map<string, UnifiedTorrent>();
  for (const t of changed) updates.set(t.compound_id, t);
  const next: UnifiedTorrent[] = [];
  for (const old of prev) {
    if (gone.has(old.compound_id)) continue;
    const t = updates.get(old.compound_id);
    if (t) {
      updates.delete(old.compound_id);
      // Keep the grab we already had if this update didn't carry one.
      next.push(t.arr_grab || !old.arr_grab ? t : { ...t, arr_grab: old.arr_grab });
    } else {
      next.push(old);
    }
  }
  for (const t of updates.values()) next.push(t);
  return next;
}

export function useTelemetry(
  activeNode: string,
  search: string,
  statusFilter: string,
  trackerFilter: string = 'all',
  // Node names belonging to the selected zone (see ZoneConfig), or null for "no zone selected" /
  // combined view — an additional filter layered on top of activeNode, same as trackerFilter.
  activeZoneNodeNames: string[] | null = null,
  // False until someone is signed in: no WebSocket, no polling (they'd only collect 401s), and
  // signing out closes both.
  enabled: boolean = true
) {
  const toast = useToast();
  const [stats, setStats] = useState<AggregateStats | null>(() => globalCachedStats);
  const [allTorrents, setAllTorrents] = useState<UnifiedTorrent[]>(() => globalCachedTorrents);
  const [pipelineItems, setPipelineItems] = useState<ArrGrabRecord[]>([]);
  const [recentEvents, setRecentEvents] = useState<EventLogRecord[]>([]);
  const [arrStats, setArrStats] = useState<ArrStats | null>(null);
  const [engines, setEngines] = useState<EngineStatus[] | null>(null);
  // Goes up each time the server says the notices changed.
  const [noticesTick, setNoticesTick] = useState(0);
  const [isConnected, setIsConnected] = useState(false);
  const isConnectedRef = useRef(false);
  const wsRef = useRef<WebSocket | null>(null);
  const reconnectTimeoutRef = useRef<any>(null);
  const reconnectDelayRef = useRef(WS_RECONNECT_MIN_MS);
  const initialLoadRef = useRef(false);
  const knownTorrentsRef = useRef<Map<string, { percent_done: number; status: string; title: string }>>(new Map());

  // 1. Establish and maintain persistent WebSocket connection
  useEffect(() => {
    if (!enabled) {
      setIsConnected(false);
      isConnectedRef.current = false;
      // Nothing from the last session stays on screen for the next one.
      setStats(null);
      setAllTorrents([]);
      setPipelineItems([]);
      setRecentEvents([]);
      setArrStats(null);
      setEngines(null);
      knownTorrentsRef.current.clear();
      return;
    }
    let unmounted = false;
    let stopReconnecting = false;

    const scheduleReconnect = (connectFn: () => void) => {
      if (unmounted || stopReconnecting) return;
      clearTimeout(reconnectTimeoutRef.current);
      reconnectTimeoutRef.current = setTimeout(connectFn, reconnectDelayRef.current);
      reconnectDelayRef.current = Math.min(reconnectDelayRef.current * 2, WS_RECONNECT_MAX_MS);
    };

    const onSessionExpired = () => {
      // No point hammering ws-ticket with an expired session — stop until the user logs back
      // in (a fresh mount of this hook, e.g. after re-login, starts the whole cycle over).
      stopReconnecting = true;
      clearTimeout(reconnectTimeoutRef.current);
      if (wsRef.current) wsRef.current.close();
    };
    window.addEventListener('conduit:session-expired', onSessionExpired);

    // Pipeline, events, Arr stats and engine health: cheap local reads on the backend. Fetched
    // once for the first paint, then kept current by the WebSocket channels, and fetched again
    // when the server says this connection missed messages ("resync").
    // Pop-ups for torrents that are new or just finished. The first list only records what's
    // already there.
    const noteArrivals = (list: UnifiedTorrent[]) => {
      const first = !initialLoadRef.current;
      initialLoadRef.current = true;
      for (const t of list) {
        const prev = knownTorrentsRef.current.get(t.compound_id);
        const title = t.arr_grab?.title || t.name;
        if (!first) {
          const indexer = t.arr_grab?.indexer ? ` • ${t.arr_grab.indexer}` : '';
          // "New" means the fetcher added it in the last few minutes, not that this page hasn't
          // seen it yet: after Conduit restarts, or a fetcher reconnects, its whole list shows
          // up again and must not announce every old torrent.
          const addedRecently = t.added_date > 0 && Date.now() / 1000 - t.added_date < NEW_TORRENT_WINDOW_SECS;
          if (!prev && addedRecently) {
            toast.info(`🐕 Conduit Sniffed: ${title}${indexer}`, 'New Content Intake');
          } else if (prev && prev.percent_done < 1.0 && t.percent_done >= 1.0) {
            toast.success(`🐕 Conduit Retrieved: ${title}`, 'Download Complete');
          }
        }
        knownTorrentsRef.current.set(t.compound_id, { percent_done: t.percent_done, status: t.status, title });
      }
    };

    const refreshChannelData = () => {
      setNoticesTick((t) => t + 1);
      Promise.allSettled([
        fetchPipelineItems({ limit: PIPELINE_ITEMS_CAP }).then((items) => { if (!unmounted && Array.isArray(items)) setPipelineItems(items); }),
        fetchEvents({ limit: RECENT_EVENTS_CAP }).then((items) => { if (!unmounted && Array.isArray(items)) setRecentEvents(items); }),
        fetchArrStats().then((s) => { if (!unmounted) setArrStats(s); }),
        fetchEngineHealth().then((e) => { if (!unmounted && Array.isArray(e)) setEngines(e); }),
      ]).catch(() => {});
    };

    let pollTimeout: ReturnType<typeof setTimeout> | undefined;
    let hiddenAt: number | null = null;
    // Counts live updates; an answer that was asked for before the last one is out of date.
    let liveUpdates = 0;
    let lastMessageAt = Date.now();

    const fetchOnce = async () => {
      const asOf = liveUpdates;
      try {
        const [st, tr] = await Promise.all([fetchStats(), fetchTorrents()]);
        if (!unmounted && asOf === liveUpdates) {
          if (st) {
            globalCachedStats = st;
            setStats(st);
          }
          if (Array.isArray(tr)) {
            setAllTorrents((prev) => {
              const merged = mergeTorrentsPreservingRefs(prev, tr);
              globalCachedTorrents = merged;
              return merged;
            });
          }
        }
      } catch {
        // Silently handle poll errors if unauthenticated or network hiccup
      }
    };

    const stopPolling = () => {
      if (pollTimeout !== undefined) {
        clearTimeout(pollTimeout);
        pollTimeout = undefined;
      }
    };

    const scheduleFallbackPoll = () => {
      if (unmounted || stopReconnecting || isConnectedRef.current) return;
      stopPolling();
      pollTimeout = setTimeout(async () => {
        pollTimeout = undefined;
        if (unmounted || stopReconnecting || isConnectedRef.current) return;
        await fetchOnce();
        scheduleFallbackPoll();
      }, POLL_INTERVAL_DISCONNECTED_MS);
    };

    const connectWs = async () => {
      if (unmounted || stopReconnecting) return;

      let ticket: string;
      try {
        ticket = await fetchWsTicket();
      } catch {
        scheduleReconnect(connectWs);
        return;
      }
      if (unmounted || stopReconnecting) return;

      const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      const wsUrl = `${protocol}//${window.location.host}/api/ws?ticket=${encodeURIComponent(ticket)}`;

      try {
        const ws = new WebSocket(wsUrl);
        wsRef.current = ws;

        ws.onopen = () => {
          if (!unmounted && wsRef.current === ws) {
            lastMessageAt = Date.now();
            setIsConnected(true);
            isConnectedRef.current = true;
            stopPolling();
            reconnectDelayRef.current = WS_RECONNECT_MIN_MS;
            ws.send(JSON.stringify({ type: 'subscribe', topics: CHANNEL_TOPICS }));
          }
        };

        ws.onmessage = (event) => {
          if (unmounted || wsRef.current !== ws) return;
          lastMessageAt = Date.now();
          try {
            const data = JSON.parse(event.data);
            if (data.type === 'telemetry' || data.type === 'telemetry_delta') liveUpdates += 1;
            if (data.type === 'channel') {
              if (data.topic === 'pipeline' && data.data) {
                const updated = data.data as ArrGrabRecord;
                setPipelineItems((prev) => {
                  const next = prev.filter((p) => p.id !== updated.id);
                  next.unshift(updated);
                  return next.slice(0, PIPELINE_ITEMS_CAP);
                });
              } else if (data.topic === 'events' && data.data) {
                const evt = data.data as EventLogRecord;
                setRecentEvents((prev) => [evt, ...prev].slice(0, RECENT_EVENTS_CAP));
              } else if (data.topic === 'arr_stats' && data.data) {
                setArrStats(data.data as ArrStats);
              } else if (data.topic === 'platform_health' && Array.isArray(data.data)) {
                setEngines(data.data as EngineStatus[]);
              } else if (data.topic === 'notices') {
                setNoticesTick((t) => t + 1);
              }
            } else if (data.type === 'resync') {
              // This connection fell behind and missed some updates: reload the lists. The
              // server sent the full torrent list just before this.
              refreshChannelData();
            } else if (data.type === 'telemetry') {
              if (data.stats) {
                globalCachedStats = data.stats;
                setStats(data.stats);
              }
              if (Array.isArray(data.torrents)) {
                noteArrivals(data.torrents);
                setAllTorrents((prev) => {
                  const merged = mergeTorrentsPreservingRefs(prev, data.torrents);
                  globalCachedTorrents = merged;
                  return merged;
                });
              }
            } else if (data.type === 'telemetry_delta') {
              // Only the torrents that changed since the last second (the full list came first).
              if (data.stats) {
                // A delta carries only the newest chart point; add it to the history we have.
                const { bandwidth_latest: latest, ...rest } = data.stats;
                const prevHistory = globalCachedStats?.bandwidth_history ?? [];
                const history =
                  latest && (prevHistory.length === 0 || prevHistory[prevHistory.length - 1].time !== latest.time)
                    ? [...prevHistory, latest].slice(-300)
                    : prevHistory;
                const merged = { ...rest, bandwidth_history: history };
                globalCachedStats = merged;
                setStats(merged);
              }
              const changed: UnifiedTorrent[] = Array.isArray(data.changed) ? data.changed : [];
              const removed: string[] = Array.isArray(data.removed) ? data.removed : [];
              noteArrivals(changed);
              for (const id of removed) knownTorrentsRef.current.delete(id);
              if (changed.length || removed.length) {
                setAllTorrents((prev) => {
                  const merged = applyTorrentDelta(prev, changed, removed);
                  globalCachedTorrents = merged;
                  return merged;
                });
              }
            }
          } catch (e) {
            console.error('Failed to parse telemetry message:', e);
          }
        };

        ws.onclose = () => {
          if (!unmounted && wsRef.current === ws) {
            setIsConnected(false);
            isConnectedRef.current = false;
            scheduleFallbackPoll();
            scheduleReconnect(connectWs);
          }
        };

        ws.onerror = () => {
          if (ws.readyState === WebSocket.OPEN) {
            ws.close();
          }
        };
      } catch {
        if (!unmounted) {
          setIsConnected(false);
          isConnectedRef.current = false;
          scheduleFallbackPoll();
          scheduleReconnect(connectWs);
        }
      }
    };

    // Closing a dead connection can take the browser minutes, so let go of it and start over.
    const replaceSilentWs = () => {
      if (unmounted || stopReconnecting || !isConnectedRef.current || Date.now() - lastMessageAt < WS_SILENT_MS) return;
      const dead = wsRef.current;
      wsRef.current = null;
      dead?.close();
      setIsConnected(false);
      isConnectedRef.current = false;
      scheduleFallbackPoll();
      scheduleReconnect(connectWs);
      refreshChannelData();
    };
    const watchTimer = setInterval(replaceSilentWs, WS_WATCH_MS);

    const onVisibilityChange = () => {
      if (document.hidden) {
        hiddenAt = Date.now();
      } else if (hiddenAt !== null) {
        const awayMs = Date.now() - hiddenAt;
        hiddenAt = null;
        if (awayMs >= VISIBILITY_RESYNC_MS && !unmounted && !stopReconnecting) {
          refreshChannelData();
          if (!isConnectedRef.current) void fetchOnce();
        }
      }
    };
    document.addEventListener('visibilitychange', onVisibilityChange);

    connectWs();

    // Instant first-paint fetch before WS connects; once connected, WS drives all updates.
    void fetchOnce().then(() => {
      scheduleFallbackPoll();
    });

    refreshChannelData();

    return () => {
      unmounted = true;
      window.removeEventListener('conduit:session-expired', onSessionExpired);
      document.removeEventListener('visibilitychange', onVisibilityChange);
      stopPolling();
      clearInterval(watchTimer);
      clearTimeout(reconnectTimeoutRef.current);
      if (wsRef.current) {
        wsRef.current.close();
      }
    };
  }, [enabled]);

  // Compute status counts across all node-filtered torrents (independent of statusFilter or search)
  const statusCounts = useMemo(() => {
    let nodeTorrents = allTorrents;
    if (activeNode && activeNode !== 'all') {
      nodeTorrents = nodeTorrents.filter((t) => t.node === activeNode);
    }
    if (activeZoneNodeNames) {
      nodeTorrents = nodeTorrents.filter((t) => activeZoneNodeNames.includes(t.node));
    }
    if (trackerFilter && trackerFilter !== 'all') {
      const tf = trackerFilter.toLowerCase();
      nodeTorrents = nodeTorrents.filter((t) =>
        (t.tracker_stats || []).some((tr) => (tr.host && tr.host.toLowerCase() === tf) || (tr.announce && tr.announce.toLowerCase().includes(tf)))
      );
    }

    return {
      all: nodeTorrents.length,
      downloading: nodeTorrents.filter((t) => t.status === 'downloading').length,
      seeding: nodeTorrents.filter((t) => t.status === 'seeding').length,
      active: nodeTorrents.filter((t) => t.rate_download > 0 || t.rate_upload > 0).length,
      queued: nodeTorrents.filter((t) => t.status === 'queued' || t.status === 'queuedseed' || t.status === 'checkwait').length,
      paused: nodeTorrents.filter((t) => t.status === 'stopped').length,
      checking: nodeTorrents.filter((t) => t.status === 'checking' || t.status === 'checkwait').length,
      error: nodeTorrents.filter((t) => t.status === 'error' || t.error > 0).length,
      pending: nodeTorrents.filter((t) => pendingState(t) !== null).length,
    };
  }, [allTorrents, activeNode, trackerFilter, activeZoneNodeNames]);

  // Unfinished fetches for the dashboard: follows the active zone, but not the Fetchers page filters
  const pendingFetches = useMemo(
    () => summarizePending(activeZoneNodeNames ? allTorrents.filter((t) => activeZoneNodeNames.includes(t.node)) : allTorrents),
    [allTorrents, activeZoneNodeNames],
  );

  // Compute tracker counts across all node-filtered torrents
  const trackerCounts = useMemo(() => {
    let nodeTorrents = allTorrents;
    if (activeNode && activeNode !== 'all') {
      nodeTorrents = nodeTorrents.filter((t) => t.node === activeNode);
    }
    if (activeZoneNodeNames) {
      nodeTorrents = nodeTorrents.filter((t) => activeZoneNodeNames.includes(t.node));
    }

    const counts: Record<string, number> = {};
    for (const t of nodeTorrents) {
      const seenForThisTorrent = new Set<string>();
      for (const tr of t.tracker_stats || []) {
        const host = tr.host ? tr.host.toLowerCase().trim() : '';
        if (host && !seenForThisTorrent.has(host)) {
          seenForThisTorrent.add(host);
          counts[host] = (counts[host] || 0) + 1;
        }
      }
    }

    return Object.entries(counts)
      .map(([host, count]) => ({ host, count }))
      .sort((a, b) => b.count - a.count);
  }, [allTorrents, activeNode, activeZoneNodeNames]);

  // 3. Fast, non-blocking client-side memoized filtering
  const torrents = useMemo(() => {
    let list = allTorrents;

    if (activeNode && activeNode !== 'all') {
      list = list.filter((t) => t.node === activeNode);
    }

    if (activeZoneNodeNames) {
      list = list.filter((t) => activeZoneNodeNames.includes(t.node));
    }

    if (statusFilter && statusFilter !== 'all') {
      list = list.filter((t) => {
        if (statusFilter === 'pending') return pendingState(t) !== null;
        if (statusFilter === 'downloading') return t.status === 'downloading';
        if (statusFilter === 'seeding') return t.status === 'seeding';
        if (statusFilter === 'queued') return t.status === 'queued' || t.status === 'queuedseed' || t.status === 'checkwait';
        if (statusFilter === 'paused') return t.status === 'stopped';
        if (statusFilter === 'error') return t.status === 'error' || t.error > 0;
        if (statusFilter === 'checking') return t.status === 'checking' || t.status === 'checkwait';
        if (statusFilter === 'active') return t.rate_download > 0 || t.rate_upload > 0;
        return true;
      });
    }

    if (trackerFilter && trackerFilter !== 'all') {
      const tf = trackerFilter.toLowerCase();
      list = list.filter((t) =>
        (t.tracker_stats || []).some((tr) => (tr.host && tr.host.toLowerCase() === tf) || (tr.announce && tr.announce.toLowerCase().includes(tf)))
      );
    }

    if (search.trim()) {
      const s = search.toLowerCase();
      // Release names use dots, dashes or underscores between words, so "the man" should find
      // The.Man.with.the.Bag: compare word by word, the last word as a prefix.
      const words = (v: string) => v.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
      const needle = ' ' + words(search).join(' ');
      list = list.filter((t) =>
        t.name.toLowerCase().includes(s) ||
        (needle.length > 1 && (' ' + words(t.name).join(' ') + ' ').includes(needle)) ||
        t.hash_string.toLowerCase().includes(s) ||
        t.download_dir.toLowerCase().includes(s) ||
        t.tracker_stats.some((tr) => tr.host.toLowerCase().includes(s) || tr.announce.toLowerCase().includes(s))
      );
    }

    return list;
  }, [allTorrents, activeNode, search, statusFilter, trackerFilter, activeZoneNodeNames]);

  return {
    noticesTick, stats, torrents, allTorrents, statusCounts, pendingFetches, trackerCounts, isConnected, pipelineItems, recentEvents, arrStats, engines };
}
