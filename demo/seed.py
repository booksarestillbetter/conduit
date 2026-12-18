#!/usr/bin/env python3
"""Configure and fill a demo Conduit.

  seed.py config <path>            write the demo config.json (before Conduit starts)
  seed.py webhooks <conduit-url>   create the demo account and send the Sonarr/Radarr webhooks
                                   (prints a JSON map of how old each grab should look, for
                                   the demo_backfill example)

All addresses are 127.0.0.1 and every name is made up.
"""

import json
import os
import random
import sys
import time
import urllib.error
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import library  # noqa: E402

P = library.PORTS
DEMO_USER = "demo"
# A throwaway password for a local demo instance only. Change it if you expose the demo.
DEMO_PASSWORD = "conduit-demo-password"


def arr(name, port, instance=None, **extra):
    node = {"name": name, "base_url": f"http://127.0.0.1:{port}", "api_key": "demo-api-key-not-secret", "version": 3}
    if instance:
        node["instance"] = instance
    node.update(extra)
    return node


def write_config(path):
    def node(name, port):
        return {"name": name, "host": "127.0.0.1", "client_type": "transmission", "port": port,
                "rpc_path": "/transmission/rpc", "use_ssl": False, "verify_tls": True}

    cfg = {
        "system": {"dashboard_title": "Doghouse Media", "poll_interval_secs": 2, "enable_registration": False,
                   "request_portal_url": "http://127.0.0.1:5055", "request_portal_label": "Request a show"},
        "nodes": {"Kennel": node("Kennel", P["kennel"]), "Kennel 4K": node("Kennel 4K", P["kennel4k"])},
        "sonarr": {"enabled": True, "primary": arr("Sonarr", P["sonarr"])},
        "radarr": {"enabled": True, "primary": arr("Radarr", P["radarr"])},
        "lidarr": {"enabled": False},
        "plex": {
            "enabled": True, "token": "demo-plex-token", "notify_on_import": True, "client_identifier": "conduit-demo",
            "nodes": [
                {"name": "Doghouse", "url": f"http://127.0.0.1:{P['plex']}", "sync_watch_status": True,
                 "server_uuid": "demo-plex-main"},
                {"name": "Doghouse UHD", "url": f"http://127.0.0.1:{P['plex4k']}", "server_uuid": "demo-plex-uhd"},
            ],
        },
        "zones": [{
            "id": "4K", "name": "4K Library",
            "sonarr": arr("Sonarr 4K", P["sonarr4k"], plex_map_from="/media", plex_map_to="/data"),
            "radarr": arr("Radarr 4K", P["radarr4k"], plex_map_from="/media", plex_map_to="/data"),
            "plex_node_names": ["Doghouse UHD"], "fetcher_node_names": ["Kennel 4K"],
        }],
    }
    with open(path, "w") as f:
        json.dump(cfg, f, indent=2)
    print(f"wrote {path}")


# ── HTTP ────────────────────────────────────────────────────────────────────────────────────

def call(base, method, path, body=None, token=None):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(base + path, data=data, method=method, headers={"Content-Type": "application/json"})
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(req, timeout=30) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw else None)
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode(errors="replace")


def wait_ready(base):
    for _ in range(120):
        try:
            if call(base, "GET", "/api/health")[0] == 200:
                return
        except OSError:
            pass
        time.sleep(1)
    sys.exit(f"Conduit did not answer at {base}")


def login(base):
    code, status = call(base, "GET", "/api/auth/setup-status")
    if isinstance(status, dict) and status.get("setup_needed", True):
        code, out = call(base, "POST", "/api/auth/setup", {"admin_username": DEMO_USER, "admin_password": DEMO_PASSWORD})
        if code >= 300:
            print(f"setup: HTTP {code} {out}", file=sys.stderr)
    code, out = call(base, "POST", "/api/auth/login", {"username": DEMO_USER, "password": DEMO_PASSWORD})
    if code != 200:
        sys.exit(f"login failed: HTTP {code} {out}")
    return out["token"]


# ── Webhooks ────────────────────────────────────────────────────────────────────────────────

def media(it):
    port = P[it["app"] + ("4k" if it["zone"] == "4k" else "")]
    base = f"http://127.0.0.1:{port}"
    common = {"id": it["arr_id"], "title": it["title"], "year": it["year"], "imdbId": it["imdb_id"],
              "genres": it.get("genres", []), "ratings": {"value": it.get("rating", 7.0)}, "runtime": it["runtime"],
              "overview": library.OVERVIEWS.get(it["title"], ""),
              "images": [{"coverType": "poster", "url": f"/MediaCover/{it['poster']}.jpg",
                          "remoteUrl": f"{base}/MediaCover/{it['poster']}.jpg"}]}
    if it["app"] == "radarr":
        return "movie", {**common, "tmdbId": it["tmdb_id"], "folderPath": f"/media/Movies/{it['title']} ({it['year']})"}
    return "series", {**common, "tvdbId": it["tvdb_id"], "path": f"/media/TV/{it['title']}"}


def payload(it, event):
    key, obj = media(it)
    client = "Kennel 4K" if it["zone"] == "4k" else "Kennel"
    rnd = random.Random(it["name"])
    p = {"eventType": event, "instanceName": "Sonarr" if it["app"] == "sonarr" else "Radarr",
         "downloadClient": client, "downloadClientType": "Transmission", "downloadId": it["hash"].upper(), key: obj}
    if it["app"] == "sonarr":
        p["episodes"] = [{"id": eid, "seasonNumber": it["season"], "episodeNumber": e, "title": f"Episode {e}"}
                         for e, eid in zip(it["episodes"], it["episode_ids"])]
    if event == "Grab":
        p["release"] = {"releaseTitle": it["name"], "indexer": rnd.choice(["Pawprint", "BarkBay", "Kibble"]),
                        "size": it["size"], "quality": it["quality"]}
    else:
        f = {"relativePath": it["name"] + ".mkv", "path": f"{obj.get('folderPath') or obj.get('path')}/{it['name']}.mkv",
             "sceneName": it["name"], "size": it["size"], "quality": it["quality"],
             "sourcePath": f"/downloads/complete/{it['name']}/{it['name']}.mkv",
             "mediaInfo": {"width": 3840 if it["zone"] else 1920, "height": 2160 if it["zone"] else 1080,
                           "videoCodec": "HEVC" if it["zone"] else "AVC", "audioCodec": "TrueHD Atmos" if it["zone"] else "DTS-HD MA",
                           "audioChannels": 7.1 if it["zone"] else 5.1}}
        p["movieFile" if it["app"] == "radarr" else "episodeFile"] = f
        p["isUpgrade"] = False
    return p


def send_webhooks(base):
    wait_ready(base)
    token = login(base)
    ages = {}
    for it in library.build():
        path = f"/api/{it['app']}/inbound" + ("?zone=4K" if it["zone"] == "4k" else "")
        rnd = random.Random(it["name"] + "age")
        st = it["state"]
        grab_h = {"seeding": rnd.uniform(30, 400), "imported_old": rnd.uniform(600, 1400), "unregistered": rnd.uniform(100, 200),
                  "downloading": rnd.uniform(0.3, 3), "stalled": rnd.uniform(8, 30), "queued": rnd.uniform(0.05, 0.4)}.get(st, 24)
        code, out = call(base, "POST", path, payload(it, "Grab"))
        if code >= 300:
            print(f"Grab {it['name']}: HTTP {code} {out}", file=sys.stderr)
        entry = {"Grab": grab_h}
        if st in ("seeding", "imported_old", "unregistered"):
            code, out = call(base, "POST", path, payload(it, "Download"))
            if code >= 300:
                print(f"Download {it['name']}: HTTP {code} {out}", file=sys.stderr)
            entry["Download"] = grab_h - rnd.uniform(0.4, 4)
        ages[it["hash"].upper()] = {"ages": entry, "node": "Kennel 4K" if it["zone"] == "4k" else "Kennel",
                                    "name": it["name"], "size": it["size"]}
        time.sleep(0.05)
    print(json.dumps(ages))
    return token


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "config":
        write_config(sys.argv[2])
    elif len(sys.argv) == 3 and sys.argv[1] == "webhooks":
        send_webhooks(sys.argv[2].rstrip("/"))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
