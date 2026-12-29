# conduit_mobile

The official Flutter mobile client for [Conduit](../README.md) — a unified, multi-node media
fetching commander and lifecycle automation daemon. Pair it with a running Conduit server by QR code,
then follow torrents and grabs, fix what needs you, and add movies and shows from your phone or tablet.

The app talks only to Conduit. It never contacts Radarr, Sonarr, Plex or a fetcher itself; a few links open
Radarr's or Sonarr's own page in the browser, which works if the device can reach it.

## Getting Started

```bash
flutter pub get
flutter run
```

Requires a running Conduit server to connect to — see the [main README](../README.md) for
server setup.

## Building an Android release

```bash
flutter build apk --release   # build/app/outputs/flutter-apk/app-release.apk
```

A phone only upgrades the app when every version is signed with the same key. Put your own key in
`android/key.properties` (git-ignored):

```properties
storeFile=/path/to/conduit-release.jks
storePassword=...
keyAlias=conduit
keyPassword=...
```

Without it, release builds are signed with the machine's debug key, which is fine for a phone you
install to from that machine. Make a key with
`keytool -genkeypair -keystore conduit-release.jks -alias conduit -keyalg RSA -keysize 4096 -validity 10000`
and keep it (and its passwords) somewhere safe: an app signed with a lost key can't be upgraded.

## What it does

- **Health:** how the platform is doing at a glance: torrent counts by state (tap one to see those
  torrents), bandwidth, fetchers and their free space, tracker circuit breakers and background engines.
- **The bandwidth graph:** green is download and blue is upload, like the web app. **Live** follows the last five
  minutes; the other ranges go back up to three days. Drag to read a moment and see the busiest torrents then, pinch to
  zoom in, drag with two fingers to move along, and tap Download or Upload to hide or show its line.
- **The bell:** the same notifications as the web app. What needs you stays at the top until it's fixed
  or dismissed, with the history below. A download no app recognises can be matched from the phone with
  **Pick what it is**, which can also add a title that isn't in Radarr or Sonarr yet (without searching for
  another copy). Imports can be retried, a download can replace the library's better copy after you've compared the two, and problems that have to be settled in an Arr app link to its queue.
- **Search:** torrents and Sonarr's and Radarr's catalogs, like the web app's search. Admins can add a new movie or
  show right there: library, quality profile, folder and which episodes, with or without searching for it.
- **Torrents:** every torrent on every fetcher, with details, peers, files and actions. A torrent's error is shown in full at
  the top, and damaged data can be verified from there.
- **Pipeline:** each grab from grab to import, the archive, and a **Needs attention** view. A download Conduit
  handled can be imported from its details.
- **Tablets and wide screens:** a sidebar replaces the bottom bar. With enough room it opens up to show the current
  speeds and every fetcher (tap one to see its torrents), and can be made smaller. Torrents and the pipeline keep the
  list and the details side by side. It goes by the width there is, so split screen and a phone on its side work too.
- **Pairing:** in the web app, click your username, then **Mobile App**, and scan the QR code. The device then shows up in
  the list there, where it can be renamed or revoked. A pairing lasts 90 days. Disconnecting in the app's settings takes it
  off the list.
- **App lock** (Settings): open the app with your fingerprint or face, a PIN of 4 to 12 digits, or both, and
  choose how long after leaving it locks. Without a PIN, the phone's own screen lock works as a fallback. After five
  wrong PINs you wait 30 seconds, then longer each time. **Can't unlock?** signs you out and turns the lock off.
  The PIN is stored only as a slow hash in the phone's keystore. The lock guards the app on this phone; if you
  lose the phone, revoke it in the web app's list of paired devices.

Picking what a download is, adding titles, and retrying or replacing imports need an admin account; operators see the
notifications and can dismiss them. Accounts that can't see notifications don't get the bell.

The web app's title page isn't in the mobile app yet: a title already in the library opens in Radarr or Sonarr.

## Screenshots

The pictures in the main README come from the real app running against the [demo](../demo/README.md). With the demo
running, on a Mac: `flutter test --update-goldens tool/screenshots_test.dart`.

## Good to know

The app asks Conduit for a small health snapshot every few seconds while it's open, and nothing in the
background, so notifications show when you open it rather than as phone alerts.

