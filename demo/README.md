# Conduit demo

A Conduit you can run on your own machine, filled with made-up data. It's for trying Conduit
without connecting anything, and for taking the screenshots in the main README.

```bash
demo/run.sh                 # http://127.0.0.1:4343, sign in as demo / conduit-demo-password
PORT=5000 demo/run.sh       # another port
node demo/screenshots.mjs   # retake docs/screenshots/*.png from a running demo
```

Needs Rust and Node (to build Conduit), Python 3, and for screenshots Chrome and Node 22+.
Everything listens on 127.0.0.1 only. Ctrl-C stops it all. Each start wipes and rebuilds
`demo/.run/` (config, encrypted database, logs).

The demo password is only for this local copy. Don't expose the demo to a network.

## What's in it

| File | What it does |
|---|---|
| `run.sh` | Builds Conduit and the history helper, writes the config, starts everything, sends the webhooks and fills in history. |
| `library.py` | The made-up library: 18 movie grabs and 3 series (dog parodies, posters in `posters/`), and the ports each fake service uses. |
| `fake_services.py` | Stand-ins that answer the way the real apps do: two Transmission fetchers ("Kennel" and "Kennel 4K"), Sonarr and Radarr, a second Sonarr and Radarr for the "4K Library" zone, and two Plex servers. |
| `seed.py` | Writes the demo `config.json`, creates the demo account, and sends Sonarr/Radarr Grab and Download webhooks to Conduit's normal inbound addresses. |
| `../examples/demo_backfill.rs` | Fills the demo database with history: 72 hours of bandwidth, 14 days of stats, per-torrent transfer, older grab and import times, and a few System Log entries. |
| `screenshots.mjs` | Drives headless Chrome to take each README screenshot. No npm packages. |

## What you'll see happen

- Torrents download, seed and change speed. One is stalled and two are queued.
- `Top.Dog.1986…-BORKED` reports "Unregistered torrent". Within about 30 seconds Conduit removes
  it and asks Radarr to search, and about 20 seconds later the fake Radarr "grabs" a new release.
  The pipeline and System Log show each step.
- Each import webhook makes Conduit ask the right Plex server to rescan that one folder. The 4K
  zone's Sonarr/Radarr use the path mapping `/media` → `/data`. The rescans are listed in
  `demo/.run/fake_services.log`.
- Search offers a few titles that aren't in any library (try `dogfather` or `bones`), and titles only the other library
  has. Adding one puts it in the fake Radarr or Sonarr until the demo stops; nothing downloads.
- Interactive release search returns a believable set of releases for any title.

Nothing here is real. Trackers use the reserved `.example` domain, peer addresses come from the
documentation ranges (RFC 5737), and the API keys are placeholders.
