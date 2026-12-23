# conduit_mobile

The official Flutter mobile client for [Conduit](../README.md) — a unified, multi-node media
fetching commander and lifecycle automation daemon. Pairs with a running Conduit server via
QR-code device linking and gives you live torrent telemetry, pipeline browsing, and node
management from your phone.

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
- **The bell:** the same notifications as the web app. What needs you stays at the top until it's fixed
  or dismissed, with the history below. A download no app recognises can be matched from the phone with
  **Pick what it is**, which can also add a title that isn't in Radarr or Sonarr yet (without searching for
  another copy). Imports can be retried, and problems that have to be settled in an Arr app link to its queue.
- **Search:** torrents and Sonarr's and Radarr's catalogs, like the web app's search.
- **Torrents:** every torrent on every fetcher, with details, peers, files and actions.
- **Pipeline:** each grab from grab to import, the archive, and a **Needs attention** view. A download Conduit
  handled can be imported from its details.

- **App lock** (Settings): open the app with your fingerprint or face, a PIN of 4 to 12 digits, or both, and
  choose how long after leaving it locks. Without a PIN, the phone's own screen lock works as a fallback. After five
  wrong PINs you wait 30 seconds, then longer each time. **Can't unlock?** signs you out and turns the lock off.
  The PIN is stored only as a slow hash in the phone's keystore. The lock guards the app on this phone; if you
  lose the phone, change your Conduit password, which signs you out everywhere.

Picking what a download is, adding titles and retrying imports need an admin account; operators see the
notifications and can dismiss them. Accounts that can't see notifications don't get the bell.

The app asks Conduit for a small health snapshot every few seconds while it's open, and nothing in the
background, so notifications show when you open it rather than as phone alerts.

