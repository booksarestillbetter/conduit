# Conduit

**A unified control plane for your torrent daemons — any of them — plus Sonarr/Radarr/Lidarr/Plex/Ombi media lifecycle automation. Written in Rust, with a React + Tailwind web UI.**

Conduit isn't a client for one particular torrent daemon — it's a generic manager that sits in front of however many daemons you run (Synapse, Transmission, qBittorrent, Deluge, mixed and matched across general, 4K, or remote seedbox nodes) and your entire media pipeline around them: every Sonarr/Radarr/Lidarr instance, Plex, and Ombi. One dashboard, one API, one set of automation rules across all of it. It replaces a pile of shell scripts, cron jobs, and single-daemon dashboards with one always-on Rust daemon that watches everything and reacts in real time.

![The Conduit dashboard: live download and upload speed across two fetchers, pending fetches, and 24 hours of bandwidth](docs/screenshots/dashboard.png)

<sub>Screenshots come from the [built-in demo](#-try-the-demo): every title, tracker and server in them is made up.</sub>

---

## Why Conduit?

| | **Conduit** | **A daemon's own bundled Web UI** | **Sonarr/Radarr alone** |
|---|---|---|---|
| Multi-daemon fetcher control | ✅ Unlimited nodes across Synapse, Transmission, qBittorrent, Deluge | ❌ One daemon, one UI, no cross-daemon view | ❌ |
| Cross-node compound torrent IDs (`node:hash`) | ✅ | ❌ (no concept of other daemons) | ❌ |
| Arr-aware enrichment (poster, quality, release match) | ✅ One-click, pulls from Sonarr/Radarr | ❌ | N/A |
| 4-tier media classification & queue routing | ✅ Tracker rules → regex → node overrides | ❌ | Partial (per-instance only) |
| Tracker circuit breaker & swarm pressure relief | ✅ Automatic canary-probe recovery | ❌ | ❌ |
| Sonarr/Radarr/Lidarr/Plex/Ombi webhook ingestion | ✅ One inbound hub, dog-themed rich cards | ❌ | Each app notifies independently |
| Plex "scan this folder" notification | ✅ Conduit triggers it directly (OAuth-linked) | ❌ | ✅ (built into each app separately) |
| Cluster stats, breakdowns & historical trends | ✅ By node, tracker, media type, peer client | ❌ (per-daemon stats only, no history) | ❌ |
| Real-time push (WebSocket) | ✅ Torrents, pipeline, events, platform health | ❌ (polls) | ❌ |
| Background task/engine health visibility | ✅ "Platform Health" panel | ❌ | ❌ |
| Runs headless as a daemon | ✅ Single static binary + Docker image | Varies by daemon | ✅ |

A daemon's own web UI only ever shows you that one daemon, in isolation, with none of the media-pipeline automation below. Conduit is the thing that runs 24/7 on your server, watches *all* of your fetcher nodes and Arr instances together — regardless of which torrent client backs each one — and automates the parts of the pipeline that would otherwise need a human (or a fragile cron job) watching them.

---

## 📸 A Tour

| | |
|---|---|
| ![Every torrent on every fetcher in one table, with posters, quality, tracker and progress](docs/screenshots/fetchers.png) | ![One torrent's details: speed, ETA, peers, the media it belongs to and its timeline](docs/screenshots/torrent-details.png) |
| **Fetchers.** Every torrent on every daemon, matched to the show or movie it belongs to. | **Torrent details.** Live speed and peers, plus where the download came from and what happened to it. |
| ![The pipeline: each grab from Sonarr and Radarr and how far it has got](docs/screenshots/pipeline.png) | ![A movie's timeline from grab to import](docs/screenshots/media-timeline.png) |
| **Pipeline.** Each Sonarr/Radarr grab, from grabbed to downloading to imported. | **Timeline.** Every grab, import, removal and re-search for one title, even across replacements. |
| ![Choosing a release from the indexers without leaving Conduit](docs/screenshots/release-search.png) | ![Stats: totals, trends and breakdowns by fetcher, tracker and media type](docs/screenshots/stats.png) |
| **Release search.** Search the indexers through Sonarr/Radarr and grab a specific release. | **Stats.** Totals and 24h/7d/30d trends, by fetcher, tracker and media type. |
| ![Swarm and health: tracker health with circuit breakers](docs/screenshots/dashboard-swarm.png) | ![Media Apps: Sonarr and Radarr library size, missing items and queues](docs/screenshots/dashboard-media-apps.png) |
| **Swarm & Health.** Tracker health, circuit breakers, fetcher daemons and background engines. | **Media Apps.** Library size, missing items and queues for each Sonarr/Radarr. |
| ![The System Log: grabs, removed unregistered torrents, tracker outages and recoveries](docs/screenshots/system-log.png) | ![Zones: a separate 4K stack with its own Sonarr, Radarr, Plex server and fetcher](docs/screenshots/settings-zones.png) |
| **System Log.** What Conduit did and why, including outages and recoveries. | **Zones.** Run a second stack (like 4K) with its own Arr apps, Plex servers and fetchers. |
| ![The setup guide's list of webhook addresses for each app](docs/screenshots/setup-connect.png) | ![The Ghost Archive: every grab, kept after the torrent is gone](docs/screenshots/archive.png) |
| **Setup guide.** Walks through the whole stack and lists the webhook address for each app. | **Archive.** Every grab is kept, even after its torrent has left the fetcher. |

---

## 🌟 Architecture

```mermaid
flowchart TD
    subgraph ArrStack ["📺 Arr Intake & Library Stack"]
        Sonarr["Sonarr (TV)"]
        Radarr["Radarr (Movies)"]
        Lidarr["Lidarr (Music)"]
    end

    subgraph Media ["🎬 Media Servers & Requests"]
        Plex["Plex Media Server(s)"]
        Ombi["Ombi Request Platform"]
    end

    subgraph ConduitHub ["🐕 Conduit Automation Hub (Rust Core)"]
        InboundHook["/api/{app}/inbound Webhook Receiver"]
        Classifier["4-Tier Media Classification Engine"]
        CircuitBreaker["Tracker Circuit Breaker & Swarm Relief"]
        PipelineTrail["Conduit's Scent Trail & Pipeline Browser"]
        TelemetryPoll["Live Arr Telemetry Poller"]
        PlexNotify["Plex Notify-Takeover (OAuth-linked)"]
        EventBus["WebSocket Channel Bus (events / pipeline / arr_stats / platform_health)"]
        Registry["Platform Health: Background Engine Registry"]
        Notifier["Central Multi-Channel Notification Dispatcher"]
        SpacePurge["Space Management & Auto-Purge"]
    end

    subgraph SwarmNodes ["⚡ Fetcher Nodes (Synapse / Transmission / qBittorrent / Deluge)"]
        Node1["Node: General / Fast"]
        Node2["Node: 4K / UHD"]
        Node3["Node: Remote Seedbox"]
    end

    subgraph StagingQueue ["📁 Queue Routing & Post Staging"]
        Copy2Queue["Fetcher Done-Hook (Zero-Copy Hardlinks)"]
        TvPost["/downloads/tv_post"]
        MoviePost["/downloads/movie_post"]
        UhdPost["/downloads/tvUHD & movieUHD"]
    end

    Sonarr -->|"Grab / Download Webhook"| InboundHook
    Radarr -->|"Grab / Download Webhook"| InboundHook
    Lidarr -->|"Grab / Download Webhook"| InboundHook
    Ombi -->|"Request Webhook"| InboundHook
    Plex -->|"Scrobble Webhook"| InboundHook
    InboundHook --> PipelineTrail
    InboundHook -->|"On Import"| PlexNotify
    PlexNotify -->|"Targeted library section refresh"| Plex
    TelemetryPoll <-->|"API Polling"| Sonarr
    TelemetryPoll <-->|"API Polling"| Radarr
    TelemetryPoll <-->|"API Polling"| Lidarr

    ConduitHub <-->|"Fetcher Driver RPC / gRPC Pool"| SwarmNodes
    SwarmNodes -->|"On Done Event"| Copy2Queue
    Copy2Queue -->|"/api/sync/classify"| Classifier
    Classifier --> StagingQueue
    CircuitBreaker -->|"Canary Probe & Swarm Relief"| SwarmNodes
    PipelineTrail --> EventBus
    TelemetryPoll --> EventBus
    Registry --> EventBus
    ConduitHub --> Notifier
    Notifier --> Mattermost["Mattermost / Discord / Generic Webhook"]
    EventBus -->|"Live Push"| WebUI["React Web UI & Mobile App"]
```

---

### ⚡ 1. Unified Multi-Node Fetcher Control
- **Cluster Control Plane**: Manages multiple fetcher instances concurrently, any mix of supported backends — Synapse, Transmission, qBittorrent, Deluge — across general, 4K, or remote seedbox nodes, through one `TorrentClientTrait` driver interface.
- **Compound Torrent IDs (`"{node}:{id}"`)**: Cluster-wide search, filtering by node/tracker/status, and bulk start, pause, delete, and location changes — the same actions, the same UI, no matter which daemon a torrent actually lives on.
- **Deep Torrent Inspector**: horizontal scrolling lifecycle timeline, per-file progress and priorities, live peer telemetry with encryption badges, tracker swarm health, and real-time SVG bandwidth curves.
- **✨ Enrich from Arr**: One-click lookup against Sonarr/Radarr/Lidarr to upgrade a manually-added torrent with posters, quality, and TMDb/TVDb/MusicBrainz IDs.
- **Cross-Node Migration**: Move a torrent from one fetcher node to another, trackers and all, without losing swarm connectivity.

### ⚡ 2. Tracker Circuit Breaker & Swarm Pressure Relief
Detects tracker-level failure patterns (`530`, `502/503/504`, `403`, `429`, connection refused, timeouts), designates a single canary probe torrent, pauses everything else on that tracker to stop hammering it, and auto-resumes the whole set the moment the canary succeeds again — with a notification either way. Works whether the breaker is Conduit's own, or mirrored from a backend's native breaker.

### 🗂️ 3. 4-Tier Media Classification & Queue Routing
On every completed torrent, from any daemon: **(1)** exact match against active Sonarr/Radarr/Lidarr grabs, **(2)** tracker-domain-to-media-type rules, **(3)** filename regex and UHD markers, **(4)** per-node destination overrides. The resulting staging command is read live from the classification response on every run — change it in Settings and every node picks it up immediately, no script redeploy needed.

### 🐕 4. Conduit's Scent Trail & Pipeline Browser
A dedicated view of everything moving through the pipeline — poster art, clean titles, quality tags, and status badges (`🦴 Sniffed` → `🐾 Fetching` → `🎾 Staged` → `🏆 Retrieved`) — updated live over WebSocket, not by polling.

### 🔌 5. Full Webhook Ingestion — Sonarr, Radarr, Lidarr, Plex, Ombi
Every event type each app can send is understood and routed to a purpose-built handler (not just "grab" and "import"): health checks, application updates, manual-interaction-required alerts, library add/delete, renames, batch season-pack imports, Ombi requests and issue tickets, and Plex scrobbles. See [`docs/webhook_reference.md`](docs/webhook_reference.md) for the full field-level reference, sourced directly from each project's own code.

### 🎬 6. Plex Notify-Takeover (OAuth-Linked)
Link your Plex account once via the same PIN-based device-linking flow Ombi uses (no more copying `X-Plex-Token` out of a browser network tab) — Conduit discovers your owned servers automatically. From then on, Conduit itself tells Plex to rescan just the affected show or movie folder when Sonarr/Radarr reports an import, rename, file delete or show/movie delete, the same way Sonarr/Radarr's own Plex connection does with "Update Library", so you don't need that connection. Conduit finds the Plex library whose folder matches the Arr instance's root folder; when the two see the library at different paths (common with Docker), it asks every TV or movie library to scan the folder and Plex skips the ones without it. Each Arr instance has an optional **Plex path mapping** (root folder as the instance sees it → as Plex sees it) to scan only the right library. A zone's instances update only that zone's Plex servers; the global instances update the servers no zone uses. A Plex server that can't be reached is noted in the System Log. Scans requested within a few seconds of each other (a season of episodes) are sent once. Supports multiple Plex servers out of the box.

### 📊 7. Live Telemetry & Real-Time WebSocket Channels
Beyond REST polling, Conduit pushes updates over a single WebSocket connection: torrent/cluster stats every second, and dedicated channels for pipeline changes, the audit log, Arr ecosystem stats, and background-engine health — published the instant something changes, not on a fixed timer.

### 📈 8. Cluster Stats, Breakdowns & Historical Trends
The dashboard keeps the headline cards and pending fetches at the top and puts the rest in tabs: **Overview** (bandwidth, seeding ratios, activity), **Media Apps** (Sonarr, Radarr, file sync), **Nodes** and **Swarm & Health** (tracker and client health, Platform Health). A dedicated Stats page: live totals (torrents, size, seeders/leechers, aggregate throughput) plus breakdowns by fetcher node, tracker, and media type — all computed from data the poller already has, at zero extra network cost. 24h/7d/30d trend charts track those totals over time, and a periodically-sampled breakdown shows which remote peer clients (qBittorrent, Transmission, Deluge, and friends) are actually connecting to your swarms.

### 🩺 9. Platform Health — Background Engine Visibility
Every background engine (the fetcher poller, space manager, circuit breaker, file sync, Arr sync, watch-history sync, Arr stats poller, and more) reports its live state, last heartbeat, and restart count. A panicking engine is automatically restarted with backoff — and you can see it happen, instead of it failing silently.

Problems also land in the **System Log**: when an engine starts reporting an error, when its error changes, when it crashes and when it recovers, and when a fetcher or Sonarr/Radarr/Lidarr instance goes down or comes back. Anything still down is logged again every 6 hours (notifications are still sent once per outage). Errors name the app, the instance and its zone, and say what actually failed, e.g. `Lidarr "Music" (global): Can't reach http://host:8686: connection refused. Nothing is listening at that address; check the app is running and the port is right.` Use the System Log's "Errors & Warnings Only" filter to find them.

### 🗺️ 10. Space Management & Auto-Purge
Per-node free-space thresholds trigger automatic cleanup that keeps torrents seeding for as long as possible. When space runs low, Conduit removes the torrents with both the longest seed time and the highest ratio, and only as many as it takes to get back above the minimum. Torrents that have seeded for less than the minimum seed time (14 days by default) are never removed, and an optional minimum ratio protects the rest. Fetchers that report the same storage are recognised as sharing a drive and purged together, once. Auto-purge only ever removes torrents and their data from the fetcher, never files in your media library.

### 🔒 11. Enterprise Security
2FA (TOTP/RFC 6238) with QR setup, Argon2id password hashing, JWT sessions, SQLCipher 256-bit AES-GCM full-database encryption with live passphrase rekeying, scoped API tokens, and encrypted AES-256-GCM configuration backups. HTTPS for the web UI, HTTPS to every app and fetcher, and your own certificate authority imported from `/data/ca-certificates/` ([details](#-https-and-your-own-certificate-authority)).

---

## 📡 Supported Daemons & Integrations

| Component | Status |
|---|---|
| **Synapse** | ✅ Fully supported — high-speed gRPC streaming delta driver (`synapse.v2`) |
| **Transmission** | ✅ Fully supported — JSON-RPC 2.0 driver (`/transmission/rpc`) |
| **qBittorrent** | ✅ Fully supported — Web API v2.x driver with cookie session pooling |
| **Deluge** | ✅ Fully supported — Web JSON-RPC driver with cookie session pooling |
| **Sonarr** | ✅ Full webhook ingestion, live telemetry, library copy between instances, re-search triggering, interactive release search |
| **Radarr** | ✅ Full webhook ingestion, live telemetry, library copy between instances, re-search triggering, interactive release search |
| **Lidarr** | ✅ Full webhook ingestion, live telemetry, primary/replica sync |
| **Plex** | ✅ OAuth account linking, multi-server support, scrobble ingestion, notify-takeover |
| **Ombi** | ✅ Request/issue webhook ingestion with dog-themed lifecycle notifications |
| **Trakt** | ✅ Watch-history sync from Plex scrobbles, with optional multi-server watch-status backup/sync using Trakt as the hub |
| **Mattermost / Discord / Generic Webhooks** | ✅ Rich card notifications for every lifecycle event |
| **Prometheus** | ✅ `/metrics` scrape endpoint (bearer token required; set `system.metrics_public = true` to scrape without one) |
| **InfluxDB v2** | ✅ Cluster telemetry line-protocol pusher |

Every fetcher backend above speaks the same internal `TorrentClientTrait` — add, remove, migrate, start/stop, classify, and report telemetry all work identically regardless of which daemon is actually running underneath. New backends plug in as a new driver crate, not a UI rewrite.

**Multi-tenant "zones"** (0.8.0+): run fully independent stacks side by side — e.g. a general library and a separate 4K library, each with its own Sonarr/Radarr/Lidarr instance and a subset of your Plex servers and fetcher nodes — with both a combined view and a per-zone view (sidebar switcher, zone-scoped webhook URLs, per-zone grab history, per-zone live Sonarr/Radarr telemetry). Purely opt-in: with no zones configured, Conduit behaves exactly as a single-instance setup.

Add instances from **Settings → Arr Stack → Add Instance**: pick the app (Sonarr, Radarr or Lidarr) and where it belongs (global, an existing zone, or a new one). There is one global instance of each app plus one per zone; each has its own connection test and webhook URL (zone instances end in `?zone=<id>`). Any instance can copy its library to any other ("Copy this library to"), with its own root folder and quality profile per target. Sonarr/Radarr IDs are numbered per instance, so Conduit always matches grabs, re-searches and release searches within the right zone. The sidebar's collapsible **Media Stack** section links to the global apps and to each zone's own apps.

---

## 🚀 Quick Start with Docker

### `docker-compose.yml`
```yaml
services:
  conduit:
    image: conduit:latest
    build: .
    container_name: conduit
    restart: unless-stopped
    ports:
      - "4242:4242"
    volumes:
      - ./data:/data
      - /mnt/storage/downloads:/downloads
      - /mnt/storage/media:/media
    environment:
      - CONDUIT_CONFIG=/data/config.json
      - CONDUIT_DB=/data/db.sqlite
      - CONDUIT_PORT=4242
```

Run:
```bash
docker compose up -d
```
Open the web UI at `http://<host>:4242`. The first visit asks you to create the admin account, then a setup guide walks through the rest of the stack, one step at a time:

1. **Name** — what this Conduit is called in the sidebar and browser tab.
2. **Fetchers** — each Transmission, qBittorrent, Deluge or Synapse daemon.
3. **Arr apps** — Sonarr, Radarr and Lidarr, with a connection test; a separate library (such as 4K) goes in its own zone.
4. **Media routing** — queue folders and classification rules, plus the done-hook script generator with install steps for each daemon.
5. **Plex & Trakt** — link Plex so Conduit can ask it to rescan new items, and optionally Trakt for watched status.
6. **Notifications** — Mattermost, Discord, Pushover or a generic webhook.
7. **Connect apps** — every webhook address to paste into Sonarr, Radarr, Lidarr, Plex, Ombi, Overseerr/Jellyseerr, Jellyfin and Bazarr, with where to find the setting and the header to add if you set a webhook secret.

Every step can be skipped. Reopen the guide any time with **Setup guide** at the top of Settings. Open Conduit by its network name or IP address (not `localhost`) before the last step, so the addresses it lists work from your other machines.

### 🔐 HTTPS and your own certificate authority

**Serving Conduit over HTTPS.** Put a certificate and its key in `/data/ssl/` (for example `fullchain.pem` and `privkey.pem`), or point `CONDUIT_SSL_CERT` and `CONDUIT_SSL_KEY` at them. The container finds them on start and serves the web UI and API over HTTPS on port 443 (change it with `CONDUIT_HTTPS_PORT`, and publish it, e.g. `"443:443"`). `CONDUIT_SSL_REDIRECT=true` sends plain-HTTP visitors to HTTPS.

**Trusting a home or company CA.** If Sonarr, Radarr, Lidarr, Plex or a fetcher uses a certificate signed by your own CA, Conduit refuses it until it trusts that CA (the error says `invalid peer certificate: UnknownIssuer`). To import the CA:

1. Copy the CA's **public certificate** (PEM, the file that starts with `-----BEGIN CERTIFICATE-----`) into `/data/ca-certificates/`, e.g. `./data/ca-certificates/home-ca.crt`. Several files are fine, and one file may hold several certificates.
2. Restart the container. The log shows `[CONDUIT-CA] Trusting 1 extra CA certificate file(s) from /data/ca-certificates.`
3. Change the app's address in Conduit to `https://…`. Every outbound connection (Arr apps, Plex, Trakt, notifications and every fetcher, Synapse included) now accepts certificates from that CA.

Never put the CA's private key there. Any file that contains a private key is skipped, with a warning in the log. The trusted set is rebuilt on every start, so deleting a file and restarting stops trusting it. Use `CONDUIT_EXTRA_CA_DIR` to read the certificates from another folder.

**Fetchers over HTTPS.** Each fetcher node has **Use HTTPS** and **Check the certificate** switches (Settings → Fetchers). Leave the check on when the fetcher's certificate comes from a public or imported CA; turn it off only for a self-signed certificate on your own network. Synapse nodes need Synapse 2.3 or newer with a certificate set.

**The other direction: webhooks to Conduit over HTTPS.** Sonarr, Radarr and Lidarr call Conduit's webhook address, so when Conduit uses a certificate from your own CA, those apps must trust it too. Add the CA to their containers (most images trust PEM files in `/usr/local/share/ca-certificates/` after `update-ca-certificates`), then use **Switch to https://…** in Settings → Arr Stack. Each app tests the new address before saving, so nothing changes if it still can't connect.

---

## 🛠️ Local Development

### Requirements
- **Rust** 1.80+
- **Node.js** 20+ and `npm`

```bash
# 1. Build React Web Interface
cd web
npm install
npm run build
cd ..

# 2. Run Backend Daemon
cargo run -- --port 4242

# 3. Run Automated Tests
cargo test
```

### 🐶 Try the demo

`demo/run.sh` starts a Conduit filled with made-up data, so you can look around without connecting anything:

```bash
demo/run.sh        # then open http://127.0.0.1:4343 and sign in as demo / conduit-demo-password
```

It builds Conduit if needed and runs small stand-ins for two Transmission fetchers, Sonarr and Radarr (plus a second pair for a "4K Library" zone) and two Plex servers, all on 127.0.0.1. The library is a set of dog-parody movies and shows. Torrents download and seed, Sonarr/Radarr send real webhooks, and one torrent is "unregistered" so you can watch Conduit remove it and Radarr find a replacement. A few weeks of history fill the charts. Press Ctrl-C to stop it; everything lives in `demo/.run/` and is rebuilt on each start.

`node demo/screenshots.mjs` retakes the screenshots in this README from a running demo (needs Chrome and Node 22+). See [`demo/README.md`](demo/README.md).

---

## 🔌 Fetcher Done-Hook Integration

Download your pre-configured done-hook script directly from Conduit's Settings → Sync page, or via the API — it's generated for whichever shell/interpreter you need (`sh`, `py`, `pl`) and can auto-embed your API key, Conduit URL, and node name so it works with zero extra configuration on the fetcher side. The endpoint needs a credential (an API token from Settings → API Tokens works well, and is the same one the hook sends back to Conduit at runtime):
```bash
curl -s -H "Authorization: Bearer $CONDUIT_API_KEY" \
  "http://localhost:4242/api/sync/hook-script?format=py" -o /usr/local/bin/conduit-hook.py
chmod +x /usr/local/bin/conduit-hook.py
```

Point your daemon's own "torrent finished" hook at it — for example, Transmission's `settings.json`:
```json
"script-torrent-done-enabled": true,
"script-torrent-done-filename": "/usr/local/bin/conduit-hook.py"
```

qBittorrent and Deluge expose the equivalent setting under their own "run external program on torrent completion" option.

The script queries Conduit's classification API on every completed download and executes whatever staging command is currently configured — falling back to sensible local heuristics if Conduit is temporarily unreachable, so downloads never get stuck waiting on the daemon.

---

## 📡 API Reference & OpenAPI 3.0 Documentation

Interactive Swagger documentation is available at **`http://localhost:4242/swagger-ui`** and the raw OpenAPI 3.0 specification at **`http://localhost:4242/api-docs/openapi.json`** — every REST endpoint is documented there, including request/response schemas and error conditions. A real-time WebSocket stream is also available at **`/api/ws`** (ticket-authenticated; see the Swagger entry for the full subscribe/channel protocol).

### Summary of REST Endpoints

| Category | Method | Path | Description |
|---|---|---|---|
| **Auth** | `GET` | `/api/auth/setup-status` | Check if initial setup is needed |
| | `POST` | `/api/auth/setup` | Create the first admin account (first launch only) |
| | `POST` | `/api/auth/login` | User login (with optional 2FA code) |
| | `POST` | `/api/auth/logout` | Invalidate session |
| | `GET` | `/api/auth/me` | Current authenticated user profile |
| | `POST` | `/api/auth/profile` | Update username |
| | `POST` | `/api/auth/change-password` | Update password |
| | `POST` | `/api/auth/2fa/setup` | Generate 2FA TOTP secret & QR Code |
| | `POST` | `/api/auth/2fa/verify` | Verify code and activate 2FA |
| | `POST` | `/api/auth/2fa/disable` | Disable 2FA |
| | `GET`/`POST` | `/api/auth/tokens` | List and create scoped API tokens |
| | `DELETE` | `/api/auth/tokens/{id}` | Revoke API token |
| | `POST` | `/api/auth/ws-ticket` | Issue a single-use WebSocket auth ticket |
| | `POST` | `/api/auth/mobile/pair-token` / `/pair` | Mobile app QR pairing |
| **Torrents** | `GET` | `/api/torrents` | List unified torrents across all nodes |
| | `POST` | `/api/torrents` | Add torrent (magnet, URL, file payload) |
| | `GET` | `/api/torrents/stats` | Global cluster aggregate stats & speed |
| | `GET` | `/api/torrents/{compound_id}` | Detailed torrent telemetry & timeline |
| | `POST` | `/api/torrents/{compound_id}/start` \| `/stop` | Resume / pause torrent |
| | `DELETE` | `/api/torrents/{compound_id}` | Delete torrent (optional data purge) |
| | `POST` | `/api/torrents/{compound_id}/location` | Move torrent download directory |
| | `POST` | `/api/torrents/{compound_id}/enrich` | Match and enrich metadata via Sonarr/Radarr/Lidarr |
| | `POST` | `/api/torrents/migrate` | Move a torrent from one fetcher node to another |
| | `POST` | `/api/torrents/bulk` | Bulk action (`start`, `stop`, `delete`, `move`) |
| **Nodes** | `GET` | `/api/nodes` | List fetcher nodes & connectivity |
| | `GET`/`PUT` | `/api/nodes/{name}/session` | Fetcher session settings |
| | `POST` | `/api/nodes/{name}/test-port` | Test peer listening port open status |
| | `PUT` | `/api/nodes/{name}/media-overrides` | Update node-specific folder mappings |
| **Arr Pipeline** | `POST` | `/api/{sonarr,radarr,lidarr}/inbound` | Webhook intake (unauthenticated or shared-secret) |
| | `POST` | `/api/arr/test-connection` | Test connection to Sonarr/Radarr/Lidarr |
| | `POST` | `/api/arr/sync-now` | Copy libraries from each instance to its replicas |
| | `GET` | `/api/arr/stats` | Sonarr/Radarr/Lidarr live telemetry & counts |
| | `GET` | `/api/arr/pipeline` | Conduit's Scent Trail pipeline browser |
| | `POST` | `/api/arr/pipeline/{id}/re-search` | Trigger automatic re-search in Sonarr/Radarr |
| | `GET` | `/api/arr/grabs` | Grab records (search, status and `zone` filters) |
| | `GET` | `/api/arr/search/releases` | Interactive release search for one movie, episode, season or album (returns `422` with `need_season` and the series' seasons when a season must be chosen) |
| | `POST` | `/api/arr/search/grab` | Grab a release picked from that search |
| **Plex & Ombi** | `POST` | `/api/plex/inbound` | Plex scrobble webhook intake |
| | `POST` | `/api/plex/oauth/pin` \| `/poll/{id}` \| `/add-server` | Plex account OAuth device-linking flow |
| | `POST` | `/api/plex/refresh` | Trigger a full Plex library refresh |
| | `POST` | `/api/ombi/inbound` | Ombi request/issue webhook intake |
| **Queue Routing** | `GET` | `/api/sync/routes` | Active routing table & UHD markers |
| | `POST` | `/api/sync/classify` | Classify release into destination queue |
| | `GET` | `/api/sync/hook-script` | Generate the fetcher done-hook script (sh, py, pl) |
| **Settings** | `GET`/`PUT` | `/api/settings` | Get / update system configuration |
| | `POST` | `/api/settings/backup` \| `/restore` | Encrypted AES-GCM backup export/import |
| | `POST` | `/api/settings/rekey-db` | Rekey SQLCipher database passphrase |
| **Stats** | `GET` | `/api/stats/current` | Live cluster totals & breakdowns (node/tracker/media type) |
| | `GET` | `/api/stats/history` | Historical stats snapshots (trend charts) |
| | `GET` | `/api/stats/peer-clients/history` | Sampled remote peer-client breakdown history |
| **Telemetry** | `GET` | `/metrics` | Prometheus metrics endpoint |
| | `GET` | `/api/system/stats` | Hardware CPU/Memory/Disk stats |
| | `GET` | `/api/system/health` | Fetcher node & tracker circuit-breaker health |
| | `GET` | `/api/system/engines` | Background engine ("Platform Health") status |
| | `GET` | `/api/events` | System Log entries (`level`, `event_type`, `q` and `limit` filters) |
| | `GET` | `/api/ws` | Real-time WebSocket telemetry + channel stream |

---

## 📜 License
MIT License. Crafted with ❤️ for media automation power-users.
