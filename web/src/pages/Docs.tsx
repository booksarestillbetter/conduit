// web/src/pages/Docs.tsx
import React, { useState } from 'react';
import { 
  BookOpen, Tv, Film, RotateCcw, HardDrive, FolderSync, 
  Tv2, KeyRound, Shield, Check, Copy, AlertTriangle, ArrowRight, Zap, Download,
} from 'lucide-react';

export const Docs: React.FC = () => {
  const [activeSection, setActiveSection] = useState<
    'overview' | 'arr' | 'replacer' | 'space' | 'sync' | 'plex_trakt' | 'security' | 'dlclient'
  >('overview');
  const [copiedUrl, setCopiedUrl] = useState<string | null>(null);

  const copyToClipboard = (text: string, id: string) => {
    navigator.clipboard.writeText(text);
    setCopiedUrl(id);
    setTimeout(() => setCopiedUrl(null), 2000);
  };

  const origin = window.location.origin;
  const sonarrWebhookUrl = `${origin}/api/sonarr/inbound`;
  const radarrWebhookUrl = `${origin}/api/radarr/inbound`;
  const lidarrWebhookUrl = `${origin}/api/lidarr/inbound`;

  const sections = [
    { id: 'overview', label: '1. Architecture & Overview', icon: BookOpen },
    { id: 'arr', label: '2. Arr Apps, Webhooks & Zones', icon: Tv },
    { id: 'replacer', label: '3. MediaReplacer & Auto Re-Search', icon: RotateCcw },
    { id: 'space', label: '4. Space Management & Scoring', icon: HardDrive },
    { id: 'sync', label: '5. File Sync & Staging Queues', icon: FolderSync },
    { id: 'plex_trakt', label: '6. Plex & Trakt Sync', icon: Tv2 },
    { id: 'security', label: '7. Encrypted Vault & Security', icon: Shield },
    { id: 'dlclient', label: '8. Conduit as Download Client', icon: Download },
  ];

  return (
    <div className="flex-1 flex overflow-hidden bg-slate-950 text-slate-100">
      {/* Table of Contents Sidebar */}
      <aside className="w-64 border-r border-slate-800/80 bg-slate-900/40 p-6 flex flex-col space-y-2 overflow-y-auto">
        <div className="flex items-center space-x-2 text-brand-400 mb-4 px-2">
          <BookOpen className="h-5 w-5" />
          <span className="font-bold text-sm tracking-wide uppercase">Conduit Manual</span>
        </div>

        {sections.map((sec) => {
          const Icon = sec.icon;
          const isActive = activeSection === sec.id;
          return (
            <button
              key={sec.id}
              onClick={() => setActiveSection(sec.id as any)}
              className={`flex items-center space-x-3 rounded-xl px-3 py-2.5 text-xs font-semibold transition-all text-left ${
                isActive
                  ? 'bg-brand-600/20 text-brand-300 border border-brand-500/30'
                  : 'text-slate-400 hover:bg-slate-800/60 hover:text-slate-200'
              }`}
            >
              <Icon className={`h-4 w-4 shrink-0 ${isActive ? 'text-brand-400' : 'text-slate-500'}`} />
              <span className="truncate">{sec.label}</span>
            </button>
          );
        })}
      </aside>

      {/* Main Documentation Content */}
      <main className="flex-1 overflow-y-auto p-8 lg:p-12 space-y-8 max-w-5xl">
        {/* 1. Architecture & Overview */}
        {activeSection === 'overview' && (
          <section className="space-y-6">
            <div>
              <span className="text-xs font-bold text-brand-400 uppercase tracking-wider">Getting Started</span>
              <h1 className="text-3xl font-extrabold text-slate-100 mt-1">Conduit System Architecture</h1>
              <p className="text-sm text-slate-400 mt-2 leading-relaxed">
                Conduit is a unified high-performance media orchestrator and BitTorrent swarm commander written in Rust. It coordinates multi-daemon seedboxes (Synapse, Transmission, qBittorrent, Deluge), automated media lifecycle pipelines, file staging queues, and metadata synchronization across your ecosystem.
              </p>
            </div>

            <div className="rounded-2xl border border-brand-500/20 bg-brand-500/5 p-5 space-y-2">
              <h3 className="text-base font-bold text-slate-200">Setting Up</h3>
              <p className="text-sm text-slate-400 leading-relaxed">
                On first launch Conduit asks for the admin account, then opens the <strong>setup guide</strong>: name, fetcher daemons, Sonarr/Radarr/Lidarr,
                media routing and the done-hook script, Plex &amp; Trakt, notifications, and finally every webhook address to paste into your other apps
                (with where the setting lives and the header to add if you use a webhook secret). Every step can be skipped. Reopen it any time with
                <strong> Setup guide</strong> at the top of Settings — open Conduit by its network name or IP first so the listed addresses work from other machines.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-base font-bold text-slate-200 flex items-center space-x-2">
                <span>Core Subsystems</span>
              </h3>
              <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                <div className="rounded-xl border border-slate-800/80 bg-slate-950/60 p-4 space-y-2">
                  <span className="text-xs font-bold text-sky-400">Multi-Daemon Fetcher Pool</span>
                  <p className="text-xs text-slate-400 leading-relaxed">
                    Maintains persistent connections to unlimited Synapse, Transmission, qBittorrent, and Deluge seedboxes/instances, pooling torrents into unified compound IDs (<code className="text-sky-300">node:id</code>).
                  </p>
                </div>
                <div className="rounded-xl border border-slate-800/80 bg-slate-950/60 p-4 space-y-2">
                  <span className="text-xs font-bold text-emerald-400">MediaReplacer Engine</span>
                  <p className="text-xs text-slate-400 leading-relaxed">
                    Tracks grabs from Sonarr & Radarr. When a torrent is unregistered or deleted on a tracker, Conduit removes it and its downloaded data from the fetcher and asks Sonarr/Radarr to search for a replacement. It never deletes library files.
                  </p>
                </div>
                <div className="rounded-xl border border-slate-800/80 bg-slate-950/60 p-4 space-y-2">
                  <span className="text-xs font-bold text-purple-400">Space Management & Auto-Purge</span>
                  <p className="text-xs text-slate-400 leading-relaxed">
                    Monitors disk headroom across nodes. When free storage falls below threshold, it purges qualifying torrents based on multi-factor ratio, age, and seeder metrics.
                  </p>
                </div>
                <div className="rounded-xl border border-slate-800/80 bg-slate-950/60 p-4 space-y-2">
                  <span className="text-xs font-bold text-amber-400">File Staging & Queue Hardlinker</span>
                  <p className="text-xs text-slate-400 leading-relaxed">
                    Processes incoming staging directories (<code className="text-amber-300">tv_pre</code>, <code className="text-amber-300">movie_pre</code>), creates instant hardlinks (<code className="text-amber-300">cp -al</code>) into post queues, and prunes stale folders.
                  </p>
                </div>
              </div>
            </div>
          </section>
        )}

        {/* 2. Sonarr & Radarr Webhooks & Centralized Notification Hub */}
        {activeSection === 'arr' && (
          <section className="space-y-6">
            <div>
              <span className="text-xs font-bold text-sky-400 uppercase tracking-wider">Integration & Notification Hub</span>
              <h1 className="text-3xl font-extrabold text-slate-100 mt-1">Sonarr, Radarr &amp; Lidarr</h1>
              <p className="text-sm text-slate-400 mt-2 leading-relaxed">
                Connect your Sonarr, Radarr and Lidarr instances directly to Conduit. Conduit bridges release grabs, fetcher downloads, staging queues, and library imports into a unified timeline—and acts as the <strong>Single Source of Truth</strong> for all your Mattermost and Discord notifications.
              </p>
            </div>

            <div className="rounded-2xl border border-brand-500/30 bg-brand-950/20 p-5 text-xs text-slate-200 space-y-2">
              <div className="flex items-center space-x-2 text-brand-400 font-bold">
                <Zap className="h-4 w-4" />
                <span>Consolidated Notification Architecture</span>
              </div>
              <p className="text-slate-300">
                You can <strong>turn off Mattermost/Discord/Email notifications inside Sonarr, Radarr, and fetcher daemons</strong>. Once connected to Conduit, all events across your entire cluster are deduplicated, enriched with node & ratio telemetry, and dispatched through Conduit's notification engine.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Step 1: Get Inbound Webhook Endpoints</h3>

              <div className="space-y-3">
                <div>
                  <label className="block text-xs font-semibold text-sky-400 mb-1">Sonarr Inbound Webhook URL</label>
                  <div className="flex items-center space-x-2">
                    <input
                      type="text"
                      readOnly
                      value={sonarrWebhookUrl}
                      className="flex-1 rounded-lg border border-slate-700 bg-slate-950 py-2 px-3 text-xs font-mono text-slate-300 select-all"
                    />
                    <button
                      onClick={() => copyToClipboard(sonarrWebhookUrl, 'sonarr')}
                      className="flex items-center space-x-1 rounded-lg bg-sky-600 px-3 py-2 text-xs font-semibold text-white hover:bg-sky-500"
                    >
                      {copiedUrl === 'sonarr' ? <Check className="h-3.5 w-3.5" /> : <Copy className="h-3.5 w-3.5" />}
                      <span>{copiedUrl === 'sonarr' ? 'Copied' : 'Copy'}</span>
                    </button>
                  </div>
                </div>

                <div>
                  <label className="block text-xs font-semibold text-amber-400 mb-1">Radarr Inbound Webhook URL</label>
                  <div className="flex items-center space-x-2">
                    <input
                      type="text"
                      readOnly
                      value={radarrWebhookUrl}
                      className="flex-1 rounded-lg border border-slate-700 bg-slate-950 py-2 px-3 text-xs font-mono text-slate-300 select-all"
                    />
                    <button
                      onClick={() => copyToClipboard(radarrWebhookUrl, 'radarr')}
                      className="flex items-center space-x-1 rounded-lg bg-amber-600 px-3 py-2 text-xs font-semibold text-white hover:bg-amber-500"
                    >
                      {copiedUrl === 'radarr' ? <Check className="h-3.5 w-3.5" /> : <Copy className="h-3.5 w-3.5" />}
                      <span>{copiedUrl === 'radarr' ? 'Copied' : 'Copy'}</span>
                    </button>
                  </div>
                </div>

                <div>
                  <label className="block text-xs font-semibold text-emerald-400 mb-1">Lidarr Inbound Webhook URL</label>
                  <div className="flex items-center space-x-2">
                    <input
                      type="text"
                      readOnly
                      value={lidarrWebhookUrl}
                      className="flex-1 rounded-lg border border-slate-700 bg-slate-950 py-2 px-3 text-xs font-mono text-slate-300 select-all"
                    />
                    <button
                      onClick={() => copyToClipboard(lidarrWebhookUrl, 'lidarr')}
                      className="flex items-center space-x-1 rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500"
                    >
                      {copiedUrl === 'lidarr' ? <Check className="h-3.5 w-3.5" /> : <Copy className="h-3.5 w-3.5" />}
                      <span>{copiedUrl === 'lidarr' ? 'Copied' : 'Copy'}</span>
                    </button>
                  </div>
                </div>
              </div>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Step 2: Add the Webhook in Each App</h3>
              <p className="text-xs text-slate-300 leading-relaxed">
                Quickest way: add the instance (Step 3), then click <strong className="text-brand-400">Set it up</strong> next to it in <strong className="text-brand-400">Settings &rarr; Arr Stack</strong>. Conduit writes the webhook into the app for you and shows whether events are arriving. To do it by hand:
              </p>
              <ol className="list-decimal list-inside space-y-2 text-xs text-slate-300 leading-relaxed">
                <li>In Sonarr, Radarr or Lidarr, go to <strong className="text-slate-100">Settings &rarr; Connect</strong>.</li>
                <li>Click the <strong className="text-slate-100">+ (Add)</strong> button and select <strong className="text-slate-100">Webhook</strong>.</li>
                <li>Set Name to <strong className="text-brand-400">Conduit Media Hub</strong>.</li>
                <li>Paste the respective URL from above into the <strong className="text-slate-100">URL</strong> field.</li>
                <li>Set Method to <strong className="text-slate-100">POST</strong>.</li>
                <li>Check the following event triggers:
                  <ul className="list-disc list-inside ml-4 mt-1 space-y-1 text-slate-400">
                    <li><strong className="text-emerald-400">On Grab</strong> (Records release & links torrent hash to TV/Movie ID)</li>
                    <li><strong className="text-emerald-400">On Download / On Import</strong> (Marks file as imported & refreshes Plex)</li>
                    <li><strong className="text-emerald-400">On Upgrade</strong></li>
                    <li><strong className="text-emerald-400">On File Delete</strong></li>
                  </ul>
                </li>
                <li>Click <strong className="text-slate-100">Save</strong>.</li>
              </ol>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Step 3: Add Your Instances</h3>
              <p className="text-xs text-slate-300 leading-relaxed">
                Navigate to <strong className="text-brand-400">Conduit Settings &rarr; Arr Stack</strong>, click <strong>Add Instance</strong>, choose the app and whether it is global or belongs to a zone, then enter its URL (e.g. <code className="text-sky-300">http://192.168.1.100:8989</code>) and API Key.
              </p>
              <p className="text-xs text-slate-300 leading-relaxed">
                <strong>Zones</strong> are separate stacks, such as a 4K library: each can have its own Sonarr, Radarr and Lidarr, Plex servers and fetchers. There is one global instance of each app plus at most one per zone. A zone instance's webhook address ends in <code className="text-sky-300">?zone=&lt;id&gt;</code>. Any instance can copy its library to another with <strong>Copy this library to</strong>.
              </p>
              <p className="text-xs text-slate-300 leading-relaxed">
                Each instance also has a <strong>Download client</strong> panel, so the app can send its downloads through Conduit. See section 8.
              </p>
              <div className="rounded-xl bg-amber-500/10 border border-amber-500/20 p-3 text-xs text-amber-300 flex items-start space-x-2">
                <AlertTriangle className="h-4 w-4 shrink-0 mt-0.5" />
                <span>
                  <strong>What if no instance is configured?</strong> Conduit will still clean up dead torrents according to your rules and record the event in the System Audit Log, but automated re-search triggers will be safely skipped.
                </span>
              </div>
            </div>
          </section>
        )}

        {/* 3. MediaReplacer & Auto Re-Search */}
        {activeSection === 'replacer' && (
          <section className="space-y-6">
            <div>
              <span className="text-xs font-bold text-emerald-400 uppercase tracking-wider">Automation Pipeline</span>
              <h1 className="text-3xl font-extrabold text-slate-100 mt-1">MediaReplacer & Error Pipeline</h1>
              <p className="text-sm text-slate-400 mt-2 leading-relaxed">
                How Conduit detects unregistered, deleted, or trumped torrents and triggers instant automated re-search in Sonarr/Radarr.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Lifecycle Sequence</h3>
              <div className="space-y-4 text-xs">
                <div className="flex items-start space-x-3 p-3 rounded-xl bg-slate-950/60 border border-slate-800">
                  <div className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-sky-500/20 text-sky-400 font-bold text-xs">1</div>
                  <div>
                    <h4 className="font-bold text-slate-200">Grab Recorded</h4>
                    <p className="text-slate-400 mt-0.5">Sonarr/Radarr sends <code className="text-sky-300">On Grab</code> webhook with torrent infohash, release title, and series/episode/movie ID. Conduit records it in the SQLCipher database: it updates the record for the same release or episode if there is one, takes over a show- or movie-level record (such as an Ombi request) of the same app, and otherwise creates a new record. Records are never shared between Sonarr and Radarr, or between zones.</p>
                  </div>
                </div>

                <div className="flex items-start space-x-3 p-3 rounded-xl bg-slate-950/60 border border-slate-800">
                  <div className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-amber-500/20 text-amber-400 font-bold text-xs">2</div>
                  <div>
                    <h4 className="font-bold text-slate-200">Tracker Error Detection</h4>
                    <p className="text-slate-400 mt-0.5">Conduit's background poller inspects tracker error strings against your customizable regular expression (<code className="text-amber-300">(?i)unregistered|torrent deleted|torrent not found|…</code>).</p>
                  </div>
                </div>

                <div className="flex items-start space-x-3 p-3 rounded-xl bg-slate-950/60 border border-slate-800">
                  <div className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-purple-500/20 text-purple-400 font-bold text-xs">3</div>
                  <div>
                    <h4 className="font-bold text-slate-200">Dead Torrent Blocklisted & Removed</h4>
                    <p className="text-slate-400 mt-0.5">The release is blocklisted in the Arr app so it isn't grabbed again. The dead download and its data are removed from the fetcher node only (never from your media library; Sonarr/Radarr replace the library file when the new download imports), and an alert is sent to your Mattermost/Discord channels. Conduit removes at most 10 an hour from each fetcher. It leaves them all in place while more than half of a tracker's torrents, or more than 5% of a fetcher's, are unregistered at once, because then the tracker is probably at fault. The bell tells you when that happens.</p>
                  </div>
                </div>

                <div className="flex items-start space-x-3 p-3 rounded-xl bg-slate-950/60 border border-slate-800">
                  <div className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-emerald-500/20 text-emerald-400 font-bold text-xs">4</div>
                  <div>
                    <h4 className="font-bold text-slate-200">Automated Re-Search Command</h4>
                    <p className="text-slate-400 mt-0.5">Conduit sends an API command to the Sonarr/Radarr instance the grab came from (the global one, or the zone's own):
                      <br /><code className="text-emerald-300">POST /api/v3/command &#123; name: "EpisodeSearch", episodeIds: [...] &#125;</code> (Sonarr; <code className="text-emerald-300">SeasonSearch</code> for a season pack, never the whole series). In a finished season nothing is searched if you have every episode; if some are missing, Sonarr gets those, or a season pack when no indexer has them any more
                      <br /><code className="text-emerald-300">POST /api/v3/command &#123; name: "MoviesSearch", movieIds: [...] &#125;</code> (Radarr)
                    </p>
                  </div>
                </div>
              </div>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3 text-xs text-slate-400">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Interactive Release Search</h3>
              <p>Open an item in the Pipeline and choose <strong className="text-slate-200">Interactive Release Search</strong> to see what your indexers offer and grab a specific release. Conduit asks the item's own Sonarr/Radarr/Lidarr instance and always names exactly what to search for, because these apps answer a vague request with their recent RSS feed (releases for everything).</p>
              <ul className="list-disc pl-5 space-y-1">
                <li>Movies are found in Radarr by TMDB ID, and shows in Sonarr by TVDB ID, when the stored Arr ID doesn't match (IDs are numbered per instance).</li>
                <li>An item for one episode searches that episode; otherwise Conduit searches its season, or shows the series' seasons to pick from, since Sonarr searches one season at a time.</li>
                <li>If the movie or show isn't in Sonarr/Radarr yet, add it there first.</li>
              </ul>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3 text-xs text-slate-400">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">When Something Is Down</h3>
              <p><strong className="text-slate-200">Dashboard → Swarm & Health → Platform Health</strong> shows each background engine's state and latest error. The same problems are written to the <strong className="text-slate-200">System Log</strong> (filter: Errors &amp; Warnings Only) when they start, change and clear, and again every 6 hours while they last. A fetcher or app that can't be reached is also listed behind the bell at the top right until it's back.</p>
              <p>Errors name the app, the instance and its zone and say what failed. For example, <code className="text-rose-300">connection refused</code> means nothing is listening at that address (the app isn't running or the port is wrong), a timeout points to an overloaded app or a firewall, and a host-name error means the address can't be looked up. To stop alerts for an app you no longer use, remove its instance in <strong className="text-slate-200">Settings → Arr Stack</strong>.</p>
            </div>
          </section>
        )}

        {/* 4. Space Management & Scoring */}
        {activeSection === 'space' && (
          <section className="space-y-6">
            <div>
              <span className="text-xs font-bold text-purple-400 uppercase tracking-wider">Disk Headroom Maintenance</span>
              <h1 className="text-3xl font-extrabold text-slate-100 mt-1">Space Management & Multi-Factor Scoring</h1>
              <p className="text-sm text-slate-400 mt-2 leading-relaxed">
                Conduit continuously safeguards disk headroom across all connected fetcher daemons.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Which Torrents Are Removed</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                When a node's free space drops below <strong className="text-slate-100">Global Min Free Space (GB)</strong>, Conduit removes finished torrents until it is back above the minimum, and no more. The goal is to keep everything seeding for as long as possible.
              </p>

              <div className="grid grid-cols-1 md:grid-cols-3 gap-3 text-xs">
                <div className="p-3 rounded-xl bg-slate-950/80 border border-slate-800">
                  <span className="font-bold text-emerald-400">1. Protected while young</span>
                  <p className="text-slate-400 mt-1">Torrents that have seeded for less than <strong className="text-slate-200">Minimum Seed Time (Days)</strong> (14 by default) are never removed. Seed time is time actually spent seeding, where the client reports it.</p>
                </div>
                <div className="p-3 rounded-xl bg-slate-950/80 border border-slate-800">
                  <span className="font-bold text-amber-400">2. Optional ratio floor</span>
                  <p className="text-slate-400 mt-1">Torrents below <strong className="text-slate-200">Minimum Ratio</strong> are never removed. 0 turns this off.</p>
                </div>
                <div className="p-3 rounded-xl bg-slate-950/80 border border-slate-800">
                  <span className="font-bold text-sky-400">3. Most-seeded first</span>
                  <p className="text-slate-400 mt-1">The rest are ranked by seed time and ratio together, so a torrent goes first only when it is high on both. A long-seeded torrent that never uploaded, or a popular one that just finished, stays near the back.</p>
                </div>
              </div>

              <div className="p-4 rounded-xl bg-slate-950/80 border border-slate-800 text-xs text-slate-400 space-y-2">
                <p><strong className="text-slate-200">Shared drives:</strong> fetchers that report the same storage are treated as one pool and purged once, instead of each removing torrents for the same shortage. A torrent is skipped when another one on the same storage has the same name, since they may share files.</p>
                <p><strong className="text-slate-200">Safety cap:</strong> at most <strong className="text-slate-200">Max Purges Per Cycle</strong> torrents are removed per check.</p>
                <p><strong className="text-slate-200">Library files are never touched:</strong> a purge removes the torrent and its data from the fetcher only.</p>
              </div>
            </div>
          </section>
        )}

        {/* 5. File Sync & Staging Queues */}
        {activeSection === 'sync' && (
          <section className="space-y-6">
            <div>
              <span className="text-xs font-bold text-amber-400 uppercase tracking-wider">Storage Automation & Hooks</span>
              <h1 className="text-3xl font-extrabold text-slate-100 mt-1">Fetcher Staging & Conduit Intake Hook</h1>
              <p className="text-sm text-slate-400 mt-2 leading-relaxed">
                Automate high-speed hardlink synchronization from fetcher nodes into your Arr queue folders using Conduit's centralized classifier and notification hooks.
              </p>
            </div>

            <div className="rounded-2xl border border-brand-500/30 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">The quick way: Connect a fetcher, step by step</h3>
              <p className="text-xs text-slate-300 leading-relaxed">
                Settings → Node Media Routing starts with a checklist for each fetcher. Every step checks itself and turns green when it works:
              </p>
              <ol className="list-decimal list-inside space-y-1 text-xs text-slate-400">
                <li>Conduit can reach the fetcher.</li>
                <li><strong className="text-slate-200">Make a key for the script</strong>: a token that can only ask where downloads go and report back.</li>
                <li>Copy one command and paste it on the computer that runs Docker. It puts the script in the fetcher's <code>/config</code> folder and runs its self-check as the fetcher's user (<code>abc</code> in the linuxserver image).</li>
                <li>The self-check shows which queue folders the script can write to. A ✗ usually means the container is missing a volume.</li>
                <li><strong className="text-slate-200">Turn it on</strong>: Conduit changes the setting in the fetcher for you: Transmission's done-script, qBittorrent's "run external program on torrent finished", or Deluge's Execute plugin.</li>
                <li>Conduit reads each Sonarr/Radarr Torrent Blackhole client and checks its folders against the queue folders and the fetcher's watch folder (Transmission only). The self-check leaves a tiny hidden <code>.conduit-mark-…</code> file in those folders, and Conduit asks Sonarr/Radarr whether they see it, so a folder mounted under different names in each container still counts as the same folder.</li>
                <li>Pick a finished download to see where it would go (nothing is copied).</li>
                <li>After the next download finishes, the checklist shows what the script did. Copy failures also go to the System Log.</li>
              </ol>
              <p className="text-xs text-slate-500">You can run <code>conduit-fetch-hook.sh --check</code> inside the fetcher at any time to repeat the self-check.</p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Fetcher Post-Download Hook (`conduit-fetch-hook`)</h3>
              <p className="text-xs text-slate-300 leading-relaxed">
                Fetcher nodes execute <code className="text-amber-300">conduit-fetch-hook.sh</code> (or <code className="text-amber-300">conduit-fetch-hook.py</code> / <code className="text-amber-300">conduit-fetch-hook.pl</code>) automatically upon completing a torrent. The script queries Conduit's <code className="text-sky-300">/api/sync/classify</code> endpoint, determines whether the release is Music, HD, 4K/UHD, Movie, or TV based on rules and grab history, hardlinks it to the queue directory, and reports back to Conduit.
              </p>

              <div className="rounded-xl bg-slate-950/80 border border-slate-800 p-4 space-y-2 text-xs">
                <span className="font-semibold text-slate-200">Transmission settings.json Configuration Example:</span>
                <pre className="p-3 rounded-lg bg-slate-900 text-slate-200 font-mono text-[11px] overflow-x-auto border border-slate-800">
{`"script-torrent-done-enabled": true,
"script-torrent-done-filename": "/config/conduit-fetch-hook.sh"`}
                </pre>
              </div>

              <p className="text-xs text-slate-400 leading-relaxed">
                By hand in qBittorrent, run it as <code>/config/conduit-fetch-hook.sh &quot;%N&quot; &quot;%K&quot; &quot;%D&quot; &quot;%T&quot; &quot;%F&quot;</code>; the path alone isn't enough. In Deluge, add the script's path to the Execute plugin for
                &quot;Torrent Complete&quot; and restart Deluge. Synapse needs no script: turn on <code>[lifecycle.instructions]</code> in its config file.
              </p>

              <div className="space-y-2 text-xs text-slate-300">
                <span className="font-semibold text-slate-200">Supported Environment Variables:</span>
                <ul className="list-disc list-inside space-y-1 text-slate-400 font-mono text-[11px]">
                  <li><code>CONDUIT_URL</code>: Base URL for Conduit (default: <code>http://127.0.0.1:4242</code>)</li>
                  <li><code>CONDUIT_API_KEY</code>: Optional API token for secured clusters (e.g. <code>cnd_...</code>)</li>
                  <li><code>CONDUIT_NODE_NAME</code>: Explicit node identifier (e.g. <code>main - general</code>)</li>
                  <li><code>CONDUIT_INSECURE</code>: Skip the certificate check (self-signed Conduit on a trusted network only)</li>
                  <li><code>CONDUIT_DEBUG</code>: Enable verbose debugging</li>
                </ul>
              </div>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Continuous Queue Cleaner Engine</h3>
              <p className="text-xs text-slate-300 leading-relaxed">
                Conduit's background <strong className="text-slate-100">FileSync Engine</strong> deletes files older than <strong className="text-amber-400">Clean Queue Days</strong> from each node's staging (<code className="text-amber-300">_pre</code>) folders, then the folders left empty. Hidden files are left alone. It doesn't clean the Arr queue folders.
              </p>
            </div>
          </section>
        )}

        {/* 6. Plex & Trakt Sync */}
        {activeSection === 'plex_trakt' && (
          <section className="space-y-6">
            <div>
              <span className="text-xs font-bold text-rose-400 uppercase tracking-wider">Ecosystem Synchronization</span>
              <h1 className="text-3xl font-extrabold text-slate-100 mt-1">Plex & Trakt Watch Sync</h1>
              <p className="text-sm text-slate-400 mt-2 leading-relaxed">
                Connect multiple Plex Media Servers and Trakt.tv accounts for automated metadata refresh and watch scrobbling.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Features</h3>
              <div className="space-y-3 text-xs text-slate-300">
                <div className="p-3 rounded-xl bg-slate-950/60 border border-slate-800 space-y-1">
                  <strong className="text-slate-100">Multi-Plex Server Refresh:</strong> When Sonarr or Radarr reports an import, rename or delete, Conduit asks Plex to scan just that show's or movie's folder. A zone's instances update only that zone's servers. You can also refresh whole libraries on demand.
                </div>
                <div className="p-3 rounded-xl bg-slate-950/60 border border-slate-800 space-y-1">
                  <strong className="text-slate-100">Trakt:</strong> Movies and episodes the Plex server's owner finishes are added to their Trakt history; other users' plays are ignored. Watched status can also be copied between your Plex servers, with Trakt as the hub.
                </div>
              </div>
            </div>
          </section>
        )}

        {/* 7. Encrypted Vault & Security */}
        {activeSection === 'security' && (
          <section className="space-y-6">
            <div>
              <span className="text-xs font-bold text-emerald-400 uppercase tracking-wider">Cryptography & Protection</span>
              <h1 className="text-3xl font-extrabold text-slate-100 mt-1">Encrypted Database & Vault</h1>
              <p className="text-sm text-slate-400 mt-2 leading-relaxed">
                Conduit protects your credentials, API keys, and session data with enterprise-grade encryption.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Security Architecture</h3>
              <ul className="list-disc list-inside space-y-2 text-xs text-slate-300 leading-relaxed">
                <li><strong className="text-emerald-400">SQLCipher Database:</strong> The entire SQLite database (<code className="text-slate-200">data/db.sqlite</code>) is encrypted at rest with SQLCipher's AES-256.</li>
                <li><strong className="text-emerald-400">Encrypted Vault Exports:</strong> Configuration backups are encrypted using Argon2id key derivation + AES-256-GCM.</li>
                <li><strong className="text-emerald-400">Live Database Rekeying:</strong> Rotate your database passphrase at any time from <strong className="text-brand-400">Conduit Settings &rarr; Vault & Backup</strong>.</li>
                <li><strong className="text-emerald-400">Scoped API Tokens:</strong> Generate granular tokens (<code className="text-slate-200">cnd_...</code>) with specific permissions for automation.</li>
              </ul>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">HTTPS &amp; Your Own Certificate Authority</h3>
              <ul className="list-disc list-inside space-y-2 text-xs text-slate-300 leading-relaxed">
                <li><strong className="text-emerald-400">Serving Conduit over HTTPS:</strong> put a certificate and its key in <code className="text-slate-200">/data/ssl/</code> (e.g. <code className="text-slate-200">fullchain.pem</code> and <code className="text-slate-200">privkey.pem</code>) or set <code className="text-slate-200">CONDUIT_SSL_CERT</code> / <code className="text-slate-200">CONDUIT_SSL_KEY</code>. The container serves HTTPS on port 443 (<code className="text-slate-200">CONDUIT_HTTPS_PORT</code>).</li>
                <li><strong className="text-emerald-400">Importing a home or company CA:</strong> if an Arr app, Plex or a fetcher uses a certificate from your own CA, Conduit refuses it (<code className="text-slate-200">UnknownIssuer</code>) until it trusts that CA. Copy the CA's <em>public</em> certificate (PEM) into <code className="text-slate-200">/data/ca-certificates/</code> and restart the container. The log then says <code className="text-slate-200">[CONDUIT-CA] Trusting 1 extra CA certificate file(s)</code>, and every outbound connection accepts certificates from that CA. Change the folder with <code className="text-slate-200">CONDUIT_EXTRA_CA_DIR</code>.</li>
                <li><strong className="text-emerald-400">Never the private key:</strong> files that contain a private key are skipped. The trusted set is rebuilt on every start, so removing a file and restarting stops trusting it.</li>
                <li><strong className="text-emerald-400">Fetchers over HTTPS:</strong> each fetcher has <strong className="text-brand-400">Use HTTPS</strong> and <strong className="text-brand-400">Check the certificate</strong> in Settings &rarr; Retrievers. Keep the check on for certificates from a public or imported CA. Synapse needs version 2.3 or newer with a certificate set.</li>
                <li><strong className="text-emerald-400">Webhooks to Conduit over HTTPS:</strong> Sonarr, Radarr and Lidarr must trust your CA too before they can call an <code className="text-slate-200">https://</code> webhook address. Add the CA to their containers, then use <strong className="text-brand-400">Switch to https://…</strong> in Settings &rarr; Arr Stack; each app tests the address before saving.</li>
              </ul>
            </div>
          </section>
        )}

        {/* 8. Conduit as the download client */}
        {activeSection === 'dlclient' && (
          <section className="space-y-6">
            <div>
              <span className="text-xs font-bold text-emerald-400 uppercase tracking-wider">Sonarr, Radarr &amp; Lidarr</span>
              <h1 className="text-3xl font-extrabold text-slate-100 mt-1">Conduit as the Download Client</h1>
              <p className="text-sm text-slate-400 mt-2 leading-relaxed">
                The Arr apps' own qBittorrent client talks to Conduit. Conduit sends each release to the fetcher you chose for that instance and tells the Arr app when it's ready to import.
                Every download is tracked by its torrent hash from grab to import, so the Arr app always knows what each one is for, however its files are named.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Setting it up</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                Settings → Arr Stack → <strong>Download client</strong> on each instance. Pick the fetcher (and one to use when it's offline, if you like), check the queue-folder path mapping
                (<strong>Check</strong> fills it in from the instance's Blackhole settings), then <strong>Use Conduit as its download client</strong>. Conduit makes a key that only works for this
                download client, adds a qBittorrent client named "Conduit" in the Arr app (which tests it before saving), and by default turns the old Blackhole client off once the downloads it started
                have been imported. Set up the <strong>Callback to Conduit</strong> as well, so grabs and imports are seen straight away.
                The Arr app still chooses the release: if the quality is a surprise, check the item's quality profile there.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">A download's life</h3>
              <div className="space-y-4 text-xs">
                <div className="flex items-start space-x-3 p-3 rounded-xl bg-slate-950/60 border border-slate-800">
                  <div className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-sky-500/20 text-sky-400 font-bold text-xs">1</div>
                  <div>
                    <h4 className="font-bold text-slate-200">Grab</h4>
                    <p className="text-slate-400 mt-0.5">The Arr app sends the .torrent or magnet. Conduit reads its hash, sends it to the instance's fetcher (or holds it until the fetcher is back), and files a grab record under the hash. The Arr app's Grab webhook fills in the movie or episodes.</p>
                  </div>
                </div>
                <div className="flex items-start space-x-3 p-3 rounded-xl bg-slate-950/60 border border-slate-800">
                  <div className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-amber-500/20 text-amber-400 font-bold text-xs">2</div>
                  <div>
                    <h4 className="font-bold text-slate-200">Downloading</h4>
                    <p className="text-slate-400 mt-0.5">The Arr app sees progress, speed and ETA from the fetcher. Conduit reports the release title the Arr app grabbed as the download's name, so an oddly named torrent is still recognised.</p>
                  </div>
                </div>
                <div className="flex items-start space-x-3 p-3 rounded-xl bg-slate-950/60 border border-slate-800">
                  <div className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-violet-500/20 text-violet-400 font-bold text-xs">3</div>
                  <div>
                    <h4 className="font-bold text-slate-200">Staged and ready</h4>
                    <p className="text-slate-400 mt-0.5">The fetcher's done-hook copies the finished download to the queue folder. Once the Arr app can see the files, Conduit reports it complete, with the path as the Arr app sees it.</p>
                  </div>
                </div>
                <div className="flex items-start space-x-3 p-3 rounded-xl bg-slate-950/60 border border-slate-800">
                  <div className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-emerald-500/20 text-emerald-400 font-bold text-xs">4</div>
                  <div>
                    <h4 className="font-bold text-slate-200">Imported</h4>
                    <p className="text-slate-400 mt-0.5">The Arr app imports it and removes it from the client. The torrent keeps seeding on the fetcher: seeding and purging stay Conduit's to manage.</p>
                  </div>
                </div>
              </div>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Which queue folder it goes to</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                Conduit goes by the release name, not the fetcher: a name with <code className="text-sky-300">2160p</code>, <code className="text-sky-300">4K</code> or <code className="text-sky-300">UHD</code> goes
                to the 4K folder, anything else to the normal one. <strong>Check</strong> lists both, so on an instance that only grabs 4K a ✗ on the normal folder matters only for a release with no 4K marker in its name.
                To send everything from a 4K fetcher to the 4K folders, set <strong>Per-Node Media Folder Overrides</strong> in Settings → Node Media Routing. Check then lists only the 4K folders.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Torrents you add yourself</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                Settings → Arr Stack → <strong>Torrents you add yourself</strong>. Turn on <strong>Watch folders</strong> to drop .torrent or .magnet files in a folder per zone, and{' '}
                <strong>Also pick up torrents added straight on a fetcher</strong> for ones added there or with Add Torrent. Conduit asks the Arr app what each one is and puts it in that
                app's queue, so it imports like any other. If the app doesn't recognise it, it still downloads and the bell asks you to pick what it is. The picker can add a title that isn't in the app's library yet, without searching for another copy.
                Removing one from the Arr app's queue never deletes the torrent you added. Dropped one in the wrong zone? Migrate it to the other zone's fetcher (and remove it from the old one), and it joins that zone's queue.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">What needs attention</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                The bell at the top right lists anything that needs you until it's fixed or dismissed: downloads nobody could match, imports an Arr app refuses, files left in a queue folder, and
                fetchers or apps that can't be reached. History is below it. The same list is on the dashboard and under <strong>Needs attention</strong> on the Pipeline page.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Grabs that don't make it</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                Conduit follows every new grab until it's imported and in Plex. If one never reaches a fetcher, gets stuck, vanishes, isn't copied or imported, imports only some episodes, or doesn't show up in
                Plex, the bell says where it stopped. It only tells you, and it doesn't need to see the download folders, so remote fetchers work too. Set how long each step may take in Settings → Arr Stack →{' '}
                <strong>Grabs that don't make it</strong>; give <strong>Imported</strong> more time if a sync brings your files over.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Adding movies and shows</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                Search everything (Ctrl/Cmd+K) also finds titles you don't have. Pick one marked <strong>Add New</strong>, choose the library, quality profile and folder, then <strong>Add and search now</strong> or{' '}
                <strong>Add only</strong>. For a show, also choose which episodes to get. It starts on future episodes only; <strong>Every episode</strong> with a search looks for every season at once. Adding needs an admin;
                others get a link to the app's own page. Music is added in Lidarr.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">The title page</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                Where's my movie? Search for it and pick it, or use <strong>Title page</strong> on a pipeline item or torrent. One page shows who asked for it, the copy in each library, every download with the time of
                each step and where it's stuck, and what Plex has. A show also gets a grid of its episodes. Times are only known for steps Conduit saw, so older downloads can show a step as done without one. A library that doesn't have it gets an <strong>Add</strong> button.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Quality surprises</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                The bell also tells you when a movie or episode is grabbed in a quality you probably didn't mean: 4K for the regular library, another quality profile than most of the library, or a file much
                bigger than usual for its length. It says so at grab time, so you can still remove it. Conduit never stops one itself. Choose what counts in Settings → Arr Stack → <strong>Quality surprises</strong>.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Weekly summary</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                Once a week Conduit sends what was added, what went wrong, which indexers gave trouble, how much moved, and how full the fetchers' disks are. Pick the day and hour in Settings → Notifications, and tick{' '}
                <strong>Weekly Summary</strong> on the targets that should get it. The last 7 days are always on the Stats page.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">When it doesn't import by itself</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                After 20 minutes, if the Arr app's queue says the download needs help, Conduit does what you'd do in its Manual Import screen: it fills in the movie or episodes from the grab,
                lets the Arr app check the files again, and imports only those that pass. It never forces a rejection by itself. When the only objection is that your library has a better copy, the bell shows both files and lets an admin choose <strong>Replace the library's copy</strong>. The Pipeline page's <strong>Import</strong> button does the same on demand.
                Unregistered torrents are handled as before: blocklisted in the Arr app, removed from the fetcher, and a narrow search for a replacement.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Damaged downloads</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                Data can go bad on a disk after it was downloaded. Transmission, and Synapse from 2.5.0, notice when a peer asks for a bad piece. Conduit then has them verify the torrent, they download the bad pieces again,
                and Radarr or Sonarr replaces the library's copy if it's still the file from that download. The torrent's Scent Trail shows each step, and the bell says if something needs you.
                Turn it off in Settings → Rules → <strong>Repair damaged downloads</strong>.
              </p>
              <p className="text-xs text-slate-400 leading-relaxed">
                qBittorrent and Deluge upload whatever is on the disk without noticing. Settings → Rules → <strong>Scheduled data check</strong> verifies their finished torrents, one at a time. It's off by default, because every
                file is read in full and a torrent doesn't seed meanwhile. Choose the hours, how much may be read a day, and how often each torrent has its turn. If a torrent's files are gone altogether, it's stopped instead of downloaded again.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">Blocklists</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                Settings → Blocklists merges any number of public blocklists into one, hosts it and gives it to your fetchers. Fill in an address where the fetchers can reach Conduit, because Transmission and Deluge download the list from there.
                Conduit's list replaces Transmission's own blocklist address, and turns on Deluge's Blocklist plugin. qBittorrent needs 5.3 or newer and keeps the bans you added yourself; Synapse needs 2.4 or newer.
                Fetchers block addresses, not names, so host names are looked up at each update; lists made for ad blockers aren't useful here. The search shows whether an address is blocked and by which list. Anything under <strong>Never block</strong> wins over every list.
              </p>
            </div>

            <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6 space-y-3">
              <h3 className="text-sm font-bold text-slate-200 uppercase tracking-wider">The mobile app</h3>
              <p className="text-xs text-slate-400 leading-relaxed">
                Click your username at the top right, then <strong>Mobile App</strong>, and scan the QR code to pair a phone or tablet. The same place lists your paired devices, where you can rename one or revoke it, which signs it out right away. Admins see everyone's in Settings → Users. It has the bell, search with adding titles, torrents, the pipeline and a bandwidth graph you can drag and pinch. Wide screens get a sidebar and show lists and
                details side by side. In its settings you can lock it with your fingerprint or face, a PIN, or both. The app only needs to reach Conduit, not the apps behind it.
              </p>
            </div>
          </section>
        )}
      </main>
    </div>
  );
};
