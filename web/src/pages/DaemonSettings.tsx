// web/src/pages/DaemonSettings.tsx
import React, { useState, useEffect } from 'react';
import {
  Sliders,
  CheckCircle2,
  XCircle,
  Gauge,
  Radio,
  Folder,
  Shield,
  Save,
  Clock,
  RefreshCw,
} from 'lucide-react';
import {
  fetchNodes,
  fetchNodeSession,
  updateNodeSession,
  testNodePort,
  updateNodeBlocklist,
} from '../services/api';
import { useNodeCapabilities } from '../hooks/useNodeCapabilities';
import { BandwidthInput } from '../components/BandwidthInput';
import type { NodeStats } from '../types';

const SCHEDULE_DAYS: { label: string; mask: number }[] = [
  { label: 'Sun', mask: 1 },
  { label: 'Mon', mask: 2 },
  { label: 'Tue', mask: 4 },
  { label: 'Wed', mask: 8 },
  { label: 'Thu', mask: 16 },
  { label: 'Fri', mask: 32 },
  { label: 'Sat', mask: 64 },
];

function minutesToTimeInput(mins: number | undefined): string {
  const m = Math.max(0, Math.min(1439, Math.round(Number(mins) || 0)));
  const hh = String(Math.floor(m / 60)).padStart(2, '0');
  const mm = String(m % 60).padStart(2, '0');
  return `${hh}:${mm}`;
}

function timeInputToMinutes(val: string): number {
  const [hh, mm] = val.split(':').map((n) => parseInt(n, 10));
  if (!Number.isFinite(hh) || !Number.isFinite(mm)) return 0;
  return Math.max(0, Math.min(1439, hh * 60 + mm));
}

export const DaemonSettings: React.FC = () => {
  const { can } = useNodeCapabilities();
  const [nodes, setNodes] = useState<NodeStats[]>([]);
  const [selectedNode, setSelectedNode] = useState('');
  const [session, setSession] = useState<any>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [portStatus, setPortStatus] = useState<boolean | null>(null);
  const [testingPort, setTestingPort] = useState(false);
  const [updatingBlocklist, setUpdatingBlocklist] = useState(false);
  const [statusMsg, setStatusMsg] = useState<{ text: string; isError?: boolean } | null>(null);

  useEffect(() => {
    fetchNodes().then((nodeList) => {
      setNodes(nodeList);
      if (nodeList.length > 0) {
        setSelectedNode(nodeList[0].node);
      }
      setLoading(false);
    });
  }, []);

  useEffect(() => {
    if (selectedNode) {
      loadNodeSession(selectedNode);
    } else {
      setSession(null);
      setLoading(false);
    }
  }, [selectedNode]);

  const loadNodeSession = async (name: string) => {
    setLoading(true);
    setPortStatus(null);
    try {
      const sess = await fetchNodeSession(name);
      setSession(sess);
    } catch {
      setSession(null);
    } finally {
      setLoading(false);
    }
  };

  const handleSave = async () => {
    if (!selectedNode || !session) return;
    setSaving(true);
    setStatusMsg(null);
    try {
      // Only send what this node reported, so a daemon is never told about settings it doesn't have.
      const numeric = [
        'speed-limit-down',
        'speed-limit-up',
        'alt-speed-down',
        'alt-speed-up',
        'alt-speed-time-begin',
        'alt-speed-time-end',
        'alt-speed-time-day',
        'alt-speed-time-days',
        'peer-limit-global',
        'peer-limit-per-torrent',
        'peer-port',
        'download-queue-size',
        'seed-queue-size',
        'max-active-torrents',
        'queue-stalled-minutes',
        'seed-ratio-limit',
        'seedRatioLimit',
        'idle-seeding-limit',
      ];
      const passthrough = [
        'download-dir',
        'incomplete-dir',
        'incomplete-dir-enabled',
        'start-added-torrents',
        'trash-original-torrent-files',
        'rename-partial-files',
        'speed-limit-down-enabled',
        'speed-limit-up-enabled',
        'alt-speed-enabled',
        'alt-speed-time-enabled',
        'dht-enabled',
        'pex-enabled',
        'lpd-enabled',
        'utp-enabled',
        'download-queue-enabled',
        'seed-queue-enabled',
        'queue-stalled-enabled',
        'seed-ratio-limited',
        'seedRatioLimited',
        'idle-seeding-limit-enabled',
        'peer-port-random-on-start',
        'port-forwarding-enabled',
        'encryption',
        'blocklist-enabled',
        'blocklist-url',
        'synapse-encryption',
        'synapse-dht-read-only',
        'synapse-zeroconf',
        'synapse-announce-ip',
      ];
      const payload: Record<string, unknown> = {};
      numeric.forEach((k) => {
        if (session[k] !== undefined && session[k] !== '') payload[k] = Number(session[k]);
      });
      passthrough.forEach((k) => {
        if (session[k] !== undefined) payload[k] = session[k];
      });
      await updateNodeSession(selectedNode, payload);
      setStatusMsg({ text: 'Fetcher daemon settings updated successfully!' });
      setTimeout(() => setStatusMsg(null), 3500);
    } catch (err: any) {
      setStatusMsg({ text: `Error: ${err.message}`, isError: true });
    } finally {
      setSaving(false);
    }
  };

  const handleTestPort = async () => {
    if (!selectedNode) return;
    setTestingPort(true);
    setPortStatus(null);
    try {
      const open = await testNodePort(selectedNode);
      setPortStatus(open);
    } catch {
      setPortStatus(false);
    } finally {
      setTestingPort(false);
    }
  };

  const handleUpdateBlocklist = async () => {
    if (!selectedNode) return;
    setUpdatingBlocklist(true);
    try {
      const res = await updateNodeBlocklist(selectedNode);
      setStatusMsg({ text: res.message || `Blocklist updated (${res.blocklist_size} rules)` });
    } catch (err: any) {
      setStatusMsg({ text: `Blocklist update failed: ${err.message}`, isError: true });
    } finally {
      setUpdatingBlocklist(false);
    }
  };

  // Transmission calls this `alt-speed-time-day`; Synapse reports `alt-speed-time-days`.
  const scheduleDaysKey =
    session?.['alt-speed-time-days'] !== undefined ? 'alt-speed-time-days' : 'alt-speed-time-day';

  const toggleScheduleDay = (mask: number) => {
    const current = Number(session?.[scheduleDaysKey]) || 0;
    setSession({ ...session, [scheduleDaysKey]: current ^ mask });
  };

  const ratioLimitedKey =
    session?.['seed-ratio-limited'] !== undefined ? 'seed-ratio-limited' : 'seedRatioLimited';
  const ratioLimitKey =
    session?.['seed-ratio-limit'] !== undefined ? 'seed-ratio-limit' : 'seedRatioLimit';

  return (
    <div className="flex-1 overflow-auto p-6 md:p-8 space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-slate-100">Fetcher Daemon Settings</h1>
          <p className="text-sm text-slate-400 mt-1">
            Configure bandwidth limits (supports units like <code className="text-slate-300">200k</code>,{' '}
            <code className="text-slate-300">20mb</code>, <code className="text-slate-300">200mbit</code>), schedules,
            directories, queues, and network options per fetcher.
          </p>
        </div>

        <div className="flex items-center space-x-3">
          <select
            value={selectedNode}
            onChange={(e) => setSelectedNode(e.target.value)}
            className="rounded-xl border border-slate-700 bg-slate-800 py-2 px-4 text-sm font-semibold text-slate-200 focus:border-brand-500 focus:outline-none cursor-pointer"
          >
            {nodes.map((n) => (
              <option key={n.node} value={n.node}>
                Node: {n.node}
                {n.client_type === 'synapse' ? ' (Synapse)' : n.client_type ? ` (${n.client_type})` : ''}
              </option>
            ))}
          </select>

          <button
            type="button"
            onClick={() => selectedNode && loadNodeSession(selectedNode)}
            disabled={loading || !selectedNode}
            title="Reload settings from daemon"
            className="rounded-xl border border-slate-700 bg-slate-800/80 p-2 text-slate-300 hover:bg-slate-800 disabled:opacity-40 cursor-pointer"
          >
            <RefreshCw className={`h-4 w-4 ${loading ? 'animate-spin' : ''}`} />
          </button>

          <button
            onClick={handleSave}
            disabled={saving || !session}
            className="flex items-center space-x-2 rounded-xl bg-brand-600 px-5 py-2 text-sm font-semibold text-white shadow-lg shadow-brand-500/20 hover:bg-brand-500 disabled:opacity-50 cursor-pointer"
          >
            <Save className="h-4 w-4" />
            <span>{saving ? 'Saving...' : 'Apply to Daemon'}</span>
          </button>
        </div>
      </div>

      {statusMsg && (
        <div
          className={`rounded-xl border p-3 text-sm ${
            statusMsg.isError
              ? 'bg-rose-500/10 border-rose-500/20 text-rose-400'
              : 'bg-emerald-500/10 border-emerald-500/20 text-emerald-400'
          }`}
        >
          {statusMsg.text}
        </div>
      )}

      {loading ? (
        <div className="p-8 text-slate-400">Loading daemon options...</div>
      ) : !session ? (
        <div className="rounded-2xl border border-rose-900/40 bg-rose-950/20 p-6 text-rose-400">
          Could not communicate with node &quot;{selectedNode}&quot;. Verify host and port in Conduit Settings.
        </div>
      ) : (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-6 max-w-6xl">
          {/* Bandwidth Limits & Turtle Mode */}
          <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-5">
            <div className="flex items-center justify-between">
              <h2 className="text-base font-bold text-slate-200 flex items-center space-x-2">
                <Gauge className="h-5 w-5 text-brand-400" />
                <span>Bandwidth Limits</span>
              </h2>
              {session['is-alt-speed-active'] && (
                <span className="rounded-full bg-amber-500/15 border border-amber-500/30 px-2.5 py-0.5 text-[11px] font-semibold text-amber-300">
                  🐢 Turtle Mode Active
                </span>
              )}
            </div>

            <div className="space-y-4">
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                <div>
                  <label className="flex items-center space-x-2 text-sm text-slate-300 mb-1.5">
                    <input
                      type="checkbox"
                      checked={!!session['speed-limit-down-enabled']}
                      onChange={(e) => setSession({ ...session, 'speed-limit-down-enabled': e.target.checked })}
                      className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <span>Limit Download</span>
                  </label>
                  <BandwidthInput
                    value={session['speed-limit-down'] ?? 0}
                    onChange={(kib) => setSession({ ...session, 'speed-limit-down': kib })}
                  />
                </div>

                <div>
                  <label className="flex items-center space-x-2 text-sm text-slate-300 mb-1.5">
                    <input
                      type="checkbox"
                      checked={!!session['speed-limit-up-enabled']}
                      onChange={(e) => setSession({ ...session, 'speed-limit-up-enabled': e.target.checked })}
                      className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <span>Limit Upload</span>
                  </label>
                  <BandwidthInput
                    value={session['speed-limit-up'] ?? 0}
                    onChange={(kib) => setSession({ ...session, 'speed-limit-up': kib })}
                  />
                </div>
              </div>

              <div className="border-t border-slate-800 pt-4 space-y-3">
                <label className="flex items-center space-x-2 text-sm text-slate-300">
                  <input
                    type="checkbox"
                    checked={!!session['alt-speed-enabled']}
                    onChange={(e) => setSession({ ...session, 'alt-speed-enabled': e.target.checked })}
                    className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                  />
                  <span className="font-semibold text-amber-400">Alternate Speed Limits (Turtle Mode)</span>
                </label>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                  <div>
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                      Alt Download
                    </label>
                    <BandwidthInput
                      value={session['alt-speed-down'] ?? 0}
                      onChange={(kib) => setSession({ ...session, 'alt-speed-down': kib })}
                    />
                  </div>
                  <div>
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                      Alt Upload
                    </label>
                    <BandwidthInput
                      value={session['alt-speed-up'] ?? 0}
                      onChange={(kib) => setSession({ ...session, 'alt-speed-up': kib })}
                    />
                  </div>
                </div>
              </div>

              {session['alt-speed-time-enabled'] !== undefined && (
                <div className="border-t border-slate-800 pt-4 space-y-3">
                  <label className="flex items-center space-x-2 text-sm text-slate-300">
                    <input
                      type="checkbox"
                      checked={!!session['alt-speed-time-enabled']}
                      onChange={(e) => setSession({ ...session, 'alt-speed-time-enabled': e.target.checked })}
                      className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <Clock className="h-4 w-4 text-amber-400" />
                    <span className="font-semibold">Scheduled Turtle Mode</span>
                  </label>

                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                        From
                      </label>
                      <input
                        type="time"
                        value={minutesToTimeInput(session['alt-speed-time-begin'])}
                        onChange={(e) =>
                          setSession({ ...session, 'alt-speed-time-begin': timeInputToMinutes(e.target.value) })
                        }
                        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                        To
                      </label>
                      <input
                        type="time"
                        value={minutesToTimeInput(session['alt-speed-time-end'])}
                        onChange={(e) =>
                          setSession({ ...session, 'alt-speed-time-end': timeInputToMinutes(e.target.value) })
                        }
                        className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                      />
                    </div>
                  </div>

                  <div>
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1.5">
                      Active Days
                    </label>
                    <div className="flex flex-wrap gap-1.5">
                      {SCHEDULE_DAYS.map((d) => {
                        const active = ((Number(session[scheduleDaysKey]) || 0) & d.mask) !== 0;
                        return (
                          <button
                            key={d.label}
                            type="button"
                            onClick={() => toggleScheduleDay(d.mask)}
                            className={`rounded-lg px-2.5 py-1 text-xs font-semibold border transition-colors cursor-pointer ${
                              active
                                ? 'bg-amber-500/20 border-amber-500/40 text-amber-300'
                                : 'bg-slate-800/70 border-slate-700 text-slate-400 hover:text-slate-200'
                            }`}
                          >
                            {d.label}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                </div>
              )}
            </div>
          </div>

          {/* Directories & Torrent Behavior */}
          <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
            <h2 className="text-base font-bold text-slate-200 flex items-center space-x-2">
              <Folder className="h-5 w-5 text-indigo-400" />
              <span>Directories &amp; Torrent Behavior</span>
            </h2>

            <div className="space-y-4">
              <div>
                <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                  Default Download Directory
                </label>
                <input
                  type="text"
                  value={session['download-dir'] ?? ''}
                  onChange={(e) => setSession({ ...session, 'download-dir': e.target.value })}
                  className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm font-mono text-slate-200 focus:border-brand-500 focus:outline-none"
                />
              </div>

              {session['incomplete-dir-enabled'] !== undefined && (
                <div className="space-y-2 border-t border-slate-800 pt-3">
                  <label className="flex items-center space-x-2 text-sm text-slate-300">
                    <input
                      type="checkbox"
                      checked={!!session['incomplete-dir-enabled']}
                      onChange={(e) => setSession({ ...session, 'incomplete-dir-enabled': e.target.checked })}
                      className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <span>Use Incomplete / Staging Directory</span>
                  </label>
                  <input
                    type="text"
                    disabled={!session['incomplete-dir-enabled']}
                    placeholder="/data/incomplete"
                    value={session['incomplete-dir'] ?? ''}
                    onChange={(e) => setSession({ ...session, 'incomplete-dir': e.target.value })}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm font-mono text-slate-200 disabled:opacity-40 focus:border-brand-500 focus:outline-none"
                  />
                </div>
              )}

              <div className="border-t border-slate-800 pt-3 space-y-2.5">
                {session['start-added-torrents'] !== undefined && (
                  <label className="flex items-start space-x-2 text-sm text-slate-300">
                    <input
                      type="checkbox"
                      checked={!!session['start-added-torrents']}
                      onChange={(e) => setSession({ ...session, 'start-added-torrents': e.target.checked })}
                      className="mt-0.5 rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <span>
                      <span className="font-semibold">Start added torrents automatically</span>
                      <span className="block text-xs text-slate-500">
                        Begin downloading or queueing newly added torrents right away.
                      </span>
                    </span>
                  </label>
                )}

                {session['trash-original-torrent-files'] !== undefined && (
                  <label className="flex items-start space-x-2 text-sm text-slate-300">
                    <input
                      type="checkbox"
                      checked={!!session['trash-original-torrent-files']}
                      onChange={(e) => setSession({ ...session, 'trash-original-torrent-files': e.target.checked })}
                      className="mt-0.5 rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <span>
                      <span className="font-semibold">Trash original .torrent files</span>
                      <span className="block text-xs text-slate-500">
                        Remove .torrent files from watch directories after loading.
                      </span>
                    </span>
                  </label>
                )}

                {session['rename-partial-files'] !== undefined && (
                  <label className="flex items-start space-x-2 text-sm text-slate-300">
                    <input
                      type="checkbox"
                      checked={!!session['rename-partial-files']}
                      onChange={(e) => setSession({ ...session, 'rename-partial-files': e.target.checked })}
                      className="mt-0.5 rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <span>
                      <span className="font-semibold">Append .part to incomplete files</span>
                    </span>
                  </label>
                )}
              </div>
            </div>
          </div>

          {/* Peers, Ports & Encryption */}
          <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
            <h2 className="text-base font-bold text-slate-200 flex items-center space-x-2">
              <Radio className="h-5 w-5 text-sky-400" />
              <span>Peers, Ports &amp; Encryption</span>
            </h2>

            <div className="space-y-4">
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Global Peer Limit
                  </label>
                  <input
                    type="number"
                    min={1}
                    value={session['peer-limit-global'] ?? ''}
                    onChange={(e) => setSession({ ...session, 'peer-limit-global': e.target.value })}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Per Torrent Limit
                  </label>
                  <input
                    type="number"
                    min={1}
                    value={session['peer-limit-per-torrent'] ?? ''}
                    onChange={(e) => setSession({ ...session, 'peer-limit-per-torrent': e.target.value })}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  />
                </div>
              </div>

              {(session['peer-port'] !== undefined || can(selectedNode, 'test_port')) && (
                <div className="border-t border-slate-800 pt-3 space-y-3">
                  {session['peer-port'] !== undefined && (
                    <div>
                      <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                        Incoming Peer Port
                      </label>
                      <div className="flex flex-wrap items-center gap-3">
                        <input
                          type="number"
                          value={session['peer-port']}
                          onChange={(e) => setSession({ ...session, 'peer-port': e.target.value })}
                          className="w-32 rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                        />
                        <button
                          type="button"
                          onClick={handleTestPort}
                          disabled={testingPort || !can(selectedNode, 'test_port')}
                          title={can(selectedNode, 'test_port') ? undefined : "This node's daemon cannot test its port"}
                          className="rounded-lg bg-slate-800 px-4 py-1.5 text-xs font-semibold text-sky-400 hover:bg-slate-700 disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer"
                        >
                          {testingPort ? 'Testing...' : 'Test Port'}
                        </button>
                        {portStatus !== null && (
                          <div className="flex items-center space-x-1.5 text-xs font-semibold">
                            {portStatus ? (
                              <span className="text-emerald-400 flex items-center space-x-1">
                                <CheckCircle2 className="h-4 w-4" />
                                <span>Open</span>
                              </span>
                            ) : (
                              <span className="text-rose-400 flex items-center space-x-1">
                                <XCircle className="h-4 w-4" />
                                <span>Closed</span>
                              </span>
                            )}
                          </div>
                        )}
                      </div>
                    </div>
                  )}

                  {session['peer-port-random-on-start'] !== undefined && (
                    <label className="flex items-center space-x-2 text-sm text-slate-300">
                      <input
                        type="checkbox"
                        checked={!!session['peer-port-random-on-start']}
                        onChange={(e) => setSession({ ...session, 'peer-port-random-on-start': e.target.checked })}
                        className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                      />
                      <span>Randomize port on start</span>
                    </label>
                  )}

                  {session['port-forwarding-enabled'] !== undefined && (
                    <label className="flex items-center space-x-2 text-sm text-slate-300">
                      <input
                        type="checkbox"
                        checked={!!session['port-forwarding-enabled']}
                        onChange={(e) => setSession({ ...session, 'port-forwarding-enabled': e.target.checked })}
                        className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                      />
                      <span>Enable UPnP / NAT-PMP port forwarding</span>
                    </label>
                  )}
                </div>
              )}

              {session['synapse-encryption'] !== undefined && (
                <div className="border-t border-slate-800 pt-3">
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Peer Encryption Mode
                  </label>
                  <select
                    value={session['synapse-encryption']}
                    onChange={(e) => setSession({ ...session, 'synapse-encryption': e.target.value })}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  >
                    <option value="prefer_encrypted">Prefer Encrypted (MSE/PE + plaintext fallback)</option>
                    <option value="require_encrypted">Require Encrypted (MSE/PE only)</option>
                    <option value="plaintext_only">Plaintext Only (Disable encryption)</option>
                  </select>
                </div>
              )}

              {session['encryption'] !== undefined && (
                <div className="border-t border-slate-800 pt-3">
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Peer Encryption Mode
                  </label>
                  <select
                    value={session['encryption']}
                    onChange={(e) => setSession({ ...session, encryption: e.target.value })}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  >
                    <option value="required">Required (Encrypted only)</option>
                    <option value="preferred">Preferred (Encrypt if supported)</option>
                    <option value="tolerated">Tolerated (Plaintext allowed)</option>
                  </select>
                </div>
              )}
            </div>
          </div>

          {/* Queue & Seeding Limits */}
          {(session['download-queue-size'] !== undefined ||
            session['seed-queue-size'] !== undefined ||
            session[ratioLimitKey] !== undefined ||
            session['idle-seeding-limit'] !== undefined) && (
            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h2 className="text-base font-bold text-slate-200 flex items-center space-x-2">
                <Sliders className="h-5 w-5 text-amber-400" />
                <span>Queue &amp; Seeding Limits</span>
              </h2>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                {session['download-queue-size'] !== undefined && (
                  <div className="space-y-1.5">
                    {session['download-queue-enabled'] !== undefined && (
                      <label className="flex items-center space-x-2 text-xs font-semibold text-slate-300">
                        <input
                          type="checkbox"
                          checked={!!session['download-queue-enabled']}
                          onChange={(e) => setSession({ ...session, 'download-queue-enabled': e.target.checked })}
                          className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                        />
                        <span>Enable Download Queue</span>
                      </label>
                    )}
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider">
                      Max Active Downloads
                    </label>
                    <input
                      type="number"
                      min={1}
                      value={session['download-queue-size']}
                      onChange={(e) => setSession({ ...session, 'download-queue-size': e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                )}

                {session['seed-queue-size'] !== undefined && (
                  <div className="space-y-1.5">
                    {session['seed-queue-enabled'] !== undefined && (
                      <label className="flex items-center space-x-2 text-xs font-semibold text-slate-300">
                        <input
                          type="checkbox"
                          checked={!!session['seed-queue-enabled']}
                          onChange={(e) => setSession({ ...session, 'seed-queue-enabled': e.target.checked })}
                          className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                        />
                        <span>Enable Seed Queue</span>
                      </label>
                    )}
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider">
                      Max Active Seeds
                    </label>
                    <input
                      type="number"
                      min={1}
                      value={session['seed-queue-size']}
                      onChange={(e) => setSession({ ...session, 'seed-queue-size': e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                )}

                {session['max-active-torrents'] !== undefined && (
                  <div className="space-y-1.5">
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider">
                      Max Active Transfers
                    </label>
                    <input
                      type="number"
                      min={1}
                      value={session['max-active-torrents']}
                      onChange={(e) => setSession({ ...session, 'max-active-torrents': e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                )}

                {session['queue-stalled-minutes'] !== undefined && (
                  <div className="space-y-1.5">
                    {session['queue-stalled-enabled'] !== undefined && (
                      <label className="flex items-center space-x-2 text-xs font-semibold text-slate-300">
                        <input
                          type="checkbox"
                          checked={!!session['queue-stalled-enabled']}
                          onChange={(e) => setSession({ ...session, 'queue-stalled-enabled': e.target.checked })}
                          className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                        />
                        <span>Detect Stalled Torrents</span>
                      </label>
                    )}
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider">
                      Stalled After (Minutes)
                    </label>
                    <input
                      type="number"
                      min={1}
                      value={session['queue-stalled-minutes']}
                      onChange={(e) => setSession({ ...session, 'queue-stalled-minutes': e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                )}

                {session[ratioLimitKey] !== undefined && (
                  <div className="space-y-1.5">
                    {session[ratioLimitedKey] !== undefined && (
                      <label className="flex items-center space-x-2 text-xs font-semibold text-slate-300">
                        <input
                          type="checkbox"
                          checked={!!session[ratioLimitedKey]}
                          onChange={(e) => setSession({ ...session, [ratioLimitedKey]: e.target.checked })}
                          className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                        />
                        <span>Stop Seeding at Ratio</span>
                      </label>
                    )}
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider">
                      Seed Ratio Limit
                    </label>
                    <input
                      type="number"
                      step="0.1"
                      min={0}
                      value={session[ratioLimitKey]}
                      onChange={(e) => setSession({ ...session, [ratioLimitKey]: e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                )}

                {session['idle-seeding-limit'] !== undefined && (
                  <div className="space-y-1.5">
                    {session['idle-seeding-limit-enabled'] !== undefined && (
                      <label className="flex items-center space-x-2 text-xs font-semibold text-slate-300">
                        <input
                          type="checkbox"
                          checked={!!session['idle-seeding-limit-enabled']}
                          onChange={(e) => setSession({ ...session, 'idle-seeding-limit-enabled': e.target.checked })}
                          className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                        />
                        <span>Stop Seeding When Idle</span>
                      </label>
                    )}
                    <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider">
                      Idle Limit (Minutes)
                    </label>
                    <input
                      type="number"
                      min={1}
                      value={session['idle-seeding-limit']}
                      onChange={(e) => setSession({ ...session, 'idle-seeding-limit': e.target.value })}
                      className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                    />
                  </div>
                )}
              </div>
            </div>
          )}

          {/* Peer discovery, transport & blocklist */}
          {(DISCOVERY_TOGGLES.some((t) => session[t.key] !== undefined) ||
            session['synapse-announce-ip'] !== undefined ||
            session['blocklist-enabled'] !== undefined) && (
            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4 md:col-span-2">
              <h2 className="text-base font-bold text-slate-200 flex items-center space-x-2">
                <Shield className="h-5 w-5 text-emerald-400" />
                <span>Peer Discovery, Transport &amp; Blocklist</span>
              </h2>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                {DISCOVERY_TOGGLES.filter((t) => session[t.key] !== undefined).map((t) => (
                  <label key={t.key} className="flex items-start space-x-2 text-sm text-slate-300">
                    <input
                      type="checkbox"
                      checked={!!session[t.key]}
                      onChange={(e) => setSession({ ...session, [t.key]: e.target.checked })}
                      className="mt-0.5 rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <span>
                      <span className="font-semibold">{t.label}</span>
                      <span className="block text-xs text-slate-500">{t.hint}</span>
                    </span>
                  </label>
                ))}
              </div>

              {session['synapse-announce-ip'] !== undefined && (
                <div className="border-t border-slate-800 pt-3">
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                    Announce Address
                  </label>
                  <input
                    type="text"
                    placeholder="Let the tracker decide"
                    value={session['synapse-announce-ip']}
                    onChange={(e) => setSession({ ...session, 'synapse-announce-ip': e.target.value })}
                    className="w-72 rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  />
                  <p className="mt-1 text-xs text-slate-500">
                    The address trackers are told to reach this node at (VPN / NAT setups). Leave empty for automatic.
                  </p>
                </div>
              )}

              {session['blocklist-enabled'] !== undefined && (
                <div className="border-t border-slate-800 pt-3 space-y-2">
                  <label className="flex items-center space-x-2 text-sm text-slate-300">
                    <input
                      type="checkbox"
                      checked={!!session['blocklist-enabled']}
                      onChange={(e) => setSession({ ...session, 'blocklist-enabled': e.target.checked })}
                      className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                    />
                    <span className="font-semibold">Enable IP Blocklist</span>
                  </label>
                  {session['blocklist-url'] !== undefined && (
                    <div className="flex flex-wrap items-center gap-3">
                      <input
                        type="text"
                        placeholder="https://..."
                        value={session['blocklist-url']}
                        onChange={(e) => setSession({ ...session, 'blocklist-url': e.target.value })}
                        className="flex-1 min-w-[240px] rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm font-mono text-slate-200 focus:border-brand-500 focus:outline-none"
                      />
                      <button
                        type="button"
                        onClick={handleUpdateBlocklist}
                        disabled={updatingBlocklist}
                        className="rounded-lg bg-slate-800 px-4 py-1.5 text-xs font-semibold text-emerald-400 hover:bg-slate-700 disabled:opacity-40 cursor-pointer"
                      >
                        {updatingBlocklist ? 'Updating...' : 'Update Blocklist'}
                      </button>
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
};

/** Switches shown when the selected node reports them (Synapse-only ones are prefixed `synapse-`). */
const DISCOVERY_TOGGLES: { key: string; label: string; hint: string }[] = [
  { key: 'dht-enabled', label: 'DHT', hint: 'Find peers through the distributed hash table (public torrents only).' },
  { key: 'pex-enabled', label: 'Peer exchange (PEX)', hint: 'Learn peers from the peers we are connected to.' },
  { key: 'lpd-enabled', label: 'Local peer discovery', hint: 'Find peers on the local network.' },
  { key: 'utp-enabled', label: 'uTP transport', hint: 'Use uTP (BEP 29) alongside TCP.' },
  { key: 'synapse-dht-read-only', label: 'DHT read-only', hint: 'Query the DHT without answering queries or being added to other nodes\' tables (BEP 43).' },
  { key: 'synapse-zeroconf', label: 'Zeroconf (mDNS)', hint: 'Advertise and discover peers on the LAN with multicast DNS (BEP 26).' },
];
