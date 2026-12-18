#!/usr/bin/env bash
# Start a Conduit demo filled with made-up data: fake fetchers, Sonarr/Radarr and Plex,
# a few weeks of history, and a 4K zone. Everything listens on 127.0.0.1 only and lives in
# demo/.run/, which is deleted and rebuilt each time. Ctrl-C stops it all.
#
#   demo/run.sh            build if needed, then start on http://127.0.0.1:4343
#   PORT=5000 demo/run.sh  use another port
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
RUN="$HERE/.run"
PORT="${PORT:-4343}"
URL="http://127.0.0.1:$PORT"

cd "$ROOT"
if [ ! -f web/dist/index.html ]; then
  echo "Building the web UI…"
  (cd web && npm ci && npm run build)
fi
echo "Building Conduit and the demo helper…"
cargo build --quiet --bin conduit --example demo_backfill

rm -rf "$RUN"
mkdir -p "$RUN"
python3 "$HERE/seed.py" config "$RUN/config.json" >/dev/null
KEY="$(python3 -c 'import secrets; print(secrets.token_hex(32))')"

pids=()
cleanup() {
  for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
  wait 2>/dev/null || true
}
trap cleanup EXIT INT TERM

python3 "$HERE/fake_services.py" --conduit "$URL" >"$RUN/fake_services.log" 2>&1 &
pids+=($!)

CONDUIT_CONFIG="$RUN/config.json" CONDUIT_DB="$RUN/db.sqlite" CONDUIT_DB_KEY="$KEY" \
  CONDUIT_BIND=127.0.0.1 CONDUIT_PORT="$PORT" CONDUIT_LOG="${CONDUIT_LOG:-info}" \
  "$ROOT/target/debug/conduit" >"$RUN/conduit.log" 2>&1 &
pids+=($!)

echo "Sending Sonarr/Radarr webhooks…"
python3 "$HERE/seed.py" webhooks "$URL" >"$RUN/plan.json"
"$ROOT/target/debug/examples/demo_backfill" "$RUN/db.sqlite" "$KEY" "$RUN/plan.json"

cat <<EOF

  Conduit demo is running at $URL
  Sign in as: demo / conduit-demo-password

  Logs: $RUN/conduit.log and $RUN/fake_services.log
  Press Ctrl-C to stop.
EOF
wait
