import {  Film, Plus, Trash2, RotateCcw,  Sparkles, Copy, Check, ExternalLink } from 'lucide-react';
import WebhookSecrets from '../../components/WebhookSecrets';
import type { AppConfig } from '../../types';
import type { SettingsState } from './state';

/** Settings → the "plex_trakt" tab. */
export default function PlexTraktTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const {
    setConfig,
    testingPlexIdx,
    plexStatusMap,
    refreshingPlexIdx,
    plexOAuthState,
    plexOAuthError,
    plexDiscoveredServers,
    addingPlexServerIdx,
    selectedConnectionUri,
    setSelectedConnectionUri,
    testingTrakt,
    traktStatus,
    traktLogin,
    setTraktLogin,
    scrobbles,
    ombiRequests,
    loadingScrobbles,
    loadingOmbi,
    testingPlexWebhook,
    testingOmbiWebhook,
    copiedPlexWebhook,
    setCopiedPlexWebhook,
    copiedOmbiWebhook,
    setCopiedOmbiWebhook,
    handleTestPlex,
    handleRefreshPlex,
    handleConnectPlexAccount,
    handleAddDiscoveredServer,
    handleTestTrakt,
    handleConnectTrakt,
    loadScrobbles,
    loadOmbiRequests,
    handleTestPlexWebhook,
    handleTestOmbiWebhook,
  } = s;
  return (
    <>
      <div className="space-y-8 max-w-5xl">
        {/* Plex Media Server Configuration */}
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-5">
          <div className="flex items-center justify-between border-b border-slate-800 pb-3">
            <div className="flex items-center space-x-2.5">
              <div className="rounded-lg bg-amber-500/10 p-2 text-amber-400 border border-amber-500/20">
                <Film className="h-5 w-5" />
              </div>
              <div>
                <h2 className="text-base font-bold text-slate-100">Plex Media Server Integration</h2>
                <p className="text-xs text-slate-400">Library refresh automation and watch history synchronization.</p>
              </div>
            </div>
            <label className="flex items-center space-x-2 text-sm text-slate-300">
              <input
                type="checkbox"
                checked={config.plex.enabled}
                onChange={(e) => setConfig({ ...config, plex: { ...config.plex, enabled: e.target.checked } })}
                className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
              />
              <span>Enable Plex</span>
            </label>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Global Plex Token (X-Plex-Token)
              </label>
              <input
                type="password"
                value={config.plex.token}
                placeholder="Plex API Token"
                onChange={(e) => setConfig({ ...config, plex: { ...config.plex, token: e.target.value } })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
            <div className="flex flex-col sm:flex-row items-start sm:items-center gap-4 pt-5">
              <label className="flex items-center space-x-2 text-sm text-slate-300">
                <input
                  type="checkbox"
                  checked={config.plex.refresh_on_sync}
                  onChange={(e) => setConfig({ ...config, plex: { ...config.plex, refresh_on_sync: e.target.checked } })}
                  className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                />
                <span>Trigger Library Refresh on Sync</span>
              </label>
              <label className="flex items-center space-x-2 text-sm text-slate-300">
                <input
                  type="checkbox"
                  checked={config.plex.digest_scrobbles ?? true}
                  onChange={(e) => setConfig({ ...config, plex: { ...config.plex, digest_scrobbles: e.target.checked } })}
                  className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                />
                <span title="Keeps your own finished movies and episodes until they are sent to Trakt. Nobody else's plays are kept.">Queue My Finished Plays for Trakt</span>
              </label>
              <label className="flex items-center space-x-2 text-sm text-slate-300">
                <input
                  type="checkbox"
                  checked={config.plex.notify_on_import ?? true}
                  onChange={(e) => setConfig({ ...config, plex: { ...config.plex, notify_on_import: e.target.checked } })}
                  className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                />
                <span>Conduit Notifies Plex on Import</span>
              </label>
            </div>
          </div>

          <div className="rounded-xl border border-amber-500/20 bg-amber-500/5 p-4 text-xs text-amber-200 leading-relaxed">
            <strong>Taking over from Sonarr/Radarr:</strong> with "Conduit Notifies Plex on Import" enabled, Conduit itself tells Plex to rescan just the affected show/movie folder when Sonarr or Radarr reports an import, rename or delete — the same targeted refresh Sonarr/Radarr's own built-in Plex connection performs with "Update Library". If an instance and Plex see the library at different paths, set the optional Plex path mapping on the instance under Arr Stack; without it, every TV or movie library is asked to scan that folder. Turn on the webhook's On Rename and On File Delete events in Sonarr/Radarr to cover those too. If you had that connection configured under Sonarr/Radarr's own <em>Settings &rarr; Connect</em>, disable or remove it there now to avoid Plex being told to scan the same folder twice.
          </div>

          {/* Connect Plex Account (OAuth) */}
          <div className="rounded-xl border border-slate-800 bg-slate-800/20 p-4 space-y-3">
            <div className="flex items-center justify-between">
              <div>
                <span className="text-xs font-bold uppercase tracking-wider text-slate-300">Connect Plex Account</span>
                <p className="text-[11px] text-slate-500 mt-0.5">Link your Plex account to register Conduit as its own device and discover your owned servers — no manual token copying.</p>
              </div>
              <button
                type="button"
                onClick={handleConnectPlexAccount}
                disabled={plexOAuthState === 'waiting'}
                className="flex items-center space-x-1.5 rounded-lg bg-amber-600/20 hover:bg-amber-600/30 border border-amber-500/30 px-3 py-1.5 text-xs font-semibold text-amber-300 disabled:opacity-50"
              >
                <ExternalLink className="h-3.5 w-3.5" />
                <span>{plexOAuthState === 'waiting' ? 'Waiting for approval...' : 'Connect Plex Account'}</span>
              </button>
            </div>

            {plexOAuthState === 'error' && plexOAuthError && (
              <div className="rounded-lg bg-rose-950/40 border border-rose-500/30 p-2 text-xs text-rose-300">{plexOAuthError}</div>
            )}

            {plexDiscoveredServers.length > 0 && (
              <div className="space-y-2 pt-1">
                <span className="text-[11px] font-semibold text-slate-400 uppercase tracking-wider">Discovered Servers</span>
                {plexDiscoveredServers.map((server, idx) => {
                  const defaultUri = (server.connections.find((c) => c.local) || server.connections[0])?.uri || '';
                  const currentUri = selectedConnectionUri[idx] ?? defaultUri;
                  return (
                    <div key={server.name} className="rounded-lg border border-slate-700 bg-slate-900/60 px-3 py-2 space-y-1.5">
                      <div className="flex items-center justify-between">
                        <span className="text-sm font-semibold text-slate-200">{server.name}</span>
                        <button
                          type="button"
                          onClick={() => handleAddDiscoveredServer(server, idx)}
                          disabled={addingPlexServerIdx === idx || !currentUri}
                          className="rounded-lg bg-emerald-600/20 hover:bg-emerald-600/30 border border-emerald-500/30 px-3 py-1 text-xs font-semibold text-emerald-300 disabled:opacity-50"
                        >
                          {addingPlexServerIdx === idx ? 'Adding...' : 'Add'}
                        </button>
                      </div>
                      <div>
                        <label className="block text-[10px] font-semibold text-slate-500 uppercase tracking-wider mb-0.5">
                          Interface / Connection {server.connections.length > 0 && `(${server.connections.length} discovered)`}
                        </label>
                        {server.connections.length > 0 && (
                          <select
                            value={server.connections.some((c) => c.uri === currentUri) ? currentUri : ''}
                            onChange={(e) => setSelectedConnectionUri((prev) => ({ ...prev, [idx]: e.target.value }))}
                            className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-2 text-[11px] font-mono text-slate-300 focus:border-brand-500 focus:outline-none mb-1.5"
                          >
                            <option value="" disabled>
                              Pick a discovered connection, or type a custom URL below
                            </option>
                            {server.connections.map((c) => (
                              <option key={c.uri} value={c.uri}>
                                {c.local ? 'LAN' : 'Remote'} — {c.uri}
                              </option>
                            ))}
                          </select>
                        )}
                        <input
                          type="text"
                          value={currentUri}
                          placeholder="http://192.168.1.50:32400"
                          onChange={(e) => setSelectedConnectionUri((prev) => ({ ...prev, [idx]: e.target.value }))}
                          className="w-full rounded-lg border border-slate-700 bg-slate-800 py-1 px-2 text-[11px] font-mono text-slate-300 focus:border-brand-500 focus:outline-none"
                        />
                        <p className="text-[10px] text-slate-500 mt-1">
                          Plex sometimes advertises a "local" address that isn't actually reachable from wherever Conduit runs — e.g. a container's internal IP rather than its host's real LAN IP. If none of the discovered connections work, type this server's real LAN address directly.
                        </p>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {/* Plex Servers List */}
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-bold uppercase tracking-wider text-slate-400">
                Plex Server Nodes ({config.plex.nodes.length})
              </span>
              <button
                type="button"
                onClick={() => {
                  const newServer = {
                    name: `Plex-Server-${config.plex.nodes.length + 1}`,
                    url: 'http://localhost:32400',
                  };
                  setConfig({
                    ...config,
                    plex: { ...config.plex, nodes: [...config.plex.nodes, newServer] },
                  });
                }}
                className="flex items-center space-x-1 rounded-lg bg-slate-800 px-3 py-1 text-xs font-semibold text-amber-400 hover:bg-slate-700"
              >
                <Plus className="h-3.5 w-3.5" />
                <span>Add Plex Server</span>
              </button>
            </div>

            {config.plex.nodes.map((server, idx) => (
              <div key={idx} className="rounded-xl border border-slate-800 bg-slate-800/20 p-4 space-y-3">
                <div className="flex items-center justify-between">
                  <div className="flex items-center space-x-3">
                    <span className="font-semibold text-sm text-slate-200">{server.name}</span>
                    {plexStatusMap[idx] && (
                      <span className="text-xs font-mono text-slate-300">{plexStatusMap[idx]}</span>
                    )}
                  </div>
                  <div className="flex items-center space-x-2">
                    <button
                      type="button"
                      onClick={() => handleTestPlex(idx, server.url, server.token_override)}
                      disabled={testingPlexIdx === idx}
                      className="rounded-lg bg-slate-800 px-3 py-1 text-xs font-semibold text-amber-400 hover:bg-slate-700 disabled:opacity-50"
                    >
                      {testingPlexIdx === idx ? 'Testing...' : 'Test Connection'}
                    </button>
                    <button
                      type="button"
                      onClick={() => handleRefreshPlex(idx, server.url, server.token_override)}
                      disabled={refreshingPlexIdx === idx}
                      className="rounded-lg bg-slate-800 px-3 py-1 text-xs font-semibold text-sky-400 hover:bg-slate-700 disabled:opacity-50 flex items-center space-x-1"
                    >
                      <RotateCcw className={`h-3 w-3 ${refreshingPlexIdx === idx ? 'animate-spin' : ''}`} />
                      <span>Refresh Sections</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        const nodes = config.plex.nodes.filter((_, i) => i !== idx);
                        setConfig({ ...config, plex: { ...config.plex, nodes } });
                      }}
                      className="text-rose-400 hover:text-rose-300 p-1"
                    >
                      <Trash2 className="h-4 w-4" />
                    </button>
                  </div>
                </div>

                <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
                  <input
                    type="text"
                    value={server.name}
                    placeholder="Server Name"
                    onChange={(e) => {
                      const nodes = [...config.plex.nodes];
                      nodes[idx] = { ...nodes[idx], name: e.target.value };
                      setConfig({ ...config, plex: { ...config.plex, nodes } });
                    }}
                    className="rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  />
                  <input
                    type="text"
                    value={server.url}
                    placeholder="http://192.168.1.50:32400"
                    onChange={(e) => {
                      const nodes = [...config.plex.nodes];
                      nodes[idx] = { ...nodes[idx], url: e.target.value };
                      setConfig({ ...config, plex: { ...config.plex, nodes } });
                    }}
                    className="rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  />
                  <input
                    type="password"
                    value={server.token_override || ''}
                    placeholder="Token Override (Optional)"
                    onChange={(e) => {
                      const nodes = [...config.plex.nodes];
                      nodes[idx] = { ...nodes[idx], token_override: e.target.value || undefined };
                      setConfig({ ...config, plex: { ...config.plex, nodes } });
                    }}
                    className="rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
                  />
                </div>

                <label className="flex items-center space-x-2 text-xs text-slate-300 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={server.sync_watch_status ?? false}
                    onChange={(e) => {
                      const nodes = [...config.plex.nodes];
                      nodes[idx] = { ...nodes[idx], sync_watch_status: e.target.checked };
                      setConfig({ ...config, plex: { ...config.plex, nodes } });
                    }}
                    className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
                  />
                  <span>Include in Trakt-backed watch-status sync</span>
                  {server.sync_watch_status && !server.server_uuid && (
                    <span className="text-[10px] text-slate-500">(detecting server identity...)</span>
                  )}
                </label>
              </div>
            ))}
          </div>
        </div>

        {/* Trakt Integration */}
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-5">
          <div className="flex items-center justify-between border-b border-slate-800 pb-3">
            <div className="flex items-center space-x-2.5">
              <div className="rounded-lg bg-rose-500/10 p-2 text-rose-400 border border-rose-500/20">
                <Sparkles className="h-5 w-5" />
              </div>
              <div>
                <h2 className="text-base font-bold text-slate-100">Trakt.tv Scrobble & Watch Sync</h2>
                <p className="text-xs text-slate-400">Sends what you finish on Plex to Trakt right away. Only the server owner's plays are sent, never other users'.</p>
              </div>
            </div>
            <label className="flex items-center space-x-2 text-sm text-slate-300">
              <input
                type="checkbox"
                checked={config.trakt.enabled}
                onChange={(e) => setConfig({ ...config, trakt: { ...config.trakt, enabled: e.target.checked } })}
                className="rounded border-slate-700 bg-slate-800 text-brand-600 focus:ring-brand-500"
              />
              <span>Enable Trakt</span>
            </label>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Client ID</label>
              <input
                type="text"
                value={config.trakt.client_id}
                placeholder="Trakt App Client ID"
                onChange={(e) => setConfig({ ...config, trakt: { ...config.trakt, client_id: e.target.value } })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">
                Client Secret <span className="normal-case font-normal text-slate-500">(if your app has one)</span>
              </label>
              <input
                type="password"
                value={config.trakt.client_secret}
                placeholder="Trakt App Client Secret"
                onChange={(e) => setConfig({ ...config, trakt: { ...config.trakt, client_secret: e.target.value } })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Access Token</label>
              <input
                type="password"
                value={config.trakt.access_token || ''}
                placeholder="OAuth Access Token"
                onChange={(e) => setConfig({ ...config, trakt: { ...config.trakt, access_token: e.target.value || undefined } })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
              />
            </div>
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Refresh Token</label>
              <input
                type="password"
                value={config.trakt.refresh_token || ''}
                placeholder="OAuth Refresh Token (optional)"
                onChange={(e) => setConfig({ ...config, trakt: { ...config.trakt, refresh_token: e.target.value || undefined } })}
                className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
              />
              <p className="mt-1 text-[11px] text-slate-500">
                With a Client ID and Refresh Token, Conduit renews the access token before it expires and saves the new pair itself.
              </p>
            </div>
          </div>

          {traktLogin && (
            <div className="rounded-xl border border-rose-500/30 bg-rose-500/5 p-4 flex flex-wrap items-center justify-between gap-4">
              <div className="space-y-1">
                <p className="text-xs text-slate-300">
                  Open{' '}
                  <a
                    href={traktLogin.verification_url}
                    target="_blank"
                    rel="noreferrer"
                    className="font-semibold text-rose-400 hover:text-rose-300 underline"
                  >
                    {traktLogin.verification_url.replace(/^https?:\/\//, '')}
                  </a>{' '}
                  on any device and enter this code:
                </p>
                <p className="text-2xl font-mono font-bold tracking-widest text-slate-100 select-all">{traktLogin.user_code}</p>
                <p className="text-[11px] text-slate-500">
                  Waiting for approval. The code is valid for {Math.round(traktLogin.expires_in / 60)} minutes.
                </p>
              </div>
              <button
                type="button"
                onClick={() => setTraktLogin(null)}
                className="rounded-lg bg-slate-800 px-3 py-1.5 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
              >
                Cancel
              </button>
            </div>
          )}

          <div className="rounded-xl border border-amber-500/20 bg-amber-500/5 p-4 space-y-2">
            <label className="flex items-start space-x-3 cursor-pointer">
              <input
                type="checkbox"
                checked={config.trakt.sync_watched_back_to_plex ?? false}
                onChange={(e) => setConfig({ ...config, trakt: { ...config.trakt, sync_watched_back_to_plex: e.target.checked } })}
                className="mt-0.5 rounded border-slate-700 bg-slate-800 text-amber-500 focus:ring-amber-500"
              />
              <div>
                <span className="block text-sm font-semibold text-slate-200">Also mark watched on my other Plex servers</span>
                <span className="block text-xs text-slate-400 mt-0.5">
                  Writes to Plex, not just Trakt. When something is watched on any Plex server with "Include in Trakt-backed watch-status sync" checked above, Conduit looks it up by IMDb/TMDb/TVDb ID on every other participating server's own library and marks it watched there too — a best-effort match.
                </span>
              </div>
            </label>
          </div>

          <div className="flex items-center justify-between pt-3 border-t border-slate-800">
            <div className="flex items-center space-x-3 text-xs text-slate-400">
              <span>Sync Interval:</span>
              <input
                type="number"
                value={config.trakt.sync_interval_mins}
                onChange={(e) => setConfig({ ...config, trakt: { ...config.trakt, sync_interval_mins: Number(e.target.value) } })}
                className="w-20 rounded border border-slate-700 bg-slate-800 px-2 py-1 text-slate-200"
              />
              <span>minutes</span>
            </div>
            <div className="flex items-center space-x-3">
              {traktStatus && <span className="text-xs font-mono text-slate-300">{traktStatus}</span>}
              <button
                type="button"
                onClick={handleConnectTrakt}
                disabled={!!traktLogin}
                className="rounded-lg bg-rose-600/20 border border-rose-500/30 px-4 py-1.5 text-xs font-semibold text-rose-300 hover:bg-rose-600/30 cursor-pointer"
              >
                Connect with Trakt
              </button>
              <button
                type="button"
                onClick={handleTestTrakt}
                disabled={testingTrakt}
                className="rounded-lg bg-slate-800 px-4 py-1.5 text-xs font-semibold text-rose-400 hover:bg-slate-700 disabled:opacity-50"
              >
                {testingTrakt ? 'Testing...' : 'Test Trakt Credentials'}
              </button>
            </div>
          </div>
        </div>

        {/* Plex Inbound Webhook & Scrobble Ingestion */}
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-5">
          <div className="flex items-center justify-between border-b border-slate-800 pb-3">
            <div className="flex items-center space-x-2.5">
              <div className="rounded-lg bg-amber-500/10 p-2 text-amber-400 border border-amber-500/20">
                <Film className="h-5 w-5" />
              </div>
              <div>
                <h2 className="text-base font-bold text-slate-100">Plex Inbound Webhook & Scrobble Ingestion</h2>
                <p className="text-xs text-slate-400">Receive real-time playback scrobbles, media progress, and library indexing from Plex Media Server.</p>
              </div>
            </div>
            <button
              type="button"
              onClick={loadScrobbles}
              disabled={loadingScrobbles}
              className="rounded-lg bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-300 hover:bg-slate-700 disabled:opacity-50"
            >
              {loadingScrobbles ? 'Refreshing...' : 'Refresh History'}
            </button>
          </div>

          <div className="space-y-3">
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Inbound Webhook URL (for Plex)</label>
              <div className="flex items-center space-x-2">
                <input
                  type="text"
                  readOnly
                  value={`${window.location.origin}/api/plex/inbound`}
                  className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm font-mono text-amber-300 focus:outline-none"
                />
                <button
                  type="button"
                  onClick={() => {
                    navigator.clipboard.writeText(`${window.location.origin}/api/plex/inbound`);
                    setCopiedPlexWebhook(true);
                    setTimeout(() => setCopiedPlexWebhook(false), 2000);
                  }}
                  className="rounded-lg bg-slate-800 border border-slate-700 px-4 py-2 text-xs font-semibold text-slate-200 hover:bg-slate-700 flex items-center space-x-1.5 shrink-0"
                >
                  {copiedPlexWebhook ? <Check className="h-4 w-4 text-emerald-400" /> : <Copy className="h-4 w-4" />}
                  <span>{copiedPlexWebhook ? 'Copied' : 'Copy URL'}</span>
                </button>
                <button
                  type="button"
                  onClick={handleTestPlexWebhook}
                  disabled={testingPlexWebhook}
                  className="rounded-lg bg-amber-500/20 border border-amber-500/30 px-4 py-2 text-xs font-semibold text-amber-300 hover:bg-amber-500/30 disabled:opacity-50 shrink-0"
                >
                  {testingPlexWebhook ? 'Simulating...' : 'Simulate Scrobble'}
                </button>
              </div>
              <p className="text-xs text-slate-400 mt-1.5">
                In Plex Web, navigate to <strong>Settings &rarr; Webhooks &rarr; Add Webhook</strong> and paste the URL above.
              </p>
            </div>

            {/* Scrobbles List */}
            {scrobbles.length > 0 && (
              <div className="mt-4 border-t border-slate-800/80 pt-3">
                <h3 className="text-xs font-bold uppercase tracking-wider text-slate-400 mb-2">Plays Waiting for Trakt</h3>
                <div className="space-y-2">
                  {scrobbles.slice(0, 5).map((s) => (
                    <div key={s.id} className="flex items-center justify-between rounded-lg bg-slate-800/50 p-2.5 text-xs text-slate-300">
                      <div className="flex items-center space-x-2">
                        <span className="font-semibold text-slate-200">{s.series_title ? `${s.series_title} - ${s.title}` : s.title}</span>
                        <span className="rounded bg-amber-500/20 px-1.5 py-0.5 text-[10px] font-mono text-amber-300">{s.event}</span>
                        <span className="text-slate-400">by {s.user_name}</span>
                      </div>
                      <div className="flex items-center space-x-2">
                        {s.trakt_synced && (
                          <span className="rounded bg-rose-500/20 px-1.5 py-0.5 text-[10px] font-mono text-rose-300">Trakt Synced</span>
                        )}
                        <span className="text-slate-500 font-mono text-[10px]">{new Date(s.created_at).toLocaleTimeString()}</span>
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        </div>

        {/* Ombi Inbound Webhook & Request Pipeline */}
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-5">
          <div className="flex items-center justify-between border-b border-slate-800 pb-3">
            <div className="flex items-center space-x-2.5">
              <div className="rounded-lg bg-pink-500/10 p-2 text-pink-400 border border-pink-500/20 text-lg">
                🍖
              </div>
              <div>
                <h2 className="text-base font-bold text-slate-100">Kibble Requests (Ombi) Inbound Webhook</h2>
                <p className="text-xs text-slate-400">Ingest user media kibble requests and approval events directly into the Conduit single living card pipeline.</p>
              </div>
            </div>
            <button
              type="button"
              onClick={loadOmbiRequests}
              disabled={loadingOmbi}
              className="rounded-lg bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-300 hover:bg-slate-700 disabled:opacity-50"
            >
              {loadingOmbi ? 'Refreshing...' : 'Refresh Kibble Orders'}
            </button>
          </div>

          <div className="space-y-3">
            <div>
              <label className="block text-xs font-semibold text-slate-400 uppercase tracking-wider mb-1">Inbound Webhook URL (for Ombi)</label>
              <div className="flex items-center space-x-2">
                <input
                  type="text"
                  readOnly
                  value={`${window.location.origin}/api/ombi/inbound`}
                  className="w-full rounded-lg border border-slate-700 bg-slate-800 py-2 px-3 text-sm font-mono text-pink-300 focus:outline-none"
                />
                <button
                  type="button"
                  onClick={() => {
                    navigator.clipboard.writeText(`${window.location.origin}/api/ombi/inbound`);
                    setCopiedOmbiWebhook(true);
                    setTimeout(() => setCopiedOmbiWebhook(false), 2000);
                  }}
                  className="rounded-lg bg-slate-800 border border-slate-700 px-4 py-2 text-xs font-semibold text-slate-200 hover:bg-slate-700 flex items-center space-x-1.5 shrink-0"
                >
                  {copiedOmbiWebhook ? <Check className="h-4 w-4 text-emerald-400" /> : <Copy className="h-4 w-4" />}
                  <span>{copiedOmbiWebhook ? 'Copied' : 'Copy URL'}</span>
                </button>
                <button
                  type="button"
                  onClick={handleTestOmbiWebhook}
                  disabled={testingOmbiWebhook}
                  className="rounded-lg bg-pink-500/20 border border-pink-500/30 px-4 py-2 text-xs font-semibold text-pink-300 hover:bg-pink-500/30 disabled:opacity-50 shrink-0"
                >
                  {testingOmbiWebhook ? 'Simulating...' : 'Simulate Kibble Request'}
                </button>
              </div>
              <p className="text-xs text-slate-400 mt-1.5">
                In Ombi, navigate to <strong>Settings &rarr; Notifications &rarr; Webhook</strong>, paste the URL above, and enable request notifications.
              </p>
            </div>

            {/* Ombi Requests List */}
            {ombiRequests.length > 0 && (
              <div className="mt-4 border-t border-slate-800/80 pt-3">
                <h3 className="text-xs font-bold uppercase tracking-wider text-slate-400 mb-2">Recent Kibble Orders (Ombi)</h3>
                <div className="space-y-2">
                  {ombiRequests.slice(0, 5).map((r) => (
                    <div key={r.id} className="flex items-center justify-between rounded-lg bg-slate-800/50 p-2.5 text-xs text-slate-300">
                      <div className="flex items-center space-x-2">
                        <span className="font-semibold text-slate-200">{r.title} {r.year ? `(${r.year})` : ''}</span>
                        <span className="rounded bg-pink-500/20 px-1.5 py-0.5 text-[10px] font-mono text-pink-300">{r.status}</span>
                        <span className="text-slate-400">ordered by {r.requested_by}</span>
                      </div>
                      <span className="text-slate-500 font-mono text-[10px]">{new Date(r.created_at).toLocaleTimeString()}</span>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        </div>

        <WebhookSecrets config={config} setConfig={setConfig} />
      </div>
    </>
  );
}
