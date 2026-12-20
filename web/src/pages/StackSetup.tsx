// web/src/pages/StackSetup.tsx
//
// The setup guide: walks a new (or existing) install through the rest of the stack after the
// admin account exists. Each step either is a small form of its own (name, finish) or shows the
// matching Settings tab in guided mode (`Settings guide={...}`), so there is one copy of every
// form. Every step can be skipped, and the guide can be reopened from Settings at any time.
import React, { useEffect, useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { Settings, SettingsTab } from './Settings';
import { fetchSettings, saveSettings } from '../services/api';
import { AppConfig } from '../types';

interface Step {
  id: string;
  label: string;
  title: string;
  intro: React.ReactNode;
  tab?: SettingsTab;
}

const STEPS: Step[] = [
  {
    id: 'basics',
    label: 'Name',
    title: 'Name this Conduit',
    intro: 'The name appears in the sidebar and the browser tab. You can change it later under Settings → System & Network.',
  },
  {
    id: 'fetchers',
    label: 'Fetchers',
    title: 'Add your download daemons',
    tab: 'nodes',
    intro: (
      <>
        Add each Transmission, qBittorrent, Deluge or Synapse daemon Conduit should watch. Use <strong>Add Node</strong>, pick the type, then
        fill in its address and login. Conduit shows every daemon's torrents in one list and manages free space on each.
      </>
    ),
  },
  {
    id: 'arr',
    label: 'Arr apps',
    title: 'Connect Sonarr, Radarr and Lidarr',
    tab: 'arr',
    intro: (
      <>
        Use <strong>Add Instance</strong> for each app, with its address and API key (in the app under Settings → General). Test the connection
        before saving. For a separate library, such as 4K, add its own Sonarr/Radarr to a new zone. Each instance shows the webhook address to
        paste into that app; the last step of this guide lists them all again.
      </>
    ),
  },
  {
    id: 'routing',
    label: 'Media routing',
    title: 'Route finished downloads to the right folder',
    tab: 'sync',
    intro: (
      <>
        When a download finishes, the fetcher runs a small script that asks Conduit where it belongs (TV, movie, music, 4K…) and copies it
        into that queue folder, where Sonarr/Radarr import it. Follow <strong>Connect a fetcher, step by step</strong> at the top of this
        page: it makes the script's key, gives you one command to paste, switches the script on in Transmission and checks that Sonarr and
        Radarr use the same folders. The queue folders and classification rules below already have sensible defaults.
      </>
    ),
  },
  {
    id: 'plex',
    label: 'Plex & Trakt',
    title: 'Link Plex (and optionally Trakt)',
    tab: 'plex_trakt',
    intro: (
      <>
        Link your Plex account to find your servers. Conduit then asks Plex to rescan a show or movie as soon as it is imported, renamed or
        deleted, so you can turn off Sonarr/Radarr's own Plex connection. Trakt is optional and keeps watched status in step across servers.
      </>
    ),
  },
  {
    id: 'notify',
    label: 'Notifications',
    title: 'Choose where notifications go',
    tab: 'notify',
    intro: 'Pick one or more places (Mattermost, Discord, Pushover, a generic webhook) for grab, import and problem notifications. Send a test message before moving on.',
  },
  {
    id: 'connect',
    label: 'Connect apps',
    title: 'Point your apps at Conduit',
    intro: 'Add these webhook addresses in each app so Conduit hears about grabs, imports, requests and playback. Apps you don\'t use can be ignored.',
  },
];

const inputCls =
  'w-full rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-sm text-slate-200 placeholder-slate-500 focus:border-brand-500 focus:outline-none focus:ring-1 focus:ring-brand-500';

const CopyField: React.FC<{ value: string }> = ({ value }) => {
  const [copied, setCopied] = useState(false);
  return (
    <div className="flex space-x-2">
      <input readOnly value={value} className={`${inputCls} font-mono text-xs`} aria-label="Webhook address" />
      <button
        type="button"
        onClick={() => {
          navigator.clipboard.writeText(value);
          setCopied(true);
          setTimeout(() => setCopied(false), 2000);
        }}
        className="rounded-lg border border-slate-700 px-3 text-slate-300 hover:bg-slate-800"
        title="Copy"
      >
        {copied ? <Check className="h-4 w-4 text-emerald-400" /> : <Copy className="h-4 w-4" />}
      </button>
    </div>
  );
};

interface Hook {
  app: string;
  scope?: string;
  url: string;
  where: React.ReactNode;
  secret?: string;
}

/** Every inbound webhook address, with where to paste it and the header to add if a secret is set. */
const webhooks = (config: AppConfig, origin: string): Hook[] => {
  const cfg = config as AppConfig & Record<string, { webhook_secret?: string } | undefined>;
  const arrWhere = (events: string) => (
    <>
      Settings → Connect → <strong>+</strong> → Webhook. Method POST. Turn on {events}.
    </>
  );
  const arrEvents: Record<string, string> = {
    sonarr: 'On Grab, On Import, On Upgrade, On Rename, On Series Add, On Series Delete, On Episode File Delete, On Health Issue and On Manual Interaction Required',
    radarr: 'On Grab, On Import, On Upgrade, On Rename, On Movie Added, On Movie Delete, On Movie File Delete, On Health Issue and On Manual Interaction Required',
    lidarr: 'On Grab, On Release Import, On Upgrade, On Rename, On Artist Add, On Health Issue',
  };
  const hooks: Hook[] = [];
  for (const app of ['sonarr', 'radarr', 'lidarr'] as const) {
    const label = app[0].toUpperCase() + app.slice(1);
    if (config[app]?.primary?.base_url) {
      hooks.push({ app: label, url: `${origin}/api/${app}/inbound`, where: arrWhere(arrEvents[app]), secret: config[app].webhook_secret ? `X-${label}-Secret` : undefined });
    }
    for (const zone of config.zones || []) {
      if (zone[app]?.base_url) {
        hooks.push({
          app: label,
          scope: zone.name || zone.id,
          url: `${origin}/api/${app}/inbound?zone=${encodeURIComponent(zone.id)}`,
          where: arrWhere(arrEvents[app]),
          secret: zone.webhook_secret ? `X-${label}-Secret` : undefined,
        });
      }
    }
  }
  if (!hooks.length) {
    hooks.push({ app: 'Sonarr', url: `${origin}/api/sonarr/inbound`, where: arrWhere(arrEvents.sonarr) });
    hooks.push({ app: 'Radarr', url: `${origin}/api/radarr/inbound`, where: arrWhere(arrEvents.radarr) });
  }
  hooks.push({
    app: 'Plex',
    url: `${origin}/api/plex/inbound`,
    where: (
      <>
        Plex Web → Settings → <strong>Webhooks</strong> → Add Webhook (needs Plex Pass). Used for playback and watched status.
      </>
    ),
  });
  hooks.push({ app: 'Ombi', url: `${origin}/api/ombi/inbound`, where: 'Settings → Notifications → Webhook. Turn on request notifications.', secret: cfg.ombi?.webhook_secret ? 'Access-Token' : undefined });
  hooks.push({ app: 'Overseerr / Jellyseerr', url: `${origin}/api/overseerr/inbound`, where: 'Settings → Notifications → Webhook. Keep the default JSON payload.', secret: cfg.overseerr?.webhook_secret ? 'X-Overseerr-Secret' : undefined });
  hooks.push({ app: 'Jellyfin', url: `${origin}/api/jellyfin/inbound`, where: 'Dashboard → Plugins → Webhook (install the Webhook plugin first) → Add Generic Destination.', secret: cfg.jellyfin?.webhook_secret ? 'X-Jellyfin-Secret' : undefined });
  hooks.push({ app: 'Bazarr', url: `${origin}/api/bazarr/inbound`, where: 'Settings → Notifications → add a JSON webhook (json://…) pointing at this address.', secret: cfg.bazarr?.webhook_secret ? 'X-Webhook-Secret' : undefined });
  return hooks;
};

const ConnectApps: React.FC<{ config: AppConfig | null }> = ({ config }) => {
  const origin = window.location.origin;
  const local = /\/\/(localhost|127\.|\[::1\])/.test(origin);
  if (!config) return <p className="text-sm text-slate-400">Loading…</p>;
  return (
    <div className="space-y-4">
      {local && (
        <div className="rounded-xl border border-amber-500/20 bg-amber-500/5 p-3 text-xs text-amber-200">
          You opened Conduit at <code>{origin}</code>. Other machines can't reach that address, so open Conduit by its network name or IP
          address and come back to this step to get addresses your apps can use.
        </div>
      )}
      {webhooks(config, origin).map((h) => (
        <div key={h.url} className="rounded-xl border border-slate-800 bg-slate-800/20 p-4 space-y-2">
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-semibold text-slate-200">
              {h.app}
              {h.scope && <span className="ml-2 rounded bg-slate-800 px-2 py-0.5 text-xs text-slate-400">zone: {h.scope}</span>}
            </h3>
          </div>
          <CopyField value={h.url} />
          <p className="text-xs text-slate-400">{h.where}</p>
          {h.secret && (
            <p className="text-xs text-slate-400">
              A webhook secret is set for this app: add a header named <code className="text-slate-300">{h.secret}</code> with the secret as its value.
            </p>
          )}
        </div>
      ))}
    </div>
  );
};

export const StackSetup: React.FC<{ onDone: () => void }> = ({ onDone }) => {
  const [index, setIndex] = useState(0);
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [name, setName] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const step = STEPS[index];
  const next = () => (index + 1 < STEPS.length ? setIndex(index + 1) : onDone());
  const back = index > 0 ? () => setIndex(index - 1) : undefined;

  // Settings tabs load and save on their own; the steps of our own need a fresh copy.
  useEffect(() => {
    if (step.tab) return;
    fetchSettings()
      .then((c) => {
        setConfig(c);
        setName(c.system.dashboard_title || 'Conduit');
      })
      .catch((e) => setError(e.message || 'Could not load the settings'));
  }, [step.tab, index]);

  const saveName = async () => {
    if (!config) return;
    setSaving(true);
    setError('');
    try {
      await saveSettings({ ...config, system: { ...config.system, dashboard_title: name.trim() || 'Conduit' } });
      window.dispatchEvent(new Event('settings-saved'));
      next();
    } catch (e: any) {
      setError(e.message || 'Saving failed');
    } finally {
      setSaving(false);
    }
  };

  const btn = 'rounded-lg px-4 py-2 text-sm font-semibold';
  return (
    <div className="flex-1 overflow-auto p-8 space-y-6">
      <div>
        <h1 className="text-2xl font-bold text-slate-100">Set up your stack</h1>
        <p className="text-sm text-slate-400 mt-1">Every step can be skipped and changed later in Settings.</p>
      </div>

      <ol className="flex flex-wrap gap-2" aria-label="Setup steps">
        {STEPS.map((s, i) => (
          <li key={s.id}>
            <button
              type="button"
              onClick={() => setIndex(i)}
              aria-current={i === index ? 'step' : undefined}
              className={`flex items-center space-x-2 rounded-lg px-3 py-1.5 text-xs font-semibold ${
                i === index ? 'bg-brand-600 text-white' : i < index ? 'bg-slate-800 text-slate-300' : 'text-slate-500 hover:bg-slate-800'
              }`}
            >
              <span className="flex h-5 w-5 items-center justify-center rounded-full bg-black/20">{i < index ? <Check className="h-3 w-3" /> : i + 1}</span>
              <span>{s.label}</span>
            </button>
          </li>
        ))}
      </ol>

      <div className="rounded-xl border border-brand-500/20 bg-brand-500/5 p-4">
        <h2 className="text-lg font-bold text-slate-100">{step.title}</h2>
        <p className="mt-1 text-sm text-slate-300 leading-relaxed">{step.intro}</p>
      </div>

      {error && <div className="rounded-xl bg-rose-500/10 border border-rose-500/20 p-3 text-sm text-rose-400">{error}</div>}

      {step.tab ? (
        <Settings key={step.id} guide={{ tab: step.tab, onBack: back, onNext: next }} />
      ) : (
        <>
          {step.id === 'basics' && (
            <div className="max-w-md">
              <label htmlFor="setup-name" className="block text-xs font-semibold text-slate-400 mb-1">Name</label>
              <input id="setup-name" value={name} onChange={(e) => setName(e.target.value)} placeholder="Conduit" className={inputCls} />
            </div>
          )}
          {step.id === 'connect' && <ConnectApps config={config} />}

          <div className="flex items-center justify-between rounded-xl border border-slate-800 bg-slate-900/95 p-3">
            <button type="button" onClick={back} disabled={!back} className={`${btn} text-slate-400 hover:bg-slate-800 disabled:invisible`}>
              Back
            </button>
            <div className="flex items-center space-x-2">
              {step.id === 'basics' && (
                <button type="button" onClick={next} className={`${btn} text-slate-400 hover:bg-slate-800`}>
                  Skip
                </button>
              )}
              <button
                type="button"
                disabled={saving || (step.id === 'basics' && !config)}
                onClick={step.id === 'basics' ? saveName : next}
                className={`${btn} bg-brand-600 text-white hover:bg-brand-500 disabled:opacity-50`}
              >
                {step.id === 'basics' ? (saving ? 'Saving…' : 'Save & continue') : index + 1 === STEPS.length ? 'Finish' : 'Continue'}
              </button>
            </div>
          </div>
        </>
      )}
    </div>
  );
};
