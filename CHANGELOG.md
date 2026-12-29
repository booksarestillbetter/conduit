# Changelog

All notable changes to the **Conduit** project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

## [0.43.4] - 2026-12-29

### Changed
- **Mobile app 1.5.2**, built with the updated packages from 0.43.3. Nothing in the app works differently.

## [0.43.3] - 2026-12-29

### Security
- **Search hides tracker passkeys from read-only accounts.** Universal search now strips private tracker passkeys for viewers and requesters, matching the main Torrents list and live updates. Read-only accounts also no longer receive raw webhook payloads in search, a torrent's details, or the grab, pipeline and request lists.
- **Safer blocklist downloads and hosting.** A public blocklist can no longer redirect Conduit to an address on your own network. Lists you host yourself still work. Conduit also caps unpacked size at 256 MB and 2,000,000 entries per list, streams the combined file instead of buffering it in memory, checks its key in constant time, and rate-limits requests.
- **Hardened download-client sign-ins and account routes.** The qBittorrent-compatible `auth/login` endpoint now slows down repeated wrong passwords (a correct one always gets through), caps active sessions, and marks its cookie `Secure` over HTTPS. Account settings, 2FA, and mobile pairing now require a signed-in user session rather than an API token, and pending pairing codes are capped.
- **Tighter web image policy and links.** External image loads in the web UI are restricted to HTTPS (posters are already proxied through Conduit), and the Plex sign-in popup link uses `noopener,noreferrer`.

### Changed
- **Updated dependencies:** Refreshed compatible Rust crates (including TLS and HTTP libraries), web packages, mobile app packages, and the Docker Rust builder image (`rust:1.99-slim-bookworm`). Tests and builds use the same Rust version.

## [0.43.2] - 2026-12-29

### Fixed
- **Removing a download from Radarr's, Sonarr's or Lidarr's queue ends its notices.** Conduit took "remove from download
  client" as a removal, but kept waiting for the import and said later that it never came. Only *Ignore Download* was
  understood. A download that failed is still reported.
- **A dismissed notice about a grab stays dismissed.** It came back after every restart of Conduit.
- **A download you chose to leave alone is left alone for good.** Conduit forgot that after 30 days, so a file still in a
  queue folder was listed again. Downloads whose torrent is still on a fetcher aren't forgotten either; with adoption
  turned on, they could be picked up as new.

## [0.43.1] - 2026-12-29

### Fixed
- **A movie is no longer shown as an episode of a show with a similar name.** Older versions could file a show's episode
  on the movie's record, and the movie kept that season and episode. Those records are cleaned up once, at the first
  start. The download itself was always filed as a movie.
- Two titles are only taken for the same one if one contains the other as whole words, and never when their TMDB or TVDB
  ids differ. A title that was merely part of another word could match before.

## [0.43.0] - 2026-12-29

### Added
- **A scheduled data check for qBittorrent and Deluge.** Transmission, and Synapse from 2.5.0, report damaged data by
  themselves. These two don't: they upload whatever is on the disk. Conduit can now have them verify their finished
  torrents, one at a time, and repairs what's damaged the same way. You choose the hours, how much may be read a day and
  how often each torrent has its turn. It's off until you turn it on under Settings → Rules, because every file is read
  in full and a torrent doesn't seed meanwhile.
- If the check finds none of a torrent's data, it stops that torrent instead of downloading everything again, pauses, and
  the bell says so: that's usually a disk that isn't connected. It also pauses after three damaged torrents in a day.
- **Repairs show in the torrent's Scent Trail:** when bad pieces were found, when they were downloaded again, and when
  the library's copy was replaced, or why it wasn't.

### Fixed
- After a repair, the bell could name much less damage than there was, because Conduit only looked every two minutes.

## [0.42.0] - 2026-12-29

### Added
- **Damaged downloads repair themselves.** When Transmission reports a corrupt piece, Conduit has it verify the torrent,
  so every bad piece is found and downloaded again. One at a time per fetcher. If the damage comes back, or more than
  three downloads on one fetcher are damaged in a day, it stops and the bell says to check the disk. Missing files and
  other errors are left alone. Turn it off under Settings → Rules.
- **The library gets the repaired file too.** Its copy was made from the same damaged data, so Radarr or Sonarr replaces
  it with the good one. Only a file of exactly the same size is replaced; an upgrade you've added since is left alone.
  The bell says when it couldn't be done.
- **A torrent's error is shown at the top of its details,** on the web and in the app, with what it means and a button
  to verify damaged data. Before, you only saw the word "Error". (App 1.5.1.)

### Fixed
- Verifying a finished torrent that turned out to have bad pieces copied it into the import queue a second time once they
  were downloaded again.

## [0.41.6] - 2026-12-28

### Changed
- **Dropped episodes of a finished season are handled as a season.** Trackers often remove single episodes once a season
  pack is out. If your library has the whole season, Conduit removes the torrent and searches for nothing. If episodes
  are missing, it has Sonarr get them by themselves, or, when no indexer has them any more, a season pack to replace the
  whole season. A pack of lower quality than what you have only fills the gap. This happens at most once a day per
  season. Seasons still airing work as before.

### Fixed
- **Migrating a torrent to another zone's fetcher now moves it to that zone's Sonarr, Radarr or Lidarr too.** Only the
  torrent moved before: the old app kept tracking it, and the new one never heard of it, so it wouldn't have been
  imported. If the new app doesn't recognise it, the bell asks what it is. This needs "Remove torrent from source node".
- Dropping a torrent in a zone's watch folder now also takes over a download that is already on that zone's fetcher but
  filed under another zone. It used to be ignored as "already being downloaded".
- A replacement search could be for the wrong episode when the saved record of a download was about another one. The
  episode in the torrent's own name now decides.
- Migrating says so when the old fetcher didn't remove the torrent, instead of leaving it there silently.
- Picking a different zone for a download in the bell no longer leaves Conduit waiting for the first one to import it,
  and its record no longer keeps the first app's movie or show number.

## [0.41.5] - 2026-12-27

### Changed
- Unregistered torrents are now judged per tracker. If a tracker dropped some torrents but still serves the rest, Conduit keeps removing the dropped ones, at most 10 an hour. If more than half of what a tracker has on a fetcher is unregistered at once, only that tracker's torrents are left alone. The limit that stops all removals on a fetcher went from 2% to 5% of its torrents.
- The dashboard's **Errors** number now includes finished torrents, like the mobile app's, and clicking it lists them.

### Added
- The bell now says when unregistered torrents aren't being removed, or are being removed slowly, and why. Before, only a chat message did, once.

### Fixed
- Removals could stop on a fetcher for good. When a season's episodes were dropped together and came to more than 2% of the fetcher, nothing there was removed any more, not even other unregistered torrents.

## [0.41.4] - 2026-12-25

### Changed
- Your tracker rules now come before anything Conduit guesses from a name. A saved guess used to win, so a torrent from a movies-only tracker could end up in the music queue. The tracker also decides which app Conduit asks what a torrent is: a TV tracker's torrents are only looked up in Sonarr, a movie tracker's in Radarr and a music tracker's in Lidarr, and torrents from a tracker for something else aren't looked up at all. What an Arr app grabbed itself still comes first, because that app is waiting for the file.

### Fixed
- Short tracker names in the tracker lists, such as `ab` or `red`, only match whole words. Before, `ab` matched any address with those two letters in it.
- Videos are never guessed to be music. A video whose name happened to contain an artist or album could be matched to it and copied to the music queue. A match that was already saved no longer decides the queue either. What Lidarr itself grabbed isn't affected.
- The built-in filename rules for music (`FLAC`, `AAC` and so on) skip videos, whose names often list the audio format. Rules you wrote yourself still apply to everything.

## [0.41.3] - 2026-12-25

### Fixed
- Disk images and software go to the misc queue. Conduit used to look them up by name like any other download, so an operating system image with a date in its name could be taken for an album and copied to the music queue. Your own tracker and filename rules still come first.
- A download added by hand is only taken for music when its name mentions the artist or the album. Before, the first search result was used, however unrelated.

## [0.41.2] - 2026-12-25

### Fixed
- Synapse torrents always showed 0 uploaded. The real total now shows, in the torrent list, Top Torrents and the weekly summary. **It needs Synapse 2.4.2**; older ones still show 0. What was uploaded before the update counts towards the all-time total, not as today's traffic.
- When a fetcher crashed and lost its last few minutes, or a torrent was rechecked, its total could go down a little, and Conduit then counted everything it had ever moved a second time.
- The README's Docker example now uses the published image. It told people to build one, which fails without the source code, and mapped folders Conduit doesn't use.

## [0.41.1] - 2026-12-24

### Changed
- **Media routing switches itself on in qBittorrent and Deluge too.** The checklist in Settings → Node Media Routing now has the same **Turn it on** button for them as for Transmission: it sets qBittorrent's "Run external program on torrent finished", or adds the script to Deluge's own Execute plugin next to any commands you already have. The checklist also names the client you're connecting instead of always saying Transmission.

### Fixed
- The done-hook script didn't work in Deluge, which passes the torrent's details in another order. It copied nothing. **Install the script again** (step 3 of the checklist) if you use Deluge or qBittorrent; Transmission needs no change.
- The guide and README said to enter only the script's path in qBittorrent, which left the script without a torrent name. They now show the full command.
- A torrent renamed in qBittorrent is now found by its name on disk.

## [0.41.0] - 2026-12-24

### Added
- **Blocklists for every fetcher** (Settings → Blocklists, off until you turn it on): add the addresses of as many lists as you like, or pick a well-known one. Conduit downloads them, merges them into one list without duplicates, hosts it, and gives it to Transmission, Synapse, Deluge and qBittorrent. It reads PeerGuardian (P2P), eMule (DAT), CIDR, plain addresses, hosts files and host names, as text, gzip or zip, and updates them every day or as often as you set.
  - **Search** an address, range, host name or word to see whether it's blocked and which list says so.
  - Add your own entries, and addresses that must never be blocked. Home network and Tailscale addresses never are.
  - Leave out any fetcher, and see for each one whether it has the list. The page warns you when your lists cover so much of the internet that downloads may suffer.
  - A list that can't be downloaded keeps its last copy, and the bell tells you after three failed tries.
  - Transmission's own blocklist address is replaced by Conduit's. Deluge's Blocklist plugin is turned on. qBittorrent needs 5.3 or newer, and keeps the bans you added yourself. Synapse needs 2.4 or newer.
- **Paired devices:** click your username, then **Mobile App**, to see every phone and tablet signed in to your account, with its name, app version, when it was paired and when and where it was last used. Rename one, or **Revoke** it to sign it out right away, live updates included. Admins see everyone's in Settings → Users.
- When a new device is paired, the bell's history, the System Log and your chat channels (the **Errors** category) say so, with the account and address, so one you didn't expect doesn't go unnoticed.
- **Mobile app 1.5.0:** tells Conduit the device's model, such as "Pixel Tablet", instead of calling every phone "Conduit Android". Pairing the same device again replaces its old entry.

### Changed
- **Everyone has to sign in once more after this update, and phones and tablets have to be paired again.** Older sign-ins can't be told apart, so they couldn't be listed or revoked. API tokens keep working.
- Signing out in a browser now signs out only that browser. Before, it also signed out every other browser, phone and tablet on the account. Changing your password still signs out all of them.
- Signing out in the mobile app now ends its sign-in on the server too. Before, it was only forgotten on the device.

### Fixed
- qBittorrent versions that name their sign-in cookie differently (seen with 5.3.1) refused everything after the sign-in, so Conduit couldn't use them.
- The in-app documentation said the pairing QR code is in Settings. It's under your username at the top right.

## [0.40.0] - 2026-12-24

### Added
- **Add movies and shows without leaving Conduit:** picking something new in search now opens Conduit's own box instead of Radarr's or Sonarr's page, in the web app and the mobile app. Choose the library (regular or a zone's, such as 4K), quality profile, folder and, for a show, which episodes to get, then **Add and search now** or **Add only**. A show starts on future episodes only, so nothing old is downloaded unless you ask for it. The title page also gets a button to add a title to a library that doesn't have it yet. Admins only.
- **Mobile app 1.4.0, made for tablets too:** on a wide screen a sidebar replaces the bottom bar, with the current speeds and every fetcher (tap one to see its torrents). Torrents and the pipeline show the list and the details side by side, and the Health page puts the graph next to the fetchers. It goes by the width available, so split screen and a phone on its side work as well.
- **A bandwidth graph you can touch (mobile app):** drag to read any moment and see which torrents were busiest then, pinch to zoom, drag with two fingers to move along, and hide or show either line. A new **Live** range follows the last five minutes, and peak and average are shown for what's on screen.

### Changed
- The mobile app now uses the web app's colors: green for download and downloading, blue for upload and seeding.
- The README, the in-app documentation and the guides cover everything added since 0.37, with pictures of the title page, adding a title, and the mobile app on a phone and a tablet.

### Fixed
- The status dots in the web app's search had the downloading and seeding colors the wrong way round.

## [0.39.0] - 2026-12-24

### Added
- **Replace the library's copy:** when Radarr or Sonarr turns a download down because the library already has a better copy, the bell now says so, with both qualities, and offers **Replace the library's copy…** and **Keep what I have**. Before anything happens you see both files with their sizes, whether the old one goes to a recycling bin or is deleted for good, and whether the quality profile may replace the new one again later. Radarr or Sonarr does the replacing, only when an admin asks for it, and never past another objection such as a sample. A file left in a queue folder can be imported the same way.
- **Mobile app 1.3.0:** the same choice, with the same comparison, in Notifications.

### Fixed
- When Radarr or Sonarr says a download needs a hand, Conduit now acts on it right away. The message only reached the System Log and chat before, so the bell took about 20 minutes to list it. For Conduit's own downloads you now get one chat message about it instead of two, and none if Conduit could finish the import itself.
- Conduit no longer asks Radarr or Sonarr again and again about a download they turned down for being no upgrade.

## [0.38.0] - 2026-12-23

### Changed
- **Lower memory usage on multi-core servers:** Conduit now caps its async worker pool (2–6 threads by default, overridable with `CONDUIT_WORKER_THREADS`), caps container Nginx workers to 2 by default (overridable with `CONDUIT_NGINX_WORKERS`), tunes jemalloc for fewer arenas and faster page return, and disables Linux Transparent Huge Pages for the Conduit process so large hosts no longer hold hundreds of megabytes of idle memory.
- **Much smaller binary and container image:** Embedded placeholder poster images are resized to thumbnail resolution (~1.6 MB total instead of ~71 MB) and release binaries strip debug symbols with thin LTO.
- **Less idle CPU and browser traffic:** Open dashboard tabs no longer load the whole torrent list again every 30 seconds while live updates are coming in. If those stop for 15 seconds, as after a laptop sleeps, the page notices, loads the list itself and reconnects. On the backend, telemetry ticks skip re-serializing all torrents when nothing changed, tracker passkey redaction is cached per snapshot, poster memory-cache hits are zero-copy, and background engines (pipeline, circuit breaker, transfer history) read torrents without cloning the entire pool.
- **Parallel Arr checks:** Zone stats polling and fetcher blackhole checks now query Arr instances concurrently instead of one at a time.
- **Leaner memory and database growth:** The in-memory grab lookup cache drops detail-only fields (overview, genres, episode IDs), the optional IP-to-ASN database uses packed string arenas and parallel IPv6 arrays, SQLite read connections are sized to 2 with explicit page cache limits, and clearing old history gives unused space back to the disk once the database has been compacted.
- **Raw webhook data is no longer kept for every step in a grab's history.** Only the latest event's data stays with each item. Nothing in Conduit showed the older ones, but the first start of this version removes them for good, so back up the database first if you want to keep them.

## [0.37.1] - 2026-12-22

### Fixed
- A notification that can't be delivered is now tried again for about 15 minutes. Before, Conduit tried twice within a second, so an alert was lost if Mattermost, Discord, Pushover or your webhook was away for a moment. An older card update never replaces a newer one.
- **Title page:** some older downloads showed an import from before the grab. Old records can share one ID between several downloads; a time that belongs to another download is now left out.

## [0.37.0] - 2026-12-22

### Added
- Conduit follows every new grab until it's imported and in Plex, and the bell says where it stopped if it doesn't get there: it never reached a fetcher, stopped downloading, vanished, wasn't copied to the queue folder, wasn't imported (or only some episodes were), or isn't in Plex. This covers grabs sent through Conduit, Blackhole and Usenet, and torrents you added yourself.
- It also says when a fetcher had already finished a torrent before it was grabbed. Its done-hook won't run again, so the download would otherwise wait forever without a word.
- Settings → Arr Stack → **Grabs that don't make it**: how long each step may take, or turn it off. It only tells you, and needs no access to the download folders, so remote fetchers and seedboxes work too.
- **Quality surprises:** the bell says so at grab time when 4K is grabbed for the regular library, a new title is on another quality profile than most of the library, or a file is much bigger than usual for its length. You can still remove it then; Conduit never stops one. Choose what counts in Settings → Arr Stack.
- **Weekly summary:** what each app added, what went wrong, which indexers gave trouble, how much was downloaded and uploaded, and how full the fetchers' disks are. It's sent on the day and hour you pick in Settings → Notifications, to targets with the new **Weekly Summary** category, and the last 7 days are on the Stats page. The forecast of when a disk is full starts after two days of measurements.
- **Title page:** one page per movie or show, from the request to Plex. It shows each library side by side (the regular one and 4K), every download with the time of each step and where it's stuck, and for a show which episodes you have, which are missing and which are in Plex. Open it from search, a pipeline item, a torrent or the bell. Step times start with this version; older downloads show what Conduit already knew.
- **Mobile app 1.2.0:** lock the app with your fingerprint or face, a PIN, or both. Pick how long after leaving the app it locks. After five wrong PINs you have to wait, longer each time. If you can't unlock it, signing out turns the lock off.

## [0.36.2] - 2026-12-21

### Fixed
- Searching torrents now matches words across the dots, dashes and underscores in release names: "the man" finds `The.Man.with.the.Bag…`. Before, only a single word or the exact dotted spelling found it. This applies to the Torrents list, the search bar and the mobile app (1.1.1).

## [0.36.1] - 2026-12-21

### Changed
- Android release builds of the mobile app are signed with your own key when `mobile/android/key.properties` exists, so every build can upgrade the app in place; without it they use the debug key as before. The mobile README explains how to make the key.

## [0.36.0] - 2026-12-21

### Added
- The mobile app (1.1.0) has the bell: a count on the Health, Torrents and Pipeline screens, a card on Health when something needs you, and a Notifications screen with what needs attention and the history. **Pick what it is** works from the phone, including adding a title that isn't in Radarr or Sonarr yet, and so do **Try importing again**, **Open its queue** and **Dismiss**.
- Mobile: the Pipeline has a **Needs attention** view, and a download Conduit handled can be imported from its details.
- `GET /api/system/overview` includes the bell's count (`attention`: open, unread, and whether the account may fix things) for operators and admins, so the app shows it without another request.

## [0.35.2] - 2026-12-21

### Changed
- The README is rewritten around what Conduit does for you: the download client, watch folders and adding titles, the bell, what it fixes by itself, zones, Plex and Trakt, stats and security. The endpoint list now includes search, the request-app webhooks, Trakt sign-in, users, off-site backups, top torrents and the health snapshot. Screenshots retaken from the demo.
- The download client guide says which instance checks the 4K queue folders for leftover files.

### Removed
- Outdated design and audit documents in `docs/` (the two code audits, the early engine and multi-daemon plans, the mobile app blueprint) and an unused copy of the poster placeholders. They remain in the git history.

## [0.35.1] - 2026-12-21

### Fixed
- The check for files left in queue folders no longer looks in the 4K folders for the main Radarr or Sonarr when a zone has its own instance of that app. Those folders belong to the zone, so a leftover there was offered to the wrong app, which then refused it as "not an upgrade".

## [0.35.0] - 2026-12-21

### Added
- **Pick what it is** can add the title for you. Besides the Arr app's library, it searches for movies and shows that aren't in it yet, with posters, and selects the best guess from the release name. Choose the quality profile and library folder (filled in with what most of that library uses), and Radarr or Sonarr adds it and takes the download in one step. It never searches for another copy, and a new show watches for future episodes only.
- API: `GET /api/dlclient/catalog`, and `add` on `POST /api/notices/{id}/match`.

## [0.34.1] - 2026-12-21

### Fixed
- Hidden files and folders are never treated as downloads. A Blackhole client lists a sync tool's hidden folder (`.sync`, for example) as a finished download that can't be imported; Conduit no longer reports those behind the bell, and they no longer keep it from turning Blackhole off after a handover. Hidden files such as the `._name` copies Macs write are skipped when importing too.

## [0.34.0] - 2026-12-21

Conduit now says when something needs you, and handles the torrents you add yourself.

### Added
- A bell at the top right: what needs attention stays at the top until it's fixed or dismissed, with a history below (imports, replaced unregistered torrents, space made). It covers downloads no Arr app recognises, downloads that are stuck, imports Sonarr/Radarr/Lidarr refuse, files left in a queue folder that nothing tracks, and fetchers or apps that can't be reached. Problems close themselves once they're gone. Admins and operators see it.
- The same list on the dashboard (only when there is something), a count next to Conduit Pipeline, and a **Needs attention** filter on the Pipeline page. New download problems are sent to your notification channels once, together.
- **Pick what it is**: search the Arr app's library from the notice and choose the movie, or the show and episodes. A download joins that app's queue; a leftover file is imported. Files the Arr app rejects are never forced, and when it can't check a file at all, Conduit imports it only if the library has no file for that title yet.
- Watch folders (Settings → Arr Stack → **Torrents you add yourself**): drop a `.torrent` or `.magnet` file in a folder per zone or app, and Conduit sends it to the right fetcher and into the Arr app's queue. This replaces keeping Blackhole on for torrents added by hand.
- Optionally, the same for torrents added straight on a fetcher or with Add Torrent, from the moment it's turned on. Removing one from the Arr app's queue never deletes the torrent you added.
- API: `/api/notices`, `/api/dlclient/intake` and `/api/dlclient/library`.

### Changed
- Docs: the README, the in-app Docs page and `docs/download_client.md` now explain how the 4K queue folder is chosen, what a ✗ in the download client's folder check means, how to keep torrents you add yourself importing, and what holds up the Blackhole handover. The in-app page also covers zones and Lidarr's webhook address.

### Fixed
- The download client's folder check follows each fetcher's **Per-Node Media Folder Overrides**, so a 4K fetcher that sends everything to the 4K folders no longer gets a ✗ for the normal one.
- Two download client messages pointed to a Settings page that doesn't exist; they now name Retrievers and Node Media Routing.
- Docs: corrected the Settings page names, the database encryption (SQLCipher uses AES-256, not AES-GCM), the Rust version needed to build, the order of the unregistered-torrent steps, what the queue cleaner deletes, and a README API table with rows under the wrong heading.

## [0.33.0] - 2026-12-21

Sonarr, Radarr and Lidarr can now use Conduit as their download client. With the Torrent Blackhole
client, the Arr app never learns which finished files belong to which grab, so it matches by name,
and a release with oddly named files waits as "Unknown Movie". Through Conduit every download is
tracked by its infohash from grab to import. Nothing changes until you set it up per instance in
Settings → Arr Stack. See `docs/download_client.md`.

### Added
- Conduit as a download client: the Arr apps' own qBittorrent client talks to Conduit at `/api/dlclient/<zone>`, and Conduit sends each release to the fetcher chosen for that instance. A zone with one fetcher uses it; Conduit never guesses between fetchers. When the fetcher is offline (or won't take the torrent), the download is held and added when it's back, or sent to a second fetcher if you allow that.
- Settings → Arr Stack → **Download client** on each instance: fetcher, fallback, category and path mapping (suggested from the instance's Blackhole folders, with a check that the Arr app can see the queue folders), and a button that sets the client up in the Arr app for you. The Arr app tests it before saving. It gets a key that only works for its download client; Conduit's other keys and logins can't call the download client.
- Handing over from Blackhole: by default the Blackhole client drops to the lowest priority and Conduit turns it off once nothing it started is still on a fetcher or in the Arr app's queue. While both are on, the Arr app lists each finished download twice, because they read the same folder.
- Conduit reports the release title the Arr app grabbed as the download's name, so Sonarr and Radarr import a file like `movie-final-cut.mkv` as the right movie or episode.
- When the Arr app still hasn't imported a ready download after 20 minutes and its queue says it needs help, Conduit fills in the movie (or series and episodes) from the grab, lets the Arr app check the files again, and imports only the files that pass. Real rejections are never forced. The Pipeline page has an **Import** button for the same thing.
- When the Arr app removes a finished download, Conduit checks its history to record whether it was imported (useful when its webhook isn't set up).
- API: `/api/dlclient/instances` (list, inspect, routing, connect, disconnect) and `POST /api/arr/pipeline/{id}/import`. Docs page section 8.

### Fixed
- A grab record's movie or series id is filled in when a later event for the same download has it and the record didn't.

### Changed
- The download client keeps unregistered torrents on the existing path: blocklisted in the Arr app by infohash, removed from the fetcher, and a search for just that item. When the Arr app removes a download that has finished, the torrent keeps seeding on its fetcher; only an unfinished one is taken off the fetcher.

## [0.32.2] - 2026-12-20

### Fixed
- Fetchers page: scrolling the torrent list could go black ("Maximum update depth exceeded"). The list guesses the height of rows it hasn't drawn; with tall and short rows mixed (new Radarr grabs next to plain seeding torrents) the guess kept flipping and each flip re-drew the list, forever. The guess now builds on every row it has measured, ignores small changes, and keeps the rows you're looking at in place when it does change.
- Web app: a page that fails to draw no longer leaves a blank black screen. A tab left open across an update reloads itself once to get the new version; any other error shows what failed with a Reload button.

### Changed
- Tests and changelog use neutral example names and a made-up Plex account id.

## [0.32.1] - 2026-12-20

### Fixed
- Dashboard: after Conduit restarted (or a fetcher reconnected), a "New Content Intake" popup appeared for every torrent as the lists came back. Popups now appear only for torrents the fetcher added in the last 15 minutes.
- Memory: jemalloc now serves the C libraries too (SQLCipher, crypto), not just Conduit's own code. SQLite's memory was still kept in glibc's heap, which never shrinks: compacting the database left 530 MB there. Compacting also builds its copy in a temporary file now instead of in memory.
- The database's `-wal` file stayed at its largest size ever (1.1 GB after compacting). It's now emptied at startup and after compacting, and cut back to 64 MB after each checkpoint.

## [0.32.0] - 2026-12-20

The first start after upgrading tidies the database once (about 3 minutes on a 1.4 GB database,
during which Conduit doesn't answer), then shrinks the file. On one server it went from 1.45 GB
to 330 MB.

### Fixed
- Plex plays never reached Trakt. Conduit only sent plays from account id 1, but Plex webhooks name the account by its plex.tv id, so nothing ever matched (0 of 50,000 stored plays were sent). Conduit now asks plex.tv which account the linked Plex token belongs to and treats that account (or id 1) as the owner. Plays you finished and that were never sent go to Trakt on the first sync after the upgrade, with the time you watched them.

### Changed
- Plex plays are kept only until Trakt has them, and only yours. Before, every webhook from every Plex user (play, pause, resume, stop…) was stored forever with its full ~10 KB body. Now only your finished movies and episodes are stored, without the body, and each is deleted once Trakt accepts it. Settings → Plex calls the switch "Queue My Finished Plays for Trakt".
- The System Log no longer stores the body of each Plex webhook (a second ~10 KB copy of every event), and no longer gets a line for every pause and resume.
- One-time cleanup on upgrade: deletes stored Plex events other than unsent finished plays, removes the stored webhook bodies (from plays and from the System Log), and compacts the file. Afterwards, Conduit compacts the database at startup whenever a quarter or more of the file is unused.

## [0.31.0] - 2026-12-20

### Changed
- Much lower memory use. On a host with ~1,500 torrents and a 10,000-movie Radarr, a test copy with 32 worker threads went from 370–610 MB to 80–100 MB (the live 32-core server was using about 3 GB):
  - The Arr stats poller no longer downloads each Sonarr, Radarr and Lidarr library list (27 MB for a 10,000-movie Radarr) every 30 seconds and reads it into memory whole. It reads only the four fields the totals need, and refreshes library totals every 10 minutes; status, queue, missing, health and disk space still update every 30 seconds. If a refresh fails the last totals are kept instead of dropping to zero.
  - The once-a-second live update no longer copies every torrent and its grab record, and no longer builds a separate text copy of each torrent just to see whether it changed.
  - Linux builds use the jemalloc memory allocator, which hands freed memory back to the system within seconds. The standard one kept it in per-thread pools, so the more CPU cores a host had, the more memory Conduit seemed to use. The Docker build stage now installs `make` for it, and ARM images are built for 64 KB memory pages so they also start on a Raspberry Pi 5 (16 KB pages).
- Bandwidth chart: the scale goes down to 64 KB/s instead of stopping at 1 MB/s, so light seeding traffic shows as a line rather than lying flat on the floor.

### Fixed
- Bandwidth chart: in the 3 h / 12 h / 24 h / 72 h views, hovering a point now lists the torrents that moved the most data in that minute. Each stored minute keeps its five busiest torrents (averaged over the minute); before, only totals were stored and the tooltip always said no contributors were attributed. Minutes stored before this version still have no list, and say so.

## [0.30.1] - 2026-12-20

### Fixed
- Fetcher setup guide: the "Transmission's container name" box no longer keeps the last fetcher's container when you switch fetchers, which made it easy to install the 4K fetcher's script into the general Transmission. It now starts with the container name you last used for that fetcher, or else the fetcher's own name when that could be a container name (so a fetcher named after its container needs nothing typed), or else `transmission`.

## [0.30.0] - 2026-12-20

Speed and memory work (the audit's Phase 3). Nothing to change in your setup, but the live-update
message format changed: a web page or mobile app left open during the upgrade should be reloaded.

### Changed
- Live updates send the full torrent list once, then each second only the torrents that changed or went away (`telemetry_delta`). Before, every open page got the whole list every second (about 6.8 MB a second with 1,500 torrents). The bandwidth chart's history comes with the first message; after that each update carries only the newest point. A connection that falls behind gets a fresh full list and a `resync` notice, so pages reload their other data instead of missing updates.
- Messages for live updates are built once and shared by every open page, instead of once per page.
- The database runs reads on four read-only connections alongside the writer, so a slow write (or a long report) no longer holds up every other request. Database work, password hashing, backups, the ASN file and folder walks run off the threads that serve requests.
- The grab cache stores each grab once (it was copied for every way it can be looked up), leaves out the stored webhook body, and is rebuilt by one request at a time.
- The ASN (IP owner) table stores each network name and country once, and the file is read line by line: far less memory for the same lookups.
- Settings are shared in memory instead of copied for every request. Outgoing HTTP requests reuse a shared pool of connections. Sonarr/Radarr/Lidarr status checks, notifications to several targets and Plex library scans on several servers now run at the same time instead of one after another.
- Web: the torrent table and System Log draw only the rows on screen, so long lists scroll smoothly. The System Log and Pipeline searches wait for a pause in typing, and a newer search cancels an older one still running. The settings the app shell, sidebar and dashboard need are fetched once instead of three times.
- Web: Settings is split into one file per tab, loaded when the tab is first opened (the Settings page was 212 KB; now 54 KB plus the tab). The search, Add Torrent dialog, first-run wizard, archive view and the dashboard's Swarm & Health panel also load on first use; the main bundle went from 385 KB to 323 KB.
- Mobile: the torrent list follows the live feed (with the same deltas) instead of polling every few seconds, reconnecting with growing pauses when the connection drops and polling only while it's down. The dashboard builds torrent cards only as they scroll into view and reuses cards whose torrent didn't change.

## [0.29.0] - 2026-12-20

### Changed
- Docker image: nginx writes its access and error logs to the container's output (`docker logs`) instead of files inside the container, which were never rotated. Health checks are left out of the access log. The HTTPS listener speaks HTTP/2.
- Docker image: when `CONDUIT_HOSTNAME` is an IP address, the self-signed certificate lists it as an IP address, so browsers and clients can match it.
- Forwarded headers (`X-Forwarded-Proto`, `-Host`, `-For` and friends) are only believed when they come from a trusted proxy (loopback, which includes the image's own nginx, or `system.trusted_proxies`). From anyone else they're dropped, so a client can't claim HTTPS or another host name.

### Fixed
- Posters: a configured Sonarr/Radarr/Plex host name is only used for that server's own scheme and port, so a poster address can't reach other ports on the same host. Redirects may only upgrade `http` to `https` from port 80 to 443. Images are recognised by their content, never by the server's Content-Type, and concurrent downloads of the same poster no longer share a temporary file.
- OIDC sign-in: a key the provider marks as an encryption key, or for a different algorithm, is refused. A failed check refetches the provider's keys at most once a minute.
- The tracker circuit breaker resumes torrents with one request per fetcher when a tracker fully recovers, instead of one per torrent.
- The fetch hook (shell, Python and Perl) only allows the same long copy options as Conduit itself (for example `rsync --delete` is refused and it falls back to `cp -av`).

## [0.28.2] - 2026-12-20

### Added
- Connect a fetcher: when the queue folders aren't inside the folder Transmission downloads to (Conduit's defaults are under `/media/queue`, while a linuxserver Transmission container usually only has `/downloads` and `/watch`), step 4 explains why the script can't reach them and offers **Use these folders**. That puts this fetcher's queue folders under, say, `/downloads/queue/` (keeping the folder names) without changing other fetchers. It can also switch this fetcher to **hard links** (`cp -alv`): instant, and no extra space when the download and the queue share a disk.
- Per-fetcher copy command (`queue_routing.node_post_cmd`), checked against the same safe-command rules as the global one when settings are saved.
- `POST /api/fetchers/{node}/queue-folders`.

### Changed
- The folder check (step 6) no longer guesses from folder names when it can confirm. The hook's `--check` leaves a tiny hidden marker file (`.conduit-mark-…`) in Transmission's watch folder and in each queue folder, and Conduit asks Sonarr/Radarr, through their file-browser API, whether they see it in their torrent and import folders. A folder mounted under different names in each container (for example `watchRadarr` in Radarr and `/watch` in Transmission) is now reported as the same folder, and two folders that only share a name are reported as different. Without a marker it falls back to comparing names.
- A fetcher's folder list (and its self-check) leaves out the global queue folders it overrides, and files UHD overrides under their media type.
- Tests: the fetcher-setup tests use a neutral sample download-client name.

### Fixed
- The hook falls back to a plain copy when its copy command fails (a hard link can't cross disks), instead of leaving the download out of the queue.
- `GET /api/sync/hook-script/install` only bakes in a limited API token. Before, calling it with a sign-in session or an admin token would have written that token into the script on the fetcher's disk. The hook's in-memory reports are capped at 256 fetcher names.
- Webhooks sent to the older addresses (`/api/webhook/<app>` and `/webhook/<app>`) are rate-limited like the others, and the rate limiter stays bounded during a burst from many addresses.
- Settings → Arr Stack recognises an existing webhook that uses one of the older addresses, so **Set it up** updates it instead of adding a second one.
- Staging never copies a download that is itself a symlink (a symlink inside a download was already skipped), and replaces a dangling symlink at the destination.

## [0.28.1] - 2026-12-20

### Fixed
- The hook's `--check` no longer creates queue folders. On a fetcher that only handles some media (a 4K-only fetcher, say), it made an empty folder for every media type. A missing folder is now reported as "will be created when first needed" after testing that its parent folder is writable, which is what the script needs when it copies there for the first time.

## [0.28.0] - 2026-12-20

### Added
- **Connect a fetcher, step by step**, at the top of Settings → Node Media Routing (and so in the setup guide's routing step). It is a numbered checklist for the done-hook that copies finished downloads into the folders Sonarr and Radarr import from. Each step checks itself and turns green when it works, so someone who has never set this up can follow it. It is written for Transmission in Docker (the linuxserver image):
  1. Conduit can reach the fetcher.
  2. **Make a key for this fetcher** creates a token that can only ask where downloads go and report back (sync scope), and puts it straight into the next step.
  3. One command to paste on the Docker host: it downloads the script into Transmission's `/config` folder, so it survives image updates, and runs its self-check as Transmission's user.
  4. The self-check result: which queue folders the script can write to from inside the container.
  5. **Turn it on** sets Transmission's "run a script when a download finishes" option over its RPC. Nobody edits `settings.json`, which Transmission overwrites while it runs.
  6. Conduit reads each Sonarr/Radarr/Lidarr **Torrent Blackhole** download client and compares its import folder with Conduit's queue folders, and its torrent folder with Transmission's watch folder, in plain words. It only checks the Arr apps that feed this fetcher: its zone's, or the global ones.
  7. Pick a finished download to see where it would go. Nothing is copied or changed.
  8. What the script did with the last finished download.
- The shell hook has a `--check` mode (`conduit-fetch-hook.sh --check`) that tests every queue folder and reports to Conduit. Folders it can't write to, and copies that fail during a real run, are written to the System Log.
- API: `GET /api/fetchers/{node}/setup`, `POST /api/fetchers/{node}/hook`, `GET`/`POST /api/sync/hook-check`, and `GET /api/sync/hook-script/install`. The last returns the shell hook with the calling token baked in, so a sync-only token is enough to install it and the token never goes in a URL. `POST /api/sync/classify` takes `dry_run: true`, which changes nothing.
- The demo's fake Transmission keeps the done-script setting, and its fake Sonarr/Radarr have a Torrent Blackhole client, so the checklist can be tried in the demo.

### Changed
- The routing instructions and the Docs show the script in `/config/conduit-fetch-hook.sh` (where linuxserver's Transmission keeps its settings) instead of `/opt/transmission/`, and the setup guide's routing step points at the checklist.

### Fixed
- The shell hook stopped before copying when it ran under `dash` (the `sh` in Debian and Ubuntu images). It passed Conduit's answer through `echo`, which in `dash` turns the backslashes in Conduit's explanation into other characters, so `jq` couldn't read it. It now uses `printf`, and a reply it can't read falls back to the built-in rules instead of stopping. Alpine-based images such as linuxserver's use busybox `sh` and weren't affected.
- The shell hook now tells Conduit when its copy command fails, instead of reporting every download as staged.

## [0.27.2] - 2026-12-20

### Added
- Settings → Plex & Trakt → **Webhook Secrets**: one place to set the secret each app must send with its webhooks (global Sonarr, Radarr and Lidarr, Plex, Ombi, Overseerr/Jellyseerr, Jellyfin and Bazarr), with **Generate**, **Copy** and remove buttons and where to put the secret in each app. Before, only zone secrets had a field; the rest could be set only by editing `config.json`. Saved secrets are never shown again. Use a secret here, not an API token: an API token can change Conduit, a webhook secret can only deliver events. For Sonarr, Radarr and Lidarr, **Fix it** in Settings → Arr Stack then adds the secret to the app's webhook headers.

### Fixed
- Overseerr and Jellyseerr webhooks can use a secret. Their only way to send one is the webhook's **Authorization Header** field, which arrives as an `Authorization` header, and Conduit didn't look there, so setting an Overseerr secret rejected every webhook.

## [0.27.1] - 2026-12-20

### Changed
- Docs: the README and the in-app Docs (Security) explain HTTPS end to end: serving Conduit over HTTPS, importing your own certificate authority through `/data/ca-certificates/` (what to put there, how to check it worked, and that private keys are skipped), fetchers over HTTPS, and what Sonarr, Radarr and Lidarr need before they can send webhooks to an `https://` address. The Docs' webhook steps now point at **Set it up** in Settings → Arr Stack.

## [0.27.0] - 2026-12-20

### Added
- Synapse nodes can use **Use HTTPS**: Conduit connects to Synapse's gRPC API over TLS (Synapse 2.3 or newer, with a certificate set). Like the other fetchers it trusts the system certificate store, including CAs added through `/data/ca-certificates/`, and **Check the certificate** can be turned off for a self-signed certificate on your own network. Before, Conduit refused to connect to a Synapse node with TLS on, because Synapse couldn't serve it. The node's token now travels encrypted when HTTPS is on.
- Tests that each fetcher type really connects over HTTPS: a TLS server with a self-signed certificate is reached when certificate checks are off and refused when they are on (Synapse and Transmission drivers).
- The Docker image trusts extra CA certificates put in `/data/ca-certificates/` (or `CONDUIT_EXTRA_CA_DIR`), so Conduit can reach Sonarr, Radarr, Plex and fetchers over HTTPS when their certificates come from a home or company CA. Files holding a private key are skipped.
- Settings → Arr Stack shows, for every Sonarr, Radarr and Lidarr, whether it sends its events to Conduit: **Sending events to Conduit**, **Needs fixing** (with the reason: wrong or missing zone, events switched off, webhook secret missing or different, or more than one webhook), **Not set up**, or **Can't check**. It also shows when Conduit last heard from it. **Set it up** / **Fix it** writes the webhook into that app for you through its API (this Conduit address with the zone, every event on, the secret header when you use one) and updates an existing one rather than adding a second. The app tests the webhook before saving, so if it can't reach Conduit, its own error is shown and nothing changes. **Send a test** runs the app's test. A field at the top sets the address the Arr apps use to reach Conduit; it starts from the address your existing webhooks use. New endpoints: `GET /api/arr/callbacks`, `POST /api/arr/callbacks/setup`, `POST /api/arr/callbacks/test` (admins only).
- `GET /api/system/overview`: a small health snapshot (torrent counts by state, speeds, each fetcher's status and free space, open circuit breakers, engine problems). The mobile app uses it instead of the live stream.
- Mobile: a new first screen, **Health**, showing how the platform is doing at a glance: counts of downloading, seeding, active, idle, queued, checking, paused and errored torrents (tap one to see those torrents), a bandwidth chart that loads up to three days of history from the server, open circuit breakers, every fetcher with its free space, and any engine problems. Turtle mode is on its top bar, with a banner while it's on.
- Mobile: **Search**, the same search as the web app. Shows and movies already in your library are marked; tapping one that isn't opens Sonarr's or Radarr's own add page, like the web app does.

### Changed
- Mobile: the app no longer uses the live stream, which sends every torrent every second (several megabytes a second on a large install, too much for a phone, so the app showed "offline"). It refreshes the overview every 5 seconds instead, only while it's open, and fetches the torrent list only while that tab is showing.
- Mobile: after connecting, the app goes straight to the Health screen. The fetcher and Arr steps of the setup wizard are gone; set those up in the web app.
- The mobile app now builds with Flutter 3.50. Flutter moved its Material widgets into a separate `material_ui` package, so the app depends on it and needs Flutter 3.47 or newer.

### Fixed
- Replacing an unregistered TV torrent no longer searches the whole show. When Conduit's record of the grab had no episode IDs, it asked Sonarr to search the entire series, and Sonarr grabbed every monitored episode the show was missing, often a dozen old season packs to replace one episode. Now Conduit searches only what the dead release covered: its episodes (from the grab record, or read from the release name and looked up in Sonarr), or its season for a season pack. If it can't tell, it doesn't search and says why in the log. The pipeline's **Search** button follows the same rule. Lidarr replacements likewise search the album only, never the artist's whole discography.
- Warnings from the fetcher drivers (Synapse, Transmission, qBittorrent, Deluge) now reach the log. The default log filter only covered Conduit itself, so, for example, why a Synapse node couldn't connect (such as an untrusted certificate) was never shown.
- Web: in the sidebar's Media Stack, the Media Portal link now sits at the top with Media Requests, above the Global and zone groups, instead of at the end under the last zone.
- Mobile: pairing with a QR code now offers to trust a server's self-signed certificate (only password sign-in did), and no longer reports a certificate problem as "Cannot reach server". Android apps don't use certificate authorities you install yourself, so a home server's certificate needs this step even when the phone's browser trusts it.
- Mobile: building for Android with Flutter 3.50 (Android Gradle plugin 9.1.1).

## [0.26.0] - 2026-12-18
A full review of Conduit (`docs/AUDIT-2026-12-18.md`) turned up data-loss risks, security holes and many smaller bugs. This release fixes them; the audit's section 6 lists every item and what was done.

### Upgrade notes
- **Web users sign in once more.** The browser no longer keeps a copy of the sign-in token; the session cookie is the only credential, so an attacker's script can't read it.
- **Plex webhooks can carry a secret** (`?secret=…` on the webhook address, or `X-Webhook-Secret`) set in `plex.webhook_secret`. The Plex account token is no longer expected on webhooks.
- **A zone without its own webhook secret now uses the app's global one** (as the docs always said), and an unknown `?zone=` is refused.
- **The poll interval is honored.** Fetchers are asked for updates every `system.poll_interval_secs`; before, a fast built-in rate overrode it.
- **HTTPS is only on when it's turned on.** Certificates found on disk no longer switch it on by themselves.
- **Behind your own reverse proxy?** Add its address to `system.trusted_proxies` so Conduit sees real client addresses (only loopback is trusted by default, which covers the container's own nginx).
- Old Mattermost/Discord settings that were already copied into the notification list are removed from `config.json` on first start (they did nothing).
- Settings, Fetcher Settings and the System Log are admin-only in the web app; other roles get the dashboard, fetchers, pipeline and stats.

### Fixed: data loss and lock-outs
- Deluge and qBittorrent torrents got new IDs whenever the list changed order, so an action could hit the **wrong torrent**. IDs now come from the info hash and never change.
- An unreadable `config.json` was replaced with defaults, wiping the setup. Conduit now refuses to start, keeps a copy, and tells you why. Saves are atomic and private (`0600`).
- Changing the database key could lock you out if anything failed half-way. The new key is written first, the database is checkpointed before and after, and the key is only switched once everything worked.
- "Purge pipeline" ignored the filters on screen and could delete everything. It now deletes only what's shown, and is admin-only.
- Staging cleanup used `find -exec rm -rf` and followed links. It's now done in Conduit itself, never leaves the staging folders, and skips links.
- File-sync and queue-routing copy commands are limited to `cp`, `ln`, `rsync` and `mv` with safe options, so a setting can't run other programs.
- The done-hook script's API key travelled in the URL; it now goes in the request body. `copy2queue.py` keeps its state in a private folder.
- First-time setup could create two admins if two requests raced. Empty 2FA secrets could be accepted. Both fixed.
- Synapse with "use SSL" sent the token in the clear. It now refuses to connect until TLS is supported.
- The mobile app accepted any HTTPS certificate. It now asks you to confirm a self-signed certificate's fingerprint once per server.

### Fixed: security
- Outbound requests (posters, notifications, Plex, backups, Influx) can't be pointed at internal-only addresses such as cloud metadata services, and don't follow redirects to other sites.
- OIDC sign-in now checks the ID token properly (signature, issuer, audience, expiry, nonce) and ties accounts to the provider's subject, not the username.
- Tracker passkeys are hidden from the live stream and from users who can't change torrents.
- Several admin-only pages and actions were open to other roles; each now needs the right permission. `/metrics` needs `system:read`.
- Security headers on every page; cross-site writes refused; webhook rate limit; sign-in throttles per username; backups are always encrypted.
- Mobile: no cloud backups of the app's data; the sign-in token stays on the device.

### Fixed: engines, fetchers and the database
- **Unregistered torrents:** the torrent is blocklisted in Sonarr/Radarr, removed from the fetcher, and only then is one replacement search started. A torrent that another tracker still serves is left alone.
- **Circuit breaker:** a missing canary only counts as "tracker recovered" when its fetcher is reachable; re-pausing after a relapse no longer loses torrents; the recovery ramp counts correctly.
- A deadlock between the health overview and node sync; a Synapse stream that could hang forever; live-cache resyncs marking nodes offline.
- qBittorrent and Deluge errors and tracker failures now show as errors; Deluge sign-in checks the password answer; Deluge shows files and peers; qBittorrent renames files and folders; Transmission details by hash include files and peers.
- IPv6 fetcher addresses work.
- Database clean-ups run once instead of on every start; episode matching uses the stored list properly; deleting a grab deletes its timeline; the shutdown flushes the database.
- Trakt token refreshes can't race; Trakt rate limits are retried. Discord and Pushover limits respected.
- Unknown API addresses return a JSON 404; larger webhook bodies accepted; Ombi requests don't overwrite Sonarr/Radarr grabs; Radarr lookups fall back to history; short tracker names only match whole words; `aria2` and IPv4-mapped peers are named correctly.

### Faster
- New database indexes and a statement cache; API tokens record "last used" at most once a minute; transfer stats look up only current torrents.
- The circuit breaker stops torrents with one request per fetcher, not one per torrent; free space is checked every 30 seconds.
- Notifications send in the background, so slow Mattermost/Discord no longer holds up Sonarr/Radarr webhooks.
- No more OpenSSL: HTTPS requests use rustls (with the system's certificates too).
- The web app's first download is about 20% smaller (big dialogs load when first opened).

### Web app
- The **Add Torrent** button is back, and you can drop a `.torrent` file or a magnet link on it.
- Popups are toasts now; dialogs close with Escape; the delete dialog always starts with "delete data" off.
- Bulk actions only touch torrents that are on screen; tracker links from the health cards filter the list.
- Show links go to TMDB's TV pages; music shows as Lidarr; sizes display correctly at every scale.
- Live updates stop when you sign out and nothing from the last session is left on screen.
- Fetchers can use HTTPS, with or without checking the certificate.

### Mobile app
- Live stats, circuit-breaker details, reannounce/recheck and "delete with data" work (they used the wrong fields or addresses).
- Two-step 2FA sign-in; an expired session goes back to sign-in; the live connection really disconnects on sign-out and backs off when the server is away.
- Posters load through Conduit; node names with spaces work; "Retriever" is now "Fetchers"; Settings shows the real app version.

### Added
- A demo you can run on your own machine: `demo/run.sh` starts Conduit filled with made-up data (stand-in Transmission fetchers, Sonarr, Radarr and Plex servers, a 4K zone, and a few weeks of history), so you can try Conduit without connecting anything. Everything listens on 127.0.0.1 only. See `demo/README.md`.
- Screenshots in the README, taken from the demo. `node demo/screenshots.mjs` retakes them.
- `GET /api/ui/bootstrap`: the names, links and zones the web and mobile apps show, for any signed-in user, without keys.

### Changed
- The Plex rescan tests use neutral example paths.

## [0.25.4] - 2026-12-18
### Changed
- The first-launch screen now only creates the admin account (it used to also add one Transmission daemon); daemons of every type are added in the setup guide that follows.
- Adding a daemon in Settings → Retrievers uses a name box on the page instead of a browser pop-up.

### Fixed
- **Plex was never told about new imports when Sonarr/Radarr and Plex see the library at different paths** (normal with Docker: Sonarr's `/tv` might be Plex's `/data/TV`). Conduit only asked Plex to rescan when the paths matched exactly, and quietly skipped it otherwise, so new items waited for Plex's own scheduled scan. Conduit now does what Sonarr/Radarr's own Plex connection does: it rescans the show or movie folder in the library whose folder matches the instance's root folder, and when none matches it asks every TV or movie library to scan that folder (Plex skips the libraries where it doesn't exist).
- Imports from the global Sonarr/Radarr no longer ask the Plex servers that belong to a zone to rescan.
- The public build's lint check failed on a repeated attribute.

### Added
- **Setup guide.** After the first admin account is created, a step-by-step guide walks through the rest of the stack: the name, fetcher daemons (any type), Sonarr/Radarr/Lidarr, media routing with the done-hook script for each daemon, Plex & Trakt, notifications, and finally every webhook address to paste into Sonarr, Radarr, Lidarr, Plex, Ombi, Overseerr/Jellyseerr, Jellyfin and Bazarr, with where the setting is and the header to add when a webhook secret is set. Each step uses the same forms as Settings and can be skipped. **Setup guide** at the top of Settings reopens it, so existing installs can use it too. It warns when Conduit was opened at `localhost`, since those addresses don't work from other machines.
- Plex is also asked to rescan after a rename, a file delete, or a show or movie delete, as Sonarr/Radarr do.
- An optional **Plex path mapping** on each Sonarr/Radarr instance (root folder as the instance sees it, and as Plex sees it), to scan only the matching library.
- A Plex server that can't be reached or refuses the scan request is noted in the System Log.
- Scan requests for the same folder within a few seconds (a season's worth of episodes) are sent to Plex once.

## [0.25.3] - 2026-12-18
### Fixed
- **Every event showed twice in an item's timeline,** a second apart. After posting or updating an event's Mattermost card, Conduit saved the record again to remember the card, and each save added a timeline entry. A save that repeats the item's latest entry from the last minute (same event, status, release and download) no longer adds another one. Entries recorded before this release stay as they are.

## [0.25.2] - 2026-12-18
### Changed
- **Connection errors say what went wrong and which app it is.** Instead of "error sending request for url (…)", Conduit now says, for example, `Lidarr "Lidarr" (global): Can't reach http://host:8686: connection refused. Nothing is listening at that address; check the app is running and the port is right.` It also tells timeouts, unknown host names and http/https mix-ups apart. This applies to Platform Health, the System Log, down alerts and "Test Connection".
- **Engine problems are written to the System Log:** when an engine starts reporting an error, when the error changes, when it crashes and when it recovers. Before, they only showed in Platform Health.
- **A service or engine that stays down is logged again every 6 hours,** so a long outage isn't a single entry buried under newer ones. The notification is still sent once.
- Platform Health's Arr stats engine now reports failing zone instances too, not just the global ones.

### Fixed
- **Interactive release search showed unrelated releases.** When Conduit didn't send a specific movie, episode or season, Sonarr and Radarr answered with their recent RSS feed instead. Conduit now always names the item: it finds movies by TMDB ID and series by TVDB ID in the right instance (Arr's own IDs differ per instance, and older records may hold another instance's ID), searches the exact episode when there is one, and otherwise asks which season to search, because Sonarr searches a season at a time.
- **"Unsupported item type 'tv'"** for shows requested through Ombi. Requests are now stored as series like everything else, and older "tv" records are read as series, so re-search and replacements handle them too.
- Indexer searches may take up to 90 seconds instead of timing out after 20.
- **New episodes were merged into old records, sometimes a movie's.** When a grab didn't match an existing record exactly, Conduit fell back to the newest record with the same series ID, TVDB/IMDB ID or a similar title, of any type. A new episode then updated an older episode's record (so it never appeared as new in the pipeline), and when the newest match was a movie record with the same title it became a "Radarr movie". Copy2queue then routed the file to the movie queue, where Sonarr never imports it. Loose matches now stay within the same app's records, and a new episode can only take over a show-level record with no episodes yet (such as an Ombi request); otherwise it gets its own record.

### Documentation
- README and the in-app Docs page describe the current purge rules (they still showed the target ratio / seeders / "match N of 3" rules replaced in 0.23.0), Add Instance and zones, the dashboard tabs, the release picker, the System Log and what common connection errors mean. The API table lists the grab, release search and System Log endpoints.
- The API docs listed the System Log endpoint as `/api/sync/events`; it is `/api/events`.

## [0.25.1] - 2026-12-17
### Changed
- **The dashboard has tabs:** Overview, Media Apps, Nodes and Swarm & Health. The summary cards and pending fetches stay at the top. The tracker list no longer pushes everything else far down the page. The last tab you opened is remembered.
- **The sidebar's Media Stack section can be collapsed** and lists each zone's own Sonarr, Radarr and Lidarr under the zone name, below the global ones.

## [0.25.0] - 2026-12-17
### Added
- **Add Instance.** The Arr Stack settings now have a button that asks which app to add (Sonarr, Radarr or Lidarr) and where it belongs: global, an existing zone or a new one. There is one global instance of each app plus one per zone, and every instance has its own connection test and webhook URL.
- **Any instance can copy its library to others,** including another instance already set up in Conduit, such as general to 4K. Each target can have its own root folder and quality profile. "Copy now" shows how many items were added and why any were refused.
- Down and recovery alerts cover zone instances too.

### Changed
- Copied items keep the source's monitored state instead of always being monitored.

### Fixed
- **Replacements for a zone's torrents were requested from the global Sonarr/Radarr/Lidarr,** which could search for an unrelated item with the same ID. Re-search from the pipeline had the same problem.
- **Two instances could overwrite each other's history,** because items were matched by ID without checking which instance reported them.
- **Torrents from a zone's instance are now identified** by looking in that instance as well as the global one.
- **Library replication** put items in the source's folder with the source's quality profile number, and never worked for Radarr entries added in the settings page. Refused items are no longer silently ignored.
- **API keys of zone instances were not masked** when settings were loaded.
- "Test Connection" works for saved instances without entering the API key again, and renaming an instance no longer loses its key.

## [0.24.0] - 2026-12-16
### Changed
- **Finished plays reach Trakt right away** instead of at the next sync interval. Anything Trakt couldn't take is retried every 15 minutes, and connecting to Trakt starts a sync at once. The interval now only sets how often Trakt's history is brought back to Plex.
- **Only the Plex server owner's finished movies and episodes are sent to Trakt.** Before, starting, pausing or stopping something counted as watching it, and so did plays by everyone else on the server.

### Fixed
- **Plex webhooks with a thumbnail were rejected,** so many plays were never recorded.
- **Bringing watched status from Trakt to Plex never found a match,** because Conduit didn't ask Plex for the IDs it compares. It now also reads each library once per sync instead of once per title, leaves items that are already watched alone, and tries again if a server couldn't be updated.

## [0.23.1] - 2026-12-16
### Fixed
- **Trakt refused every request from Conduit.** Conduit didn't send a `User-Agent`, and Trakt blocks requests without one, so sign-in, token renewal and watch sync all failed. Failed syncs are now logged as warnings instead of being hidden.
- **Test Trakt Credentials** works after connecting; it was sending the masked token instead of the saved one.
- **Connecting to Trakt no longer opens the wrong app.** Trakt now sends the browser to a `urn:` address after sign-in, which the operating system hands to whatever app claims such links. Conduit uses Trakt's device login instead: it shows a short code to enter on Trakt, then connects by itself. This replaces `/api/trakt/pkce/*` with `/api/trakt/device/start` and `/api/trakt/device/poll`.

## [0.23.0] - 2026-12-16

### Added

- **Pending Fetches on the dashboard.** Shows how many fetches have not finished, split into downloading, stalled, queued, checking, paused and errors, with the amount left to download. Click it to list them; the Fetchers page also has a matching "Pending" status filter.

### Changed

- **Auto-purge now keeps torrents seeding for as long as possible.** When space runs low, Conduit removes the torrents that have both the longest seed time and the highest ratio, instead of the largest ones, and only as many as it takes to get back above the minimum. Torrents that have seeded for less than "Minimum Seed Time" (14 days by default) are never removed, and an optional "Minimum Ratio" protects the rest. Seed time is the time actually spent seeding, where the client reports it. These replace the old target ratio, seeder count and "match N of 3" settings; the old minimum age carries over as the minimum seed time.
- **Fetchers that share a drive are purged together.** Conduit recognises nodes reporting the same storage and runs one purge across all of them. Previously each node purged separately for the same shortage.
- Auto-purge skips a torrent when another one on the same storage has the same name, since they may share files.

### Fixed

- A fetcher that does not report its free space is no longer treated as having a full disk.

## [0.22.3] - 2026-12-16

### Changed

- **Conduit no longer deletes library files.** When a tracker reports a torrent as unregistered, Conduit removes the torrent and its downloaded data from the fetcher and asks Sonarr/Radarr to search for a replacement. The existing library file stays until Sonarr/Radarr replace it themselves, following their own upgrade rules. Downloaded data is kept if another torrent has the same name, since a cross-seed may share it.

## [0.22.2] - 2026-12-16

**Upgrade recommended for anyone using Transmission.** Earlier versions could remove torrents and delete library files when Transmission reported a local problem such as a permissions error.

The published 0.22.1 image did not include the changes listed under 0.21.1, 0.21.2 and 0.22.0 below; this one does.

### Fixed

- **The error pipeline could wipe a whole node and delete library files over a permissions problem.** Every Transmission local error (code 3) was treated as missing data, so a daemon that could not write its config folder had all its torrents removed and the matching movies and episodes deleted through Radarr/Sonarr. The pipeline now acts only when a tracker says a torrent is unregistered; local errors, including missing data, are never acted on, and tracker HTTP errors such as "404 (Not Found)" no longer count. The `auto_fix_missing_data` setting is gone.
- **Replacing an unregistered torrent could delete a newer, good library file.** Conduit deleted whatever file Radarr/Sonarr held at that moment. It now deletes the file, and searches for a replacement, only when the file came from the unregistered torrent. If the library already has a different release, or the origin cannot be confirmed, only the torrent is removed and the alert says so.
- **Added brakes to the error pipeline.** It halts for a node, and sends one alert, when more than 5 torrents and more than 2% of the node's library are reported unregistered at once, or after 10 removals in an hour.
- **Sequential download never took effect on Transmission.** Conduit sent `sequentialDownload`, but every Transmission release that has the feature (4.1.0+) only accepts `sequential_download` and ignores unknown names while still answering success. The driver now uses the right name, and also requests the field so the UI shows the torrent's real state.
- **Alternate-speed schedule days were not loaded from or saved to Transmission.** The Fetcher Settings page used Synapse's `alt-speed-time-days` for every node; it now uses Transmission's `alt-speed-time-day` where that is what the node reports.
- **Transmission peers always showed blank flags and never showed uTP.** Transmission's `flagStr` and `isUTP` spellings are now recognized.

### Security

- **Updated dependencies with known advisories.** The bundled SQLCipher/SQLite moves to 4.20.0/3.54.1 (`rusqlite` 0.43), along with `serde_json`, `url`, and `utoipa` 6 / `utoipa-swagger-ui` 10 (which brings a fixed `zip`). Existing databases, encrypted or not, open unchanged. The audit exceptions for `zip` are no longer needed and were removed. Web build tooling was updated as well; nothing shipped to the browser was affected.

## [0.22.1] - 2026-11-29

### Fixed

- **Synapse torrents could show a frozen, stuck upload/download rate indefinitely, even with 0 connected peers.** Conduit's vendored `synapse.proto` (`crates/fetcher-synapse`) hadn't been kept in sync with Synapse's RPC surface across several of that project's releases, and was missing the `TorrentListEvent.updated_batch` variant entirely — the daemon sends this instead of several individual `Updated` events whenever more than one torrent changes in the same ~100ms flush window, which is routine whenever a handful of torrents update together. Conduit's gRPC client silently decoded those messages as `event: None` and dropped every delta inside them, so any field whose only correcting update ever arrived as part of a batch stayed stale forever — explaining why some torrents got stuck while others on the same connection updated fine. Resynced the vendored proto with Synapse's current RPC surface and added the missing `UpdatedBatch` handling.
- **Added a defensive periodic resync (every 5 minutes) to the Synapse live-cache stream**, independent of the above: even a healthy-looking connection has no way to prove it hasn't silently missed an update, so `fetcher-synapse` now forces a full reconnect-and-resnapshot on this cadence regardless of whether an error was ever observed, bounding how long any single missed update (from this or a future bug of the same shape) can stay stale.

## [0.22.0] - 2026-11-15

### Added

- **Top Torrents on the Stats page.** Ranks torrents by upload, download or ratio over 24 hours, 7 days, 30 days or all time (`GET /api/stats/top-torrents`). Hourly per-torrent transfer is now recorded and kept for 31 days.
- **Connect to Trakt with PKCE.** Settings can run Trakt's authorization flow directly, and a client secret is now optional, including when refreshing tokens.
- **Tracker announce times.** Torrent details show each tracker's last and next announce for the backends that report them.
- **Poster cache.** Posters are served through Conduit (`GET /api/posters`) and cached, instead of being fetched from the source each time.

### Changed

- The navigation bar has a single "Search everything" box; the node selector and torrent filter moved out of it.

### Fixed

- **Season packs and single episodes could overwrite each other's grab records.** Records now merge only for the same series, season and episode set, and release titles no longer match on short fragments.

## [0.21.2] - 2026-11-15

### Added

- **Fetcher Settings page (`/fetcher-settings`) for per-node daemon configuration (including Synapse).** Wired the existing `DaemonSettings` view into the sidebar and router (`App.tsx`, `Sidebar.tsx`), added a **Queue & Seeding Limits** section (`download-queue-enabled`, `download-queue-size`, `seed-queue-enabled`, `seed-queue-size`, `max-active-torrents`, `queue-stalled-enabled`, `queue-stalled-minutes`, `seed-ratio-limited`, `seed-ratio-limit`) and a **Peer Encryption Mode** selector (`synapse-encryption`), and updated `fetcher-synapse` (`session_json` / `session_update`) to round-trip queue, stalled/ratio, and encryption settings over gRPC `UpdateSessionSettings`.

## [0.21.1] - 2026-11-14

### Added

- **Synapse 2.2.27 parity: super-seeding, first/last piece priority, category/tags/seed limits, `.torrent` export.** `TorrentClientTrait` gains `set_super_seeding`, `set_first_last_piece_priority`, `update_torrent_metadata`, and `export_torrent` (default `Unsupported` for backends other than Synapse). New `Torrent`/`UnifiedTorrent` fields: `category`, `tags`, `seed_ratio_limit`, `seed_time_limit_secs`, `super_seeding`, `first_last_piece_priority`. New endpoints: `POST /api/torrents/{compound_id}/super-seed`, `POST /api/torrents/{compound_id}/first-last-priority`, `PATCH /api/torrents/{compound_id}/metadata`, `GET /api/torrents/{compound_id}/export`. `NodeCapabilities` reports all four per node (Synapse only, gated on the daemon's own `GetCapabilities` feature list — an older Synapse 2.2.26 or earlier reports none of them and callers get a clear 501, not a broken request). No web UI yet for any of these — same as this backend's existing queue-move/sequential-download/reannounce/replace-trackers capabilities, which also have no dedicated UI controls.

## [0.21.0] - 2026-11-14

### Added

- **Hardlink & Staging Health Checker (`hardlink_checker`)**: Periodically scans `file_sync.mappings` and `hardlink_checker.extra_pairs` using filesystem device/inode/nlink metadata (`dev`, `ino`, `nlink`) to detect cross-device copies, unlinked duplicate copies, broken symlinks, and wasted disk space, with threshold-based notifications, `GET /api/system/hardlinks` + `POST /api/system/hardlinks/scan`, and a new **Hardlinks** tab in System Health.
- **Multi-User RBAC & OIDC/SSO Login**: Added user roles (`admin`, `operator`, `requester`, `viewer`) enforced across all session/token extractors, admin user management endpoints (`/api/auth/users`, `/api/auth/users/{id}/role`, `/api/auth/users/{id}`), OpenID Connect Discovery + Authorization Code + PKCE (`S256`) login (`/api/auth/oidc/config`, `/api/auth/oidc/login`, `/api/auth/oidc/callback`), a **Sign in with SSO** button on the Login page, and a **Users & SSO** tab in Settings.
- **Automated Encrypted Off-Site Backups & Monitoring Templates**: Added scheduled AES-256-GCM encrypted config backups (`offsite_backup`) supporting local directory rotation and WebDAV / S3 HTTP `PUT` uploads, an on-demand `POST /api/settings/backup/offsite` trigger + Settings UI controls, and ready-to-import Prometheus & Grafana templates in `deploy/monitoring/`.

### Security

- Hardened webhook secret checks (constant-time comparisons and consistent enforcement across Arr/Plex/Ombi/Overseerr/Bazarr/Jellyfin endpoints), SSRF/URL validation for outbound integrations, sync command executable allowlisting (`ALLOWED_SYNC_EXECUTABLES`), `client_secret` / `passphrase` / `auth_secret` redaction & restoration in `GET/PUT /api/settings`, and API token scope enforcement across routes.
- **Fixed a login-throttle bypass introduced during this release's own hardening pass**: the new per-IP login rate limiter trusted the client-supplied `X-Forwarded-For` prefix instead of the hop a trusted reverse proxy actually appends, letting a caller spoof an arbitrary apparent source IP and sidestep both the per-account and per-IP lockouts on `POST /api/auth/login`. It now walks the header from the right and takes the first entry that isn't itself another trusted-proxy address.

### Changed

- **Native Rust File-Sync Fast Path**: `file_sync` now performs recursive directory and single-file hardlinking directly via `std::fs::hard_link` (with `std::fs::copy` fallback on cross-device `EXDEV` errors) whenever `sync_cmd` is empty or `cp -al`/`-l`, eliminating per-item `cp` subprocess spawns while preserving custom `rsync`/`rclone` commands.
- **Performance, Concurrency & Reliability Hardening**: Shared pooled HTTP client (`shared_http_client`), bounded caches and rate-limiter maps, `FetcherPool` / `synapse` tracker-cache optimizations, SQLite connection/locking and supervisor improvements, and frontend telemetry/dashboard optimizations.

---

## [0.20.2] - 2026-11-04

### Changed

- **Full-library Transmission refreshes now resume progressively instead of fetching everything in one pass.** The id-prefetch introduced in 0.20.1 now also grabs cheap activity fields (`status`, `rateDownload`, `rateUpload`) and sorts actively-transferring torrents to the front of the sweep. Each poll tick advances the sweep by one batch (still 300 torrents) and merges it into the live mirror immediately, rather than looping through every batch before returning anything — so a large library's actively-downloading/seeding torrents are fresh within the first tick, and the rest fill in over the next few seconds instead of the UI waiting on the whole sweep. A failed batch keeps its place in the queue and is retried next tick rather than restarting the sweep from scratch. Delta polling (the common steady-state path) is paused only while a sweep is actively draining.

---

## [0.20.1] - 2026-11-04

### Changed

- **Optimized Transmission RPC connectivity for large libraries.** The periodic full-library refresh (previously one `torrent-get` request for every torrent, all fields, in a single response) now fetches a lightweight id-only list first, then pulls full torrent data in bounded batches of 300 by id — a single giant response was the most likely thing to stall or get cut off mid-transfer on a busy daemon with a large library; batching keeps each response small, and a failed batch no longer costs re-fetching torrents that already came back fine. The RPC client also now negotiates gzip compression, shrinking the JSON payload for large libraries substantially. Delta polling (the common steady-state case) is unchanged.
- **Reframed the README** around Conduit being a generic multi-daemon control plane rather than a Transmission-centric tool — the feature comparison now contrasts against "a daemon's own bundled Web UI" instead of singling out one Transmission desktop client, and documented the new Stats page and its endpoints.

---

## [0.20.0] - 2026-11-04

### Added

- **A new Stats page**, showing cluster-wide totals (torrents, size, seeders/leechers, aggregate throughput), historical trend charts (24h/7d/30d), and breakdowns by fetcher node, tracker, media type, and remote peer client. The live totals and fetcher/tracker/media-type breakdowns are computed from data already pulled in by the regular poll cycle, at no extra network cost; the remote-peer-client breakdown is sampled separately, roughly every 15 minutes from each node's most active torrents, since the regular poll doesn't fetch peer lists and a full per-torrent sweep wouldn't scale with library size. History is kept for 30 days.

---

## [0.19.1] - 2026-10-29

### Security

- Bumped `rustls`, `rustls-webpki`, `h2`, and `tokio` to pull in upstream fixes, most notably an unbounded-empty-DATA-frames denial-of-service in `h2` (reachable directly against Conduit's own HTTP server) and a `Debug` impl in `rustls` that could leak TLS session secrets into logs. The remaining advisory flagged by `cargo audit` (`zip`, pulled in only as a build-time dependency of the bundled Swagger UI assets, never used to extract untrusted input at runtime) is tracked as an accepted exception in `.cargo/audit.toml` pending a semver-compatible fix upstream.

---

## [0.19.0] - 2026-10-28

### Fixed

- **Migrating a torrent to another fetcher node dropped its trackers, so it never actually downloaded on the destination.** `migrate_torrent` built the re-add from `torrent.magnet_link`, which every fetcher backend hardcodes to `None` — so the add always fell back to a bare `magnet:?xt=urn:btih:<hash>&dn=<name>` with no trackers at all, even though the source torrent's real announce URLs were sitting right there in `tracker_stats`. The migration now carries them forward as `&tr=` params on the magnet.
- **"Inspect Live Torrent" from the Pipeline Browser could open a different torrent than the one you clicked**, or show a previous torrent's stale data under an error. The button sent the torrent's hash in the slot the API expects a numeric per-node id, so the lookup 404'd; the details modal then kept rendering whatever torrent it had last loaded successfully instead of clearing out on a failed fetch. The backend now falls back to hash matching the same way the no-id-prefix case already did, and the modal clears its state whenever you open a different torrent.
- **The fetcher done-hook script had no way to authenticate with Conduit unless you manually set `CONDUIT_API_KEY`/`CONDUIT_URL` on the fetcher node itself** — easy to miss, and a redeploy of a node's container can silently reset it. Every classify call then 401'd and the script fell back to its own crude local heuristics, so Media Routing's tracker rules (and Arr-grab matching) never actually ran, regardless of what was configured in Settings.

### Added

- **Settings → Sync can now embed a real API key, Conduit URL, and node name directly into the generated hook script**, instead of leaving them to be configured separately on the fetcher node. Generating a new Fetcher-scoped token under API Tokens auto-fills it here; both the live script preview/download and the one-liner cURL command pick it up immediately.
- **A "skip TLS certificate verification" option for the hook script**, for a Conduit URL behind a self-signed certificate. Supported in all three generated formats (`sh`/`py`/`pl`).

---

## [0.18.0] - 2026-10-05

### Added

- **Sonarr / Radarr / Lidarr instances can be scoped to a zone from the Arr tab.** Each app's card now has a "Zone-scoped instances" panel under the Primary: pick a zone, enter the instance's name, URL and API key, and it belongs to that zone only — it's used for that zone's `?zone=<id>` webhooks and grabs, not as a global instance. The Primary and its replicas remain the global instance. The Zones tab now just shows which instance each app has per zone (with a link back to the Arr tab) instead of a second, separate place to enter them. A zone with no instance of its own still falls back to the global one.
- **Synapse nodes report trackers in the torrent list**, so the Fetchers sidebar's tracker list and tracker filter work for them. Needs Synapse 2.2.19+, which sends tracker hosts in its list stream (`TorrentSummary.tracker_hosts`). For an older Synapse, Conduit fetches each torrent's trackers through the existing detail RPC in the background (a few per cycle, refreshed every 10 minutes) — slower to fill in, but the same result.

### Fixed

- **Two torrents for the same movie/episode (e.g. a 1080p and a 4K grab at once) collapsed into one record, so the view flipped between them and enrichment produced duplicates.** `save_arr_grab` merged any new record into the first existing row with the same `movie_id` / `series_id` / scene name regardless of which torrent that row belonged to. A record still downloading under a *different* download id now stays its own row; finished or replaced rows still merge, so re-search and upgrade flows are unchanged.
- **A torrent could be matched to another torrent's grab by name.** The torrent list, live telemetry, the detail view and "enrich all" now share one matcher: exact hash first, then release name / stem, skipping any grab already bound to a different torrent hash.
- **Sonarr/Radarr "Added" webhooks overwrote an existing grab with an empty stub**, wiping its torrent id and quality and breaking later torrent↔grab matching. A row bound to a torrent is now left alone. The same applies to Lidarr's "Artist added".
- **Movie / series / Lidarr "Delete" webhooks only marked one grab row deleted.** They now mark every row for the item, matched by Arr id (exact title only when no id is available, instead of the old substring match).
- **Synapse nodes' tracker list vanished** from the Fetchers sidebar and "All nodes" + a tracker filter hid every Synapse torrent — see the Synapse tracker change above.

---

## [0.17.0] - 2026-09-23

### Added

- **Universal search (Ctrl/Cmd+K).** Searches active/seeding torrents by name, Sonarr's and Radarr's own catalog lookup (the same call their "Add Series"/"Add Movie" search makes, so it also reports whether a title is already in the library), and historical Plex watch / Ombi request / Ghost Archive grab records, all from one command palette reachable from any page. A Sonarr/Radarr match links to that item in its own web UI (already in the library) or to its "add new" search prefilled with the title (not yet) — Conduit doesn't replicate the root-folder/quality-profile add flow, just gets you to it faster than opening Sonarr/Radarr yourself. Searches every configured Sonarr/Radarr instance, including per-zone ones. `GET /api/search`. Lidarr isn't wired in yet.
- **Data retention.** Settings → System → "Keep History For (Days)" purges event logs, Plex watch history, Ombi requests, and per-item grab lineage older than the configured age, automatically about once an hour, or immediately via "Purge Now". Unset (the default) keeps everything forever. Never touches the Ghost Archive itself (`arr_grabs`) — that table holds current library state, including in-progress downloads, not pure history, so age-based deletion there could remove something still active.

### Fixed

- **Torrent details → Pieces: the heatmap rendered as long single-column rows, not a grid.** `grid-cols-20`/`sm:grid-cols-30`/`md:grid-cols-50` aren't real Tailwind classes (its default scale stops at 12), so they generated no CSS and every piece block stacked as its own full-width row. Switched to arbitrary-value grid classes that actually apply, and the blocks are now square (`aspect-square`) instead of a fixed thin height.

---

## [0.16.2] - 2026-09-21

### Fixed

- **The version in the web UI was stale (it said 0.13.2).** It came from `web/package.json`, which nobody bumped. The header and Settings page now show the version the server reports (`/api/health`), so it always matches what is running; `package.json` (now 0.16.2) is only the fallback until the server answers.
- **The server could hang completely under load (introduced in 0.16.1).** Looking up a node's capabilities took the client-list lock while the system health overview held the cache lock, and the poller's node sync takes those two in the opposite order, so the two could wait on each other forever and every request touching the pool stalled (the web UI and nginx then just hung). The backend kind is now kept in its own lock that is never held while taking another, and a test runs both paths concurrently to catch a recurrence. If you deployed 0.16.1, upgrade.

---

## [0.16.1] - 2026-09-21

### Security

- **Breaking: endpoints that were readable without credentials now require them.** A sweep test over every route found these open: `GET /metrics`, `GET /api/system/stats`, `/api/system/health`, `/api/system/engines`, `GET /api/plex/scrobbles`, `GET /api/ombi/requests`, `GET /api/sync/hook-script` and `POST /api/sync/classify`. All now take the usual credentials (JWT, API token, Basic or `X-Api-Key`). Scripts that fetch the hook script with a bare `curl` must add `-H "Authorization: Bearer $TOKEN"` (the README and the Settings page's copy button already show it). Prometheus scrapers need a bearer token too, or set `system.metrics_public = true` to keep the old open behavior on a trusted network.
- A permanent test (`every_route_requires_credentials_unless_it_is_public_on_purpose`) now fails if a new route is added without auth and is not on the short public list (login, setup, health, WebSocket, mobile pairing, inbound webhooks with their own secrets).

### Added

- **Synapse can reorder its queue, download sequentially, re-announce, replace trackers and reload its blocklist.** These were "not supported" errors (and re-announce a silent no-op that reported success). The vendored `synapse.proto` is synced with the new RPCs, and the Synapse adapter uses them; a Synapse node shows its queue position. Rename stays unsupported.
- **Backends say what they cannot do.** `GET /api/nodes/capabilities` lists, per node, queue reordering, sequential download, re-announce, tracker replacement, blocklist update, rename, port test and alternate speed limits. The web UI disables the controls a node's daemon cannot perform (sequential toggle, rename, port test, blocklist update). Calling one anyway now returns `501` with the reason instead of a bare `500`; bulk actions report such nodes as `unsupported`, and bulk queue-move and tracker replacement list `unsupported_nodes` (and `failed_nodes`) rather than reporting success.
- **Trakt tokens are refreshed automatically.** With a client secret and refresh token, the watch-sync engine renews the access token when it is within an hour of expiring (or has no recorded expiry yet), and saves the new pair (Trakt refresh tokens are single-use). A settings page opened before a refresh can no longer overwrite the new tokens with old ones. The Settings page has a Refresh Token field.
- **A slow Transmission daemon is no longer reported as down.** Whole-library `torrent-get` calls get 90 s instead of 15 s; after the first full read, polls ask only for `recently-active` torrents and merge them locally (full refresh every 5 minutes or after any gap), so a big library costs a few rows per poll. A node keeps serving its last good snapshot until three polls in a row fail, and health alerts now carry the real error (timeout, refused, HTTP status) instead of a generic message.
- **Synapse live alerts (`crates/fetcher-synapse`, `src/engines/node_alerts.rs`)**: a Synapse node's `SubscribeAlerts` stream (torrent finished, peer banned, tracker announced, ...) is forwarded onto a new `node_alerts` WebSocket topic as `{node, event_type, info_hash, timestamp_ms, data}`. It only adds immediacy on top of polling: nothing depends on it, the stream is opened only while something is subscribed, it reconnects with backoff, and a daemon without the RPC is left alone.
- **Synapse session settings in the Daemon Settings page (`web/src/pages/DaemonSettings.tsx`)**: the page no longer says settings are unavailable for Synapse nodes. It now reads and writes bandwidth and alternate speed limits, peer limits and the default download directory, plus a "Peer Discovery & Transport" card with only the switches the selected node has: DHT, PEX, local peer discovery and uTP, and for Synapse DHT read-only (BEP 43), Zeroconf (BEP 26) and the announce address for trackers.

### Fixed

- **Port tests no longer lie.** "Test port" returned "open" for Synapse, qBittorrent and Deluge without testing anything; it is now reported as unsupported for them (Transmission still tests for real).

### Changed

- The vendored `synapse.proto` is synced with Synapse (swarm discovery counters, `enable_utp`, `SubscribeAlerts`, and the `dht_read_only`, `zeroconf_enabled` and `announce_ip` session settings).
- A Synapse node's session no longer reports Conduit's own gRPC port as its peer port (the daemon does not expose one), so the peer-port field is hidden for it instead of showing a wrong number.
- `TorrentClientTrait::subscribe_alerts` (default: none) lets a backend offer a live event feed; `fetcher_core::NodeAlert` is the event type.

---

## [0.16.0] - 2026-09-10

### Security

- **Unauthenticated DB-write / notification-spam endpoint (`src/api/sync_routes.rs`)**: `POST /api/sync/notify-download` had no auth check at all, despite the post-download hook script itself already sending an `X-Api-Key` header for exactly this purpose — anyone able to reach the port could write arbitrary event-log rows, overwrite real Arr grab records, and trigger outbound notification spam. Now gated behind the standard `RequireAuth` extractor (JWT, API token, Basic auth, or `X-Api-Key` — whichever the caller already has).
- **Unauthenticated webhook ingestion — Bazarr, Overseerr, Jellyfin (`src/api/webhook_routes.rs`, `src/config/model.rs`)**: unlike every other inbound webhook (Sonarr/Radarr/Lidarr/Plex/Ombi), these three had no secret-verification path and no `webhook_secret` config field to configure one. New `bazarr.webhook_secret` / `overseerr.webhook_secret` / `jellyfin.webhook_secret` config fields, checked via the same constant-time `verify_webhook_secret` helper (and same fail-open-when-unconfigured convention) the other five already use. Overseerr's was the most serious of the three — unauthenticated requests could inject fabricated "media requested/approved" records straight into the pipeline DB.
- **Unauthenticated crash-log endpoint (`src/api/metrics_routes.rs`)**: `GET /api/system/crash-log` returned full panic backtraces and the crash log's absolute file path with no auth, inconsistent with its sibling `/api/system/*` routes. Now `RequireAuth`-gated.
- **Tracker passkeys were leaking into logs (was a Synapse-side fix earlier this session; the equivalent Conduit-side gap was checked for and not found)** — verified `src/notify` and the fetcher crates never log a node's raw API key/password/token, and TLS verification defaults on and is correctly honored across all three REST-backed backends.

### Fixed

- **Fetcher backends were silently no-op'ing (or fabricating a fake success response for) several UI-exposed operations instead of either working or failing loudly** — across `crates/fetcher-transmission`, `crates/fetcher-deluge`, `crates/fetcher-qbittorrent`, `crates/fetcher-synapse`:
  - `replace_trackers`: now implemented for real on Transmission (`trackerList`, the modern non-deprecated `torrent-set` mechanism) and Deluge (`core.set_torrent_trackers`). qBittorrent's was already real. Synapse has no such RPC on its own protocol — this now returns a clear "unsupported" error instead of a fake `Ok(())`.
  - `set_sequential_download`: implemented for real on Transmission (`sequentialDownload`, Transmission 4.1.0+; a safe no-op against older daemons, which ignore unrecognized `torrent-set` arguments) and Deluge (`core.set_torrent_options`). qBittorrent's now actually honors the `enabled` argument instead of unconditionally toggling — it checks each torrent's current `seq_dl` state first and only toggles the ones that need to change. Synapse: honest "unsupported" error, was a fake `Ok(())`.
  - `rename_path`: implemented for real on Deluge (`core.rename_files`, resolving the target file's index via a newly-populated file listing — see below). Synapse: honest "unsupported" error, was a fabricated `{"result": "success"}` response while doing nothing.
  - `set_turtle_mode`: qBittorrent now honors the `enabled` argument the same way as sequential-download above, instead of unconditionally toggling. Deluge has no native alternate-speed concept at all (only raw bandwidth limits, no remembered "alt" pair to swap to) — honest "unsupported" error, was a fake `Ok(())`.
  - `update_blocklist`: qBittorrent, Deluge, and Synapse all genuinely have no built-in blocklist-refresh RPC (this is a Transmission-specific concept) — honest "unsupported" error on all three instead of a fake `Ok(0)`.
  - `queue_move` (Deluge): now issues one batched RPC covering the whole selection instead of one RPC per torrent — both faster and semantically correct for a multi-select reorder (moving torrents one at a time doesn't preserve their relative order the way a real batch move does), and no longer silently swallows a failed call.
  - Deluge's file listing (`files` on `Torrent`) was silently always empty even though the by-hash detail RPC already requested it — `map_deluge_to_torrent` just discarded the response. Now correctly populated from Deluge's `files` + `file_progress` status fields, which is also what makes the `rename_path` fix above actually reachable from the UI's per-file rename control.
- **"Cross-Node Torrent Migration" had no UI entry point** despite being marked complete in `TODO.md` — the backend route and `api.ts` wrapper were both fully implemented and correct, but nothing in the web app ever called it. Added a "Migrate" action to the torrent details modal (target node picker, optional remove-from-source, optional delete-source-data).
- **8 mutating web UI actions never sent the auth header** (`web/src/services/api.ts`): bulk/per-torrent queue-move, sequential-download toggle, rename-path, batch-tracker-replace, turtle-mode toggle (per-node and global), blocklist-update. Each built its `fetch` call with a literal `Content-Type`-only header instead of this file's own `getAuthHeaders()` helper. The backend correctly requires auth on all of them (verified via `RequireAuth` on each handler), so in practice these were live 401 failures on real buttons (e.g. the bulk queue-move buttons, the global turtle-mode toggle) rather than a security hole — but broken all the same. All 8 now use `getAuthHeaders()`.
- **Mobile's queue-move sent the wrong JSON field name** (`mobile/lib/core/network/api_client.dart`): `{"action": direction}` instead of the `{"direction": ...}` the backend's `QueueMovePayload` actually deserializes — every queue-move from the mobile app was silently failing.
- **Mobile stored its auth token in plaintext `SharedPreferences`** (Android: private XML; iOS: plist) instead of the platform keystore — recoverable from an unencrypted device backup or a rooted/jailbroken device. Now stored via `flutter_secure_storage` (Android Keystore / iOS Keychain), with a one-time lazy migration for tokens saved by an older app version so existing users aren't silently logged out on upgrade.
- **7 dead `notify_on_*` config fields** (`notifications.notify_on_grab/download/error/autopurge/replacement/sync/scrobble`) plus `batch_min_count`, all leftover from the pre-0.11 single-target notification model and never read anywhere since (filtering is done entirely per-target via each target's own `categories` list) — removed from `NotificationConfig` and the corresponding TypeScript type, rather than left as config that silently does nothing if someone sets it.
- **`tracker_circuit_breaker.canary_probe_enabled`** — the breaker engine already correctly read this (it gates whether a tripped tracker's recovery is probed early or just waits out its full cooldown), but there was no Settings UI control for it, only a hardcoded default. Added a toggle next to "Auto-resume all on recovery".
- **`enable_registration`** — confirmed this is a genuine forward-looking placeholder for the not-yet-built RBAC/multi-user milestone (`TODO.md`), not an oversight; there's no registration endpoint yet for it to gate. Left as-is, with a doc comment explaining why so it doesn't read as another silent bug.

## [0.15.0] - 2026-09-09

### Added

- **Circuit Breaker Capability Negotiation & Passive Mode (`fetcher-core`, `fetcher-synapse`, `src/fetcher/pool.rs`, `src/engines/circuit_breaker.rs`)**:
  - Conduit now auto-detects, per node, whether the backend daemon has its own native tracker circuit breaker (currently: Synapse's `tracker_circuit_breaker_v1`, via a new `GetCapabilities` gRPC RPC / `features` field on `GET /api/v1/health`), and switches that node's trackers into **passive mode** — Conduit stops managing them externally and instead mirrors the node's own breaker state into the existing dashboard/API surface (new `breaker_mode: "active" | "passive"` field on `TrackerHealthStatus`, alongside `cb_state` and `recovery_progress_pct`).
  - Passive-mode overrides: `POST /api/system/circuit-breakers/{host}/trip` and `/reset` proxy through to the owning node's native breaker.
  - Nodes without the capability (Transmission, qBittorrent, Deluge, or an older Synapse) keep running Conduit's own external breaker (**active mode**) exactly as before, unchanged behavior for anyone not on a capable Synapse build.
  - `TorrentClientTrait` gained `get_capabilities`, `list_circuit_breakers`, `force_trip_circuit_breaker`, and `force_reset_circuit_breaker`, all with no-op default implementations — only `fetcher-synapse` overrides them for now.
- **Active-Mode Circuit Breaker Ramp-Up & Backoff Doubling (`src/engines/circuit_breaker.rs`, `src/fetcher/models.rs`, `src/config/model.rs`)**:
  - Conduit's own (active-mode) tracker breaker no longer resumes every paused torrent the instant a canary probe succeeds — it now enters a `Recovering` ramp phase, staggering resumption across a configurable window (`tracker_circuit_breaker.recovery_ramp_secs`, default 30s) and requiring a minimum number of consecutive successful canary checks (`recovery_success_threshold`, default 5) before declaring the tracker fully healthy.
  - Any canary failure during `Recovering` immediately re-trips with doubled backoff (`initial_backoff_secs`, default 30s, capped at `max_tripped_secs`), mirroring Synapse's own fast-relapse-abort behavior.
  - `ActiveCircuitBreaker` gained `state`, `recovery_started_at`, `consecutive_successes`, and `backoff_secs` fields, persisted across restarts via new `circuit_breakers` table columns (idempotent `ALTER TABLE` migration).

## [0.14.7] - 2026-09-07

### Added
- **Queued Status Filtering & Dashboard Badges**:
  - Added dedicated 'Queued' status tab in the UI sidebar (`web/src/components/Sidebar.tsx`) with dynamic counter aggregation for queued/waiting downloads (`queued`, `queuedseed`, `checkwait`).
  - Added amber badge styling and metadata tags for queued items in `TorrentTable.tsx` and `TorrentDetailsModal.tsx`.
- **Modular Cargo Workspace Driver Crates**:
  - Refactored monolithic downloader/fetcher implementations into decoupled, reusable workspace crates:
    - `crates/fetcher-core`: Canonical traits (`TorrentClientTrait`), unified data models (`Torrent`, `TorrentStatus`, `TrackerStat`, `NodeStats`), error handling (`FetcherError`), and dynamic driver SPI registry (`FetcherRegistry`, `FetcherDriverFactory`).
    - `crates/fetcher-transmission`: Standalone Transmission JSON-RPC client adapter and driver factory.
    - `crates/fetcher-qbittorrent`: Standalone qBittorrent Web API client adapter and driver factory.
    - `crates/fetcher-deluge`: Standalone Deluge JSON-RPC client adapter and driver factory.
    - `crates/fetcher-synapse`: High-performance Synapse 2.0 streaming gRPC driver integrated with `synapse-client` SDK and push-driven `SynapseLiveCache`.
  - Configured feature flags (`transmission`, `qbittorrent`, `deluge`, `synapse`) at workspace root with 100% backward-compatible re-exports in `conduit::downloader` and `conduit::fetcher`.

## [0.14.6] - 2026-08-31

### Changed
- **Finished the Transmission→Fetcher identifier rename** started in 0.14.5's alias/accessor scaffolding, now that Synapse/Deluge/qBittorrent are first-class backends alongside Transmission:
  - `src/transmission/` → `src/fetcher/` (module directory rename; `src/downloader/transmission.rs`, the actual Transmission-RPC protocol adapter, is untouched — it's a sibling of `deluge.rs`/`qbittorrent.rs`/`synapse.rs` and genuinely protocol-specific).
  - `TransmissionPool` → `FetcherPool` is now the real struct name (the `FetcherPool`/`RetrieverPool` type aliases it used to hide behind are gone).
  - `TransmissionNodeConfig` → `FetcherNodeConfig` is now the real struct name (same — the alias is gone).
  - `AppState.tr_pool` → `AppState.fetcher_pool`, and every `tr_pool` local variable renamed to `fetcher_pool`.
  - `ZoneConfig.transmission_node_names` → `ZoneConfig.fetcher_node_names` is now the real field (`#[serde(rename = "fetcher_node_names", alias = "transmission_node_names")]` so existing saved configs using the old JSON key still parse — the now-redundant `fetcher_node_names()` accessor method, which had no callers, was removed in favor of direct field access); mirrored on the frontend (`ZoneConfig` TS interface, `Settings.tsx`, `App.tsx`) and in Flutter (`ZoneConfig.fetcherNodeNames` in `mobile/lib/core/models/zone.dart`, reading either JSON key).
  - Swagger doc strings and log/tracing messages that describe genuinely multi-backend behavior (`GET /api/nodes`, `GET/PUT /api/nodes/{name}/session`, `POST /api/nodes/{name}/test-port`, the torrent list/add/remove endpoints, the health monitor and poller engine's per-node log lines, the top-level OpenAPI description) now say "fetcher" instead of "Transmission" — verified against each backend's actual `get_session`/`set_session` trait impl (qBittorrent and Deluge both genuinely implement these; only Synapse doesn't, which the frontend already handles separately). Left untouched: `TransmissionClient`/`TransmissionAdapter` and their RPC-internal strings (genuinely Transmission-protocol-specific), the copy2queue hook-script generator and its `TR_*` env-var-shaped payload struct (Transmission's own `script-torrent-done-filename` mechanism), and the `"transmission_node"` DB event-log category string (left alone since renaming it would fragment historical event-log queries).
  - Full workspace build, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace` (all suites green), frontend `tsc --noEmit`, and `dart analyze` all pass after the rename.

## [0.14.5] - 2026-08-31

### Added
- **Configurable dashboard title** (`system.dashboard_title` in `AppConfig`, `src/config/model.rs`) — a per-deployment display name shown in the navbar wordmark and browser tab, editable from Conduit Settings → System & Networking. Defaults to `"Conduit"`. Exposed on the unauthenticated `GET /api/health` response (`dashboard_title` field) so it's available on the login/setup screens before a session exists, not just once logged in. The frontend (`web/src/App.tsx`) fetches it on mount and re-fetches on a `settings-saved` event dispatched by `Settings.tsx` after a successful save, so an admin editing it sees the navbar/tab title update immediately without a full page reload.

### Changed
- **`client_type` wired through `NodeStats`** (`src/transmission/models.rs`, `src/transmission/pool.rs`, `web/src/types/index.ts`) — all 4 `NodeStats` construction sites in `pool.rs` now populate it, letting the frontend distinguish backend types per-node instead of assuming Transmission everywhere.
- **`DaemonSettings.tsx` fixed for non-Transmission nodes**: was reading `n.config.name`, but `/api/nodes` returns a flat `NodeStats` with no `.config` sub-object — this would have thrown at runtime for any user opening "Configure Daemon RPC". Now reads `n.node`, and Synapse nodes get a "Not available for Synapse nodes" notice panel instead of the broken Transmission-RPC-shaped session form (the "Apply to Daemon" button is disabled too).
- **Removed remaining "Transmission"-branded copy from generic, multi-backend-capable UI text** now that Synapse/Deluge/qBittorrent are all supported alongside Transmission: page title, login subtitle, and setup-wizard copy no longer say "Transmission Commander" (now "Media Fetching Commander"); "Transmission nodes" in Settings/Zones prose, Swagger doc strings (`settings_routes.rs`, `metrics_routes.rs`, `arr_routes.rs`, `webhook_routes.rs`), and internal comments (`config/model.rs`, `api/mod.rs`) now say "fetcher nodes" to match the app's own established vocabulary (the "Fetchers" nav item, "Total Fetchers" stat, "Retriever Instances" settings heading). The setup wizard's node-connect step is still Transmission-RPC-shaped under the hood (it doesn't have a client-type selector yet), so its copy was reworded to "Connect First Fetcher Node" with an explicit note that Synapse/Deluge/qBittorrent nodes can be added afterward in Conduit Settings → Retrievers, rather than silently overclaiming multi-backend setup support.
- Fixed a handful of stray "Conduit" strings left over from an earlier, since-reversed rename attempt (SetupWizard's finish button, a DaemonSettings error message, a stale file-path comment in `Settings.tsx`, and three Swagger doc strings) — the product name stays **Conduit**.
- Flutter: added the `'synapse'` case to `clientDisplayName` in `mobile/lib/core/models/node.dart` (was falling through to "Transmission").

## [0.14.4] - 2026-08-31

### Changed
- **`SynapseClient` rewritten to be push-driven, not poll-driven (`src/downloader/synapse.rs`)**: previously `get_torrents`/`get_torrent_details*`/every bulk action opened a fresh `SubscribeTorrents` stream, pulled a snapshot, and closed it — a full-list network round trip on every single poll tick, the same "full list every refresh" pattern as the Transmission/qBittorrent/Deluge backends (which have no alternative, since their APIs are request/response only — Synapse's isn't). Now the client holds one long-lived `SubscribeTorrents` stream open for the node's entire lifetime in a background task, applying snapshot/added/updated/removed events to an in-memory cache as they arrive; every read (`get_torrents`, hash resolution for bulk actions, id/hash lookups) is now an instant in-memory read with **zero network calls** — measured at ~1.5µs/call in a live test, vs. what would otherwise be a gRPC round trip every poll cycle. Freshness is now bounded by synapse's own ~100ms push latency, not by conduit's poll interval. A genuinely unreachable node correctly reports as disconnected (errors from `get_torrents`) rather than silently serving stale cached data, and the background stream reconnects automatically with capped exponential backoff — both verified live: killing and restarting a real synapse process mid-test, confirmed the client detects the outage within seconds and reconnects on its own with no client restart needed. The background task is aborted on `Drop` so a config-triggered client replacement doesn't leak it.
- **Clippy `unnecessary_unwrap` fixed in `src/engines/pipeline.rs`** (3 occurrences, all the same `if COND && x.is_some() { let y = x.unwrap(); ... }` pattern) — was failing CI, which runs clippy with `-D warnings`. Replaced with `if let (true, Some(y)) = (COND, x) { ... }`, a minimal-diff fix that doesn't require reindenting the (long) existing bodies.
- **New clippy `enum_variant_names` lint on tonic-generated proto code silenced** (`src/downloader/synapse_proto.rs`) — `TorrentState`'s `State*` variants are dictated by the wire schema in `proto/synapse.proto`, not something this codebase controls; without `#[allow(clippy::enum_variant_names)]` on the generated module, CI's `-D warnings` would fail on every regen.

## [0.14.3] - 2026-08-31

### Fixed
- **Database / Cache Lock Inversion Deadlock (`src/db/mod.rs`)**:
  - Fixed a deadlock between SQLite `conn.lock()` and `arr_grabs_cache.write()` in `get_arr_grabs_lookup_map()` where holding `arr_grabs_cache.write()` before acquiring `conn.lock()` collided with `record_arr_grab()` / `clear_arr_grabs()`.
  - Enforced strict unidirectional lock ordering (`conn.lock()` released prior to updating cache).
- **Self-Contained Protobuf Compilation (`build.rs`, `Cargo.toml`, CI config)**:
  - Integrated `protoc-bin-vendored` into build dependencies so `tonic-build` / `prost-build` automatically resolves `protoc` on any platform without requiring system packages.
  - Added `protobuf-compiler` to the CI test & lint stages for multi-tier redundancy.

## [0.14.2] - 2026-08-31

### Fixed
- **Docker Build Script & Protobuf Inclusion (`Dockerfile`)**:
  - Added `build.rs` and `proto/` directory to Docker context copying in `rust-builder` stage.
  - Installed `protobuf-compiler` in builder image to ensure `tonic-build` / `prost-build` compiles `synapse.proto` stubs cleanly in containerized CI environments.

## [0.14.1] - 2026-08-31

### Fixed & Improved
- **MediaReplacer Queue Blocklisting & Cutoff-Bypass (`src/engines/pipeline.rs`)**:
  - Added automatic query and blocklist deletion (`DELETE /api/v3/queue/{id}?removeFromClient=false&blocklist=true&skipRedownload=false`) across Sonarr, Radarr, and Lidarr when dead, corrupted, or unregistered torrents are detected.
  - Added library file purging (`DELETE /api/v3/episodefile/{fileId}` / `DELETE /api/v3/moviefile/{fileId}`) to clear Quality Profile Cutoff locks, resetting corrupted/trumped media to Missing & Monitored so automated searches are never skipped.
  - Added explicit backup search dispatch (`EpisodeSearch`, `MoviesSearch`, `AlbumSearch`, `ArtistSearch`) via Arr `/api/v3/command` endpoints.

### Added
- **Native Synapse 2.0 Retriever Integration (`src/downloader/synapse.rs`, `src/config/model.rs`)**:
  - Registered `RetrieverClientType::Synapse` across configuration models and node routing.

## [0.14.0] - 2026-08-31

### Added
- **Real Synapse gRPC client (`src/downloader/synapse.rs`, `src/downloader/synapse_proto.rs`, `proto/synapse.proto`)**: replaced the placeholder stub (`get_torrents` always returned empty, every mutating call no-opped to `Ok(())`) with a working Tonic client built against synapse's vendored `synapse.v2` proto (client-only codegen in `build.rs`, no dependency on synapse's own server-side crate). Derives a stable, deterministic torrent id from each hash instead of the positional-index convention `qbittorrent.rs`/`deluge.rs` use (which reshuffles `compound_id` across polls if a backend's list ordering changes); batch actions loop per-hash and collect failures rather than abandoning the rest of the batch on the first one; genuinely unsupported operations (no RPC exists in `synapse.v2` for reannounce, queue reordering, sequential-download toggle, rename, turtle mode, tracker replace, port test) no-op consistently with how `deluge.rs` already handles its own capability gaps, rather than either erroring loudly or silently pretending success. Live-verified end-to-end against a running `synapsed` instance (add/list/detail/start/stop/verify/remove, plus auth rejection with no/wrong token).

### Fixed
- **Every connected WebSocket client independently recomputed the shared telemetry snapshot (`src/api/ws.rs`)**: each connection ran its own 1s timer and re-ran the grab-map enrichment loop over every torrent — O(N·M) work per second across N clients. Pulled into a single supervised `engines::telemetry` publisher on the existing event bus (new `TOPIC_TELEMETRY`); new connections still get an instant first frame via a one-off snapshot rather than waiting up to 1s for the shared publisher's next tick.
- **Deluge bulk actions could report false success or mask real failures (`src/downloader/deluge.rs`)**: `verify_torrents`/`reannounce_torrents` silently swallowed per-torrent RPC errors; `remove_torrents` used `?` inside its per-hash loop, which abandoned every remaining torrent in the batch after the first failure while also reporting torrents that had *already* succeeded as failed. All three now attempt every resolved hash regardless of earlier failures and report an aggregate error only when something actually failed.

### Notes
- JWT-in-localStorage (flagged in `docs/AUDIT-2026-08-27.md`) remains open — the real fix is a migration to httpOnly cookies + CSRF, out of scope for this pass.
- `TorrentClientTrait` has no `set_file_priority`/`set_rate_limits` methods — even though synapse now supports both server-side, conduit has no way to drive them without widening the trait. Flagged as follow-up.

## [0.13.2] - 2026-08-30

### Inbound Webhook Reconciliation, Lifecycle Timeline, qBittorrent & Mobile Client Parity
- **Inbound Webhook Reconciliation (`src/api/arr_routes.rs` & `src/db/mod.rs`)**:
  - Unified handling for Sonarr `WebhookImportPayload` and `WebhookImportCompletePayload` (handling root `sourcePath`, `destinationPath`, and `episodeFiles[]`).
  - Fixed `record.id` overwrite bug on `Download` (import) webhooks, updating canonical grab records in place without creating duplicate orphan records.
  - Added filename stem extraction from `sourcePath` / `destinationPath` and series + season + episode matching (`find_arr_grab_by_series_episode`).
  - Added automated database self-healing on startup to reconcile past imported grabs.
  - Enhanced title and season/episode parser in `mediaParser.ts` to cleanly format series releases.
- **Visual Lifecycle Timeline (`src/api/torrent_routes.rs`)**:
  - Added `🏆 Ingest Completed & Live in Library` stage to `TorrentTimelineEvent`, displaying the complete lifecycle from Sniffed $\rightarrow$ Active Fetch $\rightarrow$ Staged & Hardlinked $\rightarrow$ Live in Library $\rightarrow$ Seeding.
- **Fetcher Daemons & qBittorrent Support**:
  - Added full qBittorrent Web API v2 support in `src/downloader/qbittorrent.rs` with automatic fallback handling across 4.x and 5.x endpoints (`resume`/`start`, `pause`/`stop`).
  - Refactored Web and Mobile UI to generic "Fetcher Daemons" terminology and multi-client tags.
  - Supported `fetcher_node_names` alongside `transmission_node_names` across unzoned and zoned cluster setups.
- **Mobile Client Feature Parity (`mobile/`)**:
  - Implemented interactive onboarding setup wizard with node skip options.
  - Added rich media detail bottom sheet and enriched media metadata across Dashboard, Pipeline, and Torrent Detail screens.
  - Resolved Torrent ID lookup and wired real-time cluster nodes and pipeline views.

## [0.13.1] - 2026-08-30

### Ghost Archive Deleted & Replaced Lifecycle Query Fix
- **Root Cause**:
  - `arr_grabs` maintains the current-state snapshot of each media entity. When releases were deleted and subsequently replaced/upgraded, the row's `status` progressed from `deleted` back to `imported` while the deletion was faithfully recorded in `arr_grab_history`.
  - In `search_arr_grabs` and `list_pipeline_items`, filtering by `status = "deleted"` or `status = "replaced"` previously executed a strict scalar equality match against `arr_grabs.status`, causing all historical deletions and replaced items that progressed to an upgrade to be excluded from the Ghost Archive view.
  - Additionally, `MovieDelete`, `SeriesDelete`, and `ArtistDelete` webhooks logged events and sent notifications but did not record `status = "deleted"` in `arr_grabs`.
- **Fixes Applied**:
  - **Comprehensive Status Search Matching**: Enhanced `search_arr_grabs` and `list_pipeline_items` so the `"deleted"` filter queries current deletions, delete event types (`MovieDelete`, `SeriesDelete`, `MovieFileDelete`, etc.), and historical deletion occurrences in `arr_grab_history`.
  - **Replaced Lifecycle Matching**: Updated `"replaced"` filter to match `re_searched = 1`, `re_search_count > 0`, `status IN ('replaced', 're-searched')`, and historical replacement events in `arr_grab_history`.
  - **Full Media Delete Persistence**: `handle_arr_media_deleted` and `handle_lidarr_deleted` now locate or create the corresponding `ArrGrabRecord` with `status: "deleted"` and append to history.
  - **UI Deleted Badge**: Added `DELETED` status badge support with `Trash2` icon in `ArchivedGrabsView.tsx`.

## [0.13.0] - 2026-08-30

### Multi-Daemon Retriever Support & Interactive Pipeline Control (1.0 Milestone Roadmap Sections 1 & 2)

- **Section 1: Multi-Daemon Retriever Support (qBittorrent, Deluge, Cross-Node Migration)**:
  - **Unified `TorrentClientTrait` Abstraction**:
    - Created `src/downloader/traits.rs` with `TorrentClientTrait` providing a unified interface across all torrent daemon backends.
    - Implemented `TransmissionAdapter` (`src/downloader/transmission.rs`) wrapping Transmission RPC.
    - Implemented `QBittorrentClient` (`src/downloader/qbittorrent.rs`) supporting qBittorrent Web API v2 (`auth/login`, `torrents/info`, `torrents/resume`, `torrents/pause`, `torrents/delete`, `torrents/recheck`, `torrents/reannounce`, `torrents/setLocation`, `torrents/add`, `sync/maindata`, `torrents/files`, `torrents/pieceStates`, `torrents/editTracker`).
    - Implemented `DelugeClient` (`src/downloader/deluge.rs`) supporting Deluge Web JSON-RPC (`auth.login`, `core.get_torrents_status`, `core.pause_torrents`, `core.resume_torrents`, `core.remove_torrent`, `core.add_torrent_magnet`, `core.add_torrent_file`, `core.get_free_space`).
    - Added dynamic client factory `create_client` in `src/downloader/mod.rs` and updated `TransmissionPool` to manage heterogeneous `Arc<dyn TorrentClientTrait>`.
  - **Cross-Node Torrent Migration**:
    - Added `POST /api/torrents/migrate` supporting one-click transfers between any cluster nodes and client backends (Transmission, qBittorrent, Deluge) with magnet reconstruction, directory remapping, and source deletion options.
    - Added `migrateTorrent` frontend API client.
  - **Retriever Configuration UI**:
    - Updated `web/src/pages/Settings.tsx` to add a Daemon Type selector (`Transmission`, `qBittorrent`, `Deluge`) with automatic port and RPC path defaults.

- **Section 2: Interactive Media Pipeline & Arr Control (Release Search/Grab, Bazarr, Overseerr, Jellyfin)**:
  - **Interactive Indexer Release Search & Manual Grab**:
    - Added `GET /api/arr/search/releases` and `POST /api/arr/search/grab` in `src/api/arr_routes.rs` querying Sonarr, Radarr, and Lidarr indexers directly.
    - Added "Interactive Release Search" tab in `MediaDetailModal.tsx` allowing operators to query indexers, view quality/indexer/custom-format scores/rejections, and execute 1-click manual release grabs directly within Conduit.
  - **Bazarr Subtitle Webhook Ingestion**:
    - Added `POST /api/bazarr/inbound` (and `/api/webhook/bazarr`) in `src/api/webhook_routes.rs` with automatic event logging and notification dispatch (`bazarr.download`).
  - **Overseerr / Jellyseerr Webhook Ingestion**:
    - Added `POST /api/overseerr/inbound` (and `/api/webhook/overseerr`) in `src/api/webhook_routes.rs` saving user media requests directly into the Kibble Bowl pipeline.
  - **Jellyfin / Emby Webhook Ingestion**:
    - Added `POST /api/jellyfin/inbound` (and `/api/webhook/jellyfin`) in `src/api/webhook_routes.rs` tracking library additions and scrobbles.

## [0.12.2] - 2026-08-30

### Arr Poller Resiliency & Health Monitor False-Alarm Fix
- **Root Cause of Flapping Health Alerts**:
  - The Arr telemetry poller (`fetch_radarr_live_stats`, `fetch_sonarr_live_stats`, `fetch_lidarr_live_stats`) used an overly aggressive 4-second HTTP timeout when querying full library arrays (`/api/v3/movie`, `/api/v3/series`, `/api/v1/artist`). On large libraries, a transient delay in Radarr/Sonarr serializing the library caused `reqwest` to time out and reject the entire telemetry structure with `error sending request for url (http://...:7878/api/v3/movie)`.
  - The health monitor interpreted any error returned by the poller as total daemon unreachability, triggering a false `🚨 Conduit Health Alert` followed 30 seconds later by a `✅ Conduit Health Restored` notification.
- **Fixes Applied**:
  - **Increased Timeout & Connect Timeout**: Expanded HTTP timeout to `15s` with `5s` connect timeout across Sonarr, Radarr, and Lidarr telemetry pollers.
  - **Differentiated Health from Heavyweight Queries**: System status (`/api/v3/system/status`) remains the authoritative connectivity and daemon reachability check. Secondary statistics queries (movie array, series array, queue, wanted, health checks, diskspace) now fail gracefully to cached/empty defaults if delayed, logging debug messages without marking the entire service offline or flapping health monitor notifications.

## [0.12.1] - 2026-08-30

### Ombi Living Card Chaining & Notification Categorization Audit
- **Ombi Request & Media Added Living Card Unification**:
  - Fixed an issue where Ombi requests and Sonarr/Radarr `MovieAdded`/`SeriesAdd`/`ArtistAdd` webhooks produced disconnected standalone notification cards instead of linking into the pipeline's single Living Card.
  - In `handle_ombi_inbound_direct`, incoming Ombi requests now immediately seed an `ArrGrabRecord` with initial `requested` status and capture the Mattermost `mattermost_post_id`.
  - In `handle_arr_media_added` and `handle_lidarr_artist_added`, incoming media additions check for existing Ombi request records or grab entities, dispatch in-place card updates or thread notes using `dispatch_rich_or_update`, and persist `mattermost_post_id` into `ArrGrabRecord`.
  - When Sonarr/Radarr/Lidarr subsequently grab a release, the grab handler locates the existing grab record and updates the *same* living card seamlessly from Request → Tracking → Grabbed → Staged → Retrieved.
- **Notification Event Categorization Audit**:
  - Overhauled `categorize_event` in `src/notify/mod.rs` to comprehensively categorize all event types (`*.added`, `ombi.*`, `*.delete`, `*.health`, `*.update`, `*.manual`, `*.rename`, `torrent.started`, `torrent.deleted`, `torrent.enriched`) across the 8 notification categories (`grab`, `download`, `replacement`, `health`, `error`, `autopurge`, `sync`, `scrobble`), eliminating erroneous fallthrough into the `"error"` category.
- **Conduit 1.0 Milestone Roadmap**:
  - Conducted full architecture audit and authored `TODO.md` outlining roadmap items for the upcoming 1.0 release (qBittorrent/Deluge adapters, interactive search release picker, Bazarr integration, zone storage quotas, mobile push alerts, and OIDC SSO).

## [0.12.0] - 2026-08-30

### Trakt-Backed Multi-Server Plex Watch-Status Sync
- **Fixed a real gap**: `export_backup` UI promised "Passphrase (Optional) — Leave empty for unencrypted JSON," but the route handler has always required an 8+ character passphrase and never actually takes the unencrypted path — leaving it blank threw a real, specific 400 that `exportBackup()` then discarded in favor of a generic "Failed to export backup" message. Fixed both the UI copy and the swallowed error.
- **New: pick which Plex servers participate** in Trakt-backed watch-status sync — each `PlexNodeConfig` gains an "Include in Trakt-backed watch-status sync" toggle. `engines::watch_sync` now tags every incoming scrobble with its originating server (matched via the webhook's `Server.uuid`/`title` — previously scrobbles had no server-origin tracking at all) and only pushes scrobbles from opted-in servers to Trakt.
- **New: optional push-back to Plex** (`trakt.sync_watched_back_to_plex`, off by default and separate from the push-to-Trakt toggle above since it's the riskier direction) — Conduit now reads Trakt's `/sync/watched/movies` and `/sync/watched/shows`, and for anything watched since the last check, searches every participating server's own library for a matching item by IMDb/TMDb/TVDb ID and marks it watched there too. A server not owning a given title is logged as informational, never an error.
- New `src/trakt_client.rs` (watched-history reads) and additions to `src/plex_client.rs` (server identity detection, library GUID search, mark-watched) supporting the above.
- Known limitation, called out deliberately rather than hidden: GUID matching depends on both servers' metadata agents having resolved the same external ids — reliable on modern Plex agents, less so on older/legacy-agent libraries.

## [0.11.0] - 2026-08-29

### Notification Targets Settings UI
Frontend follow-up to 0.10.0's multi-target notification backend — the Notifications settings tab is fully rebuilt around the new model.

- Replaced the fixed Mattermost/Discord/Webhook config blocks and the global event-category checkboxes with a dynamic **Notification Targets** list: add any number of Mattermost/Discord/Pushover/Webhook targets, each with its own connection fields, an 8-category checkbox grid (grab/download/replacement/health/error/autopurge/sync/scrobble), an enabled toggle, and — when zones are configured — a zone-scope dropdown.
- Pushover gets its own field set (user key, API token, device, sound); Webhook targets get a Summary/Full payload-mode selector.
- "Send Test" now dispatches to one specific target by id instead of a bare channel-type string, matching the backend's `target_id`-based `POST /api/notifications/test`.
- Verified end-to-end against a real running instance: added a Pushover target, toggled its Health Alerts category, saved, reloaded the page, and confirmed both the credentials and category selection persisted through a real settings save/reload round trip; triggered a real `health.alert` event (via an intentionally-unreachable Transmission node) and confirmed it dispatched through the new per-target pipeline without error.

## [0.10.0] - 2026-08-29

### Full Grab/Import/Delete/Re-search Lineage (Media Item History)
- **Root cause fixed**: `arr_grabs` is a current-state table — "canonical entity reconciliation" in `save_arr_grab` deliberately collapses every grab/import/delete/re-search event for the same movie/series (matched by `movie_id`/`series_id`/`download_id`/scene name) onto one row, so the Pipeline/Fetchers/Ghost Archive views show one card per item rather than splitting on every re-fetch. The side effect: once an item was trumped and re-grabbed, its original import's details — and the fact a delete ever happened — were silently overwritten with no trace.
- **New: append-only `arr_grab_history` table** — every write to `arr_grabs` (via `save_arr_grab` or `mark_grab_status`, which covers every webhook handler, the re-search endpoint, and the MediaReplacer engine) now also appends one timeline row keyed by the same canonical grab id, recording event type, status, release detail, and timestamp without overwriting anything.
- **New `GET /api/arr/pipeline/{id}/history`** endpoint and a `GrabHistoryTimeline` component surfacing it in both the Ghost Archive's expanded row and the Pipeline Browser's Media Detail modal ("Recorded Event History", alongside the existing derived stage-overview stepper) — a trumped-and-replaced item now shows its full grabbed → imported → deleted → re-searched → re-imported history, not just its current status.
- Extended `test_arr_grab_lifecycle_and_lookup` to assert the full 3-event lineage (Grab → StatusChange → ReSearch) survives even though `arr_grabs` itself only ever reflects the final "replaced" state.

## [0.9.1] - 2026-08-29

### Long-Range Bandwidth History (up to 72h)
- **New: SQLite-backed downsampled bandwidth history** — the live Dashboard chart's in-memory buffer is still exactly 5 minutes at 1-second resolution (unchanged, no performance impact), but a new `bandwidth_history_downsampled` table now also persists a 1-minute average (smoothed from that same buffer) every minute, pruned to a 72h rolling window (~4320 rows). New `GET /api/torrents/bandwidth-history?hours=N` endpoint (N clamped to 1-72) serves it.
- **Dashboard**: the bandwidth chart now has a range selector (Live 5m / 3h / 12h / 24h / 72h) — anything past "Live 5m" fetches from the new endpoint and refreshes every 60s (matching its actual resolution). Per-torrent contributor breakdown in the hover tooltip is only available on the live 5-minute view, since the downsampled tier doesn't track it.
- Deliberately does not add a general historical query/chart engine against InfluxDB — for weeks/months-scale analysis, Grafana/Chronograf against the existing `influx_pusher` export remains the recommended path; this pass only covers the "just let me see more than 5 minutes without needing Influx" gap.

## [0.9.0] - 2026-08-29

### Peer IP Enrichment, Settings Reorganization, and Network/Influx Visibility
- **New: opt-in peer IP enrichment via iptoasn.com** (`src/ip_asn.rs`, `src/engines/ip_asn_updater.rs`) — shows each peer's country and network operator (AS description) in the torrent detail view. Deliberately built against iptoasn.com's free `ip2asn-combined.tsv.gz` instead of MaxMind GeoLite2, which requires an account/license. A new background engine downloads and refreshes the ~9MB gzipped database weekly, parsing it into an in-memory sorted-range lookup (~717K ranges, ~50-60MB resident) — off by default given that memory cost, toggleable in Settings → System & Network. `TorrentPeer.country_code` (previously always empty — Transmission's own RPC never actually populates it) and a new `as_name` field are now filled in by `get_torrent`/`enrich_torrent` when enabled.
- **Settings reorg**: "Nodes & Transmission" tab renamed to **Retrievers**; the Tracker Circuit Breaker & Swarm Pressure Relief settings moved there from System & Network, since they're specific to Transmission nodes rather than general system config.
- **New: Network Listener info card** in System & Network — shows the actual effective `http(s)://` and `ws(s)://` scheme/address/port Conduit is listening on, and clarifies that WebSocket traffic automatically shares the same native TLS termination as the HTTP API (no separate WS/WSS port or config exists, and a reverse proxy in front remains fully supported by simply leaving Conduit's own HTTPS disabled).
- **New: InfluxDB v2 Settings UI** — the `influx_pusher` engine (per-node bandwidth/torrent-count export every 30s) has existed since a previous pass but had no configuration UI at all; Settings → System & Network now has a full section to enable/configure it (host, port, org, bucket, token, TLS).

## [0.8.0] - 2026-08-29

### Multi-Tenant "Zones" — Combined + Per-Stack Views
Conduit can now represent fully independent stacks (e.g. a "General Library" and a separate "4K Library") sharing the same instance, following up on the zones architecture scoped in 0.7.0's planning notes.

- **New: `zones` config** (`AppConfig.zones`) — each zone groups one Sonarr/Radarr/Lidarr instance with a subset of Plex servers and Transmission nodes. Purely additive: `zones` defaults to empty, so a single-instance setup sees zero behavior change.
- **Zone-aware webhook routing**: the Sonarr/Radarr/Lidarr inbound webhooks accept an optional `?zone=<id>` query param — when it matches a configured zone, that zone's Arr instance/webhook secret is used for auth and the resulting grab is tagged with `zone_id`; absent or unmatched falls back to today's global-secret behavior exactly as before. Plex notify-takeover now only notifies a zone's own Plex server(s) once a zone is known, instead of every configured Plex node.
- **New `zone_id` column** on `arr_grabs`, with `zone` filter support on `GET /api/arr/pipeline` and `GET /api/arr/grabs`.
- **Frontend zone switcher**: a new "Zones" section in the sidebar (All Zones / one button per zone) filters the Dashboard, Pipeline Browser, Fetchers, and Ghost Archive views by the zone's Transmission nodes/grabs — hidden entirely with no zones configured. New "Zones" tab in Settings to add/edit/delete zones, configure each zone's Sonarr/Radarr/Lidarr connection, select its Plex servers and Transmission nodes, and copy its zone-scoped webhook URLs.
- **Completeness pass**: extended the `zone` filter to `GET /api/arr/grabs`/`search_arr_grabs` (previously only `GET /api/arr/pipeline` had it, leaving the Ghost Archive view zone-blind); added `zone_id` to the frontend `ArrGrabRecord` type; the Dashboard's activity feed now filters by the active zone client-side, with an explicit "not zone-scoped" callout on the still-global Arr stats cards; documented zone-scoped webhook routing in `docs/webhook_reference.md` §6.5 and refreshed the README's zones description (previously described it as "on the roadmap").
- **Fixed: Plex OAuth "Add Discovered Server" picked an unreachable connection** — it silently used whichever connection Plex's `/api/v2/resources` marked `local: true`, which reflects what the Plex Media Server itself considers local, not what's reachable from wherever Conduit runs (e.g. a containerized Plex server can advertise its own container-internal IP). Settings now shows every discovered connection in a dropdown plus an editable URL field, so a genuinely unreachable auto-pick can be overridden before adding the server.
- **Per-zone live Arr telemetry, closing the one deferred item from the initial zones pass**: `engines::arr_stats_poller` now computes and caches one `ArrStatsResponse` per configured zone (its own Sonarr/Radarr/Lidarr instance, its own tagged grabs) alongside the existing global snapshot, on the same 30s cycle. `GET /api/arr/stats?zone=<id>` returns a zone's own stats; the Dashboard's Sonarr/Radarr cards now show the active zone's instance name and numbers (polled every 30s while a zone is selected, since the `arr_stats` WebSocket topic itself stays global-only) instead of a "not zone-scoped" disclaimer.
- Added `artist_id`/`album_id` to the frontend `ArrGrabRecord` type — present in the API response since the Lidarr re-search fix but missing from the TS type, same class of gap as the `zone_id` fix above.

## [0.7.0] - 2026-08-29

### Plex OAuth Takeover, API/Swagger Completeness, and Publish-Readiness Pass
Conduit now takes over Sonarr/Radarr's built-in "notify Plex" responsibility using a proper account-linked OAuth flow instead of a pasted token, plus a full audit and cleanup of the REST API's Swagger documentation, a public-facing README rewrite, and a pre-publish security review of the git history.

- **New: Plex OAuth account linking** (`src/plex_client.rs`, `src/api/plex_oauth_routes.rs`) — a PIN-based device-linking flow against plex.tv, modeled directly on Sonarr's and Ombi's own implementations (`POST /api/plex/oauth/pin` → user approves at `app.plex.tv` → `GET /api/plex/oauth/poll/{pin_id}` → discovered servers via plex.tv's resource listing → `POST /api/plex/oauth/add-server`). Registers Conduit as its own stable device via a `client_identifier` UUID generated once at startup. New "Connect Plex Account" button in Settings replaces manual `X-Plex-Token` copying for owned servers (manual entry remains available for shared/non-owned servers).
- **New: Sonarr/Radarr → Plex notify-takeover** — on every import webhook, Conduit itself now triggers a *targeted* Plex library section refresh (`GET /library/sections/{id}/refresh?path=...`) for just the affected show/movie folder, replicating exactly what Sonarr/Radarr's own built-in "Plex Media Server" connection does (enumerate sections, match by root folder path, partial rescan — not a full library refresh). Gated behind a new `plex.notify_on_import` setting (on by default); Settings UI now prompts to disable Sonarr/Radarr's own Plex connection to avoid double-triggering scans.
- **API/Swagger completeness audit and fixes**: registered `GET /api/system/engines` (the v0.6.0 Platform Health endpoint) in the OpenAPI spec — it had a complete annotation but was never added to the paths list, so it was invisible in Swagger UI despite looking documented; added a full protocol description for `GET /api/ws`'s subscribe/channel WebSocket messages (previously undocumented entirely); reconciled inconsistent tags (`"System Logs"`/`"Transmission Nodes"` folded into `"System"`/`"Nodes"`; `"File Staging"` and `"Integrations"` now properly declared); `info.version` now reads from `Cargo.toml` via `env!("CARGO_PKG_VERSION")` instead of a hardcoded string that had drifted three versions stale; added `contact`/`license` metadata; added real error-response documentation (401/500, and clarified which "test connection" endpoints report failure as `success: false` in a 200 body rather than an HTTP error) to the highest-value previously-200-only endpoints: the three Arr webhook receivers and the Plex/Trakt/Arr "test connection" endpoints.
- **README rewrite**: replaced the stale pre-rebrand branding (the project had been renamed to Conduit back in v0.5.0 but the README was never updated) with a public-facing overview — what Conduit is, a feature comparison against transgui, current daemon/integration support status (Transmission fully supported; qBittorrent/Deluge researched but not yet built, per `docs/tracker_support.md`), and a refreshed architecture diagram including the v0.6.0 WebSocket channel system and Platform Health, plus the new Plex OAuth/notify-takeover flow. Added a proper `LICENSE` file (MIT, as the README already claimed with none actually present).
- **Pre-publish git history security audit**: scanned all 82 commits — no credentials, API keys, or private key material were ever committed. The only exposure was internal identifying info (an internal domain name, plus internal deploy-host and project references in the private CI configuration) — nothing requiring history rewrite/squash, which would be destructive for no security benefit here. The CI configuration is private-only and is not part of the published tree.
- **Documented, not yet built**: a multi-tenant "zones" architecture (independent Sonarr/Radarr/Plex/Transmission stacks — e.g. a general library and a separate 4K library — with combined and per-zone views) was scoped in detail as a future initiative; see the session's planning notes for the recommended config/webhook/DB/UI build order.

## [0.6.0] - 2026-08-29

### Unified Background Task Registry & WebSocket Channel System
A full audit of every outbound integration and background engine, following up on the `/api/arr/stats` caching fix in 0.5.8, plus a new modular real-time push architecture replacing several REST polling loops.

**Backend performance fixes found in the audit:**
- `health_monitor.rs` and the new `arr_stats_poller` were independently polling the same Sonarr/Radarr/Lidarr `system/status` endpoints on two uncoordinated 30s timers. Consolidated: `health_monitor` now reads Sonarr/Radarr/Lidarr connectivity from the `arr_stats_poller`'s own cache (via new `sonarr_error`/`radarr_error`/`lidarr_error` fields on `ArrStatsResponse`) instead of re-polling those endpoints itself.
- `pipeline.rs` was building a fresh `reqwest::Client::new()` per broken torrent found, **with no timeout configured at all** — a dead Sonarr/Radarr could hang the whole engine loop indefinitely. Now built once at startup with a 10s timeout.
- `arr_sync.rs` was building a new `reqwest::Client` per replica per sync cycle (no connection reuse). Now built once per cycle and shared across replicas.
- `watch_sync.rs` was sending **one Trakt API call per unsynced Plex scrobble**, even though Trakt's `/sync/history` endpoint natively accepts a batch of movies/episodes in one call. Now batches all pending scrobbles into a single request per cycle.

**New: Platform Health — background engine/task visibility**
- New `engines::registry` module tracks every background engine (poller, space manager, pipeline, circuit breaker, file sync, arr sync, watch sync, influx pusher, health monitor, arr stats poller): current state (running/degraded/crashed/starting), last heartbeat, cycle count, and restart count. The existing panic-catching supervisor now feeds this registry on every crash/restart.
- New `GET /api/system/engines` endpoint and a new "Platform Health" tab in the Dashboard's health panel, showing every engine's live status — separate from the existing Arr-stack and Transmission-node health views.

**New: modular WebSocket channel system**
- Replaced Redis-as-a-consideration with a simple in-process `tokio::sync::broadcast` bus (`src/events.rs`) — Conduit is a single self-hosted binary, so an external pub/sub service would add deployment complexity for no capability actually needed here.
- The WebSocket endpoint now supports topic subscriptions (`{"type":"subscribe","topics":[...]}`) alongside the original always-on `telemetry` stream (unchanged, for backward compatibility). Four new topics: `events` and `pipeline` publish the instant a row is written to the database (`Database::log_event`/`save_arr_grab`, no polling involved — this data was never slow, just polled needlessly); `arr_stats` and `platform_health` publish at the end of their respective 30s/5s background poller cycles.
- The Dashboard, Pipeline Browser, and Events Log pages no longer poll their REST endpoints on a blind 5-second timer — they now update live from the WebSocket push (debounced where server-side filters mean a raw re-fetch is still needed), falling back to a slow safety-net poll only while the WebSocket is disconnected. Also fixes a loading-spinner flicker in the Pipeline Browser that was re-triggering on every poll tick.

## [0.5.8] - 2026-08-29

### Settings UX & Arr Stats Performance
- **Settings**: renamed the "Sonarr & Radarr" tab to "Arr Stack" (it already covers Lidarr too) and added the same inbound webhook URL card Lidarr had to Sonarr and Radarr, so all three `*arr` apps show a consistent, copyable webhook URL.
- **Fixed a stale UI default**: the Post-Staging Command field's placeholder/help text still said `cp -alv` (hardlink) was the default, but the backend default was changed to `cp -av` (copy) back in 0.5.4 to avoid SMB/CIFS lease collisions — the UI now matches, and clarifies that the command is read live on every hook execution (no re-install needed on any node to change it).
- **`GET /api/arr/stats` is now cached** — this endpoint was making ~15 sequential live HTTP calls to Sonarr/Radarr/Lidarr (6 calls per app: system status, library, queue, wanted/missing, health, diskspace) on every single request, which is what made it take multiple seconds to load on the dashboard. A new background poller (`engines::arr_stats_poller`, 30s cycle) now refreshes a shared cache, and the endpoint just serves it instantly; live computation only happens as a one-time fallback on a cold cache immediately after startup.
- Verified (no changes needed): the Lidarr re-search/routing changes from 0.5.6, the Space Manager's free-space check is already correctly evaluated per-node against each node's own threshold (never aggregated across nodes) before running its ratio/age/seeder-count purge criteria, and the main torrent dashboard already prefers the WebSocket telemetry stream over REST polling (with a slow 30s safety-net poll only while disconnected).

## [0.5.7] - 2026-08-29

### Torrent Detail Page: Seeding & Upload Telemetry
- **Active Seeding Hero Banner**:
  - Added a dedicated Seeding & Upload Hero banner when torrents are seeding or complete (`status === 'seeding'` or 100% done).
  - Prominently displays Share Ratio (`4.82x`), Total Uploaded vs Swarm Size, Current Upload Speed, Active Seeding Leechers count, Total Seeding Duration (`⏱️ Seed Time`), and a dynamic high-contrast ratio progress bar toward 2.0x target.
- **Comprehensive 4-Card Telemetry Grid**:
  - Added dedicated **Seeding & Upload Telemetry** card showcasing Share Ratio (with qualitative status badge `🎯 Target Met` / `🟢 Positive` / `🟡 Seeding`), Total Uploaded, Upload Speed, Uploading To (Leechers), Seeding Time, and Payload Ratio.
  - Upgraded **Intake & Download Telemetry**, **Swarm & Peer Dynamics**, and **Lifecycle & Activity Dates** cards with rich metrics (downloaded ever, piece specs, seeder/leecher breakdown, completion dates, and time since last swarm activity).
- **Mobile Torrent Details**:
  - Added Share Ratio, Total Uploaded, Total Downloaded, Upload/Download Speeds, Seeding Duration, and Leechers/Seeders breakdown to the Flutter mobile app transfer telemetry view.

## [0.5.6] - 2026-08-29

### Lidarr, Plex & Ombi Webhook Ingestion Fixes
Extends the Sonarr/Radarr webhook rebuild in 0.5.5 to the remaining three integrations, sourced directly from vendored Lidarr/Ombi source and Plex's official webhook documentation (see `docs/webhook_reference.md`).

- **Lidarr**:
  - Added dedicated handling for `ArtistAdd`, `ArtistDelete`/`AlbumDelete`, and `DownloadFailure`/`ImportFailure` (Lidarr's equivalent of Sonarr/Radarr's `ManualInteractionRequired` — previously dropped entirely).
  - Removed two dead event-type match arms (`AlbumDownload`, `TrackFileDelete`) that don't exist in Lidarr's real webhook protocol.
  - Fixed `Download` event parsing to read the real `trackFiles[]`/`tracks[]` arrays instead of a `release` object Lidarr's Download payload never actually sends.
  - Added `artist_id`/`album_id` columns to the grab-history table so Lidarr re-search can target the real album/artist instead of silently POSTing an empty `AlbumSearch` command that searched nothing.
  - Fixed the Lidarr artist/album lookup used by the torrent auto-enrich feature, which was reading fields at the wrong JSON nesting level (Lidarr's combined search endpoint nests artist/album data one level deeper than assumed).
- **Ombi**: fixed an auth bug where the webhook secret check never recognized Ombi's actual `Access-Token` header; fixed a status bug where every declined request was silently stored as `"pending"` because the code checked for `"requestdenied"` instead of Ombi's real `RequestDeclined` value; fixed poster/external-ID extraction to use Ombi's real `posterImage`/`providerId` fields instead of field names Ombi never sends; normalized `media_type` from Ombi's humanized `"TV Show"` string; surfaced `denyReason` on declined requests and added dedicated notification titles for partial availability and issue-tracker events.
- **Plex**: added an always-on alert for `admin.database.corrupted` (previously Plex's highest-severity event produced no notification at all) and a new `media.rate` notification surfacing the user's rating and the item's plot summary.

## [0.5.5] - 2026-08-29

### Sonarr & Radarr Webhook Ingestion & System Event Routing
- **Non-Media System Event Routing**:
  - `Health` and `HealthRestored` events (such as `RemovedMovieCheck`, `IndexerStatusCheck`, `DownloadClientCheck`) are now routed to system event logs and rich alert notifications rather than creating dummy/phantom grab records with "Unknown Movie" / "Unknown Series".
  - `ApplicationUpdate` events now dispatch dedicated upgrade announcements (`🚀 Radarr/Sonarr Updated to v...`) with version comparisons.
  - `ManualInteractionRequired` events extract and format human-readable error reasons from `downloadStatusMessages` (e.g. sample releases, missing preferred word upgrades) and dispatch high-priority actionable alerts (`🐕 Conduit Needs Help`).
- **Media Lifecycle & Batch Handling**:
  - `SeriesAdd` / `MovieAdded`: Added dedicated library tracking notifications with synopsis and add method details.
  - `SeriesDelete` / `MovieDelete`: Added removal tracking with disk cleanup and freed storage metrics.
  - `Rename`: Added dedicated file rename tracking without creating false media grabs.
  - Batch Season Packs (`episodeFiles`): Added full multi-file aggregation for Sonarr season pack imports.
  - Rich Media Details: Extracted resolution, video codec, dynamic range (HDR10 / Dolby Vision), audio codec, and channel count from `mediaInfo`.
  - Added extraction for indexer flags (Freeleech, Scene, Internal) and custom formats with scores.
  - Differentiated file delete events by `deleteReason` (`Upgrade`, `Manual`, `MissingFromDisk`).

## [0.5.4] - 2026-08-29

### CIFS Staging & Hardlink Collision Resolution
- **SMB Server-Side Copy & Lease Collision Fix**:
  - Resolved `[Errno 22] Invalid argument` / `STATUS_INVALID_PARAMETER` on CIFS network shares by switching default staging command from hardlink (`cp -alv`) to copy (`cp -av`).
  - Added `nolease` to CIFS mount configurations in `/etc/fstab` to eliminate SMB lease/oplock collisions when files are open concurrently for seeding in Transmission and imported by Sonarr/Radarr.
  - Re-linked and verified existing queued media files in `tvQueue`.

## [0.5.3] - 2026-08-28

### Web UI & Chart Tooltip Enhancements
- **Click-to-Pin Bandwidth Snapshot**:
  - Clicking anywhere on the 5-minute throughput chart locks the active tooltip snapshot in place, enabling smooth scrolling through all active swarms.
  - Added visual pinned badge (`PINNED`), close/unpin button (`X`), and keyboard `Escape` unpin shortcut.
  - Interactive swarm cards: clicking any swarm in the pinned list opens the full torrent details modal.
  - Resolved boundary clipping by removing chart container overflow cutoffs and adding custom-scrollable contributor list.

## [0.5.2] - 2026-08-28

### Mobile Pairing & Reachability Fixes
- **Dynamic Mobile QR Origin Grounding**:
  - Web UI `ProfileModal` now grounds QR code pairing payloads to `window.location.origin` so external domains (e.g. `https://conduit.example.com`) are correctly scanned instead of internal server bind listener addresses (`0.0.0.0` / `127.0.0.1`).
  - Backend `create_mobile_pair_token` endpoint updated to inspect `Host`, `X-Forwarded-Host`, and `X-Forwarded-Proto` request headers.
  - Mobile client now detects and handles any legacy loopback URLs gracefully with pre-filled address validation.

## [0.5.1] - 2026-08-28

### Live Telemetry & Swarm Attribution
- **Bandwidth Spike Attribution on Hover**:
  - `BandwidthPoint` telemetry model enhanced with `topTorrents` (`TorrentBandwidthContributor` objects with `id`, `name`, `node`, `downloadSpeed`, `uploadSpeed`).
  - Server-side pool snapshot recording (`record_bandwidth_snapshot`) now actively collects and sorts top active swarms per second by combined throughput.
  - Web `BandwidthChart` tooltip updated with an active contributors panel displaying individual torrent names, node badges, download and upload speeds, and proportional bandwidth contribution percentages.
  - Conduit Mobile Flutter chart updated with interactive touch tooltips displaying top active swarm contributors.

## [0.5.0] - 2026-08-27

### Application Rebranding (Conduit)
- **Rebranded Core Daemon & UI to Conduit**:
  - Rebranded the unified BitTorrent orchestrator and media automation daemon to **Conduit**, reserving the previous name strictly for the player portal and playback applications.
  - Cargo package and binary renamed to `conduit` (`/app/conduit`).
  - Frontend UI package updated to `conduit-web` v0.5.0 with updated page titles, headers, navigation labels, and documentation.
  - Dual environment variable support during the rename transition, with fallback to the previous naming scheme (fallback support later removed once the rename fully settled).
  - Dual session cookie support during the rename transition, with fallback to the previous naming scheme.
  - Mobile QR code pairing protocol updated with fallback support for the previous token naming scheme during the transition.
  - Updated hook script generators (`conduit-fetch-hook.py`, `conduit-fetch-hook.pl`, `conduit-fetch-hook.sh`) and endpoints.

### Native SSL / TLS & Nginx Reverse Proxy Fixes
- Added native SSL/TLS configuration card in Settings UI (`ssl_enabled`, `ssl_cert`, `ssl_key`).
- Resolved container loopback hang by decoupling internal daemon HTTP mode (`--ssl-enabled false` on loopback) from Nginx external TLS termination.
- Added Nginx error page 497 auto-redirect for plain HTTP requests hitting HTTPS ports.

## [0.4.0] - 2026-08-27

### Transmission-Derived Power Features (From 3rd/ Research)
- **Queue Position & Priority Management**:
  - Implemented single and bulk queue reordering controls: Move to Top (`⇈ Top`), Up (`↑ Up`), Down (`↓ Down`), and Bottom (`⇊ Bottom`).
  - Added `/api/torrents/{compound_id}/queue-move` and `/api/torrents/queue-move` backend endpoints mapping directly to Transmission RPC `queue-move-top`, `queue-move-up`, `queue-move-down`, and `queue-move-bottom`.
  - Added queue movement buttons to `BulkActionBar` and exposed Queue # badges in torrent details.
- **Sequential Download Mode (Media Preview / Fast Stream)**:
  - Added support for `sequentialDownload` across RPC client, add torrent payloads, and runtime toggles.
  - Added sequential download checkbox to `AddTorrentModal` and 1-click live toggle in `TorrentDetailsModal`.
  - Added sequential delivery badge indicators.
- **Interactive Visual Piece Availability & Heatmap Visualizer**:
  - Decoded base64 `pieces` bitfields and mapped swarm `availability` arrays into an interactive piece availability heatmap grid inside `TorrentDetailsModal`.
  - Displays completed pieces, rarest-first swarm availability depth, and missing pieces with real-time hover tooltips.
- **Peer GeoIP Flags, Encryption Locks & uTP Protocol Badges**:
  - Enhanced peer swarm table with GeoIP country flags, SSL/TLS encryption lock badges (🔒 SSL vs Plain), and uTP/TCP protocol badges.
- **In-App File & Path Renaming**:
  - Added inline file and directory renaming within active torrents via `torrent-rename-path` RPC in `TorrentDetailsModal` Files tab.
- **Global & Per-Node Turtle Mode (Alternate Speed Limits)**:
  - Added 1-click Turtle Mode (🐢) status button in the global navigation bar and `/api/nodes/turtle-mode` endpoints to quickly throttle speeds across all nodes during peak hours.
- **Batch Tracker Search & Replace**:
  - Added dedicated `/api/torrents/batch-replace-trackers` endpoint and modal dialog in `HealthPanel` to find and replace tracker announce URLs and announce tiers across all torrents or specific nodes.
- **Remote IP Blocklist Updating**:
  - Added `blocklist-update` RPC trigger and rule count verification in daemon RPC settings.

### Multi-Client Architecture Documentation
- Created `docs/tracker_support.md` specifying the roadmap, unified `TorrentClient` async trait, and API mapping requirements for qBittorrent Web API v2 and Deluge JSON-RPC.

### Tracker Swarm Health & Circuit Breaker Intelligence
- **Multi-Tier Visual Swarm Health & Ratio Meter**:
  - Tracker health is now categorized and visualised across granular tiers:
    - 🟢 **100% Online**: 0 errors across all swarms.
    - 🟡 **Nominal**: Minor errors (<15% failure ratio, e.g. 5 errors out of 689 torrents), displaying exact online/error count and percentage.
    - 🟠 **Degraded**: Moderate errors (15% - 49% failure ratio).
    - 🔴 **Critical**: High failure ratio ($\ge$50% failure ratio), indicating imminent breaker trip.
    - 🟣 **Circuit Broken**: Breaker tripped with 1 active canary probe running while pausing the remaining swarms.
  - Added a visual multi-segment Swarm Health Progress Meter directly to tracker cards in the Health Panel.
- **Ratio-Based Circuit Breaker Thresholds & False-Positive Prevention**:
  - Circuit breakers no longer trip aggressively on a single transient torrent error.
  - Added `failure_ratio_threshold` (default 50%) and `min_failures` (default 3) to `TrackerCircuitBreakerConfig`, ensuring breakers only trip when a critical mass of swarms are confirmed failing.
  - Expanded default error patterns to match `"The tracker is down"`, `"tracker is down"`, and `"unreachable"`.
- **Circuit Breaker Configuration UI**:
  - Exposed full Tracker Circuit Breaker settings in Settings (System tab) with adjustable failure ratio threshold slider, minimum failing swarms input, stuck-open recovery ceiling, and auto-resume toggles.

## [0.3.20] - 2026-08-27

### Performance & Scalability
- **Added In-Memory Caching for Arr Grabs Map**:
  - Eliminated full-table SQLite scans and mutex contention executing every 1.0s on all connected WebSocket streams and `/api/torrents` routes; invalidation occurs on write/delete/purge.
- **Omitted Unused Torrent File Lists in Periodic Daemon Polling**:
  - `get_torrents()` no longer queries the heavy `"files"` array on 1-2s poll cycles across all transmission nodes, drastically reducing Transmission JSON serialization CPU and network payload sizes while keeping full file listings in on-demand `get_torrent_details()`.
- **Enabled SQLite WAL Concurrency Pragmas**:
  - Added `PRAGMA busy_timeout = 5000;` and `PRAGMA synchronous = NORMAL;` to prevent transient `SQLITE_BUSY` contention errors on concurrent transactions.
- **Offloaded Argon2id Password Verification to Dedicated Blocking Pool**:
  - Wrapped CPU-heavy password hashing/verification in `tokio::task::spawn_blocking` to prevent blocking Tokio async event loop worker threads.

### Security & Hardening
- **Mitigated Username Enumeration via Constant-Time Dummy Verification**:
  - Login attempts with non-existent usernames now perform constant-time dummy Argon2 verification before returning 401, eliminating response latency discrepancies used to discover valid accounts.
- **Added Defensive HTTP Security Headers**:
  - Static asset serving now injects `X-Content-Type-Options: nosniff`, `X-Frame-Options: SAMEORIGIN`, and `Referrer-Policy: strict-origin-when-cross-origin`.
- **Bounded and Sanitized Public Hook Inputs**:
  - Clamped input payload lengths on `/api/sync/notify` and `/api/sync/classify` to prevent abuse.

### Bug Fixes
- **Fixed RateLimiter Map Eviction Logic**:
  - Corrected inverted retention predicate in `RateLimiter::record_failure` so stale unlocked attempt windows are properly pruned.
- **Fixed Database Rekey Persistence**:
  - `Database::rekey()` now updates and saves the encryption key to disk with restricted `0600` permissions so subsequent daemon restarts can decrypt SQLite storage.
- **Fixed InfluxDB Line Protocol Formatting**:
  - Node names with spaces, commas, or equals signs are now properly escaped according to InfluxDB Line Protocol specs.
- **Added Automatic Cleanup of Empty Ingestion Watch Directories**:
  - Directory sync now prunes empty source subdirectories after moving content when `delete_source_after_move` is enabled.

## [0.3.19] - 2026-08-27

### Security & Hardening (Audit Follow-Up — Remaining Findings Resolved)
- **Added Server-Side Authentication to the WebSocket Endpoint**:
  - `/api/ws` previously accepted any connection with no server-side auth check at all — the frontend sent a JWT in the query string, but nothing validated it. Added `POST /api/auth/ws-ticket` (authenticated) issuing a short-lived, single-use 30s ticket; the WS upgrade now rejects any connection without a valid, unredeemed ticket.
- **Added Login & 2FA Rate Limiting**:
  - New in-memory limiter locks an account out for 15 minutes after 5 failed attempts within a rolling 15-minute window, applied to both `/api/auth/login` and the Basic Auth path.
- **Added TOTP Replay Protection**:
  - Added `totp_last_step` tracking with an atomic `consume_totp_step()` DB check; a captured 6-digit code can no longer be reused within its validity window.
- **Enforced Secure Cookie Attribute Behind TLS**:
  - Session cookies now carry `Secure` whenever the request arrived over HTTPS (directly or via `X-Forwarded-Proto`/`X-Forwarded-Ssl`), without breaking plain-HTTP-only deployments.
- **Required a Passphrase for Backup Export**:
  - `POST /api/settings/backup` now rejects export without an 8+ character passphrase, closing the accidental-plaintext-secrets-dump path.
- **Raised Password Minimum to 12 Characters**:
  - Bumped from the 8-character interim minimum (0.3.14) to the originally-recommended 12, consistently across setup, change-password, and the setup wizard's stale "4 characters" placeholder.
- **Replaced the Offline QR Generator with a Standards-Compliant Library**:
  - The hand-rolled QR matrix generator from 0.3.14 drew finder/timing/alignment patterns correctly but had no real Reed-Solomon error correction, so it produced something QR-*shaped* that didn't actually scan. Replaced with `qrcode-generator`; verified end-to-end by decoding the rendered output back to the original `otpauth://` URL.

### Reliability & Performance
- **Added Background Engine Supervision**:
  - All 9 engines now run under a supervisor that catches panics, logs them loudly, and restarts with capped exponential backoff instead of dying silently and permanently.
- **Added a Circuit Breaker Stuck-Open Escape Hatch**:
  - New `max_tripped_secs` ceiling (default 6h) force-clears a breaker if canary-based recovery detection never fires, with a distinct "force-cleared" notification.
- **Bounded Manual Batch Enrichment**:
  - `POST /api/torrents/enrich-all` now caps concurrency (5 in flight) and items per call (100) instead of firing an unbounded burst of sequential Sonarr/Radarr/Lidarr requests.
- **Fixed Auto-Purge Free-Space Path & Purge Ordering**:
  - Space manager and node health stats now measure free space on the torrent's actual download directory instead of the root filesystem, and purge candidates are sorted largest-reclaimable-first with a free-space recheck between removals.
- **Added Atomic Staging for File Sync**:
  - Remote-sync and per-node file copies now land in a hidden same-directory staging name and are atomically renamed into place on success, so a killed transfer can no longer leave a partial file mistaken for "already synced."
- **Wrapped the Hot-Path Auth DB Check in `spawn_blocking`**:
  - The per-request auth lookup (hit by every authenticated call) now runs off the async executor via new `*_async` `Database` methods.
- **Wired Up Response Compression & Static Asset Caching**:
  - `tower-http`'s gzip compression feature was already a dependency but was never applied to the router; added. Hashed build assets now get `immutable, max-age=1y`; `index.html` gets `no-cache`.
- **Code-Split the Frontend Bundle**:
  - Route-based `React.lazy` splitting dropped the main JS chunk from 612 KB to 427 KB; Settings (~3,900 lines, the largest file in the app), Docs, Events Log, and Pipeline Browser now load on demand.
- **Memoized Torrent Table Rows & Reduced WS/Poll Redundancy**:
  - `TorrentTable` rows are now a memoized component so a telemetry tick updating one torrent no longer re-renders (and re-parses) every other row; the REST polling fallback now backs off to a 30s safety net once the WebSocket is connected instead of duplicating it every 2s.
- **Cached Static Regex Patterns**:
  - Hoisted all static classification/parsing regexes into `LazyLock` statics instead of recompiling them per request; the pipeline engine now only rebuilds its configured-pattern regex when the pattern text actually changes.

### Frontend Fixes
- **Fixed Bulk Action False-Success Reporting**:
  - `POST /api/torrents/bulk` now returns one result per compound ID (including explicit errors for malformed ones) instead of an aggregated per-node string; the UI reads it and shows real partial-success/failure toasts.
- **Added Session-Expiry Handling**:
  - A central `apiFetch` wrapper detects a 401 on an authenticated call and routes the user back to login with a toast, instead of leaving the UI silently stuck.
- **Removed the Non-Functional Theme Toggle**:
  - The light-mode toggle promised a theme no component actually implemented; removed rather than building full theming in a fix pass.
- **Fixed Add-Torrent Node Selection & Added URL Validation**:
  - The target-node dropdown could silently stay unselected if opened before the node list loaded; now self-corrects, plus a submit-time check for a valid `magnet:`/`http(s)://` value.
- **Added Settings Load Error/Retry UI**:
  - A failed settings fetch no longer leaves a permanent "Loading settings..." with no recourse; shows the error with a retry button.
- **Fixed Delete Confirmation Closing on Failure**:
  - The modal now stays open and shows the real error when a delete fails, instead of closing as if it succeeded.
- **Fixed In-Place State Mutation in Settings Forms**:
  - All 12 sites that mutated an array element from React state directly before `setState` now spread it correctly.

### Developer Tooling
- **Added ESLint**:
  - New flat config with `rules-of-hooks` enforced and `exhaustive-deps`/`no-explicit-any` as warnings — a deliberately-scoped baseline rather than the plugin's newer React-Compiler-oriented "recommended" preset, which would have flagged many long-standing working patterns as hard errors.
- **Expanded CI**:
  - Added `lint-rust` (`cargo clippy --all-targets -D warnings`) and `test-web` (`npm run lint && npm run build`) pipeline stages alongside the existing Rust test job.

---

## [0.3.18] - 2026-08-27

### Fixed
- **RustEmbed Asset Directory Fallback (`web/dist`)**:
  - Added `build.rs` and CI step to ensure `web/dist` and a fallback `index.html` exist prior to compilation, preventing `#[derive(RustEmbed)]` compile-time failure on clean CI checkouts.

---

## [0.3.17] - 2026-08-27

### Fixed
- **CI Toolchain & SQLCipher System Dependencies**:
  - Added `libssl-dev` and `pkg-config` package installation to the CI `test-rust` job container to provide C development headers required by `rusqlite` (`bundled-sqlcipher`) and OpenSSL linking.
  - Ensured temporary database and configuration files remain pinned in `TestContext` across the lifecycle of integration tests.

---

## [0.3.16] - 2026-08-27

### Added & Fixed
- **Automated Arr Grab Detection & Real Indexer Attribution**:
  - Auto-enrichment now inspects live Sonarr/Radarr/Lidarr active queues (`/api/v3/queue`) and history (`/api/v3/history`) by `downloadId` (hash) and release title.
  - Automatically identifies RSS / push automated grabs and attributes the real indexer (e.g. `BroadcasTheNet`, `PassThePopcorn`, `Redacted`) rather than defaulting to `Manual Intake`.
  - Dispatches proper `🐕 Conduit Grabbed (Sonarr Automation)` Mattermost cards with indexer, quality, episode details, and structured timeline timestamps.
- **Tracker Domain Inference Engine**:
  - Added intelligent tracker matcher (`infer_tracker_name_from_string`) that maps tracker hosts (e.g. `broadcasthe.net` $\to$ `BroadcasTheNet`, `passthepopcorn.me` $\to$ `PassThePopcorn`, `redacted.ch` $\to$ `Redacted`, `orpheus.network` $\to$ `Orpheus`, `animebytes.tv` $\to$ `AnimeBytes`) even when webhooks or queue entries are absent.
- **Inbound Webhook Path Aliasing**:
  - Added route aliases for standard Arr, Plex, and Ombi webhook URL paths (`/api/webhook/sonarr`, `/api/webhooks/sonarr`, `/webhook/sonarr`, `/api/webhook/radarr`, `/webhook/radarr`, `/api/webhook/lidarr`, `/webhook/lidarr`, `/api/webhook/plex`, `/webhook/plex`, `/api/webhook/ombi`, `/webhook/ombi`).
- **Live Ingest & Completion Toast Notifications**:
  - Integrated real-time toast popups in the web interface whenever new content is grabbed or a download completes (`🐕 Conduit Sniffed: <Title> • <Indexer>`, `🐕 Conduit Retrieved: <Title>`).

---

## [0.3.15] - 2026-08-27

### Fixed
- **CI/CD Test Runner Rust Toolchain Compatibility**:
  - Updated CI `test-rust` runner image from `rust:1.80-bullseye` to `rust:1.94-bookworm` to support modern crate manifests requiring `edition2024` (such as `sha2 v0.11+`) and match the production `Dockerfile` build image.

---

## [0.3.14] - 2026-08-27

### Security & Hardening (Comprehensive Audit Fixes)
- **Eliminated Command Injection in File Sync & Hook Scripts (Critical #1)**:
  - Replaced shell execution string formatting (`sh -c`, `shell=True`, Perl backticks) in `file_sync.rs`, `scripts/copy2queue.py`, `scripts/copy2queue.pl`, and dynamic hook generator `src/api/sync_routes.rs` with direct list-argument execution (`subprocess.run(shell=False)`, Perl `system(@cmd)`, Rust `Command::new()`).
  - Added strict root-directory guards preventing destructive queue cleanup on root paths (`/`, `/root`, `/etc`, etc.).
- **Prevented Unbounded Inbound Webhook Cross-Delegation (Critical #2)**:
  - Refactored media type forwarding between Sonarr, Radarr, and Lidarr to route directly to terminal processors without looping.
- **Fixed Done-Date Sign-Cast Underflow Bug in Space Manager (Critical #3)**:
  - Guarded `space_manager.rs` done_date age calculation against underflow causing spurious auto-purging of newly completed downloads.
- **Enforced 2FA on Basic Auth and Added Token Revocation (`token_version`) (Critical #4 & High #2)**:
  - Updated Basic Auth middleware to require `user:password:totp_code` when 2FA is active on an account.
  - Added `token_version` tracking to users and JWT claims; invalidates all active sessions immediately upon logout, password change, or 2FA toggle.
- **Decoupled Database Key from JWT Secret & Secure Key Storage (Critical #5)**:
  - Database initialization now checks `CONDUIT_DB_KEY`, dedicated `.key` files (with `0600` permissions), or generates unique 256-bit passphrases independently from `jwt_secret`.
- **Enforced Webhook Secrets Across All Inbound Endpoints (High #1)**:
  - Added constant-time (`subtle::ConstantTimeEq`) secret/token verification for Sonarr, Radarr, Lidarr, Plex, and Ombi inbound webhooks.
- **Self-Contained Offline 2FA QR Code Generator (High #3)**:
  - Replaced 3rd party QR code external image API requests with an offline, high-contrast client-side SVG QR matrix generator.
- **Enforced Strict Password Policy (High #4)**:
  - Raised minimum password requirement from 4 to 8 characters across setup, change password, and profile modals.
- **Gated Session Configuration Behind Admin Privileges (High #12)**:
  - Restricted `POST /api/nodes/{name}/session` to `RequireAdmin`.
- **Configurable TLS Certificate Verification (High #6)**:
  - Added `verify_tls` configuration setting to Transmission nodes, defaulting to strict certificate verification.
- **Added Explicit Timeouts to Outbound HTTP Clients (High #10)**:
  - Configured 10s-15s request timeouts and 5s connect timeouts across Discord, Mattermost, Generic Webhook, Arr Sync, Watch Sync, InfluxDB, and Plex library refreshers.
- **Fixed Circuit Breaker Boolean Logic & False-Positive OK Matches (High #9)**:
  - Fixed boolean expression clippy error and refined recovery string checks to avoid false positives on words like "broken".
- **Added Lidarr Automated Re-Search & Fixed Status Update (Medium #6)**:
  - Added Lidarr `AlbumSearch` command integration to `/api/arr/pipeline/{id}/re-search` and only updated status upon confirmed dispatcher execution.

---

## [0.3.13] - 2026-08-27

### Fixed & Optimized
- **Eliminated N+1 Database Lock Bottleneck on `/api/torrents` & WebSockets**:
  - Diagnosed and resolved severe API hang where `GET /api/torrents` and `/api/ws` were performing thousands of sequential un-indexed SQLCipher queries with `LIKE '%' || ...` full table scans across the entire swarm while holding the SQLite mutex.
  - Replaced $O(N)$ database query iterations with a single batch `get_arr_grabs_lookup_map()` query, performing $O(1)$ in-memory lookups.
  - Added dedicated SQLite indexes on `arr_grabs(release_title)` and `arr_grabs(title)`.
  - Replaced slow wildcards with indexed `COLLATE NOCASE` lookups in `find_arr_grab_by_hash_or_name`.

---

## [0.3.12] - 2026-08-27

### Fixed & Added
- **Transmission Node Cache & Fetcher List Initialization**:
  - Fixed issue where configured nodes showed count `0` and fetcher list was empty upon startup.
  - Initialized `TransmissionPool` nodes from configuration immediately in `main.rs` before server launch.
  - Optimized `sync_nodes_from_config` in `TransmissionPool` to avoid discarding live `TransmissionClient` connections every 500ms, preserving authenticated session tokens and immediately populating default node cache entries.
- **Interactive UI Toast Notification System**:
  - Added comprehensive `ToastProvider` and `useToast` hook across the web interface with Dog/Conduit themed icons (`CheckCircle2`, `AlertTriangle`, `XCircle`, `Info`).
  - Added live toast notifications for adding torrents, starting/stopping downloads, executing bulk operations, removing torrents from nodes, and user session changes.

---

## [0.3.11] - 2026-08-27

### Fixed & Optimized
- **Auto-Enrichment Throttle & Non-Blocking Execution**:
  - Fixed severe runtime congestion caused by un-throttled synchronous HTTP queries across entire historical swarm on startup.
  - Restricted background automatic enrichment strictly to active intake torrents (actively downloading `percent_done < 1.0` or added in the last 15 minutes).
  - Added in-memory hash negative cache (`checked_enrichment_hashes`) to ensure each torrent is only evaluated once and never queried again if no match exists.
  - Offloaded enrichment lookups to a decoupled background task (`tokio::spawn`) with a maximum batch limit of 2 candidates per 30-second cycle, eliminating SQLite contention and UI latency.
- **Service Health Monitor Optimization**:
  - Reduced probe timeout to 3s and cycle interval to 30s for minimal background overhead.

---

## [0.3.10] - 2026-08-27

### Added & Enhanced
- **Automatic Media Enrichment for Manual Downloads**:
  - Automatically enriches newly detected torrents added manually to Transmission without requiring manual clicks.
  - Background pipeline loop periodically discovers un-tracked torrents and queries Sonarr, Radarr, and Lidarr to associate metadata and create living cards.
- **Unified Media Lifecycle Living Cards**:
  - Replaced disjoint single-event notifications with persistent living cards across the entire media lifecycle.
  - Enhanced `notify-download` staging endpoint to auto-enrich and evolve cards in-place with hardlink staging threads.
  - Handled `MovieFileDelete`, `EpisodeFileDelete`, and `TrackFileDelete` gracefully by threading upgrade/cleanup notes under the parent living card rather than replacing or duplicating top-level cards.
  - Added smart cross-identifier lookups (`movie_id`, `series_id`, `imdb_id`, `tmdb_id`, `tvdb_id`, and fuzzy title matching) so delete and import webhooks always locate the parent card.
- **Conduit Service Health Monitor & Failure Alerts**:
  - Added background health monitoring engine (`src/engines/health_monitor.rs`) that continuously probes Transmission nodes, Sonarr, Radarr, Lidarr, and Plex.
  - Automatically dispatches high-priority alert notifications (`🚨 Conduit Health Alert`) on persistent service failures and recovery notifications (`✅ Conduit Health Restored`) on restoration.
- **Full Prometheus Metrics Exposition (`/metrics`)**:
  - Expanded `/metrics` with per-node download/upload speeds, active torrents, RPC latency, Arr stack service configuration status, tracker circuit breaker metrics, and host hardware telemetry.
  - Added dedicated **Prometheus Metrics** tab in the Swarm & Client Health Panel with copyable endpoints and sample job configurations.

---

## [0.3.9] - 2026-08-26

### Added & Enhanced
- **Continuous Changelog Maintenance**:
  - Established persistent project changelog updating across all release version bumps.

---

## [0.3.8] - 2026-08-26

### Added & Enhanced
- **Kibble Requests (Ombi) & Media Portal Integration**:
  - Rebranded Ombi request pipeline to **Kibble Requests** across all notifications, audit logs, and settings UI:
    - `🐕🦴 Conduit Sniffing for Kibble • <Title> (<Year>)`
    - `🐕🥣 Conduit Approved Kibble Bowl • <Title> (<Year>)`
    - `🐕🎉 Conduit Delivered Kibble Bowl • <Title> (<Year>)`
    - `🐕🚫 Conduit Dropped Kibble Request • <Title> (<Year>)`
    - Thread comments: `🐕 Kibble bowl update: <event> by <user> -> Status: <status>`
  - Added dedicated **Kibble Requests** and **Media Portal** quick links in the left sidebar under the Media Stack section (later made fully configurable via `system.request_portal_url` / `system.media_portal_url`).
  - Updated Torrent Lifecycle timeline with `🦴 Conduit Sniffed Kibble (<App>)`.
  - Updated Settings UI with Kibble branding 🍖 and quick test simulator.

---

## [0.3.7] - 2026-08-26

### Added & Enhanced
- **Left Sidebar Media Stack Quick Links**:
  - Added direct quick links with Lucide icons for configured services:
    - 📺 **Sonarr TV**
    - 🎬 **Radarr Movies**
    - 🎵 **Lidarr Music**
- **Transmission Hook Script Debug Diagnostics**:
  - Added `--debug` / `-d` flags and `CONDUIT_DEBUG=1` / `DEBUG=1` environment variables to Python, Perl, and Bash hook script generators (`/api/sync/hook-script`).
  - Added automatic capture and printing of the server's exact response body on non-200 HTTP codes (`[DEBUG] Conduit Server Response: ...`) and outbound payload logging.

---

## [0.3.6] - 2026-08-26

### Added & Enhanced
- **Torrent Details Modal Active Download Progress Bar**:
  - Added a prominent full-width animated gradient progress bar near the top of the modal body when a torrent is actively downloading.
  - Displays real-time download and upload speed badges, downloaded vs. total bytes, active peer count, and dynamic ETA duration countdown.
- **Ombi Unified Living Card Pipeline & Webhook Audit Logging**:
  - Added `mattermost_post_id` column and migration to `ombi_requests` table.
  - Linked Ombi media requests directly into the single living Mattermost card lifecycle: Ombi request card seamlessly updates when Sonarr/Radarr/Lidarr grabs the release, when Transmission stages it, when the Arr stack imports it, and when Ombi marks it available.
  - Added dual audit logging under both `ombi` and `webhook` event types in SQLite.

---

## [0.3.5] - 2026-08-25

### Added & Enhanced
- **Database Self-Healing Retroactive Migration**:
  - Automatically heals existing historical rows in SQLite (`arr_grabs`) that were previously misclassified as `"series"` / `"Unknown Series"` to `"music"`.
  - Updates title to parsed release name for clear presentation in the Pipeline Browser and Torrent Lifecycle timeline.
- **Code Quality & Warning Elimination**:
  - Removed all unused imports and added appropriate dead code attributes across all subsystems.
  - Zero compiler warnings across `cargo check --tests` and `cargo check --bin conduit`.

---

## [0.3.4] - 2026-08-25

### Added & Enhanced
- **Dog-Themed Conduit Intake Hook Rebranding**:
  - Rebranded all Transmission client staging hook references from `copy2queue` to **`conduit-fetch-hook`** across the UI, settings, and timeline.
  - Updated Torrent Lifecycle timeline with `"🎾 Conduit Intake Staged & Hardlinked"`.
- **Transmission Hook Script Multiline & JSON Escaping Fixes**:
  - Fixed `HTTP 400 Bad Request` in shell hook scripts caused by multiline `TR_TORRENT_TRACKERS` and unescaped special characters.
  - Added POSIX `escape_json` helper and numeric coercion for `priority` and `bytes_downloaded`.
  - Added dual authentication headers (`Authorization: Bearer` and `X-Api-Key`).
- **Cross-App Media & Tracker Auto-Classification**:
  - Enhanced classifier with tracker aliases (`RED`, `OPS`, `Orpheus`, `Redacted`, `Rutracker`, `PTP`, `BTN`, etc.).
  - Added auto-delegation between Sonarr, Radarr, and Lidarr inbound webhooks for cross-app media detection.
  - Added built-in offline music regex heuristics (`[V0]`, `FLAC`, `MP3`, `Lossless`) routing directly to `/media/queue/musicQueue/`.

---

## [0.3.3] - 2026-08-25

### Added & Enhanced
- **Lidarr Music Integration & Inbound Webhooks (`/api/lidarr/inbound`)**:
  - Full ingestion of Lidarr music lifecycle events: `Grab`, `Download` / `AlbumDownload`, `TrackFileDelete`, `Rename`, and `Test`.
  - Extracts Artist Name, Album Title, Release Year, Genres, Album Artwork/Cover URL, Quality profile, Indexer, and Infohash.
  - Persists records to `arr_grabs` table with `item_type = "music"`.
  - Dispatches dog-themed rich notifications (`🐕🐾 Conduit Tracked Album`, `🐕🏆 Conduit Imported Album`) and evolves Living Cards with in-place updates.
- **Classification Tier 1 Routing for Music**:
  - Music grabs automatically classify torrents to `media_type = "music"` and route them into the `/media/queue/musicQueue/` directory.
- **Lidarr Multi-Node Master-Replica Synchronization**:
  - Automatically synchronizes artists, albums, quality profiles, and root folders between Lidarr master and replica nodes.
  - Added support for `/api/v1/artist` propagation via MusicBrainz ID matching.
- **Lidarr Settings & Pipeline Browser UI**:
  - Added dedicated **Lidarr (Music Automation)** card to **Settings $\to$ Arr Stack** with test connection button and one-click copyable webhook endpoint.
  - Updated **Pipeline Browser** with `Lidarr Music` intake telemetry, artist/album artwork badges, and music filters.

---

## [0.3.2] - 2026-08-25

### Added & Enhanced
- **Plex Media Server Webhook Inbound & Scrobble Ingestion (`/api/plex/inbound`)**:
  - Full support for Plex webhooks (`multipart/form-data` with `payload` JSON field as well as direct `application/json`).
  - Real-time ingestion of playback events (`media.scrobble`, `media.play`, `media.pause`, `media.stop`, `library.new`).
  - Extracts Series, Season/Episode numbers, Movie titles, User/Account name, view offsets, duration, and GUIDs (`imdb://`, `tmdb://`, `tvdb://`).
  - Stores scrobbles in dedicated SQLite `plex_scrobbles` table and `event_logs` audit trail.
  - Automatically dispatches dog-themed watch notifications (`🐕🍿 Conduit Watched`) to Mattermost and Discord.
- **Trakt Watch History Sync Engine Integration**:
  - Automatically pairs un-synced Plex scrobble events with Trakt (`/sync/history` API) when Trakt is configured.
  - Updates `trakt_synced` status in SQLite database.
- **Ombi Request Webhook Inbound (`/api/ombi/inbound`)**:
  - Real-time ingestion of Ombi media requests (`NewRequest`, `RequestApproved`, `RequestAvailable`, `RequestDenied`, `IssueCreated`).
  - Extracts requester, title, media type, release year, poster URL, overview, and external IDs.
  - Stores requests in SQLite `ombi_requests` table.
  - Automatically dispatches dog-themed request notifications (`🐕🙋 Conduit Sniffed Request`) to Mattermost and Discord.
- **Webhook Management & History in Settings UI**:
  - Added dedicated **Plex Webhook & Scrobble Ingestion** and **Ombi Webhook & Request Ingestion** cards to **Settings $\to$ Plex & Trakt**.
  - One-click copyable webhook endpoints (`/api/plex/inbound` and `/api/ombi/inbound`) with setup guides.
  - Live simulation test buttons and interactive recent history views.

---

## [0.3.1] - 2026-08-25

### Added & Enhanced
- **Mattermost Bot Token & REST API v4 Integration**:
  - Full support for official Mattermost Bot Token authentication (`Authorization: Bearer <bot_token>`).
  - Direct integration with `/api/v4/posts` REST endpoints with fallback to standard incoming webhooks.
- **Evolving "Living" Cards (In-Place Updates)**:
  - Persistent tracking of Mattermost `post_id` in SQLite across the entire media lifecycle.
  - Cards evolve in-place:
    - **Step 1 (Grab)**: `🟡 Sniffed & Fetching (0%)`
    - **Step 2 (Staged)**: `🟢 Staged & Hardlinked -> /media/queue/`
    - **Step 3 (Imported)**: `🏆 Imported & Library Ready`
- **Threaded Lifecycle Activity**:
  - Hardlink staging execution logs, replacement searches, and auto-purge details are threaded beneath the parent media card (`root_id: post_id`), reducing channel clutter.
- **Mattermost Test Verification in Settings**:
  - Added live verification sequence in Settings UI to test initial card creation and confirm in-place edit permissions.

---

## [0.3.0] - 2026-08-25

### Fixed & Improved
- **Zero-Latency Dashboard Telemetry Cache**:
  - Implemented module-level in-memory cache for aggregate bandwidth metrics, transmission speeds, and active fetcher lists.
  - Eliminates loading flashes/skeletons when navigating between tabs (Dashboard, Fetchers, Pipeline, Settings).
- **Ghost Notification Elimination**:
  - Filtered out non-media lifecycle webhooks (e.g. Sonarr/Radarr connection test pings, health checks) from generating empty `Unknown Series (0)` cards.
  - Required actionable media events (`Grab`, `Download`, `Rename`, `Delete`) with resolved titles before generating rich notifications.
- **Enhanced Arr Webhook Audit Trail**:
  - Preserved complete raw JSON payloads in `arr_grabs.payload_json` and `event_logs.details` for advanced debugging and future automation analysis.

---

## [0.2.9] - 2026-08-25

### Fixed & Improved
- **Stationary Status Sidebar Counts**:
  - Decoupled sidebar status filter counts (`downloading`, `seeding`, `active`, `paused`, `error`) from the active status filter in `useTelemetry.ts`.
  - Sidebar counts remain stationary and accurate when clicking through filters.
- **Enhanced 4-Tier Media Classification Engine**:
  - Added multi-protocol and host extraction for tracker announce URLs (supporting `http://`, `udp://`, ports, and multi-line strings).
  - Evaluated both structured `tracker_mappings` and `tracker_rules` map (supporting `landof.tv`, `passthepopcorn.me`, `morethantv.me`, `bitmetv.org`, etc.).
  - Added high-accuracy built-in heuristic classifiers for TV episodes (`S01E02`, `1x02`, `Season 1`, `S01`), Feature Films (`Hadestown.2026.1080p...`), Audio/Music, and Anime.
  - Added `.media` alias alongside `.media_type` in `ClassifyFileResponse` for seamless compatibility with ingestion scripts.
- **System Logs & Notification Feed Integration**:
  - Normalized event log level indexing to lowercase `"info"` so all download and staging events are immediately visible in the UI logs.
  - Added quick **System Logs & Staging Activity** shortcut button in the Navbar.

---

## [0.2.8] - 2026-08-25

### Fixed & Added
- **Full Circuit Breaker State Persistence in SQLite**:
  - Added persistent `circuit_breakers` database table tracking tripped trackers, canary probe IDs, failing error strings, and full lists of paused torrents.
  - Automatically restores all active circuit breaker states into `TransmissionPool` on daemon startup/restart.
  - Preserves swarm pressure relief and canary monitoring across container restarts and upgrades.
  - Automatically cleans up resolved circuit breakers from SQLite upon successful tracker announce recovery.

---

## [0.2.7] - 2026-08-25

### Fixed
- **Host Network Mode Port Collision**:
  - Relocated internal backend daemon port (`CONDUIT_INTERNAL_PORT`) from generic `3000` to isolated `42420`.
  - Fixes `Address already in use (os error 98)` when running with Docker `network_mode: "host"` on servers with existing services on port 3000.
  - Updated container healthcheck and Nginx proxy upstream accordingly.

---

## [0.2.6] - 2026-08-25

### Added
- **Dynamic Nginx SSL Reverse Proxy & Container Bundling**:
  - Integrated Nginx reverse proxy into production container image with dynamic `/data/ssl/` certificate detection.
  - Added TLSv1.2 & TLSv1.3 support, WebSocket upgrade mapping, and automatic HTTPS redirect option.
- **Batch Metadata Enrichment**:
  - Added `POST /api/torrents/enrich-all` and an **"Enrich All"** button in Navbar for bulk Sonarr/Radarr synchronization.
- **Canonical Lifecycle Reconciliation**:
  - Enhanced `save_arr_grab` to reconcile multi-stage pipeline grabs and prevent split cards.
- **Dog Movie Poster Placeholders**:
  - Bundled 20 canine parody movie posters as default fallback artwork across all UI views.
- **Scoped API Tokens**:
  - Added scoped API tokens (`fetcher`, `sync`, `torrents:read`, `*`) and `X-Api-Key` support for Transmission script integration.

---

## [0.2.5] - 2026-08-25

### Added
- **Integrated Nginx Reverse Proxy with Dynamic SSL/TLS**:
  - Bundled high-performance Nginx reverse proxy with full URL/URI routing (`/`, `/api/*`, `/ws/*`, `/metrics`).
  - Added dynamic SSL auto-detection (`CONDUIT_SSL_ENABLED=auto`, `true`, `false`).
  - Seamless certificate dropping: place `conduit.crt` and `conduit.key` (or `fullchain.pem` / `privkey.pem`) in `/data/ssl/` and Conduit automatically enables SSL.
  - Added modern TLS security (TLSv1.2 & TLSv1.3, Mozilla intermediate ciphers, session caching).
  - Support for dual HTTP & HTTPS modes and optional HTTPS 301 redirection (`CONDUIT_SSL_REDIRECT=true`).
  - WebSocket connection upgrade mapping with keepalive tuning and streaming buffering optimization.
  - Created `scripts/generate-cert.sh` for convenient certificate generation.
  - Added standalone `nginx/conduit.conf` reference configuration.
- **Batch "Enrich All" Action**:
  - Added `POST /api/torrents/enrich-all` endpoint to batch correlate and enrich un-enriched torrents across all nodes with Arr metadata.
  - Added **"Enrich All"** button in Navbar with live progress feedback.
- **Canonical Entity Reconciliation in Pipeline Feed**:
  - Enhanced `save_arr_grab` database layer to reconcile incoming webhooks by `download_id` (info hash), `movie_id`, `(series_id, season_number)`, or matching scene release names.
  - Eliminates duplicate/split cards in the Pipeline activity feed during lifecycle transitions.
- **Dog Movie Poster Placeholders**:
  - Bundled 20 canine parody movie posters in `/placeholders/` as default artwork for unenriched swarm torrents.
  - Deterministic hash-based poster assignment across table, cards, and modal views.
- **Scoped API Tokens & Transmission Inbound Auth**:
  - Added token scoping (`fetcher`, `sync`, `torrents:read`, `*`) in token generator and authentication middleware.
  - Added `X-Api-Key` header extraction support for Transmission completion hooks (`copy2queue.sh`).

---

## [0.2.4] - 2026-08-25

### Added
- **Intelligent Media Release & Season/Episode Parsing**:
  - Implemented `mediaParser.ts` utility to extract series titles, season numbers, episode ranges, and quality specs.
  - Automatically identifies **Season Packs** (e.g. `Nashville.2012.S05...` $\to$ `Nashville (2012) - Season 5`) and assigns prominent `📦 Season X Pack` badges.
  - Formats single/multi episodes (e.g. `House.of.the.Dragon.S02E01...` $\to$ `House of the Dragon (2022) - S02E01`).
  - Added duplicate-year suppression so titles like `Nashville (2012)` are never displayed as `Nashville (2012) (2012)`.
  - Backend `manual_enrich_torrent` now parses and stores `season_number`, `episode_numbers`, and `quality` in `ArrGrabRecord`.

### Changed
- **Dynamic Frontend Version Synchronization**:
  - Wired Vite's `define` configuration to inject `__APP_VERSION__` directly from `package.json` into the Navbar and Settings header badges.

---

## [0.2.3] - 2026-08-25

### Added
- **Comprehensive API Endpoint Test Suite**:
  - Full end-to-end integration test coverage across all REST endpoints in `tests/api_endpoint_tests.rs`:
    - Authentication, 2FA setup/verification, password management, profile updates, and API token lifecycle.
    - Torrent and fetcher operations, timeline generation, node filtering, and bulk actions.
    - Transmission node sessions, port testing, and media directory overrides.
    - Application settings, encrypted/plaintext backup exports and restores, and database rekeying.
    - Sonarr and Radarr inbound webhooks (Grab, Download, Rename, Delete), connection tests, and pipeline management.
    - Integrations (Plex, Trakt, Notifications, Pipeline Regex tester).
    - Queue routing, 4-tier file classification, and event audit log queries.
    - Prometheus `/metrics`, `/api/system/stats`, and `/api/system/health`.
- **Route & Security Hardening**:
  - Validated parameter binding and SQL injection immunity across all SQLite queries.
  - Enforced continuous swarm pressure relief in background circuit breaker loop.
  - Hardened lifecycle timeline status calculation for circuit-broken torrents and canary probes.

---

## [0.2.2] - 2026-08-25

### Added
- **Swarm & Transmission Client Health Panel**:
  - Live health telemetry endpoint `GET /api/system/health` exposing cluster daemon statuses, round-trip latencies, free storage, and tracker swarm states.
  - Interactive dashboard Health Panel with tabbed views for **Trackers** (circuit-broken count, active canary probes with live announce response messages, affected nodes) and **Transmission Daemons** (online/offline status, latency, error counts, free disk space).
  - Quick-action shortcuts to jump directly to active canary probe fetchers and swarm listings.
- **Color Palette Consistency**:
  - Aligned Download (Emerald / Green `#10b981`) and Upload (Sky / Blue `#0ea5e9`) telemetry metrics across top dashboard stat cards, charts, and table badges.
- **Richer Engine Audit Logging**:
  - Transmission Poller, Circuit Breaker, Space Manager, and Auto-Correction Pipeline engines now log startup events, cluster telemetry heartbeats, probe status scans, and connection state transitions.
  - Events Log default view now defaults to **All Log Levels** so operational audit trails are immediately visible.

---

## [0.2.1] - 2026-08-25

### Added
- **Transmission 4.x RPC Protocol Fix**:
  - Removed standard JSON-RPC 2.0 wrapper keys from outgoing Transmission requests to resolve `-32601` (`Method not found`) errors across Transmission 4.0+ daemons.
- **Enhanced Arr Metadata Enrichment**:
  - Added robust release title cleaning and media-type heuristics (`S01`, `Season`, release years) with automatic multi-arr fallbacks for movies and TV series.
- **Local Data Missing (Error 3) Self-Healing**: Automated 2-step healing workflow for Transmission `TR_STAT_LOCAL_ERROR` ("No data found! Ensure your drives are connected..."):
  - Automatically triggers Transmission's `torrent-verify` and resumes seeding if files are intact or drives remount.
  - Automatically invokes `MediaReplacer` (re-search in Sonarr/Radarr) and safely purges broken 0% torrents if data is permanently lost.
  - Dispatches self-healing alerts to Mattermost, Discord, and Webhooks.
- **Canary Probe Keep-Alive**: The Tracker Circuit Breaker now ensures the designated canary probe is always active (`start_torrents`) so announce queries continue during swarm outages.
- **User-Pause Isolation**: Auto-recovery selectively unpauses only torrents it paused itself, while preserving torrents paused manually by the user.
- **Graceful Tracker Backpressure Handling**: `TR_STAT_TRACKER_WARNING` notices (rate limits, retry timers) no longer falsely mark torrents as broken errors; amber warning badges are displayed in the Tracker Swarm inspector.
- **Project Changelog**: Added `CHANGELOG.md` tracking all historical releases and features.

---

## [0.2.0] - 2026-08-25

### Added
- **Real-Time Sonarr & Radarr Telemetry Polling**: Concurrently queries remote Sonarr/Radarr instances (`/api/v3/system/status`, `/api/v3/series`, `/api/v3/movie`, `/api/v3/queue`, `/api/v3/wanted/missing`, `/api/v3/health`, `/api/v3/diskspace`):
  - Live library sizes and monitored item counts.
  - Missing wanted episode/movie counters.
  - Active intake queue monitoring.
  - Disk mount storage metrics and health issue diagnostics.
- **OpenAPI 3.0 & Swagger UI Exposition**: Full OpenAPI 3.0 documentation covering all 35+ REST endpoints with interactive Swagger UI at `/swagger-ui` and spec at `/api-docs/openapi.json`.
- **Horizontal Lifecycle Timeline**: Responsive, horizontally scrolling 5-stage scent trail (`🦴 Sniffed`, `🐾 Fetching`, `🎾 Staged`, `🏆 Retrieved`) in Torrent Details modal.
- **Manual Metadata Enrichment ("Enrich from Arr")**: `POST /api/torrents/{compound_id}/enrich` endpoint and UI button to enrich unlinked torrents with posters, plot summaries, and IDs.
- **Version Exposure**: System telemetry (`GET /api/system/stats`), health check (`GET /api/health`), UI Navbar, and Settings header now expose the runtime daemon version.

---

## [0.1.0] - 2026-08-24

### Added
- **Multi-Node Transmission Control Plane**: Unified management of multiple Transmission daemons with Compound IDs (`{node}:{id}`).
- **Tracker Circuit Breaker & Swarm Pressure Relief**: Detects HTTP `530`, `502`, `503`, timeouts, and connection errors, pausing swarms while maintaining 1 canary probe.
- **4-Tier Content Classification Engine**:
  - Tier 1: Arr Webhook Correlation (`/api/{app}/inbound`).
  - Tier 2: Central Tracker Mapping Rules.
  - Tier 3: Regex Pattern Matching & UHD Markers (`tvUHD`, `movieUHD`).
  - Tier 4: Node Destination Overrides.
- **Conduit Pipeline Browser (`/pipeline`)**: Dedicated interface to inspect media moving through the pipeline with poster art and re-search triggers.
- **Hook Script Generator (`copy2queue`)**: Automated hook script generation supporting Shell, Python, and Perl with zero-copy hardlinks (`cp -al`).
- **Multi-Channel Notification Dispatcher**: Dog-themed alerts for Mattermost, Discord, and Webhooks.
- **Enterprise Security & SQLCipher Encryption**: TOTP 2FA, Argon2id hashing, JWT authentication, scoped API tokens (`cnd_...`), and 256-bit AES-GCM database encryption.

