# Conduit

**The center of your media setup.** Conduit sits between your torrent clients, Sonarr, Radarr, Lidarr, Plex and
everything around them, and takes care of the parts that usually need a person, a script or a cron job: getting
each download to the right place, matching it to the right movie or episode, replacing dead torrents, keeping
your disks from filling up, and telling you when something needs you.

It's one Rust daemon with a web app and a mobile app. It works with Transmission, qBittorrent, Deluge and
Synapse, in any mix, on as many machines as you like.

![The Conduit dashboard: live download and upload speed across two fetchers, pending fetches, and 24 hours of bandwidth](docs/screenshots/dashboard.png)

<sub>Screenshots come from the [built-in demo](#-try-the-demo): every title, tracker and server in them is made up.</sub>

---

## The hassle it takes away

| Without Conduit | With Conduit |
|---|---|
| A torrent client per machine, each with its own web page. | Every torrent on every client in one list, with the poster and the show or movie it belongs to. |
| Blackhole folders and copy scripts between your downloader and the Arr apps. | Sonarr, Radarr and Lidarr hand releases straight to Conduit, which sends each one to the client you chose and tells the app when it's ready. |
| A file named `final-cut-v2.mkv` that Radarr won't import. | Every download is tracked from grab to import, so the Arr app knows exactly what it is. When it still needs help, Conduit fills in the movie or episodes and lets the app check again. |
| Adding a torrent by hand, then adding the movie in Radarr, then importing it yourself. | Drop the `.torrent` in a watch folder. Conduit downloads it, works out what it is, and lets you add the title with one click if your library doesn't have it yet. |
| Opening Radarr to add a movie, and a second Radarr to get it in 4K. | Search once in Conduit, on the web or your phone, and add it to either library from there. |
| Radarr refuses a download because it has a "better" copy, and you wanted this one. | The bell shows both files side by side, and one click has Radarr swap them. |
| "Where's my movie?" means checking four apps. | One page per title, from the request to Plex, showing the exact step where it's stuck. |
| A tracker drops a torrent ("unregistered") and the episode silently never arrives. | Conduit removes it, blocklists that release, and searches for a replacement for just that episode or movie. |
| The download disk fills up overnight. | Conduit makes room by removing the torrents that have seeded longest, and never touches your library. |
| Finding out something broke days later. | A bell keeps everything that needs you at the top until it's fixed, and your chat channel gets told once. |
| Plex, Trakt, requests and notifications each set up in every app. | One place that rescans Plex, syncs watched status to Trakt, follows requests and sends notifications. |

---

## What it does

### 📥 One download client for every Arr app
Sonarr, Radarr and Lidarr use Conduit as their download client through the qBittorrent client they already have.
Per instance, you choose which fetchers get its releases (the 4K Radarr can use the 4K fetcher, for example), a
fallback, and how the paths differ between containers. **Settings → Arr Stack** sets it up in the Arr app for you
and checks that the app can see the download folders. If you used Torrent Blackhole before, Conduit turns it off by
itself once nothing it started is left.

Each download is tracked by its infohash from grab to import, and the Arr app sees the name of the release it grabbed,
so oddly named files still import as the right thing. When an import stalls, Conduit does what you'd do in the
app's Manual Import screen, but never forces past a real rejection. [How it works](docs/download_client.md).

### 🧲 Torrents you add yourself
Drop a `.torrent` or `.magnet` file in a **watch folder**, one per zone or app. Conduit sends it to the right fetcher
and asks the Arr app what it is. If it's in the library, it imports like anything else. If it isn't, Conduit
suggests the title it thinks it is, with the poster, and one click adds it to Radarr or Sonarr and uses the
download. Nothing is searched for, so you never get a second copy. Torrents added straight on a fetcher can be
picked up the same way.

### 🔎 Find it, add it, follow it
- **Search everything** (Ctrl/Cmd+K): torrents, your Sonarr and Radarr libraries, titles you don't have yet, and history.
- **Add movies and shows without leaving Conduit.** Pick a new title, then the library (regular or 4K, say), quality
  profile and folder, already filled in with what most of that library uses. For a show, choose future episodes, the
  latest season, the first one or all of them. **Add and search now**, or just add it. It starts on future episodes
  only, so a back catalogue never downloads by accident.
- **The title page** tells one movie's or show's whole story: who asked for it, each library's copy side by side, every
  download with the time of each step, what Plex has, and a grid of episodes. A library that doesn't have it yet gets
  an **Add** button.
- **Release search:** pick a specific release from your indexers through Sonarr or Radarr.

### 🔔 Tells you what needs you, and nothing else
The bell at the top right lists what needs a person, until it's fixed or dismissed, with a history below of what Conduit
did by itself:
- **Downloads no app recognises**, and files in a queue folder that nobody is tracking. Pick what they are.
- **Imports the app refused.** When the only reason is a better copy in your library, compare the two files and
  replace it anyway, or keep what you have. Sonarr or Radarr does the replacing, only when you confirm.
- **Grabs that don't make it.** Every grab is followed until it's imported and in Plex, and the bell says where one got
  stuck or vanished. You set how long each step may take.
- **Quality surprises:** 4K headed for the regular library, an unusual quality profile, or a file far bigger than normal,
  while you can still cancel it.
- **Apps and fetchers that are down.**

The dashboard and Pipeline page show the same list. New problems go to Mattermost, Discord, Pushover or any webhook,
once, and a message that can't be delivered is tried again for about 15 minutes.

### 🩹 Fixes what it safely can
- **Unregistered torrents:** removed from the fetcher, blocklisted in the Arr app, and replaced by a search for
  just that movie, episode or season. Never a whole-series search, and never anything else a tracker complains about.
  At most 10 an hour per fetcher, and none while a tracker or fetcher looks broken; the bell tells you when.
- **Damaged downloads:** when Transmission or Synapse (2.5+) reports a corrupt piece, Conduit has it verify the torrent and
  download the bad pieces again, then Radarr or Sonarr replaces the library's copy. qBittorrent and Deluge don't notice
  damage themselves, so an optional schedule verifies their torrents in turn. If it keeps happening, the bell says to check the disk.
- **Tracker outages:** when a tracker starts failing, Conduit pauses its torrents except one "canary", and
  resumes them all when the canary gets through. Torrents you paused stay paused.
- **Space:** when a fetcher's disk runs low, Conduit removes the torrents with the longest seed time and highest
  ratio, only as many as it needs, after a minimum seed time. Fetchers sharing one disk are handled together.
- **Conduit never deletes files from your library.** It only removes torrents and their data from the fetchers.

### 🗂️ Every torrent, every client, one place
- Every torrent on every fetcher in one list, filtered by fetcher, tracker, status or media, with posters,
  quality and the grab it came from.
- Details for any torrent: speed, peers, files, trackers with their announce times, any error in full, and its Scent Trail:
  grabbed, fetched, imported, and repaired if its data went bad.
- Start, pause, delete, move, re-announce or reorder, one at a time or in bulk, the same way on every backend
  (where the daemon supports it). Move a torrent from
  one fetcher to another. Turtle mode for every fetcher at once.

### 🛡️ One blocklist for every fetcher
- **Combine as many lists as you like:** give Conduit their addresses, or pick a well-known one. It merges them without
  duplicates, keeps them up to date and hosts the result.
- **Every fetcher gets it**, each in the way it supports: Transmission, Synapse 2.4+, Deluge and qBittorrent 5.3+.
- **Search it** to see whether an address is blocked and which list says so. Add your own entries, and ones that must never be blocked.

### 📺 Libraries, zones and copies
- **Zones** run separate stacks side by side, such as a regular library and a 4K one, each with its own Sonarr,
  Radarr, Lidarr, Plex servers and fetchers. Everything (webhooks, matching, searches, rescans) stays within its zone.
- **Copy a library** from any instance to any other, with its own root folder and quality profile per target.
- **Pipeline and Archive:** every grab from grab to import, with a timeline that follows a title across
  replacements, kept after the torrent is gone.
- Conduit checks that each app's webhook points at it, and can set it up for you.

### 🎬 Plex, Trakt and requests
- After an import, rename or delete, Conduit asks Plex to rescan just that folder, on the right server for the
  zone. Link Plex with a PIN; no token copying.
- Plex plays sync to Trakt as watched (for the owner's account only), with Trakt linked by device code.
- Webhooks from Ombi, Overseerr/Jellyseerr, Jellyfin and Bazarr join the same history and notifications.

### 📊 See how it's all doing
- A dashboard with live speeds, pending fetches and what needs attention, plus tabs for your media apps,
  fetchers, and tracker and engine health.
- **Stats:** totals and 24h/7d/30d trends by fetcher, tracker and media type, top torrents, and which peer clients
  connect to you.
- **Weekly summary:** what was added, what went wrong, which indexers gave trouble and how full your disks are, sent on
  the day and hour you pick.
- **System Log:** what Conduit did and why, including outages and recoveries in plain words.
- **Platform Health:** every background engine's state; a crashed one restarts by itself and you can see it.
- Prometheus `/metrics` and an InfluxDB v2 pusher.

### 📱 Web and mobile
The web app updates live over one WebSocket. The Flutter mobile app ([`mobile/`](mobile/README.md)) pairs by QR code
and talks only to Conduit, so your phone never needs to reach the apps behind it, or hold their keys:
- **The bell in your pocket:** say what a download is, retry an import or replace the library's copy.
- **Search and add** movies and shows, with the same choices as on the web.
- **A bandwidth graph you can touch:** drag to read any moment and its busiest torrents, pinch to zoom, or follow it live.
- **Made for tablets too:** a sidebar with live speeds and every fetcher, and lists with their details side by side.
- **App lock** with your fingerprint or face, a PIN, or both.
- **Paired devices:** see every phone and tablet that's signed in, and revoke a lost one right away.

<p align="center">
  <img src="docs/screenshots/mobile-health.png" height="420" alt="The mobile app's Health screen, with torrent counts and the bandwidth graph">
  <img src="docs/screenshots/mobile-add.png" height="420" alt="Adding a movie from the phone: library, quality profile and folder">
</p>

![The app on a tablet: a sidebar with speeds and fetchers, the torrent list, and one torrent's details beside it](docs/screenshots/mobile-tablet.png)

### ⚡ Light on your server
A setup with about 1,600 torrents runs in roughly 100 MB of memory and a couple of percent of one CPU core.

### 🔒 Secure by default
Users with roles (admin, operator, requester, viewer) and SSO through OIDC, two-factor sign-in, Argon2id
passwords, a fully encrypted database (SQLCipher), scoped API tokens, encrypted config backups (scheduled, to a
folder, WebDAV or S3), HTTPS for the web app, and HTTPS to every app and fetcher, including ones signed by your own
certificate authority.

---

## 📸 A tour

| | |
|---|---|
| ![Every torrent on every fetcher in one table, with posters, quality, tracker and progress](docs/screenshots/fetchers.png) | ![One torrent's details: speed, ETA, peers, the media it belongs to and its timeline](docs/screenshots/torrent-details.png) |
| **Fetchers.** Every torrent on every daemon, matched to the show or movie it belongs to. | **Torrent details.** Live speed and peers, plus where the download came from and what happened to it. |
| ![The pipeline: each grab from Sonarr and Radarr and how far it has got](docs/screenshots/pipeline.png) | ![A movie's timeline from grab to import](docs/screenshots/media-timeline.png) |
| **Pipeline.** Each Sonarr/Radarr grab, from grabbed to downloading to imported. | **Timeline.** Every grab, import, removal and re-search for one title, even across replacements. |
| ![Choosing a release from the indexers without leaving Conduit](docs/screenshots/release-search.png) | ![Stats: totals, trends and breakdowns by fetcher, tracker and media type](docs/screenshots/stats.png) |
| **Release search.** Search the indexers through Sonarr/Radarr and grab a specific release. | **Stats.** Totals and 24h/7d/30d trends, by fetcher, tracker and media type. |
| ![Adding a movie from search: library, quality profile and folder](docs/screenshots/add-title.png) | ![The title page: a movie's copy in the regular and 4K libraries, and each download's steps from grab to Plex](docs/screenshots/title-page.png) |
| **Add from search.** Pick the library, profile and folder, and have Radarr or Sonarr look for it. | **Title page.** Each library's copy, and every step from the grab to Plex. |
| ![Swarm and health: tracker health with circuit breakers](docs/screenshots/dashboard-swarm.png) | ![Media Apps: Sonarr and Radarr library size, missing items and queues](docs/screenshots/dashboard-media-apps.png) |
| **Swarm & Health.** Tracker health, circuit breakers, fetcher daemons and background engines. | **Media Apps.** Library size, missing items and queues for each Sonarr/Radarr. |
| ![The System Log: grabs, removed unregistered torrents, tracker outages and recoveries](docs/screenshots/system-log.png) | ![Zones: a separate 4K stack with its own Sonarr, Radarr, Plex server and fetcher](docs/screenshots/settings-zones.png) |
| **System Log.** What Conduit did and why, including outages and recoveries. | **Zones.** Run a second stack (like 4K) with its own Arr apps, Plex servers and fetchers. |
| ![The setup guide's list of webhook addresses for each app](docs/screenshots/setup-connect.png) | ![The Ghost Archive: every grab, kept after the torrent is gone](docs/screenshots/archive.png) |
| **Setup guide.** Walks through the whole stack and lists the webhook address for each app. | **Archive.** Every grab is kept, even after its torrent has left the fetcher. |

---

## How it fits together

```mermaid
flowchart LR
    subgraph Apps ["Your media apps"]
        Arr["Sonarr / Radarr / Lidarr"]
        Req["Ombi / Overseerr / Jellyfin / Bazarr"]
        Plex["Plex"]
    end
    subgraph Conduit ["Conduit"]
        DL["Download client"]
        Watch["Watch folders"]
        Brain["Pipeline, matching, notices"]
        Care["Unregistered fixes, tracker breaker, space manager"]
    end
    Fetchers["Fetchers: Transmission, qBittorrent, Deluge, Synapse"]
    Queue["Queue folders"]
    You["You: web app, mobile app, bell, chat"]

    Arr -- "releases" --> DL
    Watch --> DL
    DL --> Fetchers
    Fetchers -- "finished files (done hook)" --> Queue
    Queue -- "import" --> Arr
    Arr -- "webhooks" --> Brain
    Req -- "webhooks" --> Brain
    Brain -- "rescan this folder" --> Plex
    You -- "search and add titles" --> Brain
    Brain -- "add and search" --> Arr
    Plex -- "plays" --> Brain
    Care --> Fetchers
    Brain --> You
```

A fetcher's done hook copies (or hard-links) each finished download into the queue folder Conduit picks for it,
where the Arr app imports it.

---

## Supported apps

| App | What Conduit does with it |
|---|---|
| **Transmission** | Full control over RPC |
| **qBittorrent** | Full control over the Web API v2 |
| **Deluge** | Full control over its Web JSON-RPC |
| **Synapse** | Full control over gRPC, with a live stream of changes and alerts |
| **Sonarr, Radarr** | Download client, webhooks, release search, narrow re-searches, adding titles, library copies, live stats |
| **Lidarr** | Download client, webhooks, library copies, live stats |
| **Plex** | Targeted rescans, plays for Trakt, several servers, PIN sign-in |
| **Trakt** | Watched status from Plex |
| **Ombi, Overseerr/Jellyseerr, Jellyfin, Bazarr** | Webhooks into the history and notifications |
| **Mattermost, Discord, Pushover, any webhook** | Notifications |
| **Prometheus, InfluxDB v2** | Metrics |

Every fetcher backend speaks the same internal interface, so a new one is a driver crate, not a new UI.

---

## 🚀 Getting started

### 1. Start it

Save this as `docker-compose.yml`. The image is on [Docker Hub](https://hub.docker.com/r/booksarestillbetter/conduit),
for Intel/AMD and ARM:
```yaml
services:
  conduit:
    image: booksarestillbetter/conduit:latest
    container_name: conduit
    restart: unless-stopped
    ports:
      - "4242:4242"
    volumes:
      - ./data:/data      # settings and database
      - ./queue:/queue    # the folder your watch and queue folders are in
    environment:
      - TZ=UTC
```

Run:
```bash
docker compose up -d
```
To update later: `docker compose pull && docker compose up -d`. For a fixed version, use a tag such as `0.41.1` instead of `latest`.

Open the web UI at `http://<host>:4242`. The first visit asks you to create the admin account, then a setup guide walks through the rest of the stack, one step at a time:

1. **Name** — what this Conduit is called in the sidebar and browser tab.
2. **Fetchers** — each Transmission, qBittorrent, Deluge or Synapse daemon.
3. **Arr apps** — Sonarr, Radarr and Lidarr, with a connection test; a separate library (such as 4K) goes in its own zone.
4. **Media routing** — queue folders and classification rules, plus the done-hook script generator with install steps for each daemon.
5. **Plex & Trakt** — link Plex so Conduit can ask it to rescan new items, and optionally Trakt for watched status.
6. **Notifications** — Mattermost, Discord, Pushover or a generic webhook.
7. **Connect apps** — every webhook address to paste into Sonarr, Radarr, Lidarr, Plex, Ombi, Overseerr/Jellyseerr, Jellyfin and Bazarr, with where to find the setting and the header to add if you set a webhook secret.

Every step can be skipped. Reopen the guide any time with **Setup guide** at the top of Settings. Open Conduit by its network name or IP address (not `localhost`) before the last step, so the addresses it lists work from your other machines.

### 2. Let the Arr apps use Conduit

In **Settings → Arr Stack**, open **Download client** on each Sonarr, Radarr or Lidarr: choose its fetchers, check
the folders, and **Connect**. Conduit adds itself as a qBittorrent client in that app and hands over from
Blackhole. Then add watch folders under **Torrents you add yourself** if you drop torrents in by hand. The full
walk-through is in [`docs/download_client.md`](docs/download_client.md).

### 🔐 HTTPS and your own certificate authority

**Serving Conduit over HTTPS.** Put a certificate and its key in `/data/ssl/` (for example `fullchain.pem` and `privkey.pem`), or point `CONDUIT_SSL_CERT` and `CONDUIT_SSL_KEY` at them. The container finds them on start and serves the web UI and API over HTTPS on port 443 (change it with `CONDUIT_HTTPS_PORT`, and publish it, e.g. `"443:443"`). `CONDUIT_SSL_REDIRECT=true` sends plain-HTTP visitors to HTTPS.

**Trusting a home or company CA.** If Sonarr, Radarr, Lidarr, Plex or a fetcher uses a certificate signed by your own CA, Conduit refuses it until it trusts that CA (the error says `invalid peer certificate: UnknownIssuer`). To import the CA:

1. Copy the CA's **public certificate** (PEM, the file that starts with `-----BEGIN CERTIFICATE-----`) into `/data/ca-certificates/`, e.g. `./data/ca-certificates/home-ca.crt`. Several files are fine, and one file may hold several certificates.
2. Restart the container. The log shows `[CONDUIT-CA] Trusting 1 extra CA certificate file(s) from /data/ca-certificates.`
3. Change the app's address in Conduit to `https://…`. Every outbound connection (Arr apps, Plex, Trakt, notifications and every fetcher, Synapse included) now accepts certificates from that CA.

Never put the CA's private key there. Any file that contains a private key is skipped, with a warning in the log. The trusted set is rebuilt on every start, so deleting a file and restarting stops trusting it. Use `CONDUIT_EXTRA_CA_DIR` to read the certificates from another folder.

**Fetchers over HTTPS.** Each fetcher node has **Use HTTPS** and **Check the certificate** switches (Settings → Retrievers, where the fetchers are). Leave the check on when the fetcher's certificate comes from a public or imported CA; turn it off only for a self-signed certificate on your own network. Synapse nodes need Synapse 2.3 or newer with a certificate set.

**The other direction: webhooks to Conduit over HTTPS.** Sonarr, Radarr and Lidarr call Conduit's webhook address, so when Conduit uses a certificate from your own CA, those apps must trust it too. Add the CA to their containers (most images trust PEM files in `/usr/local/share/ca-certificates/` after `update-ca-certificates`), then use **Switch to https://…** in Settings → Arr Stack. Each app tests the new address before saving, so nothing changes if it still can't connect.

---

## 🔌 The fetcher done hook

When a download finishes, the fetcher runs a small script that asks Conduit where it belongs and links or copies it into
the folder your Arr app imports from. The same script works for Transmission, qBittorrent and Deluge.

**The easy way:** Settings → **Node Media Routing** has a checklist for each fetcher. It gives you one command that installs
the script and tests the queue folders, and then Conduit switches it on in the fetcher for you.

**By hand:** download the script from the same page or the API (`sh`, `py` or `pl`), with an API token from Settings → API Tokens:
```bash
curl -s -H "Authorization: Bearer $CONDUIT_API_KEY" \
  "http://localhost:4242/api/sync/hook-script?format=sh" -o /config/conduit-fetch-hook.sh
chmod 755 /config/conduit-fetch-hook.sh
```

| Fetcher | Where to set it |
|---|---|
| **Transmission** | `script-torrent-done-enabled` and `script-torrent-done-filename` in `settings.json` |
| **qBittorrent** | Options → Downloads → Run external program on torrent finished: `/config/conduit-fetch-hook.sh "%N" "%K" "%D" "%T" "%F"` |
| **Deluge** | The Execute plugin: event "Torrent Complete", command `/config/conduit-fetch-hook.sh`, then restart Deluge |
| **Synapse** | No script needed: `[lifecycle.instructions]` in its config file |

The script queries Conduit's classification API on every completed download and executes whatever staging command is currently configured — falling back to sensible local heuristics if Conduit is temporarily unreachable, so downloads never get stuck waiting on the daemon.

**Settings → Node Media Routing** has a step-by-step checklist for each fetcher, and the shell hook's `--check` mode
tests every queue folder and reports back to Conduit.

---

## 🛠️ Local development

Needs **Rust** 1.94+ with `protoc`, and **Node.js** 20+.

```bash
(cd web && npm ci && npm run build)   # the Rust build embeds web/dist
cargo run -- --port 4242
cargo test --workspace
```

### 🐶 Try the demo

`demo/run.sh` starts a Conduit filled with made-up data, so you can look around without connecting anything:

```bash
demo/run.sh        # then open http://127.0.0.1:4343 and sign in as demo / conduit-demo-password
```

It runs small stand-ins for two Transmission fetchers, Sonarr and Radarr (plus a second pair for a "4K Library"
zone) and two Plex servers, all on 127.0.0.1, with a library of dog-parody movies and shows. Torrents download and
seed, the apps send real webhooks, and one torrent turns "unregistered" so you can watch Conduit replace it. A few
weeks of history fill the charts. `node demo/screenshots.mjs` retakes the screenshots above. See
[`demo/README.md`](demo/README.md).

---

## 📡 API

Every endpoint is documented in Swagger at **`/swagger-ui`** (spec at `/api-docs/openapi.json`). Live updates come
over the WebSocket at **`/api/ws`** (ticket sign-in; see Swagger). Webhook payloads Conduit understands are listed in
[`docs/webhook_reference.md`](docs/webhook_reference.md).

<details>
<summary>All REST endpoints</summary>

| Category | Method | Path | Description |
|---|---|---|---|
| **Auth** | `GET` | `/api/auth/setup-status` | Check if initial setup is needed |
| | `POST` | `/api/auth/setup` | Create the first admin account (first launch only) |
| | `POST` | `/api/auth/login` | User login (with optional 2FA code) |
| | `POST` | `/api/auth/logout` | Sign out this browser or device |
| | `GET` | `/api/auth/me` | Current authenticated user profile |
| | `POST` | `/api/auth/profile` | Update username |
| | `POST` | `/api/auth/change-password` | Update password |
| | `POST` | `/api/auth/2fa/setup` | Generate 2FA TOTP secret & QR Code |
| | `POST` | `/api/auth/2fa/verify` | Verify code and activate 2FA |
| | `POST` | `/api/auth/2fa/disable` | Disable 2FA |
| | `GET`/`POST` | `/api/auth/tokens` | List and create scoped API tokens |
| | `GET` | `/api/auth/users` | Users and their roles (admin only) |
| | `GET` | `/api/auth/oidc/login` | Sign in with your SSO provider |
| | `DELETE` | `/api/auth/tokens/{id}` | Revoke API token |
| | `POST` | `/api/auth/ws-ticket` | Issue a single-use WebSocket auth ticket |
| | `POST` | `/api/auth/mobile/pair-token` / `/pair` | Mobile app QR pairing |
| | `GET` | `/api/auth/devices` | Your paired phones and tablets (`all=true`: everyone's, admins) |
| | `PUT`/`DELETE` | `/api/auth/devices/{id}` | Rename one, or revoke it |
| **Blocklists** | `GET` | `/api/blocklists` | The combined list, each source and which fetchers use it (admins) |
| | `POST` | `/api/blocklists/refresh` | Download, merge and hand out the lists now |
| | `GET` | `/api/blocklists/search?q=` | Which lists have an address, range, host name or word |
| | `GET` | `/api/blocklist/{key}/all.p2p` | The combined list for fetchers (`ipv4.p2p`: without IPv6). The key stands in for a sign-in |
| **Torrents** | `GET` | `/api/torrents` | List unified torrents across all nodes |
| | `POST` | `/api/torrents` | Add torrent (magnet, URL, file payload) |
| | `GET` | `/api/torrents/stats` | Global cluster aggregate stats & speed |
| | `GET` | `/api/search` | Universal search: torrents, plus Sonarr's and Radarr's catalogs |
| | `GET`/`POST` | `/api/search/add` | Where a movie or show can be added and with what; add it (admins) |
| | `GET` | `/api/title` | Everything about one movie or show (`tmdb`, `tvdb`, `grab` or `download`): each library's copy, downloads and their steps, episodes |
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
| | `POST` | `/api/arr/pipeline/{id}/import` | Import a download Conduit's download client handled as the item it was grabbed for |
| | `GET` | `/api/arr/grabs` | Grab records (search, status and `zone` filters) |
| | `GET` | `/api/arr/search/releases` | Interactive release search for one movie, episode, season or album (returns `422` with `need_season` and the series' seasons when a season must be chosen) |
| | `POST` | `/api/arr/search/grab` | Grab a release picked from that search |
| | `GET` | `/api/arr/callbacks` | Whether each Arr instance's webhook points at Conduit |
| | `POST` | `/api/arr/callbacks/setup` | Write that webhook into the Arr app |
| **Download client** | `GET` | `/api/dlclient/instances` | Each Arr instance's download-client routing and status |
| | `POST` | `/api/dlclient/instances/inspect` | Read an instance's download clients and suggest a path mapping |
| | `PUT` | `/api/dlclient/instances/routing` | Fetchers, fallback, category and path mapping for an instance |
| | `POST` | `/api/dlclient/instances/connect` | Add Conduit as the instance's qBittorrent download client |
| | `POST` | `/api/dlclient/instances/disconnect` | Remove it again (optionally turning Blackhole back on) |
| | `GET`/`PUT` | `/api/dlclient/intake` | Watch folders, and picking up torrents added on a fetcher |
| | `GET` | `/api/dlclient/library` | Search an instance's library by title |
| | `GET` | `/api/dlclient/catalog` | Search for titles an instance could add |
| | `*` | `/api/dlclient/{zone}/api/v2/...` | The qBittorrent Web API the Arr apps call (download-client keys only) |
| **Notices** | `GET` | `/api/notices` | What needs attention, and what happened |
| | `POST` | `/api/notices/read` | Mark them all as seen |
| | `POST` | `/api/notices/{id}/dismiss` | Dismiss one |
| | `POST` | `/api/notices/{id}/import` | Try a stuck import again |
| | `POST` | `/api/notices/{id}/match` | Say which movie or episodes something is, adding the title if it's new |
| | `GET`/`POST` | `/api/notices/{id}/replace` | Compare a refused download with the library's copy; replace it (admins) |
| **Plex, requests & more** | `POST` | `/api/plex/inbound` | Plex scrobble webhook intake |
| | `POST` | `/api/plex/oauth/pin` \| `/poll/{id}` \| `/add-server` | Plex account OAuth device-linking flow |
| | `POST` | `/api/plex/refresh` | Trigger a full Plex library refresh |
| | `POST` | `/api/ombi/inbound` | Ombi request/issue webhook intake |
| | `POST` | `/api/overseerr/inbound` \| `/api/jellyfin/inbound` \| `/api/bazarr/inbound` | Overseerr/Jellyseerr, Jellyfin and Bazarr webhooks |
| | `POST` | `/api/trakt/device/start` \| `/poll` | Link Trakt with a device code |
| **Queue Routing** | `GET` | `/api/sync/routes` | Active routing table & UHD markers |
| | `POST` | `/api/sync/classify` | Classify release into destination queue |
| | `GET` | `/api/sync/hook-script` | Generate the fetcher done-hook script (sh, py, pl) |
| **Settings** | `GET`/`PUT` | `/api/settings` | Get / update system configuration |
| | `POST` | `/api/settings/backup` \| `/restore` | Encrypted AES-GCM backup export/import |
| | `POST` | `/api/settings/rekey-db` | Rekey SQLCipher database passphrase |
| | `POST` | `/api/settings/backup/offsite` | Run the scheduled off-site backup now |
| | `GET` | `/api/ui/bootstrap` | Names, links and zones the web and mobile apps show |
| **Stats** | `GET` | `/api/stats/current` | Live cluster totals & breakdowns (node/tracker/media type) |
| | `GET` | `/api/stats/history` | Historical stats snapshots (trend charts) |
| | `GET` | `/api/stats/peer-clients/history` | Sampled remote peer-client breakdown history |
| | `GET` | `/api/stats/summary` | How the last 7 days went |
| | `POST` | `/api/stats/summary/send` | Send that summary to the notification targets now |
| | `GET` | `/api/stats/top-torrents` | Top torrents by upload, download or ratio |
| **Telemetry** | `GET` | `/metrics` | Prometheus metrics endpoint |
| | `GET` | `/api/system/stats` | Hardware CPU/Memory/Disk stats |
| | `GET` | `/api/system/health` | Fetcher node & tracker circuit-breaker health |
| | `GET` | `/api/system/engines` | Background engine ("Platform Health") status |
| | `GET` | `/api/system/overview` | A small health snapshot (what the mobile app's first screen shows) |
| | `GET` | `/api/events` | System Log entries (`level`, `event_type`, `q` and `limit` filters) |
| | `GET` | `/api/ws` | Real-time WebSocket telemetry + channel stream |

</details>

---

## 📜 License

MIT. Made for people who'd rather watch their media than babysit it.
