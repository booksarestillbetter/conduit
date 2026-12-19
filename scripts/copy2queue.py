#!/usr/bin/env python3
"""
Conduit Transmission Post-Download Hook (copy2queue.py)
---------------------------------------------------
Executed by Transmission's `script-torrent-done-filename` or invoked via CLI.

Environment variables passed by Transmission:
  TR_TORRENT_ID      - Torrent ID
  TR_TORRENT_HASH    - Info Hash
  TR_TORRENT_NAME    - Torrent Name
  TR_TORRENT_DIR     - Download directory

Usage via CLI:
  python3 copy2queue.py --id 123 --hash abcdef... --name "Show.S01E01.mkv" --dir "/media/downloads"
"""

import os
import sys
import json
import argparse
import subprocess
import urllib.request
import urllib.error

CONDUIT_API_URL = os.environ.get("CONDUIT_API_URL", "http://127.0.0.1:4242")
CONDUIT_API_TOKEN = os.environ.get("CONDUIT_API_TOKEN", "")

# Programs the copy step may run. Conduit only ever sends one of these with options; anything
# else (a path, an extra argument, a flag that runs another command) is ignored.
ALLOWED_COPY_PROGRAMS = ("cp", "ln", "rsync", "mv")


def _state_dir() -> str:
    """A folder only this user can read for the cache and log (not a shared /tmp name another
    user could create or link first)."""
    base = os.environ.get("XDG_STATE_HOME") or os.path.join(os.path.expanduser("~"), ".local", "state")
    for candidate in (os.path.join(base, "conduit-hook"), f"/tmp/conduit-hook-{os.getuid()}"):
        try:
            os.makedirs(candidate, mode=0o700, exist_ok=True)
            st = os.lstat(candidate)
            if st.st_uid == os.getuid() and not os.path.islink(candidate):
                os.chmod(candidate, 0o700)
                return candidate
        except OSError:
            continue
    return ""


_STATE = _state_dir()
CACHE_FILE = os.environ.get("CONDUIT_CACHE_FILE") or (os.path.join(_STATE, "queue_routes.json") if _STATE else "")
LOG_FILE = os.environ.get("CONDUIT_HOOK_LOG") or (os.path.join(_STATE, "copy2queue.log") if _STATE else "")


def safe_copy_command(post_cmd: str) -> list:
    """Splits `post_cmd` and returns it only if it's an allowed program with options."""
    import shlex
    try:
        parts = shlex.split(post_cmd or "")
    except ValueError:
        return []
    if not parts or parts[0] not in ALLOWED_COPY_PROGRAMS:
        return []
    for arg in parts[1:]:
        if not arg.startswith("-") or arg.startswith(("--rsh", "--rsync-path", "--remote-option")):
            return []
        if parts[0] == "rsync" and not arg.startswith("--") and ("e" in arg or "M" in arg):
            return []
    return parts


def safe_torrent_name(name: str) -> bool:
    """The name must be a plain name inside the download folder, not a path out of it."""
    return bool(name) and not os.path.isabs(name) and ".." not in name.replace("\\", "/").split("/")


def log(msg: str):
    line = f"[copy2queue] {msg}"
    print(line)
    if not LOG_FILE:
        return
    try:
        fd = os.open(LOG_FILE, os.O_WRONLY | os.O_APPEND | os.O_CREAT | getattr(os, "O_NOFOLLOW", 0), 0o600)
        with os.fdopen(fd, "a", encoding="utf-8") as f:
            f.write(line + "\n")
    except Exception:
        pass


def http_post(endpoint: str, payload: dict, timeout=5) -> dict:
    url = f"{CONDUIT_API_URL.rstrip('/')}/{endpoint.lstrip('/')}"
    headers = {"Content-Type": "application/json"}
    if CONDUIT_API_TOKEN:
        headers["Authorization"] = f"Bearer {CONDUIT_API_TOKEN}"

    data = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(url, data=data, headers=headers, method="POST")
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


def classify_file(name: str, info_hash: str, directory: str, node: str = "", tracker: str = "") -> dict:
    """Hits Conduit's /api/sync/classify with local cache fallback."""
    payload = {
        "name": name,
        "hash": info_hash,
        "dir": directory,
        "node": node,
        "tracker": tracker,
    }

    try:
        res = http_post("/api/sync/classify", payload, timeout=5)
        _remember_queue(res)
        return res
    except Exception as e:
        log(f"Warning: Failed to reach Conduit API ({e}), using the offline fallback...")

    # Offline: guess the queue from the name, then use the folder Conduit last gave for that
    # queue. (Reusing the last answer as-is sent every later torrent to the same queue.)
    final_queue = "tv" if any(s in name for s in ["S0", "S1", "S2", "E0", "E1", "E2"]) else "movie"
    if "2160p" in name or "UHD" in name or "4K" in name:
        final_queue += "UHD"
    known = _load_cache().get(final_queue, {})
    return {
        "media_type": final_queue,
        "queue": final_queue,
        "target_dir": known.get("target_dir") or f"/media/queue/{final_queue}Queue/",
        "post_cmd": known.get("post_cmd") or "cp -alv",
        "notify": True,
        "match_source": "offline_fallback",
        "decision_trace": ["Conduit unreachable: queue guessed from the name"],
    }


def _load_cache() -> dict:
    if not CACHE_FILE or not os.path.exists(CACHE_FILE):
        return {}
    try:
        with open(CACHE_FILE, "r", encoding="utf-8") as f:
            data = json.load(f)
        return data if isinstance(data, dict) and "queue" not in data else {}
    except Exception:
        return {}


def _remember_queue(res: dict):
    """Keeps the folder and copy command Conduit uses for each queue, for offline use."""
    queue, target = res.get("queue"), res.get("target_dir")
    if not CACHE_FILE or not queue or not target:
        return
    cache = _load_cache()
    cache[queue] = {"target_dir": target, "post_cmd": res.get("post_cmd") or ""}
    try:
        tmp = f"{CACHE_FILE}.{os.getpid()}.tmp"
        fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC | getattr(os, "O_NOFOLLOW", 0), 0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(cache, f)
        os.replace(tmp, CACHE_FILE)
    except Exception:
        pass


def main():
    parser = argparse.ArgumentParser(description="Conduit Transmission Queue Staging Hook")
    parser.add_argument("--id", type=int, default=os.environ.get("TR_TORRENT_ID"))
    parser.add_argument("--hash", type=str, default=os.environ.get("TR_TORRENT_HASH"))
    parser.add_argument("--name", type=str, default=os.environ.get("TR_TORRENT_NAME"))
    parser.add_argument("--dir", type=str, default=os.environ.get("TR_TORRENT_DIR"))
    parser.add_argument("--node", type=str, default=os.environ.get("CONDUIT_NODE_NAME") or os.environ.get("TR_NODE_NAME"))
    parser.add_argument("--tracker", type=str, default=os.environ.get("TR_TORRENT_TRACKERS") or os.environ.get("TR_TORRENT_TRACKER") or "")
    args = parser.parse_args()

    torrent_id = args.id
    torrent_hash = args.hash or ""
    torrent_name = args.name or ""
    torrent_dir = args.dir or ""
    node_name = args.node or "Transmission"
    tracker_info = args.tracker or ""

    if not torrent_name:
        log("Error: No torrent name provided (via --name or TR_TORRENT_NAME).")
        sys.exit(1)

    if not safe_torrent_name(torrent_name):
        log(f"Error: refusing unsafe torrent name {torrent_name!r}")
        sys.exit(1)
    source_path = os.path.join(torrent_dir, torrent_name) if torrent_dir else torrent_name
    log(f"Processing finished torrent on [{node_name}]: '{torrent_name}' (Hash: {torrent_hash})")

    # 1. Classify file destination via Conduit 4-tier API
    classification = classify_file(torrent_name, torrent_hash, torrent_dir, node=node_name, tracker=tracker_info)
    target_dir = classification.get("target_dir", "/media/queue/miscQueue/")
    post_cmd = classification.get("post_cmd", "cp -alv")
    queue_name = classification.get("queue", "misc")
    match_source = classification.get("match_source", "unknown")
    trace = classification.get("decision_trace", [])

    log(f"Classified '{torrent_name}' -> Queue '{queue_name}' ({target_dir}) [Source: {match_source}]")
    for step in trace:
        log(f"  -> {step}")

    # 2. Ensure target queue directory exists
    os.makedirs(target_dir, exist_ok=True)

    # 3. Execute staging hardlink/copy
    import shlex
    cmd_parts = safe_copy_command(post_cmd) if post_cmd else ["cp", "-alv"]
    if not cmd_parts:
        log(f"Warning: ignoring unsafe copy command {post_cmd!r}; using cp -alv")
        cmd_parts = ["cp", "-alv"]
    exec_args = cmd_parts + ["--", source_path, target_dir]
    log(f"Running staging command: {' '.join(shlex.quote(a) for a in exec_args)}")
    try:
        result = subprocess.run(exec_args, shell=False, capture_output=True, text=True)
        if result.returncode == 0:
            log(f"Successfully staged payload to {target_dir}")
        else:
            log(f"Warning: Staging command exited with code {result.returncode}: {result.stderr.strip()}")
    except Exception as ex:
        log(f"Error executing command: {ex}")

    # 4. Notify Conduit of completed download & staging
    try:
        notify_payload = {
            "hash": torrent_hash,
            "name": torrent_name,
            "node": node_name,
            "path": source_path,
            "queue": queue_name,
            "target_dir": target_dir,
        }
        http_post("/api/sync/notify-download", notify_payload, timeout=5)
        log("Sent download & staging confirmation to Conduit API.")
    except Exception as e:
        log(f"Warning: Could not send notify-download to Conduit: {e}")


if __name__ == "__main__":
    main()
