#!/usr/bin/env bash
set -e

# ==============================================================================
#  Conduit Entrypoint with Nginx Reverse Proxy & Dynamic SSL Management
# ==============================================================================

# 1. Configuration & Default Ports
CONDUIT_INTERNAL_PORT="${CONDUIT_INTERNAL_PORT:-42420}"
CONDUIT_PORT="${CONDUIT_PORT:-4242}"
CONDUIT_HTTP_PORT="${CONDUIT_HTTP_PORT:-$CONDUIT_PORT}"
CONDUIT_HTTPS_PORT="${CONDUIT_HTTPS_PORT:-443}"
CONDUIT_SSL_REDIRECT="${CONDUIT_SSL_REDIRECT:-false}"
CONDUIT_CLIENT_MAX_BODY_SIZE="${CONDUIT_CLIENT_MAX_BODY_SIZE:-256M}"
CONDUIT_SSL_ENABLED="${CONDUIT_SSL_ENABLED:-auto}"
CONDUIT_SSL_CERT="${CONDUIT_SSL_CERT}"
CONDUIT_SSL_KEY="${CONDUIT_SSL_KEY}"
CONDUIT_SSL_AUTO_GENERATE="${CONDUIT_SSL_AUTO_GENERATE:-false}"
CONDUIT_HOSTNAME="${CONDUIT_HOSTNAME:-conduit.local}"
CONDUIT_NGINX_ENABLED="${CONDUIT_NGINX_ENABLED:-true}"
CONDUIT_BIND="${CONDUIT_BIND:-0.0.0.0}"

echo "========================================================"
echo "Starting Conduit"
echo "========================================================"

# 1b. Extra CA certificates to trust for outbound connections (a home or company CA), so
# Conduit can reach Sonarr, Radarr, Plex and the rest over HTTPS when their certificates come
# from that CA. Put the CA's public certificate (PEM) in /data/ca-certificates/. Files holding
# a private key are skipped: only certificates belong there.
CONDUIT_EXTRA_CA_DIR="${CONDUIT_EXTRA_CA_DIR:-/data/ca-certificates}"
# Rebuilt on every start, so a certificate removed from the folder stops being trusted after a
# restart (a restarted container keeps its files).
TRUST_DIR=/usr/local/share/ca-certificates/conduit-extra
HAD_EXTRA=false
[ -d "$TRUST_DIR" ] && HAD_EXTRA=true
rm -rf "$TRUST_DIR"
COUNT=0
if [ -d "$CONDUIT_EXTRA_CA_DIR" ]; then
    mkdir -p "$TRUST_DIR"
    for f in "$CONDUIT_EXTRA_CA_DIR"/*; do
        [ -f "$f" ] || continue
        if grep -q -- "PRIVATE KEY" "$f" 2>/dev/null; then
            echo "[CONDUIT-CA] Skipping ${f}: it contains a private key. Only put CA certificates here." >&2
            continue
        fi
        grep -q "BEGIN CERTIFICATE" "$f" 2>/dev/null || continue
        name="$(basename "$f")"
        cp "$f" "$TRUST_DIR/${name%.*}.crt"
        COUNT=$((COUNT + 1))
    done
fi
if [ "$COUNT" -gt 0 ] || [ "$HAD_EXTRA" = "true" ]; then
    if update-ca-certificates --fresh >/dev/null 2>&1; then
        [ "$COUNT" -gt 0 ] && echo "[CONDUIT-CA] Trusting ${COUNT} extra CA certificate file(s) from ${CONDUIT_EXTRA_CA_DIR}."
    else
        echo "[CONDUIT-CA] Warning: could not update the trusted CA certificates (is the container running as root?)." >&2
    fi
fi

# 2. Check for Direct Binary Mode (Bypass Nginx)
if [ "$CONDUIT_NGINX_ENABLED" = "false" ] || [ "$CONDUIT_NGINX_ENABLED" = "0" ]; then
    echo "[CONDUIT-START] Nginx bypassed via CONDUIT_NGINX_ENABLED=false. Running backend directly on ${CONDUIT_BIND}:${CONDUIT_PORT}."
    exec /app/conduit
fi

# 3. Locate SSL Certificates
CERT_FILE=""
KEY_FILE=""

# Check explicit variables first
if [ -n "$CONDUIT_SSL_CERT" ] && [ -n "$CONDUIT_SSL_KEY" ]; then
    if [ -f "$CONDUIT_SSL_CERT" ] && [ -f "$CONDUIT_SSL_KEY" ]; then
        CERT_FILE="$CONDUIT_SSL_CERT"
        KEY_FILE="$CONDUIT_SSL_KEY"
    else
        echo "[CONDUIT-SSL] Warning: Specified SSL cert ($CONDUIT_SSL_CERT) or key ($CONDUIT_SSL_KEY) not found!"
    fi
fi

# Search well-known directory locations if not explicitly found
if [ -z "$CERT_FILE" ] || [ -z "$KEY_FILE" ]; then
    # Only Conduit's own cert folders: /data holds other files, and /etc/ssl/certs is the
    # system CA bundle (never a server certificate).
    CANDIDATE_DIRS=("/data/ssl" "/data/certs")
    CERT_NAMES=(
        "conduit.crt" "conduit.pem" "conduit-fullchain.pem"
        "fullchain.pem" "cert.pem" "tls.crt"
    )
    KEY_NAMES=(
        "conduit.key" "conduit-key.pem"
        "privkey.pem" "key.pem" "tls.key"
    )

    for dir in "${CANDIDATE_DIRS[@]}"; do
        if [ -d "$dir" ]; then
            for c in "${CERT_NAMES[@]}"; do
                if [ -z "$CERT_FILE" ] && [ -f "$dir/$c" ] && [ -s "$dir/$c" ]; then
                    CERT_FILE="$dir/$c"
                    break
                fi
            done
            for k in "${KEY_NAMES[@]}"; do
                if [ -z "$KEY_FILE" ] && [ -f "$dir/$k" ] && [ -s "$dir/$k" ]; then
                    KEY_FILE="$dir/$k"
                    break
                fi
            done
        fi
        if [ -n "$CERT_FILE" ] && [ -n "$KEY_FILE" ]; then
            break
        fi
    done
fi

# Fallback: Dynamic wildcard scanning for any valid cert and key in candidate directories
if [ -z "$CERT_FILE" ] || [ -z "$KEY_FILE" ]; then
    CANDIDATE_DIRS=("/data/ssl" "/data/certs")
    for dir in "${CANDIDATE_DIRS[@]}"; do
        if [ -d "$dir" ]; then
            if [ -z "$CERT_FILE" ]; then
                for f in "$dir"/*.crt "$dir"/*.pem "$dir"/*.cer; do
                    if [ -f "$f" ] && grep -q "BEGIN CERTIFICATE" "$f" 2>/dev/null; then
                        CERT_FILE="$f"
                        break
                    fi
                done
            fi
            if [ -z "$KEY_FILE" ]; then
                for f in "$dir"/*.key "$dir"/*.pem; do
                    if [ -f "$f" ] && grep -q -- "PRIVATE KEY" "$f" 2>/dev/null; then
                        KEY_FILE="$f"
                        break
                    fi
                done
            fi
        fi
        if [ -n "$CERT_FILE" ] && [ -n "$KEY_FILE" ]; then
            break
        fi
    done
fi

# 4. Determine SSL Mode
USE_SSL=false
case "${CONDUIT_SSL_ENABLED,,}" in
    true|1|yes|on)
        if [ -n "$CERT_FILE" ] && [ -n "$KEY_FILE" ]; then
            USE_SSL=true
        elif [ "$CONDUIT_SSL_AUTO_GENERATE" = "true" ] || [ "$CONDUIT_SSL_AUTO_GENERATE" = "1" ]; then
            echo "[CONDUIT-SSL] CONDUIT_SSL_ENABLED=true but no cert found. Auto-generating self-signed certificate in /data/ssl/..."
            mkdir -p /data/ssl
            CERT_FILE="/data/ssl/conduit.crt"
            KEY_FILE="/data/ssl/conduit.key"
            # An IP address goes in the certificate as an IP entry, a name as a DNS entry.
            if [[ "$CONDUIT_HOSTNAME" =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]] || [[ "$CONDUIT_HOSTNAME" == *:* ]]; then
                HOST_SAN="IP:${CONDUIT_HOSTNAME}"
            else
                HOST_SAN="DNS:${CONDUIT_HOSTNAME}"
            fi
            (umask 077; openssl req -x509 -nodes -days 825 -newkey rsa:2048 \
                -keyout "$KEY_FILE" -out "$CERT_FILE" \
                -subj "/O=Conduit/CN=${CONDUIT_HOSTNAME}" \
                -addext "subjectAltName=${HOST_SAN},DNS:localhost,IP:127.0.0.1" 2>/dev/null)
            chmod 600 "$KEY_FILE"
            chmod 644 "$CERT_FILE"
            USE_SSL=true
            echo "[CONDUIT-SSL] Self-signed certificate generated successfully at $CERT_FILE."
        else
            echo "--------------------------------------------------------"
            echo "❌ [CONDUIT-SSL] ERROR: CONDUIT_SSL_ENABLED=true is set, but no valid SSL certificate or key was found!"
            echo "   Please place your certificate and private key in:"
            echo "   - Certificate: /data/ssl/conduit.crt (or fullchain.pem)"
            echo "   - Private Key: /data/ssl/conduit.key (or privkey.pem)"
            echo "   Or set CONDUIT_SSL_AUTO_GENERATE=true to create a self-signed cert."
            echo "--------------------------------------------------------"
            echo "[CONDUIT-SSL] Not starting: HTTPS was required, and serving plain HTTP instead would send passwords unencrypted."
            exit 1
        fi
        ;;
    false|0|no|off)
        echo "[CONDUIT-SSL] SSL explicitly disabled (CONDUIT_SSL_ENABLED=${CONDUIT_SSL_ENABLED})."
        USE_SSL=false
        ;;
    auto|*)
        if [ -n "$CERT_FILE" ] && [ -n "$KEY_FILE" ]; then
            echo "[CONDUIT-SSL] Valid SSL certificates found at ${CERT_FILE} and ${KEY_FILE}. Auto-enabling SSL mode."
            USE_SSL=true
        else
            echo "[CONDUIT-SSL] No SSL certificates detected in /data/ssl/. Running in standard HTTP mode."
            echo "[CONDUIT-SSL] (To enable SSL later, place conduit.crt and conduit.key in /data/ssl/ and restart)."
            USE_SSL=false
        fi
        ;;
esac

# Where HTTP→HTTPS redirects point. With CONDUIT_HOSTNAME set, always there; otherwise the
# requested host (nginx's \$host only allows host-name characters).
if [ "$CONDUIT_HOSTNAME" != "conduit.local" ] && [[ "$CONDUIT_HOSTNAME" =~ ^[A-Za-z0-9.-]+$ ]]; then
    REDIRECT_HOST="$CONDUIT_HOSTNAME"
else
    REDIRECT_HOST='$host'
fi

# 5. Generate Dynamic Nginx Configuration
NGINX_WORKERS="${CONDUIT_NGINX_WORKERS:-2}"
if [ "$NGINX_WORKERS" != "auto" ] && ! [[ "$NGINX_WORKERS" =~ ^[1-9][0-9]*$ ]]; then
    echo "[CONDUIT] Invalid CONDUIT_NGINX_WORKERS='${NGINX_WORKERS}', falling back to 2."
    NGINX_WORKERS=2
fi

mkdir -p /etc/nginx/conf.d /etc/nginx/sites-enabled /var/log/nginx /var/cache/nginx
rm -f /etc/nginx/conf.d/*.conf /etc/nginx/sites-enabled/* /etc/nginx/sites-available/*

cat << 'EOF' > /etc/nginx/nginx.conf
user www-data;
worker_processes __CONDUIT_NGINX_WORKERS__;
pid /run/nginx.pid;
# Logs go to the container's output (docker logs), not to files that grow inside the container.
error_log /dev/stderr warn;

events {
    worker_connections 1024;
    multi_accept on;
}

http {
    include /etc/nginx/mime.types;
    default_type application/octet-stream;

    log_format main '$remote_addr - $remote_user [$time_local] "$request" '
                    '$status $body_bytes_sent "$http_referer" '
                    '"$http_user_agent" "$http_x_forwarded_for" '
                    'rt=$request_time uct="$upstream_connect_time" uht="$upstream_header_time" urt="$upstream_response_time"';

    # Health checks (every 30 s) are left out of the access log.
    map $request_uri $conduit_loggable {
        ~^/api/health 0;
        default 1;
    }
    access_log /dev/stdout main if=$conduit_loggable;

    sendfile on;
    tcp_nopush on;
    tcp_nodelay on;
    keepalive_timeout 65;
    types_hash_max_size 2048;
    server_tokens off;

    # Gzip Compression
    gzip on;
    gzip_disable "msie6";
    gzip_vary on;
    gzip_proxied any;
    gzip_comp_level 6;
    gzip_types text/plain text/css text/xml application/json application/javascript application/rss+xml application/atom+xml image/svg+xml;

    # WebSocket Upgrade Mapping
    map $http_upgrade $connection_upgrade {
        default upgrade;
        '' close;
    }

    include /etc/nginx/conf.d/*.conf;
}
EOF
sed -i "s/__CONDUIT_NGINX_WORKERS__/${NGINX_WORKERS}/" /etc/nginx/nginx.conf

# Build Server Block
if [ "$USE_SSL" = "true" ]; then
    echo "[CONDUIT-NGINX] Configuring Nginx with SSL (Certificate: ${CERT_FILE}, Key: ${KEY_FILE}, Port: ${CONDUIT_HTTPS_PORT})..."

    # If HTTP port differs from HTTPS port
    if [ "$CONDUIT_HTTP_PORT" != "$CONDUIT_HTTPS_PORT" ]; then
        if [ "$CONDUIT_SSL_REDIRECT" = "true" ] || [ "$CONDUIT_SSL_REDIRECT" = "1" ]; then
            cat << EOF > /etc/nginx/conf.d/conduit_http_redirect.conf
server {
    listen ${CONDUIT_HTTP_PORT};
    listen [::]:${CONDUIT_HTTP_PORT};
    server_name _;

    location / {
        return 301 https://${REDIRECT_HOST}:${CONDUIT_HTTPS_PORT}\$request_uri;
    }
}
EOF
        else
            cat << EOF > /etc/nginx/conf.d/conduit_http_dual.conf
server {
    listen ${CONDUIT_HTTP_PORT};
    listen [::]:${CONDUIT_HTTP_PORT};
    server_name _;
    client_max_body_size ${CONDUIT_CLIENT_MAX_BODY_SIZE};

    location / {
        proxy_pass http://127.0.0.1:${CONDUIT_INTERNAL_PORT};
        proxy_http_version 1.1;
        proxy_set_header Host \$http_host;
        proxy_set_header X-Real-IP \$remote_addr;
        proxy_set_header X-Forwarded-For \$proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto \$scheme;
        proxy_set_header X-Forwarded-Host \$http_host;
        proxy_set_header X-Forwarded-Port \$server_port;
        proxy_set_header Upgrade \$http_upgrade;
        proxy_set_header Connection \$connection_upgrade;
        proxy_buffering off;
        proxy_read_timeout 3600s;
        proxy_send_timeout 3600s;
    }
}
EOF
        fi
    fi

    cat << EOF > /etc/nginx/conf.d/conduit_https.conf
server {
    listen ${CONDUIT_HTTPS_PORT} ssl http2;
    listen [::]:${CONDUIT_HTTPS_PORT} ssl http2;
    server_name _;
    client_max_body_size ${CONDUIT_CLIENT_MAX_BODY_SIZE};

    ssl_certificate ${CERT_FILE};
    ssl_certificate_key ${KEY_FILE};

    # Modern TLS Security
    ssl_protocols TLSv1.2 TLSv1.3;
    ssl_ciphers 'ECDHE-ECDSA-AES128-GCM-SHA256:ECDHE-RSA-AES128-GCM-SHA256:ECDHE-ECDSA-AES256-GCM-SHA384:ECDHE-RSA-AES256-GCM-SHA384:ECDHE-ECDSA-CHACHA20-POLY1305:ECDHE-RSA-CHACHA20-POLY1305';
    ssl_prefer_server_ciphers off;
    ssl_session_cache shared:CONDUIT_SSL:10m;
    ssl_session_timeout 1d;
    ssl_session_tickets off;

    # Conduit adds HSTS itself for HTTPS requests (it sees X-Forwarded-Proto).
    # Auto-redirect plain HTTP requests hitting the HTTPS port to HTTPS
    error_page 497 =301 https://${REDIRECT_HOST}:\$server_port\$request_uri;

    # Full Reverse Proxy Routing for Conduit (SPA, API, WebSockets, Metrics)
    location / {
        proxy_pass http://127.0.0.1:${CONDUIT_INTERNAL_PORT};
        proxy_http_version 1.1;
        proxy_set_header Host \$http_host;
        proxy_set_header X-Real-IP \$remote_addr;
        proxy_set_header X-Forwarded-For \$proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto https;
        proxy_set_header X-Forwarded-Host \$http_host;
        proxy_set_header X-Forwarded-Port \$server_port;
        proxy_set_header Upgrade \$http_upgrade;
        proxy_set_header Connection \$connection_upgrade;
        proxy_buffering off;
        proxy_read_timeout 3600s;
        proxy_send_timeout 3600s;
    }
}
EOF

else
    echo "[CONDUIT-NGINX] Configuring Nginx in HTTP mode (Port: ${CONDUIT_HTTP_PORT})..."

    cat << EOF > /etc/nginx/conf.d/conduit_http.conf
server {
    listen ${CONDUIT_HTTP_PORT};
    listen [::]:${CONDUIT_HTTP_PORT};
    server_name _;
    client_max_body_size ${CONDUIT_CLIENT_MAX_BODY_SIZE};

    # Full Reverse Proxy Routing for Conduit (SPA, API, WebSockets, Metrics)
    location / {
        proxy_pass http://127.0.0.1:${CONDUIT_INTERNAL_PORT};
        proxy_http_version 1.1;
        proxy_set_header Host \$http_host;
        proxy_set_header X-Real-IP \$remote_addr;
        proxy_set_header X-Forwarded-For \$proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto \$scheme;
        proxy_set_header X-Forwarded-Host \$http_host;
        proxy_set_header X-Forwarded-Port \$server_port;
        proxy_set_header Upgrade \$http_upgrade;
        proxy_set_header Connection \$connection_upgrade;
        proxy_buffering off;
        proxy_read_timeout 3600s;
        proxy_send_timeout 3600s;
    }
}
EOF
fi

# 6. Test Nginx Configuration
nginx -t

# 7. Start Conduit Backend (Internal Daemon)
echo "[CONDUIT-START] Launching Conduit backend binary on 127.0.0.1:${CONDUIT_INTERNAL_PORT} (HTTP)..."
export CONDUIT_BIND="127.0.0.1"
export CONDUIT_PORT="${CONDUIT_INTERNAL_PORT}"

# Nginx handles SSL termination externally, so the internal daemon runs in HTTP mode
unset CONDUIT_SSL_ENABLED CONDUIT_SSL_CERT CONDUIT_SSL_KEY

# Optional: run the daemon as another user (PUID/PGID), e.g. to match the owner of the
# media folders. Unset keeps the old behavior (root), so existing setups keep working.
RUN_AS=()
if [ -n "${PUID:-}" ]; then
    PGID="${PGID:-$PUID}"
    if ! [[ "$PUID" =~ ^[0-9]+$ && "$PGID" =~ ^[0-9]+$ ]]; then
        echo "[CONDUIT-START] PUID/PGID must be numbers." >&2
        exit 1
    fi
    chown -R "$PUID:$PGID" /data 2>/dev/null || echo "[CONDUIT-START] Warning: could not change the owner of /data."
    RUN_AS=(setpriv --reuid="$PUID" --regid="$PGID" --clear-groups --)
    echo "[CONDUIT-START] Running the daemon as ${PUID}:${PGID}."
fi

"${RUN_AS[@]}" /app/conduit --bind 127.0.0.1 --port "${CONDUIT_INTERNAL_PORT}" --ssl-enabled false &
CONDUIT_PID=$!

# Trap signals for graceful shutdown
cleanup() {
    echo "[CONDUIT-SHUTDOWN] Received termination signal. Shutting down gracefully..."
    kill -TERM "$CONDUIT_PID" 2>/dev/null || true
    nginx -s quit 2>/dev/null || true
    wait "$CONDUIT_PID" 2>/dev/null || true
    exit 0
}

trap cleanup SIGINT SIGTERM SIGHUP

# 8. Start Nginx Reverse Proxy in Foreground
echo "[CONDUIT-START] Nginx reverse proxy online. Ready for connections."
nginx -g 'daemon off;' &
NGINX_PID=$!

# Wait for either process to terminate. If one stops on its own (a crash), stop the other and
# exit with its code, so `docker ps` / restart policies see a failure instead of a clean exit.
STATUS=0
wait -n "$CONDUIT_PID" "$NGINX_PID" || STATUS=$?
if ! kill -0 "$CONDUIT_PID" 2>/dev/null; then
    echo "[CONDUIT-SHUTDOWN] Conduit stopped unexpectedly (exit ${STATUS})." >&2
else
    echo "[CONDUIT-SHUTDOWN] nginx stopped unexpectedly (exit ${STATUS})." >&2
fi
trap - SIGINT SIGTERM SIGHUP
kill -TERM "$CONDUIT_PID" 2>/dev/null || true
nginx -s quit 2>/dev/null || true
wait "$CONDUIT_PID" 2>/dev/null || true
[ "$STATUS" -eq 0 ] && STATUS=1
exit "$STATUS"
