import React, { useState } from 'react';
import { Check, Copy, KeyRound, RefreshCw, X } from 'lucide-react';
import type { AppConfig } from '../types';

/** The server sends saved secrets back as this mask; saving the mask keeps the stored value. */
const MASK = '••••••••';

type AppKey = 'sonarr' | 'radarr' | 'lidarr' | 'plex' | 'ombi' | 'overseerr' | 'jellyfin' | 'bazarr';

interface AppRow {
  key: AppKey;
  label: string;
  /** How the app sends the secret, in that app's own words. */
  how: React.ReactNode;
}

const ROWS: AppRow[] = [
  { key: 'sonarr', label: 'Sonarr (global)', how: <>Header <code>X-Webhook-Secret</code>. Settings → Arr Stack → <strong>Fix it</strong> adds it for you.</> },
  { key: 'radarr', label: 'Radarr (global)', how: <>Header <code>X-Webhook-Secret</code>. Settings → Arr Stack → <strong>Fix it</strong> adds it for you.</> },
  { key: 'lidarr', label: 'Lidarr (global)', how: <>Header <code>X-Webhook-Secret</code>. Settings → Arr Stack → <strong>Fix it</strong> adds it for you (in Lidarr the Headers list only shows with <strong>Show Advanced</strong>).</> },
  { key: 'plex', label: 'Plex', how: <>Plex can't send headers: add <code>?secret=&lt;secret&gt;</code> to the webhook address in Plex.</> },
  { key: 'ombi', label: 'Ombi', how: <>Ombi → Settings → Notifications → Webhook → <strong>Application Token</strong> (sent as <code>Access-Token</code>).</> },
  { key: 'overseerr', label: 'Overseerr / Jellyseerr', how: <>Settings → Notifications → Webhook → <strong>Authorization Header</strong>: paste the secret alone.</> },
  { key: 'jellyfin', label: 'Jellyfin', how: <>Webhook plugin → add a request header <code>X-Jellyfin-Secret</code>.</> },
  { key: 'bazarr', label: 'Bazarr', how: <>In the Apprise URL, add <code>?+X-Webhook-Secret=&lt;secret&gt;</code> (a <code>+</code> parameter becomes a header).</> },
];

/** 32 random bytes as URL-safe text: safe in headers and in Plex's query string. */
function generateSecret(): string {
  const bytes = new Uint8Array(32);
  crypto.getRandomValues(bytes);
  return btoa(String.fromCharCode(...bytes)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

function getSecret(config: AppConfig, key: AppKey): string {
  const section = (config as unknown as Record<string, { webhook_secret?: string | null } | undefined>)[key];
  return section?.webhook_secret ?? '';
}

interface Props {
  config: AppConfig;
  setConfig: (c: AppConfig) => void;
}

/**
 * One place to set the shared secret each app must send with its webhooks. Empty means Conduit
 * accepts that app's webhooks without one. Changes apply when Settings is saved.
 */
const WebhookSecrets: React.FC<Props> = ({ config, setConfig }) => {
  const [revealed, setRevealed] = useState<Partial<Record<AppKey, boolean>>>({});
  const [copied, setCopied] = useState<AppKey | null>(null);

  const update = (key: AppKey, value: string) => {
    const cfg = config as unknown as Record<string, Record<string, unknown> | undefined>;
    const section = { ...(cfg[key] ?? {}), webhook_secret: value === '' ? null : value };
    setConfig({ ...(config as unknown as Record<string, unknown>), [key]: section } as unknown as AppConfig);
  };

  const copy = async (key: AppKey, value: string) => {
    try {
      await navigator.clipboard.writeText(value);
      setCopied(key);
      setTimeout(() => setCopied(null), 2000);
    } catch {
      setRevealed((r) => ({ ...r, [key]: true }));
    }
  };

  return (
    <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
      <div className="flex items-center space-x-2.5 border-b border-slate-800 pb-3">
        <div className="rounded-lg bg-emerald-500/10 p-2 text-emerald-400 border border-emerald-500/20">
          <KeyRound className="h-5 w-5" />
        </div>
        <div>
          <h2 className="text-base font-bold text-slate-100">Webhook Secrets</h2>
          <p className="text-xs text-slate-400">
            A secret each app sends with its webhooks, so only that app can post events to Conduit. Leave one empty to
            accept that app's webhooks without a secret. Use a secret here, never an API token: an API token can change
            Conduit, a webhook secret can only deliver events. Save Settings, then put the same value in the app.
          </p>
        </div>
      </div>

      <div className="space-y-3">
        {ROWS.map(({ key, label, how }) => {
          const value = getSecret(config, key);
          const saved = value === MASK;
          const shown = revealed[key] && !saved;
          return (
            <div key={key} className="grid grid-cols-1 md:grid-cols-[11rem_1fr] gap-2 items-start">
              <div className="pt-1.5">
                <div className="text-sm font-semibold text-slate-200">{label}</div>
                <div className={`text-[10px] font-semibold uppercase tracking-wider ${value ? 'text-emerald-400' : 'text-slate-500'}`}>
                  {value ? (saved ? 'Set' : 'Not saved yet') : 'Not required'}
                </div>
              </div>
              <div className="space-y-1">
                <div className="flex items-center gap-2">
                  <input
                    type={shown ? 'text' : 'password'}
                    value={value}
                    autoComplete="off"
                    spellCheck={false}
                    placeholder="No secret: webhooks are accepted without one"
                    aria-label={`${label} webhook secret`}
                    // Typing over a saved (masked) secret replaces it; the mask itself is never kept.
                    onChange={(e) => update(key, saved ? e.target.value.split(MASK).join('') : e.target.value)}
                    className="flex-1 min-w-0 rounded-lg border border-slate-700 bg-slate-800 py-1.5 px-3 text-sm font-mono text-slate-200 focus:border-brand-500 focus:outline-none"
                  />
                  <button
                    type="button"
                    onClick={() => { update(key, generateSecret()); setRevealed((r) => ({ ...r, [key]: true })); }}
                    className="flex items-center space-x-1 rounded-lg bg-slate-800 border border-slate-700 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 shrink-0"
                    title="Make a new random secret"
                  >
                    <RefreshCw className="h-3.5 w-3.5" />
                    <span>Generate</span>
                  </button>
                  <button
                    type="button"
                    disabled={!value || saved}
                    onClick={() => copy(key, value)}
                    className="flex items-center space-x-1 rounded-lg bg-slate-800 border border-slate-700 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-40 shrink-0"
                    title={saved ? 'A saved secret is never shown again. Generate a new one to copy it.' : 'Copy'}
                  >
                    {copied === key ? <Check className="h-3.5 w-3.5 text-emerald-400" /> : <Copy className="h-3.5 w-3.5" />}
                    <span>{copied === key ? 'Copied' : 'Copy'}</span>
                  </button>
                  <button
                    type="button"
                    disabled={!value}
                    onClick={() => update(key, '')}
                    className="rounded-lg bg-slate-800 border border-slate-700 p-1.5 text-slate-400 hover:bg-slate-700 hover:text-rose-400 disabled:opacity-40 shrink-0"
                    title="Remove the secret"
                    aria-label={`Remove the ${label} webhook secret`}
                  >
                    <X className="h-4 w-4" />
                  </button>
                </div>
                <p className="text-[11px] text-slate-400 leading-relaxed">{how}</p>
              </div>
            </div>
          );
        })}
      </div>
      <p className="text-[11px] text-slate-500">
        A saved secret is never shown again. To change one, generate a new secret, save, and update the app. Zones have
        their own secret under Settings → Zones; a zone without one uses the global Sonarr/Radarr/Lidarr secret.
      </p>
    </div>
  );
};

export default WebhookSecrets;
