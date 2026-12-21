import { Server,  Shield, Gauge, Cpu, Lock, Globe, Clock } from 'lucide-react';
import { purgeHistoryNow } from '../../services/api';
import { notify } from '../../context/ToastContext';
import type { AppConfig } from '../../types';
import type { SettingsState } from './state';

/** Settings → the "system" tab. */
export default function SystemTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const {
    setConfig,
    purging,
    setPurging,
    lastPurge,
    setLastPurge,
  } = s;
  return (
    <>
      <div className="max-w-2xl space-y-5 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
        <h2 className="text-base font-bold text-slate-100 flex items-center space-x-2">
          <Cpu className="h-5 w-5 text-brand-400" />
          <span>System & Networking Configuration</span>
        </h2>

        <div>
          <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Dashboard Title</label>
          <input
            type="text"
            value={config.system.dashboard_title ?? ''}
            onChange={(e) => setConfig({
              ...config,
              system: { ...config.system, dashboard_title: e.target.value },
            })}
            placeholder="Conduit"
            className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
          />
          <span className="text-[10px] text-slate-500 mt-0.5 block">
            Shown in the top navbar and browser tab. Purely cosmetic — doesn't rename the app, just this instance's display name.
          </span>
        </div>

        <div className="grid grid-cols-2 gap-4">
          <div>
            <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Media Request Portal (optional)</label>
            <input
              type="text"
              value={config.system.request_portal_url ?? ''}
              onChange={(e) => setConfig({
                ...config,
                system: { ...config.system, request_portal_url: e.target.value || undefined },
              })}
              placeholder="https://requests.example.com"
              className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />
            <span className="text-[10px] text-slate-500 mt-0.5 block">
              Sidebar quick-link (e.g. Ombi/Overseerr/Jellyseerr). Hidden if left blank.
            </span>
          </div>
          <div>
            <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Request Portal Label</label>
            <input
              type="text"
              value={config.system.request_portal_label ?? ''}
              onChange={(e) => setConfig({
                ...config,
                system: { ...config.system, request_portal_label: e.target.value },
              })}
              placeholder="Media Requests"
              className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />
          </div>
        </div>

        <div className="grid grid-cols-2 gap-4">
          <div>
            <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Media Playback Portal (optional)</label>
            <input
              type="text"
              value={config.system.media_portal_url ?? ''}
              onChange={(e) => setConfig({
                ...config,
                system: { ...config.system, media_portal_url: e.target.value || undefined },
              })}
              placeholder="https://watch.example.com"
              className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />
            <span className="text-[10px] text-slate-500 mt-0.5 block">
              Sidebar quick-link (e.g. Plex/Jellyfin/Emby). Hidden if left blank.
            </span>
          </div>
          <div>
            <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Media Portal Label</label>
            <input
              type="text"
              value={config.system.media_portal_label ?? ''}
              onChange={(e) => setConfig({
                ...config,
                system: { ...config.system, media_portal_label: e.target.value },
              })}
              placeholder="Media Portal"
              className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />
          </div>
        </div>

        <div className="grid grid-cols-2 gap-4">
          <div>
            <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Bind Address</label>
            <input
              type="text"
              value={config.system.bind_addr}
              onChange={(e) => setConfig({
                ...config,
                system: { ...config.system, bind_addr: e.target.value },
              })}
              className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />
          </div>
          <div>
            <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Server Port</label>
            <input
              type="number"
              value={config.system.port}
              onChange={(e) => setConfig({
                ...config,
                system: { ...config.system, port: Number(e.target.value) },
              })}
              className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />
          </div>
        </div>

        <div className="grid grid-cols-2 gap-4">
          <div>
            <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
              Poller Interval (Seconds)
            </label>
            <input
              type="number"
              value={config.system.poll_interval_secs}
              onChange={(e) => setConfig({
                ...config,
                system: { ...config.system, poll_interval_secs: Number(e.target.value) },
              })}
              className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />
          </div>
          <div>
            <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Log Level</label>
            <select
              value={config.system.log_level}
              onChange={(e) => setConfig({
                ...config,
                system: { ...config.system, log_level: e.target.value },
              })}
              className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            >
              <option value="trace">Trace (Most Verbose)</option>
              <option value="debug">Debug</option>
              <option value="info">Info (Standard)</option>
              <option value="warn">Warn</option>
              <option value="error">Error</option>
            </select>
          </div>
        </div>

        {/* HTTPS / TLS Server Security Configuration */}
        <div className="border-t border-slate-800 pt-6 space-y-4">
          <div className="flex items-center justify-between">
            <div className="space-y-0.5">
              <h3 className="text-sm font-bold text-slate-200 flex items-center space-x-2">
                <Lock className="h-4 w-4 text-emerald-400" />
                <span>HTTPS / TLS Server Security</span>
              </h3>
              <p className="text-xs text-slate-400">
                Enable native TLS termination for secure HTTPS and WSS WebSocket telemetry.
              </p>
            </div>
            <label className="relative inline-flex cursor-pointer items-center">
              <input
                type="checkbox"
                checked={config.system.ssl_enabled ?? false}
                onChange={(e) => {
                  setConfig({
                    ...config,
                    system: { ...config.system, ssl_enabled: e.target.checked },
                  });
                }}
                className="peer sr-only"
              />
              <div className="peer h-6 w-11 rounded-full bg-slate-700 after:absolute after:top-[2px] after:left-[2px] after:h-5 after:w-5 after:rounded-full after:bg-white after:transition-all after:content-[''] peer-checked:bg-emerald-600 peer-checked:after:translate-x-full"></div>
            </label>
          </div>

          {(config.system.ssl_enabled ?? false) && (
            <div className="space-y-4 pt-2">
              <div>
                <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                  Certificate Chain File Path (.pem / .crt)
                </label>
                <input
                  type="text"
                  placeholder="/data/ssl/fullchain.pem"
                  value={config.system.ssl_cert ?? ''}
                  onChange={(e) => setConfig({
                    ...config,
                    system: { ...config.system, ssl_cert: e.target.value },
                  })}
                  className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 font-mono focus:border-brand-500 focus:outline-none"
                />
                <span className="text-[11px] text-slate-500 mt-1 block">
                  Absolute path to the full-chain certificate PEM file containing server cert & intermediate CA.
                </span>
              </div>

              <div>
                <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                  Private Key File Path (.key / .pem)
                </label>
                <input
                  type="text"
                  placeholder="/data/ssl/privkey.pem"
                  value={config.system.ssl_key ?? ''}
                  onChange={(e) => setConfig({
                    ...config,
                    system: { ...config.system, ssl_key: e.target.value },
                  })}
                  className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 font-mono focus:border-brand-500 focus:outline-none"
                />
                <span className="text-[11px] text-slate-500 mt-1 block">
                  Absolute path to the unencrypted PEM private key file (RSA or PKCS#8).
                </span>
              </div>

              <div className="rounded-xl border border-emerald-500/20 bg-emerald-500/5 p-3 flex items-start space-x-2.5">
                <Shield className="h-4 w-4 text-emerald-400 shrink-0 mt-0.5" />
                <div className="text-xs text-emerald-300 leading-relaxed">
                  <strong>Note:</strong> Changes to TLS certificates require saving settings and restarting the Conduit daemon service to bind the HTTPS socket.
                </div>
              </div>
            </div>
          )}
        </div>

        {/* Network Listener Summary — Conduit has exactly one listening socket; there is no
            separate WS/WSS port to configure. WebSocket upgrades happen over whatever
            transport (plain or TLS) accepted the underlying connection, on this same port. */}
        <div className="border-t border-slate-800 pt-6 space-y-3">
          <h3 className="text-sm font-bold text-slate-200 flex items-center space-x-2">
            <Server className="h-4 w-4 text-sky-400" />
            <span>Network Listener</span>
          </h3>
          <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-4 space-y-2 font-mono text-xs">
            <div className="flex items-center justify-between">
              <span className="text-slate-400">HTTP API + Web UI</span>
              <span className="text-slate-200">
                {config.system.ssl_enabled ? 'https' : 'http'}://{config.system.bind_addr}:{config.system.port}
              </span>
            </div>
            <div className="flex items-center justify-between">
              <span className="text-slate-400">WebSocket Telemetry</span>
              <span className="text-slate-200">
                {config.system.ssl_enabled ? 'wss' : 'ws'}://{config.system.bind_addr}:{config.system.port}/api/ws
              </span>
            </div>
          </div>
          <p className="text-[11px] text-slate-500 leading-relaxed font-sans">
            Conduit terminates TLS natively (via rustls) on this single port when HTTPS is enabled above — there is no separate WS/WSS port or config; the WebSocket upgrade automatically follows whichever scheme this port is already serving. Running a reverse proxy (nginx, Caddy, Traefik) in front is still fully supported: just leave HTTPS disabled here and let the proxy terminate TLS instead.
          </p>
        </div>

        {/* InfluxDB v2 Metrics Export */}
        <div className="border-t border-slate-800 pt-6 space-y-4">
          <div className="flex items-center justify-between">
            <div className="space-y-0.5">
              <h3 className="text-sm font-bold text-slate-200 flex items-center space-x-2">
                <Gauge className="h-4 w-4 text-purple-400" />
                <span>InfluxDB v2 Metrics Export</span>
              </h3>
              <p className="text-xs text-slate-400">
                Pushes per-node download/upload speed, torrent counts, and free space to an InfluxDB v2 bucket every 30s for use in Grafana/Chronograf dashboards.
              </p>
            </div>
            <label className="relative inline-flex cursor-pointer items-center">
              <input
                type="checkbox"
                checked={config.influx?.enabled ?? false}
                onChange={(e) => setConfig({
                  ...config,
                  influx: { ...(config.influx ?? { enabled: false, host: 'localhost', port: 8086, org: '', bucket: '', token: '', use_ssl: false }), enabled: e.target.checked },
                })}
                className="peer sr-only"
              />
              <div className="peer h-6 w-11 rounded-full bg-slate-700 after:absolute after:top-[2px] after:left-[2px] after:h-5 after:w-5 after:rounded-full after:bg-white after:transition-all after:content-[''] peer-checked:bg-purple-600 peer-checked:after:translate-x-full"></div>
            </label>
          </div>

          {config.influx?.enabled && (
            <div className="space-y-4 pt-2">
              <div className="grid grid-cols-2 gap-4">
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Host</label>
                  <input
                    type="text"
                    value={config.influx.host}
                    placeholder="localhost"
                    onChange={(e) => setConfig({ ...config, influx: { ...config.influx, host: e.target.value } })}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-purple-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Port</label>
                  <input
                    type="number"
                    value={config.influx.port}
                    onChange={(e) => setConfig({ ...config, influx: { ...config.influx, port: Number(e.target.value) } })}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-purple-500 focus:outline-none"
                  />
                </div>
              </div>
              <div className="grid grid-cols-2 gap-4">
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Organization</label>
                  <input
                    type="text"
                    value={config.influx.org}
                    onChange={(e) => setConfig({ ...config, influx: { ...config.influx, org: e.target.value } })}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-purple-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Bucket</label>
                  <input
                    type="text"
                    value={config.influx.bucket}
                    onChange={(e) => setConfig({ ...config, influx: { ...config.influx, bucket: e.target.value } })}
                    className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-purple-500 focus:outline-none"
                  />
                </div>
              </div>
              <div>
                <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">API Token</label>
                <input
                  type="password"
                  value={config.influx.token}
                  onChange={(e) => setConfig({ ...config, influx: { ...config.influx, token: e.target.value } })}
                  className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 font-mono focus:border-purple-500 focus:outline-none"
                />
              </div>
              <label className="flex items-center space-x-2 text-xs text-slate-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={config.influx.use_ssl}
                  onChange={(e) => setConfig({ ...config, influx: { ...config.influx, use_ssl: e.target.checked } })}
                  className="rounded border-slate-700 bg-slate-800 text-purple-500 focus:ring-purple-500"
                />
                <span>Use HTTPS to reach InfluxDB</span>
              </label>
            </div>
          )}
        </div>

        {/* IP-to-ASN Peer Enrichment */}
        <div className="border-t border-slate-800 pt-6 space-y-4">
          <div className="flex items-center justify-between">
            <div className="space-y-0.5">
              <h3 className="text-sm font-bold text-slate-200 flex items-center space-x-2">
                <Globe className="h-4 w-4 text-emerald-400" />
                <span>Peer IP Enrichment (Country & ASN)</span>
              </h3>
              <p className="text-xs text-slate-400 max-w-xl">
                Shows each peer's country and network operator in the torrent detail view, using iptoasn.com's free database (no account/license required, unlike MaxMind). Downloaded once and refreshed weekly.
              </p>
            </div>
            <label className="relative inline-flex cursor-pointer items-center shrink-0 ml-4">
              <input
                type="checkbox"
                checked={config.ip_asn?.enabled ?? false}
                onChange={(e) => setConfig({ ...config, ip_asn: { enabled: e.target.checked } })}
                className="peer sr-only"
              />
              <div className="peer h-6 w-11 rounded-full bg-slate-700 after:absolute after:top-[2px] after:left-[2px] after:h-5 after:w-5 after:rounded-full after:bg-white after:transition-all after:content-[''] peer-checked:bg-emerald-600 peer-checked:after:translate-x-full"></div>
            </label>
          </div>
          {config.ip_asn?.enabled && (
            <div className="rounded-xl border border-amber-500/20 bg-amber-500/5 p-3 text-xs text-amber-300">
              Loads roughly 50-60MB of IP range data into memory once enabled and Conduit is restarted or the weekly refresh runs. Disable this if memory footprint matters more than peer geolocation on your setup.
            </div>
          )}
        </div>

        {/* Data Retention */}
        <div className="border-t border-slate-800 pt-6 space-y-4">
          <div className="space-y-0.5">
            <h3 className="text-sm font-bold text-slate-200 flex items-center space-x-2">
              <Clock className="h-4 w-4 text-sky-400" />
              <span>Data Retention</span>
            </h3>
            <p className="text-xs text-slate-400 max-w-xl">
              Automatically deletes old rows from event logs, Plex watch history, Ombi requests, and per-item grab lineage once they're older than this. Never touches the Ghost Archive itself — that stays forever, since it's your current library state, not a log. Leave blank to keep everything indefinitely (the default).
            </p>
          </div>
          <div className="flex items-end space-x-3">
            <div className="w-48">
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Keep History For (Days)</label>
              <input
                type="number"
                min={0}
                value={config.system.history_retention_days ?? ''}
                onChange={(e) => {
                  const raw = e.target.value;
                  const days = raw === '' ? undefined : Math.max(0, Number(raw));
                  setConfig({ ...config, system: { ...config.system, history_retention_days: days } });
                }}
                placeholder="Forever"
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
            <button
              type="button"
              disabled={purging || !config.system.history_retention_days}
              title={config.system.history_retention_days ? undefined : 'Set and save a retention period first'}
              onClick={async () => {
                setPurging(true);
                try {
                  const summary = await purgeHistoryNow();
                  setLastPurge(summary);
                } catch (err: any) {
                  notify(`Purge failed: ${err.message}`);
                } finally {
                  setPurging(false);
                }
              }}
              className="rounded-lg bg-slate-800 px-3 py-2 text-xs font-semibold text-slate-200 hover:bg-slate-700 hover:text-rose-400 transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
            >
              {purging ? 'Purging…' : 'Purge Now'}
            </button>
          </div>
          {lastPurge && (
            <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-3 text-xs text-slate-400">
              Purged {lastPurge.event_logs + lastPurge.plex_scrobbles + lastPurge.ombi_requests + lastPurge.arr_grab_history} row(s):{' '}
              {lastPurge.event_logs} event log(s), {lastPurge.plex_scrobbles} Plex scrobble(s), {lastPurge.ombi_requests} Ombi request(s),{' '}
              {lastPurge.arr_grab_history} grab history row(s).
            </div>
          )}
          <p className="text-[10px] text-slate-500">
            The retention period above also runs automatically about once an hour once it's set and saved — "Purge Now" just runs it immediately instead of waiting.
          </p>
        </div>

      </div>
    </>
  );
}
