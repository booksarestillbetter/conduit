#!/usr/bin/env python3
"""Fake fetchers, Arr apps and Plex servers for the Conduit demo.

Starts, on 127.0.0.1 only:
  * two Transmission RPC servers ("Kennel" and "Kennel 4K") whose torrents download, seed and
    change speed over time, including one "Unregistered torrent" for Conduit's pipeline to fix;
  * Sonarr and Radarr for the main library, and another pair for the 4K zone;
  * two Plex Media Servers (identity, libraries and rescans only).

Everything is in memory and made up; see library.py. Usage:
  python3 fake_services.py [--conduit http://127.0.0.1:4343]
The Conduit URL is used only to send the Grab webhook when Radarr "finds" a replacement for the
unregistered torrent, the way a real Radarr would.
"""

import argparse
import base64
import json
import math
import os
import random
import sys
import threading
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import library  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
START = time.time()
NOW = int(START)
LOCK = threading.Lock()
ITEMS = library.build()
CONDUIT = None

PEER_CLIENTS = [
    ("qBittorrent 5.0.4", 30), ("Transmission 4.1.5", 22), ("libTorrent (Rakshasa) 0.15.1", 14),
    ("Deluge 2.1.1", 10), ("µTorrent 3.6.0", 8), ("BiglyBT 3.7.0.0", 5), ("Synapse 2.2.38", 6),
    ("Tixati 3.29", 3), ("Vuze 5.7.6.0", 2),
]
COUNTRIES = ["US", "DE", "NL", "FR", "GB", "CA", "SE", "JP", "AU", "BR", "PL", "ES"]
AS_NAMES = ["Example Fiber", "Doghouse Broadband", "Kibble Cloud", "Pawsome Hosting", "Fetch Networks"]
PIECE = 4 * 1024 * 1024


def log(msg):
    print(f"[fake] {msg}", flush=True)


# ── Torrents ────────────────────────────────────────────────────────────────────────────────

def make_torrent(tid, name, size, state, *, hash_=None, item=None):
    rnd = random.Random(name)
    ages = {
        "seeding": rnd.uniform(1.5, 20) * 86400, "imported_old": rnd.uniform(25, 60) * 86400,
        "downloading": rnd.uniform(0.2, 3) * 3600, "stalled": rnd.uniform(8, 30) * 3600,
        "queued": rnd.uniform(0.05, 0.5) * 3600, "stopped": rnd.uniform(40, 90) * 86400,
        "unregistered": rnd.uniform(4, 9) * 86400,
    }
    age = int(ages.get(state, 86400))
    return {
        "id": tid, "name": name, "hash": hash_ or library.info_hash(name), "size": size,
        "state": state, "added": NOW - age, "age": age, "item": item,
        "start_pct": rnd.uniform(0.12, 0.7) if state in ("downloading", "stalled") else (0.0 if state == "queued" else 1.0),
        "dl_peak": rnd.uniform(6, 38) * 1024 * 1024,
        "ul_peak": rnd.uniform(0.2, 4.5) * 1024 * 1024,
        "ratio": rnd.uniform(0.6, 2.4) if state != "imported_old" else rnd.uniform(3, 9),
        "tracker": library.TRACKERS[rnd.randrange(len(library.TRACKERS))],
        "seeders": rnd.randint(4, 380), "leechers": rnd.randint(0, 60), "downloads": rnd.randint(50, 9000),
        "phase": rnd.uniform(0, 6.28), "stopped": state == "stopped", "seed": rnd.random(),
    }


def build_nodes():
    nodes = {"kennel": {}, "kennel4k": {}}
    ids = {"kennel": 0, "kennel4k": 0}
    for it in ITEMS:
        node = "kennel4k" if it["zone"] == "4k" else "kennel"
        ids[node] += 1
        nodes[node][ids[node]] = make_torrent(ids[node], it["name"], it["size"], it["state"], hash_=it["hash"], item=it)
    for name, gib, state in library.EXTRA_TORRENTS:
        ids["kennel"] += 1
        nodes["kennel"][ids["kennel"]] = make_torrent(ids["kennel"], name, int(gib * library.GiB), state)
    # DEMO_FILLER=N adds N extra seeding torrents, for measuring Conduit with a big library.
    for i in range(int(os.environ.get("DEMO_FILLER", "0") or 0)):
        node = "kennel4k" if i % 4 == 0 else "kennel"
        ids[node] += 1
        name = f"Filler.Show.{i // 10:04d}.S{i % 10 + 1:02d}.1080p.WEB-DL.DDP5.1.H.264-DEMO"
        nodes[node][ids[node]] = make_torrent(ids[node], name, (2 + i % 30) * library.GiB, "seeding")
    return nodes, ids


NODES, NEXT_ID = build_nodes()
REMOVED = {"kennel": [], "kennel4k": []}  # ids to report as "removed" on the next delta read


def progress(t, now):
    if t["state"] in ("seeding", "imported_old", "unregistered", "stopped"):
        return 1.0
    if t["state"] in ("queued", "stalled"):
        return t["start_pct"]
    # Downloading: creep towards 99.x % at the average speed, then hold.
    gained = (now - START) * t["dl_peak"] * 0.03 / max(t["size"], 1)
    return min(0.995, t["start_pct"] + gained)


def wave(t, now, period=40.0):
    return 0.55 + 0.45 * math.sin(now / period + t["phase"]) * math.sin(now / (period * 2.7) + t["seed"] * 3)


def torrent_fields(t, node, now, details=False):
    pct = progress(t, now)
    st = t["state"]
    downloading = st == "downloading" and pct < 0.995
    if t["stopped"]:
        status = 0
    elif st == "queued":
        status = 3
    elif st in ("downloading", "stalled"):
        status = 4
    else:
        status = 6
    rate_dl = int(t["dl_peak"] * wave(t, now)) if downloading and not t["stopped"] else 0
    active_seed = status == 6 and (math.sin(now / 90 + t["phase"]) > 0.1) and st != "unregistered"
    rate_ul = int(t["ul_peak"] * wave(t, now, 25)) if (active_seed or (downloading and status == 4)) else 0
    if status == 4 and downloading:
        rate_ul //= 3
    left = int(t["size"] * (1 - pct))
    done = t["size"] - left
    uploaded = int(t["size"] * t["ratio"] * min(1.0, t["age"] / 86400 / 3)) if pct >= 1 else int(done * 0.15)
    seeding_secs = max(0, int(now - t["added"] - 3 * 3600)) if pct >= 1 else 0
    peers_send = 0 if (st == "stalled" or not downloading) else 3 + int(wave(t, now) * 18)
    peers_get = (1 + int(wave(t, now, 25) * 6)) if rate_ul else 0
    tracker_ok = st != "unregistered"
    out = {
        "id": t["id"], "name": t["name"], "hashString": t["hash"], "status": status,
        "rateDownload": rate_dl, "rateUpload": rate_ul,
        "uploadedEver": uploaded, "downloadedEver": done, "uploadRatio": round(uploaded / max(done, 1), 3),
        "totalSize": t["size"], "sizeWhenDone": t["size"], "leftUntilDone": left, "percentDone": round(pct, 4),
        "eta": int(left / rate_dl) if rate_dl else -1, "etaIdle": -1,
        "error": 0 if tracker_ok else 2, "errorString": "" if tracker_ok else "Unregistered torrent",
        "peersConnected": peers_send + peers_get + (2 if status != 0 else 0),
        "peersSendingToUs": peers_send, "peersGettingFromUs": peers_get,
        "addedDate": t["added"], "doneDate": (t["added"] + 3 * 3600) if pct >= 1 else 0,
        "downloadDir": "/downloads/complete" if pct >= 1 else "/downloads/incomplete",
        "queuePosition": t["id"], "sequential_download": False, "secondsSeeding": seeding_secs,
        "trackerStats": [{
            "announce": f"https://{t['tracker']}/announce/abcdef0123456789",
            "host": f"{t['tracker']}:443",
            "seederCount": t["seeders"] if tracker_ok else -1, "leecherCount": t["leechers"] if tracker_ok else -1,
            "downloadCount": t["downloads"],
            "lastAnnounceSucceeded": tracker_ok,
            "lastAnnounceResult": "Success" if tracker_ok else "Unregistered torrent",
            "isBackup": False, "lastAnnounceTime": int(now) - 600, "nextAnnounceTime": int(now) + 1200,
            "tier": 0,
        }],
    }
    if details:
        rnd = random.Random(t["name"] + "files")
        out.update(detail_fields(t, pct, rnd, now))
    return out


def detail_fields(t, pct, rnd, now):
    item = t["item"]
    files = []
    if item:
        main = int(t["size"] * 0.985)
        files.append({"name": f"{t['name']}/{t['name']}.mkv", "length": main, "bytesCompleted": int(main * pct)})
        files.append({"name": f"{t['name']}/{t['name']}.nfo", "length": 4_812, "bytesCompleted": 4_812})
        files.append({"name": f"{t['name']}/Subs/English.srt", "length": 96_331, "bytesCompleted": 96_331})
        rest = t["size"] - sum(f["length"] for f in files)
        files.append({"name": f"{t['name']}/Sample/sample.mkv", "length": max(rest, 1), "bytesCompleted": int(max(rest, 1) * pct)})
    else:
        files.append({"name": t["name"], "length": t["size"], "bytesCompleted": int(t["size"] * pct)})
    pieces = max(1, t["size"] // PIECE)
    have = bytearray((pieces + 7) // 8)
    for i in range(pieces):
        if pct >= 1 or rnd.random() < pct:
            have[i // 8] |= 0x80 >> (i % 8)
    peers = []
    weights = [w for _, w in PEER_CLIENTS]
    for i in range(min(24, 4 + int(t["seeders"] / 12))):
        client = rnd.choices([c for c, _ in PEER_CLIENTS], weights)[0]
        net = rnd.choice(["192.0.2", "198.51.100", "203.0.113"])
        sending = pct < 1 and i < 10 and t["state"] == "downloading"
        peers.append({
            "address": f"{net}.{rnd.randint(2, 254)}", "port": rnd.randint(10000, 65000),
            "clientName": client, "progress": 1.0 if rnd.random() < 0.6 else round(rnd.random(), 3),
            "rateToClient": int(rnd.uniform(0.2, 3.5) * 1024 * 1024 * wave(t, now)) if sending else 0,
            "rateToPeer": int(rnd.uniform(20, 600) * 1024) if (pct >= 1 and i < 3) else 0,
            "isEncrypted": rnd.random() < 0.8, "isIncoming": rnd.random() < 0.4, "isUTP": rnd.random() < 0.3,
            "isDownloadingFrom": sending, "isUploadingTo": pct >= 1 and i < 3,
            "clientIsChoked": not sending, "clientIsInterested": pct < 1, "peerIsChoked": False,
            "peerIsInterested": pct >= 1 and i < 3, "flagStr": "DEI" if sending else "TE",
            "countryCode": rnd.choice(COUNTRIES), "asName": rnd.choice(AS_NAMES),
        })
    return {
        "files": files, "peers": peers, "comment": "Made-up torrent for the Conduit demo",
        "creator": "mktorrent 1.1", "dateCreated": t["added"] - 7200, "pieceCount": pieces, "pieceSize": PIECE,
        "isPrivate": True, "magnetLink": f"magnet:?xt=urn:btih:{t['hash']}&dn={t['name']}",
        "corruptEver": 0, "secondsDownloading": 3 * 3600 if pct >= 1 else int(now - t["added"]),
        "activityDate": int(now) - 5, "pieces": base64.b64encode(bytes(have)).decode(),
    }


# ── HTTP plumbing ───────────────────────────────────────────────────────────────────────────

class Handler(BaseHTTPRequestHandler):
    server_version = "demo"
    kind = ""
    node = ""

    def log_message(self, *args):
        pass

    def send_json(self, obj, code=200, headers=None):
        body = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        for k, v in (headers or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)

    def read_body(self):
        n = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(n) if n else b""
        try:
            return json.loads(raw or b"{}")
        except ValueError:
            return {}

    def do_GET(self):
        self.route("GET")

    def do_POST(self):
        self.route("POST")

    def do_PUT(self):
        self.route("PUT")

    def do_DELETE(self):
        self.route("DELETE")

    def route(self, method):
        try:
            if self.kind == "transmission":
                return self.transmission(method)
            if self.kind in ("sonarr", "radarr"):
                return self.arr(method)
            if self.kind == "plex":
                return self.plex(method)
        except Exception as e:  # keep the demo running whatever Conduit sends
            log(f"{self.node}: error on {method} {self.path}: {e!r}")
            self.send_json({"error": str(e)}, 500)

    # ── Transmission ────────────────────────────────────────────────────────────────────────

    def transmission(self, method):
        if method != "POST":
            return self.send_json({"result": "method not allowed"}, 405)
        req = self.read_body()
        m, args = req.get("method", ""), req.get("arguments") or {}
        node = self.node
        now = time.time()
        torrents = NODES[node]
        sel = select(torrents, args.get("ids"))
        res = {}
        with LOCK:
            if m == "torrent-get":
                fields = args.get("fields") or []
                details = "files" in fields or "peers" in fields
                rows = [torrent_fields(t, node, now, details) for t in sel]
                if fields:
                    rows = [{k: r[k] for k in fields if k in r} for r in rows]
                res = {"torrents": rows}
                if args.get("ids") == "recently-active":
                    res["removed"], REMOVED[node] = REMOVED[node], []
            elif m in ("torrent-stop",):
                for t in sel:
                    t["stopped"] = True
            elif m in ("torrent-start", "torrent-start-now"):
                for t in sel:
                    t["stopped"] = False
            elif m == "torrent-remove":
                for t in sel:
                    log(f"{node}: removed torrent {t['name']}")
                    torrents.pop(t["id"], None)
                    REMOVED[node].append(t["id"])
            elif m == "torrent-add":
                NEXT_ID[node] += 1
                name = args.get("filename", "Added.Torrent")[-60:]
                t = make_torrent(NEXT_ID[node], name, 4 * library.GiB, "downloading")
                torrents[t["id"]] = t
                res = {"torrent-added": {"id": t["id"], "name": t["name"], "hashString": t["hash"]}}
            elif m == "session-get":
                res = session(node)
            elif m == "session-stats":
                rows = [torrent_fields(t, node, now) for t in torrents.values()]
                res = {
                    "activeTorrentCount": sum(1 for r in rows if r["rateDownload"] or r["rateUpload"]),
                    "pausedTorrentCount": sum(1 for r in rows if r["status"] == 0),
                    "torrentCount": len(rows),
                    "downloadSpeed": sum(r["rateDownload"] for r in rows),
                    "uploadSpeed": sum(r["rateUpload"] for r in rows),
                    "cumulative-stats": {"uploadedBytes": 412 * 1024 ** 4, "downloadedBytes": 268 * 1024 ** 4,
                                         "filesAdded": 18233, "sessionCount": 41, "secondsActive": 41_472_000},
                    "current-stats": {"uploadedBytes": 2_983_000_000_000, "downloadedBytes": 1_310_000_000_000,
                                      "filesAdded": 1210, "sessionCount": 1, "secondsActive": int(now - START) + 1_036_800},
                }
            elif m == "free-space":
                total = (24 if node == "kennel" else 72) * 1024 ** 4
                res = {"path": args.get("path", "/downloads"), "size-bytes": int(total * (0.38 if node == "kennel" else 0.22)), "total_size": total}
            elif m == "port-test":
                res = {"port-is-open": True}
            elif m == "blocklist-update":
                res = {"blocklist-size": 412_337}
            elif m == "session-set":
                # Keep the done-script setting, so the setup checklist's "Turn it on" sticks.
                for k in ("script-torrent-done-enabled", "script-torrent-done-filename"):
                    if k in args:
                        SESSION_SET.setdefault(node, {})[k] = args[k]
            # torrent-set, verify, reannounce, queue moves: accept and ignore.
        self.send_json({"result": "success", "arguments": res, "tag": req.get("tag")},
                       headers={"X-Transmission-Session-Id": "demo-session"})

    # ── Sonarr / Radarr ─────────────────────────────────────────────────────────────────────

    def arr(self, method):
        url = urlparse(self.path)
        q = {k: v[0] for k, v in parse_qs(url.query).items()}
        path = url.path.rstrip("/")
        app, zone = self.kind, ("4k" if self.node.endswith("4k") else None)
        if path.startswith("/MediaCover/"):
            return self.poster(path.rsplit("/", 1)[-1])
        if not path.startswith("/api/v3"):
            return self.send_json({"error": "not found"}, 404)
        p = path[len("/api/v3"):]
        mine = [i for i in ITEMS if i["app"] == app and i["zone"] == zone]
        resource = "movie" if app == "radarr" else "series"
        if p == "/system/status":
            return self.send_json({"appName": app.capitalize(), "instanceName": self.label(),
                                   "version": "5.14.0.9383" if app == "radarr" else "4.0.14.2939",
                                   "isDocker": True, "osName": "linux"})
        if p == f"/{resource}" and method == "GET":
            items = arr_items(app, zone, base=self.base())
            for key in ("tmdbId", "tvdbId"):
                if key in q:
                    items = [i for i in items if str(i.get(key)) == q[key]]
            return self.send_json(items)
        if p.startswith(f"/{resource}/") and p.split("/")[-1].isdigit():
            iid = int(p.split("/")[-1])
            for i in arr_items(app, zone, base=self.base()):
                if i["id"] == iid:
                    return self.send_json(i)
            return self.send_json({"message": "NotFound"}, 404)
        if p == f"/{resource}/lookup":
            return self.send_json(lookup(app, zone, q.get("term", ""), self.base()))
        if p == f"/{resource}" and method == "POST":
            body = self.read_body()
            log(f"{self.label()}: added {body.get('title')} {body.get('addOptions')}")
            body["id"] = 50_000 + len(ADDED)
            ADDED.append((app, zone, body))
            return self.send_json(body, 201)
        if p == "/episode":
            return self.send_json(episodes_for(mine, int(q.get("seriesId", 0))))
        if p == "/queue":
            recs = queue_records(app, zone)
            return self.send_json({"page": 1, "pageSize": 50, "totalRecords": len(recs), "records": recs})
        if p == "/wanted/missing":
            return self.send_json({"page": 1, "pageSize": 1, "totalRecords": 37 if zone is None else 6, "records": []})
        if p == "/health":
            if app == "sonarr" and zone is None:
                return self.send_json([{"source": "IndexerStatusCheck", "type": "warning",
                                        "message": "Indexers unavailable due to failures for more than 6 hours: BarkBay"}])
            return self.send_json([])
        if p == "/diskspace":
            total = (64 if zone is None else 120) * 1024 ** 4
            return self.send_json([{"path": "/media", "label": "library", "freeSpace": int(total * 0.31), "totalSpace": total}])
        if p == "/rootfolder":
            root = "/media/Movies" if app == "radarr" else "/media/TV"
            return self.send_json([{"id": 1, "path": root, "accessible": True, "freeSpace": 21 * 1024 ** 4}])
        if p == "/downloadclient":
            # A Torrent Blackhole client, as in the setup checklist's folder check.
            queue = {("sonarr", None): "tvQueue", ("radarr", None): "movieQueue",
                     ("sonarr", "4k"): "tvUHDqueue", ("radarr", "4k"): "movieUHDqueue"}[(app, zone)]
            fields = [{"name": "torrentFolder", "value": "/data/watch/"},
                      {"name": "watchFolder", "value": f"/data/queue/{queue}/"},
                      {"name": "saveMagnetFiles", "value": False}, {"name": "readOnly", "value": False}]
            return self.send_json([{"id": 1, "name": "Blackhole", "implementation": "TorrentBlackhole",
                                    "enable": True, "protocol": "torrent", "fields": fields}])
        if p == "/qualityprofile":
            names = ["HD-1080p", "Ultra-HD", "Any"] if zone is None else ["Ultra-HD", "Remux-2160p"]
            return self.send_json([{"id": n + 1, "name": name} for n, name in enumerate(names)])
        if p == "/history/since":
            return self.send_json(history_for(app, mine, int(q.get("eventType", 0))))
        if p in ("/tag", "/history", "/calendar", "/metadataprofile"):
            return self.send_json({"records": [], "totalRecords": 0} if p == "/history" else [])
        if p == "/release" and method == "GET":
            return self.send_json(releases_for(mine, q))
        if p == "/release" and method == "POST":
            body = self.read_body()
            log(f"{self.label()}: grab requested for {body.get('guid')}")
            return self.send_json({"guid": body.get("guid"), "approved": True})
        if p == "/command" and method == "POST":
            body = self.read_body()
            log(f"{self.label()}: command {body.get('name')} {body}")
            if body.get("name") in ("MoviesSearch", "MovieSearch") and CONDUIT:
                threading.Thread(target=find_replacement, args=(body.get("movieIds") or [],), daemon=True).start()
            return self.send_json({"id": random.randint(1000, 9999), "name": body.get("name"), "status": "queued"}, 201)
        log(f"{self.label()}: unhandled {method} {self.path}")
        return self.send_json([])

    def base(self):
        return f"http://127.0.0.1:{self.server.server_address[1]}"

    def label(self):
        return {"sonarr": "Sonarr", "radarr": "Radarr", "sonarr4k": "Sonarr 4K", "radarr4k": "Radarr 4K"}[self.node]

    def poster(self, file):
        path = os.path.join(HERE, "posters", os.path.basename(file))
        if not os.path.isfile(path):
            return self.send_json({"error": "not found"}, 404)
        with open(path, "rb") as f:
            data = f.read()
        self.send_response(200)
        self.send_header("Content-Type", "image/jpeg")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    # ── Plex ────────────────────────────────────────────────────────────────────────────────

    def plex(self, method):
        url = urlparse(self.path)
        uhd = self.node == "plex4k"
        if url.path == "/identity":
            return self.send_json({"MediaContainer": {"machineIdentifier": "demo-plex-uhd" if uhd else "demo-plex-main",
                                                      "version": "1.41.3.9314"}})
        if url.path == "/library/sections":
            libs = ([("1", "4K Movies", "movie", "/data/Movies"), ("2", "4K TV", "show", "/data/TV")] if uhd else
                    [("1", "Movies", "movie", "/media/Movies"), ("2", "TV Shows", "show", "/media/TV"),
                     ("3", "Music", "artist", "/media/Music")])
            return self.send_json({"MediaContainer": {"Directory": [
                {"key": k, "title": t, "type": ty, "Location": [{"id": int(k), "path": p}]} for k, t, ty, p in libs]}})
        if url.path in ("/library/sections/1/all", "/library/sections/2/all"):
            app = "radarr" if url.path.endswith("1/all") else "sonarr"
            idk = "tmdb" if app == "radarr" else "tvdb"
            title = parse_qs(url.query).get("title", [""])[0].lower()
            have = {i[idk + "_id"]: i for i in ITEMS if i["app"] == app and i["zone"] == ("4k" if uhd else None)
                    and i["state"] in ("seeding", "imported_old", "unregistered") and title in i["title"].lower()}
            return self.send_json({"MediaContainer": {"size": len(have), "Metadata": [
                {"ratingKey": str(n), "title": i["title"], "Guid": [{"id": f"{idk}://{n}"}]} for n, i in have.items()]}})
        if "/refresh" in url.path:
            log(f"{self.node}: rescan {url.path}?{url.query}")
            return self.send_json({})
        if url.path == "/":
            return self.send_json({"MediaContainer": {"friendlyName": "Doghouse UHD" if uhd else "Doghouse",
                                                      "version": "1.41.3.9314"}})
        return self.send_json({"MediaContainer": {"size": 0, "Metadata": []}})


def select(torrents, ids):
    if ids is None or ids == "recently-active":
        return list(torrents.values())
    if not isinstance(ids, list):
        ids = [ids]
    out = []
    for i in ids:
        if isinstance(i, int) and i in torrents:
            out.append(torrents[i])
        elif isinstance(i, str):
            out.extend(t for t in torrents.values() if t["hash"].lower() == i.lower())
    return out


SESSION_SET = {}


def session(node):
    return {**base_session(node), **SESSION_SET.get(node, {})}


def base_session(node):
    return {
        "script-torrent-done-enabled": False, "script-torrent-done-filename": "",
        "version": "4.1.5 (demo)", "rpc-version": 18, "rpc-version-semver": "6.0.0", "rpc-version-minimum": 14,
        "download-dir": "/downloads/complete", "incomplete-dir": "/downloads/incomplete", "incomplete-dir-enabled": True,
        "peer-port": 51413 if node == "kennel" else 51414, "peer-limit-global": 800, "peer-limit-per-torrent": 80,
        "speed-limit-down": 100000, "speed-limit-down-enabled": False, "speed-limit-up": 25000,
        "speed-limit-up-enabled": False, "alt-speed-down": 5000, "alt-speed-up": 1000, "alt-speed-enabled": False,
        "seedRatioLimit": 2.0, "seedRatioLimited": False, "dht-enabled": False, "pex-enabled": False,
        "lpd-enabled": False, "utp-enabled": True, "encryption": "preferred", "cache-size-mb": 256,
        "download-queue-enabled": True, "download-queue-size": 8, "seed-queue-enabled": False,
        "blocklist-enabled": True, "blocklist-size": 412337, "start-added-torrents": True,
        "rename-partial-files": True, "config-dir": "/config", "session-id": "demo-session",
    }


# ── Arr data ────────────────────────────────────────────────────────────────────────────────

FILLER_MOVIES = int(os.environ.get("DEMO_FILLER_MOVIES") or 1342)
FILLER_SERIES = int(os.environ.get("DEMO_FILLER_SERIES") or 187)


def images(base, poster):
    return [{"coverType": "poster", "url": f"/MediaCover/{poster}.jpg",
             "remoteUrl": f"{base}/MediaCover/{poster}.jpg"}]


ADDED = []  # (app, zone, item) added through Conduit since the demo started


def lookup(app, zone, term, base):
    """The catalog search: what's in the library, then titles that could be added."""
    key = "tmdbId" if app == "radarr" else "tvdbId"
    have = [i for i in arr_items(app, zone, base) if key in i]
    known = {i[key] for i in have}
    others = [{**i, "id": 0} for z in (None, "4k") if z != zone for i in arr_items(app, z, base) if key in i]
    others += [{"title": t, "year": y, key: n, "images": [], "titleSlug": library.slug(t),
                "overview": f"{t}, as nobody has seen it yet: a good dog, a hard choice and one very large bone."}
               for t, y, n in library.NEW_TITLES[app]]
    found = have + [i for i in others if i[key] not in known]
    if ":" in term:
        return [i for i in found if str(i[key]) == term.split(":")[1]]
    words = term.lower().split()
    return [i for i in found if words and all(w in i["title"].lower() for w in words)]


def arr_items(app, zone, base):
    """The library as the Arr app's API shows it: our items plus nameless filler for the counts."""
    out, seen = [], set()
    for it in ITEMS:
        if it["app"] != app or it["zone"] != zone or it["arr_id"] in seen:
            continue
        seen.add(it["arr_id"])
        common = {
            "id": it["arr_id"], "title": it["title"], "year": it["year"], "monitored": True,
            "images": images(base, it["poster"]), "genres": it.get("genres", []),
            "ratings": {"value": it.get("rating", 7.0), "votes": 1200}, "runtime": it["runtime"],
            "imdbId": it["imdb_id"], "overview": library.OVERVIEWS.get(it["title"], ""),
        }
        if app == "radarr":
            has = it["state"] in ("seeding", "imported_old", "unregistered")
            out.append({**common, "tmdbId": it["tmdb_id"], "hasFile": has, "sizeOnDisk": it["size"] if has else 0,
                        "path": f"/media/Movies/{it['title']} ({it['year']})",
                        "folderName": f"/media/Movies/{it['title']} ({it['year']})", "status": "released"})
        else:
            seasons = sorted({i["season"] for i in ITEMS if i["app"] == app and i["zone"] == zone and i["arr_id"] == it["arr_id"]})
            out.append({**common, "tvdbId": it["tvdb_id"], "network": it.get("network"), "path": f"/media/TV/{it['title']}",
                        "seasons": [{"seasonNumber": s, "monitored": True,
                                     "statistics": {"totalEpisodeCount": 8, "episodeFileCount": 3 + s}} for s in seasons],
                        "statistics": {"seasonCount": len(seasons), "totalEpisodeCount": 8 * len(seasons),
                                       "episodeFileCount": 4 * len(seasons), "sizeOnDisk": 61 * library.GiB}})
    out += [{"hasFile": False, "sizeOnDisk": 0, **i} for a, z, i in ADDED if (a, z) == (app, zone)]
    n = (FILLER_MOVIES if app == "radarr" else FILLER_SERIES) // (1 if zone is None else 6)
    rnd = random.Random(f"{app}{zone}")
    for i in range(n):
        if app == "radarr":
            has = rnd.random() < 0.94
            out.append({"id": 10_000 + i, "title": f"Library Movie {i}", "monitored": rnd.random() < 0.9,
                        "hasFile": has, "sizeOnDisk": int(rnd.uniform(4, 60) * library.GiB) if has else 0})
        else:
            eps = rnd.randint(8, 120)
            out.append({"id": 10_000 + i, "title": f"Library Series {i}", "monitored": rnd.random() < 0.8,
                        "statistics": {"totalEpisodeCount": eps, "episodeFileCount": int(eps * rnd.uniform(0.7, 1)),
                                       "sizeOnDisk": int(eps * rnd.uniform(1.2, 4) * library.GiB)}})
    # DEMO_BIG_LIBRARY=1 pads every filler entry with the fields a real Arr app sends (images,
    # alternate titles, ratings, a long overview), so the list is as heavy as a real one.
    if os.environ.get("DEMO_BIG_LIBRARY"):
        for x in out[-n:] if n else []:
            x.update({
                "overview": "A made-up overview. " * 30, "genres": ["Drama", "Comedy", "Thriller"],
                "images": [{"coverType": c, "url": f"/MediaCover/{x['id']}/{c}.jpg", "remoteUrl": f"https://image.example/{x['id']}/{c}.jpg"}
                           for c in ("poster", "fanart", "banner", "clearlogo")],
                "alternateTitles": [{"sourceType": "tmdb", "title": f"{x['title']} alt {k}", "sourceId": k} for k in range(12)],
                "ratings": {"imdb": {"votes": 1234, "value": 6.6, "type": "user"}, "tmdb": {"votes": 321, "value": 7.1, "type": "user"}},
                "tags": [1, 2], "added": "2024-01-01T00:00:00Z", "qualityProfileId": 4, "path": f"/media/x/{x['title']}",
                "rootFolderPath": "/media/x", "certification": "PG-13", "studio": "Example Studio", "runtime": 104,
            })
    return out


def episodes_for(mine, series_id):
    out = []
    for it in mine:
        if it["arr_id"] != series_id:
            continue
        for e, eid in zip(it["episodes"], it["episode_ids"]):
            out.append({"id": eid, "seriesId": series_id, "seasonNumber": it["season"], "episodeNumber": e,
                        "title": f"Episode {e}", "hasFile": it["state"] == "seeding", "monitored": True,
                        "airDateUtc": "2024-01-01T00:00:00Z"})
    return out


def history_for(app, mine, event):
    """The last week's grabs (1), imports (3) and failed downloads (4)."""
    out = []
    for n, it in enumerate(mine[:9]):
        base = {"downloadId": it["hash"].upper(), "data": {"indexer": ("BarkBay", "Fetchlight")[n % 2]}}
        ids = {"movieId": it["arr_id"]} if app == "radarr" else {"episodeId": it["arr_id"] * 100}
        owner = {"movie" if app == "radarr" else "series": {"title": it["title"]}}
        if event == 1:
            out.append({**base, **ids, "eventType": "grabbed"})
        elif event == 3 and n % 4 != 3:
            out.append({**base, **ids, **owner, "eventType": "downloadFolderImported"})
        elif event == 4 and n % 4 == 3:
            out.append({**base, **ids, "eventType": "downloadFailed"})
    return out


def queue_records(app, zone):
    recs = []
    node = "kennel4k" if zone == "4k" else "kennel"
    now = time.time()
    for t in NODES[node].values():
        it = t["item"]
        if not it or it["app"] != app or progress(t, now) >= 1:
            continue
        f = torrent_fields(t, node, now)
        recs.append({
            "id": t["id"], "title": t["name"], "downloadId": t["hash"].upper(), "protocol": "torrent",
            "downloadClient": "Kennel 4K" if zone else "Kennel", "size": t["size"], "sizeleft": f["leftUntilDone"],
            "status": "downloading" if f["status"] == 4 else "queued", "trackedDownloadState": "downloading",
            "trackedDownloadStatus": "ok", "timeleft": "00:12:00",
            ("movieId" if app == "radarr" else "seriesId"): it["arr_id"],
        })
    return recs


def releases_for(mine, q):
    """Interactive search results: a believable spread of releases for the requested item."""
    it = None
    if "movieId" in q:
        it = next((i for i in mine if str(i["arr_id"]) == q["movieId"]), None)
    elif "seriesId" in q or "episodeId" in q:
        it = next((i for i in mine if str(i["arr_id"]) == q.get("seriesId")
                   or q.get("episodeId") in [str(e) for e in i.get("episode_ids", [])]), None)
    if not it:
        return []
    rnd = random.Random(it["name"])
    base = library.slug(it["title"]) + (f".{it['year']}" if it["kind"] == "movie" else f".S{it['season']:02d}")
    variants = [
        ("2160p.UHD.BluRay.REMUX.HDR.HEVC.TrueHD.Atmos.7.1", "Remux-2160p", 62, 2400),
        ("2160p.WEB-DL.DV.HDR.DDP5.1.Atmos.H.265", "WEBDL-2160p", 18, 1450),
        ("1080p.BluRay.x264.DTS-HD.MA.5.1", "Bluray-1080p", 14, 900),
        ("1080p.WEB-DL.DDP5.1.H.264", "WEBDL-1080p", 6, 400),
        ("720p.BluRay.x264.DTS", "Bluray-720p", 4, 120),
        ("1080p.WEBRip.x265.10bit.AAC5.1", "WEBRip-1080p", 3, -50),
    ]
    out = []
    for n, (res, quality, gib, score) in enumerate(variants):
        for g in rnd.sample(library.GROUPS, 2):
            title = f"{base}.{res}-{g}"
            rej = ["Not an upgrade for existing movie file(s)"] if (quality == it["quality"] and n % 2 == 0) else []
            if quality == "Bluray-720p":
                rej.append("Quality Bluray-720p is not wanted in profile")
            out.append({
                "guid": f"demo-{library.info_hash(title)[:16]}", "title": title, "indexer": rnd.choice(["Pawprint", "BarkBay", "Kibble"]),
                "indexerId": 1, "size": int(gib * library.GiB * rnd.uniform(0.85, 1.2)), "seeders": rnd.randint(2, 400),
                "leechers": rnd.randint(0, 40), "protocol": "torrent", "ageMinutes": rnd.uniform(60, 60 * 24 * 400),
                "quality": {"quality": {"name": quality}}, "customFormatScore": score + rnd.randint(-30, 30),
                "rejected": bool(rej), "rejections": rej, "approved": not rej,
            })
    out.sort(key=lambda r: (-r["customFormatScore"], -r["seeders"]))
    return out


def find_replacement(movie_ids):
    """What Radarr does after Conduit asks it to search: grab a new release a little later."""
    time.sleep(20)
    for it in ITEMS:
        if it["app"] != "radarr" or it["zone"] is not None or it["arr_id"] not in movie_ids:
            continue
        name = f"{library.slug(it['title'])}.{it['year']}.1080p.BluRay.x264.DTS-HD.MA.5.1-WOOFHD"
        with LOCK:
            NEXT_ID["kennel"] += 1
            t = make_torrent(NEXT_ID["kennel"], name, it["size"], "downloading", item=dict(it, name=name, state="downloading"))
            t["start_pct"] = 0.02
            NODES["kennel"][t["id"]] = t
        payload = {
            "eventType": "Grab", "instanceName": "Radarr", "downloadClient": "Kennel", "downloadClientType": "Transmission",
            "downloadId": t["hash"].upper(),
            "movie": {"id": it["arr_id"], "title": it["title"], "year": it["year"], "tmdbId": it["tmdb_id"],
                      "imdbId": it["imdb_id"], "images": images(f"http://127.0.0.1:{library.PORTS['radarr']}", it["poster"])},
            "release": {"releaseTitle": name, "indexer": "Pawprint", "size": it["size"], "quality": "Bluray-1080p"},
        }
        post_conduit("/api/radarr/inbound", payload)
        log(f"Radarr found a replacement for {it['title']}: {name}")


def post_conduit(path, payload):
    req = urllib.request.Request(CONDUIT + path, data=json.dumps(payload).encode(),
                                 headers={"Content-Type": "application/json"}, method="POST")
    try:
        urllib.request.urlopen(req, timeout=10).read()
    except Exception as e:
        log(f"could not reach Conduit at {CONDUIT}{path}: {e}")


def serve(name, kind):
    handler = type(f"{name}Handler", (Handler,), {"kind": kind, "node": name})
    srv = ThreadingHTTPServer(("127.0.0.1", library.PORTS[name]), handler)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


def main():
    global CONDUIT
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--conduit", default="http://127.0.0.1:4343")
    CONDUIT = ap.parse_args().conduit.rstrip("/")
    kinds = {"kennel": "transmission", "kennel4k": "transmission", "sonarr": "sonarr", "radarr": "radarr",
             "sonarr4k": "sonarr", "radarr4k": "radarr", "plex": "plex", "plex4k": "plex"}
    for name, kind in kinds.items():
        serve(name, kind)
        log(f"{name:9s} {kind:12s} http://127.0.0.1:{library.PORTS[name]}")
    log(f"{sum(len(n) for n in NODES.values())} torrents on 2 fetchers. Ctrl-C to stop.")
    try:
        while True:
            time.sleep(3600)
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
