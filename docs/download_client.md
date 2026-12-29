# Conduit as the download client for Sonarr, Radarr and Lidarr

Conduit can stand in for qBittorrent in Sonarr, Radarr and Lidarr. The Arr app hands each release
to Conduit, Conduit sends it to the fetcher you chose for that instance, and tells the Arr app when
the files are ready to import. No Arr fork or plugin is needed: the Arr apps' own qBittorrent client
talks to Conduit.

Why bother, when the Torrent Blackhole client already works? Blackhole hands over a `.torrent` file
and later finds "a file in a folder". It never learns which download is which, so it matches
finished files by name. A release whose files are named differently from the release ends up as
"Unknown Movie" or "Unable to parse file" and waits for a person. With Conduit as the client, every
download is tracked by its **infohash** from grab to import, so the Arr app always knows what each
one is for.

## Setting it up

Settings → Arr Stack → each instance has a **Download client** panel.

1. **Send downloads to**: the fetcher for this instance. A zone with a single fetcher uses it
   without asking; otherwise pick one. Conduit never guesses between fetchers.
2. **If it's offline**: wait for it (the download is held and added when it's back) or use a
   second fetcher.
3. **Queue folder as the fetcher sees it / as the Arr app sees it**: the path mapping between where
   the fetcher's done-hook copies finished downloads and where the Arr app reads the same folder.
   **Check** fills these in from the instance's Blackhole settings.
4. **Use Conduit as …'s download client** shows what will change, then:
   - makes a key that only works for this instance's download client (it can't call anything else
     in Conduit, and Conduit's other keys can't call the download client);
   - adds a qBittorrent client named "Conduit" in the Arr app (URL base
     `/api/dlclient/<zone>`, the key in its API Key field, priority 1). The Arr app tests it before
     saving;
   - deals with the existing Torrent Blackhole clients. The default, **turn off once the downloads it
     started are imported**, drops them to the lowest priority now, and Conduit turns them off when
     nothing they started is still on a fetcher or in the Arr app's queue. (Both read the same queue
     folder, so while a Blackhole client is on, the Arr app lists each finished download twice.)

The Arr app still chooses the release. If the quality isn't what you expected, look at the item's quality
profile in the Arr app: Conduit downloads whatever it's sent.

The handover waits for everything Blackhole started, including downloads stuck in the Arr app's queue
waiting for a manual import. Import or remove those and Conduit turns Blackhole off within a few minutes. Hidden
folders in the queue folder (a sync tool's, say) don't count, though Blackhole lists them as downloads.

**Stop using Conduit** removes the client from the Arr app, can turn its Blackhole clients back on,
and revokes the key. Downloads already on the fetchers carry on.

Use the **Callback to Conduit** panel too: with the Arr app's webhook pointed at Conduit, Conduit hears
about grabs and imports straight away instead of from the next poll.

## What happens to a download

| Step | Conduit | The Arr app sees |
|---|---|---|
| Grab | Reads the infohash from the `.torrent` or magnet, sends it to the fetcher (or holds it), and files a grab record under the hash. The Arr app's Grab webhook fills in the movie/episodes. | `downloading`, `queuedDL` while held |
| Downloading | Follows the torrent on its fetcher. | progress, speed, ETA |
| Finished | The fetcher's done-hook copies it to the queue folder and tells Conduit. | `moving` |
| Ready | The Arr app's filesystem API shows the files (within 2 % of the size). | `stoppedUP`, path in the Arr app's terms |
| Imported | The Arr app imports and removes it from the client. The torrent keeps seeding on the fetcher. | gone from the queue |

Conduit reports the **release title the Arr app grabbed** as the download's name, not the torrent's own
name. Sonarr and Radarr parse that name, so a file called `movie-final-cut.mkv` still imports as the
right movie or episode.

## Which queue folder a download goes to

The done-hook asks Conduit where a finished download goes, and Conduit decides by the kind of media and the
release name, not by which fetcher ran it. A name with a 4K marker (`2160p`, `4K`, `UHD`; the list is in
Settings → Node Media Routing) goes to the 4K folder (`movieUHDqueue`, `tvUHDqueue`), anything else to the
normal one. So a 2160p release grabbed by your main Radarr lands in `movieUHDqueue`, and that Radarr needs to
see that folder too.

**Check** lists the folders an instance's downloads can land in, going by its fetchers. (When a zone has its own
instance of the app, the global one's 4K folder isn't listed.) On an instance that only grabs 4K, a ✗
on the normal folder (`movieQueue`) matters only for a release whose name has no 4K marker. To rule that out,
set **Per-Node Media Folder Overrides** for the 4K fetcher (Settings → Node Media Routing): Movies →
`/media/queue/movieUHDqueue/`, TV → `/media/queue/tvUHDqueue/`. Everything from that fetcher then goes to the
4K folders, and Check lists only those.

## Moving a download to another zone's fetcher

Migrating a torrent (torrent details → Migrate) and removing it from its old fetcher also moves an unfinished
download to the Arr app that uses the new fetcher, for example from Radarr to Radarr 4K. If that app doesn't
recognise it, the bell asks what it is. If you moved the torrent some other way, drop its `.torrent` file in the
other zone's watch folder: Conduit moves the download it already has instead of adding it again.

In the Arr app itself, *Ignore Download* only hides an entry there. Conduit keeps the download filed under
that app, and stops waiting for its import.

## Torrents you add yourself

Settings → Arr Stack → **Torrents you add yourself** covers what didn't come from an Arr app. Both parts are
off until you turn them on, and only work for instances that use Conduit as their download client.

**Watch folders.** Choose a main folder as Conduit sees it (say `/queue/watch`) and one or more folders in it,
each for the global stack or a zone (`general`, `4k`), and for one app if you like. Drop a `.torrent` file, or a
`.magnet` file holding a magnet link, in one of them. Conduit makes missing folders, looks every 30 seconds,
sends the torrent to that instance's fetcher, and moves the file to `added`. A file it can't read goes to
`failed` with a notice. If the Arr app or the routing isn't there, the file stays put, Conduit keeps trying, and
a notice says why. Don't use a folder a fetcher already watches, or both will take the file.

**Torrents added straight on a fetcher** (or with Conduit's Add Torrent). When this is on, Conduit picks up
torrents added from then on, on fetchers an instance sends its downloads to. Ones already there, ones an Arr app
sent some other way, complete torrents that downloaded nothing (moved or cross-seeded), and names that don't
look like a movie, show or album are left alone.

Either way Conduit works out the app from the name, then asks that app what the release is. If it's in the app's
library, the download joins its queue and imports like any other. If not, it still downloads, and a notice asks
you to **pick what it is**; dismiss it to leave the torrent alone.

The picker searches the Arr app's library, and below that titles that aren't in it yet. When the release name
clearly means one of them, it's already selected. For a new title, choose the quality profile and library folder
(filled in with what most of that library uses), and **Add to Radarr and use it** adds it and matches the download
in one step. The Arr app isn't asked to search, since the download is already here, and a new show only watches for
future episodes. Conduit never adds a title without being told to. Music has to be added and matched in Lidarr.

Removing one of these from the Arr app's queue never takes the torrent off the fetcher.

With this on, you don't need Blackhole for hand-added torrents. (A disabled Blackhole client scans nothing.)

## What needs attention

The bell at the top right lists what needs a person, until it's fixed or you dismiss it, with a history of what
happened below. The same list is on the dashboard and under **Needs attention** on the Pipeline page. Admins and
operators see it.

| It says | What to do |
|---|---|
| The app doesn't recognise it | Pick the movie or episodes (it can add a new title), or dismiss it. |
| A download waits for its fetcher, wasn't copied to the queue folder, or the Arr app can't see it | The notice says why. It clears itself once that's fixed. |
| The library already has a better copy | Replace it with this one, or keep what you have; see below. |
| The Arr app won't import it for another reason | Try importing again, or pick what it is. |
| Stuck in an Arr app's queue (not sent through Conduit) | Finish it in that app; the notice links to its queue. |
| A file in a queue folder that nothing is tracking (after about two hours) | Import it as something, or dismiss it. Conduit never deletes it. When a zone has its own Radarr or Sonarr, the 4K folders are checked only for that zone's instance. |
| A grab stopped on its way to the library or Plex | The notice says where; see below. |
| A grab in a surprising quality | Remove it from the app's queue if you don't want it, or dismiss it. |
| A fetcher or app can't be reached | It clears itself when it's back. |

A dismissed problem comes back only if it goes away and happens again. A grab that
never arrived stays dismissed for good, and removing or ignoring a download in the Arr app's queue ends its notices too. New problems with downloads are also sent
to your notification channels once, together in one message.

When a leftover file's name says nothing at all, Radarr and Sonarr can't run their checks on it. Conduit then
imports it only if the library has no file yet for what you picked.

## Grabs that don't make it

Conduit follows every new grab, however it was sent, until it's imported and in Plex. If one stops on the way, the
bell says where. It only tells you: Conduit doesn't need to see the download folders, so this works for a remote
fetcher or seedbox too. Every limit can be changed in Settings → Arr Stack → **Grabs that don't make it**.

| It stopped at | Told after (default) |
|---|---|
| Never showed up on a fetcher | 30 minutes |
| No download progress | 24 hours |
| Vanished: it was on a fetcher, now it's on none | 15 minutes (6 hours when Conduit removed it as unregistered and searched again) |
| The fetcher had already finished it before the grab, so its done-hook won't run | 15 minutes |
| Finished, not copied to the queue folder (only fetchers whose done-hook reports to Conduit) | 1 hour |
| Not imported, or only some of its episodes. This leaves time for a sync from another machine | 6 hours |
| Imported, but not in Plex | 2 hours |

Before it says something wasn't imported, Conduit checks the Arr app's own history. A newer grab of the same thing
replaces the older one, and deleting the title from the Arr app stops following it. Downloads Conduit can't see on a
fetcher, such as Usenet, are only checked for the import and Plex. Music isn't checked in Plex. Grabs from before
this was added aren't followed, and one that nobody acts on is dropped after 30 days.

## Adding movies and shows from search

Search (Ctrl/Cmd+K, or Search in the mobile app) also finds titles you don't have. An admin can add one right there:

- **Library:** the regular Radarr or Sonarr, or a zone's. One that has the title already can't be picked.
- **Quality profile and folder:** filled in with what most of that library uses.
- **Episodes to get**, for a show: future ones only (the default), the latest season, the first season, or all of them.
- **Add and search now** has the app look for it right away; **Add only** doesn't. Future episodes haven't aired, so
  there's nothing to search for and the button just says **Add it**.

**Every episode** with a search looks for every season at once, which can be a lot of downloads. Other accounts get a link to the app's own page, and music is added in Lidarr.

## The title page

Search for a movie or show you have and pick it, or use **Title page** on a pipeline item or torrent, or **See the whole story**
in the bell. The page shows who requested it, the copy in each Radarr or Sonarr, what Plex has, and every download with
the time of each step. A show also gets a grid of its episodes. Times are only known for steps Conduit saw: older
downloads can show a step as done without one. "In the queue folder" is only listed when the fetcher's done-hook reported it.
A library that doesn't have the title gets an **Add** button.

## Quality surprises

When a movie or episode is grabbed in a quality you probably didn't mean, the bell says so right away, while you can
still remove it from the Arr app's queue. Conduit never stops a download for this. It looks for:

- **4K for the regular library**, when a zone with 4K or UHD in its name or id has its own Radarr or Sonarr. A title
  that already got 4K there isn't reported again.
- **Another quality profile than most of the library**, the first time a title is grabbed. At least 60% of the library
  has to share a profile for it to count as the usual one.
- **Much bigger than usual**: 2.5 times the middle size of earlier grabs of the same resolution, for its length. It
  needs ten of those to compare with, and files under 4 GB never count.

A notice goes away when the title is grabbed again or deleted, or after 14 days. The checks and the size are in
Settings → Arr Stack → **Quality surprises**. Music isn't checked.

## When an import doesn't happen by itself

If the Arr app still hasn't imported a ready download after 20 minutes and its queue says it needs
help (`importBlocked`, `importPending`), Conduit does what a person would do in the Arr app's Manual
Import screen: it lists the download's files, fills in the movie (or series and episodes) from the grab
record, lets the Arr app check them again with that, and imports only the files that then pass every
check. It never forces a rejection by itself (not an upgrade, a sample, missing audio). It tries up to three
times, and right away when the Arr app sends its "manual interaction required" event. The Pipeline page has an **Import** button for the same thing on demand.

### Replacing a better copy

"Not an upgrade" means the library has a better copy by the quality profile's rules. If you want the new one anyway, an
admin can choose **Replace the library's copy…** in the bell. It shows both files first, and:

- whether the Arr app moves the old file to its recycling bin or deletes it for good (Settings → Media Management in
  the Arr app);
- whether the quality profile still wants something better than the new file, in which case the Arr app may replace it again.

The Arr app does the replacing. This only works when "not an upgrade" (by quality, revision or custom format) is the only
objection; a sample or a file without audio is still refused.

Lidarr imports that need help have to be finished in Lidarr (Activity → Queue).

## Damaged downloads

When a fetcher reports a corrupt piece (Transmission: "Please Verify Local Data! Piece #… is corrupt"), Conduit has it
verify the torrent, one at a time per fetcher. A torrent that was running downloads its bad pieces again. The fetcher
then calls the done script a second time.

The library's copy was made from the same damaged data. If Radarr or Sonarr still has a file of exactly the same size as
one in the download, the script copies the good files to the queue folder again and the Arr app replaces its own with
them (its recycling bin applies). Conduit waits up to a day for that copy to arrive. A library file of any other size is
left alone, and then nothing is copied: the script is told to copy the download onto itself, which does nothing.

A torrent is verified by itself once a week at most, and three a day per fetcher; after that the bell asks for a look at
the disk. "No data found" and other local errors never start this. The setting is `rule_pipeline.auto_verify_corrupt`.

Transmission, and Synapse from 2.5.0, notice a damaged piece when a peer asks for it. qBittorrent and Deluge don't, so
**Settings → Rules → Scheduled data check** can have those two verify their finished torrents in turn. It's off by default:
every file is read in full, and a torrent doesn't seed while it's checked. Pick the hours, the most that may be read per
fetcher in 24 hours, and how many days until a torrent's next turn. Paused torrents are left alone. If none of a torrent's
data is there, it's stopped rather than downloaded again, and the check pauses for a day, as it does after three damaged
torrents.

Each step also shows in the Scent Trail on the torrent's page. If Conduit restarts during a repair, the fetcher still
finishes it, but Conduit no longer knows it was one, so replacing the library's copy may be up to you.

## Unregistered torrents

Unchanged: when a tracker says a torrent is unregistered, the pipeline blocklists the release in the
Arr app (found by infohash), removes the torrent from the fetcher, and searches for a replacement for
just that movie, episode or season. Conduit never deletes library files.

Episodes of a finished season (its finale has aired, or nothing new for 30 days) are different, because trackers
often drop them for a season pack. If the library has the whole season, nothing is searched. If episodes are missing,
Conduit has Sonarr get them by themselves, monitored or not. When no indexer has them any more, it picks the first
season pack that has them all and that Sonarr objects to only because the library already has the other episodes, and
Sonarr replaces the season with it. A file Sonarr scores higher than the pack's (a proper, or by custom formats) stays.
If every pack is lower quality than what the library has, one is grabbed for the missing episodes only. This is done at
most once a day per season.

It goes carefully, because a broken tracker can call everything unregistered:

- At most 10 torrents an hour are removed from each fetcher. The rest wait their turn.
- If more than half of what one tracker has on a fetcher is unregistered at once, that tracker's torrents are left alone.
- If more than 5% of a fetcher's torrents are, nothing is removed there.

The last two only apply above 5 torrents. The bell shows any of these while it lasts.

## What Conduit doesn't do

Seeding limits, pausing, queue order, tags and "force start" from the Arr app are accepted and ignored:
seeding is Conduit's to manage (the space manager keeps seeding as long as it can). When the Arr app
removes a download that has finished, the torrent stays on the fetcher; only a download that hasn't
finished is taken off the fetcher (with its data, if the Arr app asks).

## The API

The qBittorrent Web API v2 subset the Arr apps use is served at `/api/dlclient/<zone>/api/v2/…`
(`<zone>` is `global` or the zone id): `auth/login`, `app/version`, `app/webapiVersion`,
`app/preferences`, `torrents/categories`, `torrents/createCategory`, `torrents/add`, `torrents/info`,
`torrents/properties`, `torrents/files`, `torrents/delete`, `torrents/setCategory`, and no-ops for the
rest. It signs in with the instance's key as a Bearer token (the API Key field), or as the password
on `auth/login`.

Settings: `GET /api/dlclient/instances`, `POST /api/dlclient/instances/inspect`,
`PUT /api/dlclient/instances/routing`, `POST /api/dlclient/instances/connect`,
`POST /api/dlclient/instances/disconnect`, and `POST /api/arr/pipeline/{id}/import`. Watch folders: `GET`/`PUT /api/dlclient/intake`. The picker: `GET /api/dlclient/library` and `/catalog`. Notices:
`GET /api/notices`, `POST /api/notices/read`, and `POST /api/notices/{id}/dismiss`, `/import` and `/match`. See
`/swagger-ui`.
