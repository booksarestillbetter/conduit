import {  Trash2 } from 'lucide-react';
import type { AppConfig } from '../../types';
import type { SettingsState } from './state';

/** Settings → the "tokens" tab. */
export default function TokensTab({ s, config }: { s: SettingsState; config: AppConfig }) {
  const {
    tokens,
    newTokenName,
    setNewTokenName,
    newTokenScope,
    setNewTokenScope,
    newRawToken,
    handleCreateToken,
    handleDeleteToken,
  } = s;
  return (
    <>
      <div className="max-w-3xl space-y-6">
        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
          <h2 className="text-base font-bold text-slate-200">Create Scoped API Token</h2>
          <p className="text-xs text-slate-400">
            Generate isolated API tokens for fetcher scripts, HomeAssistant, or remote sync nodes.
          </p>

          <div className="space-y-3">
            <input
              type="text"
              value={newTokenName}
              onChange={(e) => setNewTokenName(e.target.value)}
              placeholder="Token name (e.g. Fetcher-Hook, Copy2Queue Hook)"
              className="w-full rounded-xl border border-slate-700 bg-slate-800 py-2 px-4 text-sm text-slate-200 focus:border-brand-500 focus:outline-none"
            />

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              <label
                onClick={() => setNewTokenScope('fetcher')}
                className={`p-3 rounded-xl border cursor-pointer transition-colors ${
                  newTokenScope === 'fetcher'
                    ? 'border-indigo-500/80 bg-indigo-500/10 text-white'
                    : 'border-slate-800 bg-slate-950/40 text-slate-400 hover:border-slate-700'
                }`}
              >
                <div className="font-semibold text-xs text-indigo-300">📡 Fetcher / Inbound Only</div>
                <div className="text-[11px] text-slate-400 mt-1 leading-snug">
                  Can only classify files & notify downloads (fetcher hook)
                </div>
              </label>

              <label
                onClick={() => setNewTokenScope('read')}
                className={`p-3 rounded-xl border cursor-pointer transition-colors ${
                  newTokenScope === 'read'
                    ? 'border-sky-500/80 bg-sky-500/10 text-white'
                    : 'border-slate-800 bg-slate-950/40 text-slate-400 hover:border-slate-700'
                }`}
              >
                <div className="font-semibold text-xs text-sky-300">👁️ Read Only</div>
                <div className="text-[11px] text-slate-400 mt-1 leading-snug">
                  Telemetry, system health & status monitoring
                </div>
              </label>

              <label
                onClick={() => setNewTokenScope('*')}
                className={`p-3 rounded-xl border cursor-pointer transition-colors ${
                  newTokenScope === '*'
                    ? 'border-amber-500/80 bg-amber-500/10 text-white'
                    : 'border-slate-800 bg-slate-950/40 text-slate-400 hover:border-slate-700'
                }`}
              >
                <div className="font-semibold text-xs text-amber-300">⚡ Full Admin (*)</div>
                <div className="text-[11px] text-slate-400 mt-1 leading-snug">
                  Full read/write access to settings, users & controls
                </div>
              </label>
            </div>

            <div className="flex justify-end pt-2">
              <button
                onClick={handleCreateToken}
                className="rounded-xl bg-brand-600 px-5 py-2 text-sm font-semibold text-white hover:bg-brand-500 cursor-pointer"
              >
                Generate Scoped Token
              </button>
            </div>
          </div>

          {newRawToken && (
            <div className="rounded-xl bg-emerald-500/10 border border-emerald-500/30 p-4 space-y-2">
              <p className="text-xs font-semibold uppercase tracking-wider text-emerald-400">
                Save this token now — it will not be shown again:
              </p>
              <code className="block rounded-lg bg-slate-950 p-2.5 text-xs font-mono text-emerald-300 select-all break-all">
                {newRawToken}
              </code>
            </div>
          )}
        </div>

        <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
          <h2 className="text-base font-bold text-slate-200">Active API Tokens</h2>
          <div className="divide-y divide-slate-800">
            {tokens.length === 0 ? (
              <p className="text-sm text-slate-500 py-3">No active API tokens.</p>
            ) : (
              tokens.map((tok) => (
                <div key={tok.id} className="py-3 flex items-center justify-between">
                  <div>
                    <div className="font-semibold text-sm text-slate-200">{tok.name}</div>
                    <div className="text-xs text-slate-400 font-mono">
                      Created: {new Date(tok.created_at).toLocaleDateString()} &bull; Scopes: {tok.scopes.join(', ')}
                    </div>
                  </div>
                  <button
                    onClick={() => handleDeleteToken(tok.id)}
                    className="rounded-lg p-1.5 text-rose-400 hover:bg-rose-950/40 hover:text-rose-300"
                    title="Revoke Token"
                  >
                    <Trash2 className="h-4 w-4" />
                  </button>
                </div>
              ))
            )}
          </div>
        </div>
      </div>
    </>
  );
}
