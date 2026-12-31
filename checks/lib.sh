# Shared by the checks; source it from checks/*.sh. Changes to the root of the repository.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
OUT=$(mkdir -p .tmp && cd .tmp && pwd)
RUN=(docker run --label ai-agent=true)
# Update these by hand; the other images are in docker-compose.yml and the Dockerfile
PLAYWRIGHT=1.66.1
NODE_IMAGE=node:24-slim
CHROME_IMAGE=zzci/chrome
CURL_IMAGE=curlimages/curl:8.17.0
secret() { openssl rand -hex 24; }

# The image that docker-compose.yml or the Dockerfile name
image() { sed -nE "s#^( *image:|FROM) ($1:[^ ]+).*#\2#p" docker-compose.yml Dockerfile | grep -m1 .; }
SRS_IMAGE=$(image ossrs/srs)

# Starts a private copy of the services with an own database, at https://site.internal inside its network. Usage: start <project> <profiles> <service>...
start() {
  P=$1
  export COMPOSE_PROFILES=$2 LIVEC_VERSION=check LIVEC_DOMAIN=site.internal SRS_CANDIDATE='*' LIVEC_ADMIN_USERNAME=admin
  export POSTGRES_PASSWORD=check LIVEC_DATABASE_URL=postgres://livec:check@postgres/livec LIVEC_GRAFANA_PASSWORD=check
  LIVEC_HOOK_SECRET=$(secret) LIVEC_PLAYBACK_SECRET=$(secret) LIVEKIT_API_SECRET=$(secret) LIVEC_ADMIN_PASSWORD=$(secret)
  export LIVEC_HOOK_SECRET LIVEC_PLAYBACK_SECRET LIVEKIT_API_SECRET LIVEC_ADMIN_PASSWORD
  shift 2
  COMPOSE=(docker compose --env-file /dev/null -p "$P" -f "$OUT/$P.json")
  trap stop EXIT
  # Docker refuses more processors than its host has; LIVEC_CHECK_CPUS simulates a smaller host
  local cpus=${LIVEC_CHECK_CPUS:-$(docker info --format '{{.NCPU}}')}
  # No ports of this machine. Only what the checks start has the label. Egress refuses a composite that costs more processors
  # than it has; the default is 4. LiveKit does not know the * of SRS, and finds its own address without node_ip
  docker compose --env-file /dev/null -p "$P" -f docker-compose.yml config --format json | jq --argjson cpus "$cpus" '
    {"ai-agent": "true"} as $label
    | .services[] |= (del(.ports) | .labels = $label | if .cpus then .cpus = ([.cpus, $cpus] | min) else . end)
    | .volumes[] |= . + {labels: $label} | .networks[] |= . + {labels: $label}
    | .services |= with_entries(if .value.build then .value.image = "ai-agent/livec-\(.key)" | .value.build.labels = $label else . end)
    | .services.front.networks.default = {aliases: ["site.internal"]}
    | if .services.egress and $cpus < 4 then .services.egress.environment.EGRESS_CONFIG_BODY +=
      "\ncpu_cost:\n  room_composite_cpu_cost: \($cpus)\n" else . end
    | if .services.livekit then .services.livekit.environment.LIVEKIT_CONFIG |= sub("\n *node_ip:[^\n]*"; "") else . end' >"$OUT/$P.json"
  "${COMPOSE[@]}" build --quiet api front >/dev/null
  "${COMPOSE[@]}" up -d --quiet-pull "$@" >"$OUT/$P-start.log" 2>&1 || { tail -5 "$OUT/$P-start.log"; exit 1; }
  "${RUN[@]}" -d --network "${P}_default" --name "$P-tools" --entrypoint sleep "$CURL_IMAGE" 600 >/dev/null
}
stop() {
  docker rm -f "$P-tools" "$P-obs" "$P-chrome" "$P-chrome-hidden" "$P-chrome-away" "$P-chrome-driver" >/dev/null 2>&1 || true
  "${COMPOSE[@]}" logs --no-color >"$OUT/$P-services.log" 2>&1 || true
  "${COMPOSE[@]}" down -v -t 1 >/dev/null 2>&1 || true
}

fail() { echo "FAIL $1 [$SECONDS s]"; exit 1; }
pass() { echo "PASS $1 [$SECONDS s]"; }
until_ok() { # until_ok <name> <seconds> <command>
  local end=$((SECONDS + $2))
  while [ "$SECONDS" -lt "$end" ]; do eval "$3" && { pass "$1"; return; }; sleep 0.5; done
  fail "$1"
}

# Requests to the service, signed in as admin
COOKIE=
curl_in() { docker exec -i "$P-tools" curl -s --max-time 5 "$@"; }
api() { # api <method> <path> [body]; prints the body
  curl_in -X "$1" -H "Cookie: $COOKIE" -H 'Origin: http://api:8080' -H 'Content-Type: application/json' ${3:+-d "$3"} "http://api:8080$2"
}
api_code() { curl_in -o /dev/null -w '%{http_code}' -X "$1" -H "Cookie: $COOKIE" -H 'Origin: http://api:8080' "http://api:8080$2"; }
code() { curl_in -o /dev/null -w '%{http_code}' --max-time 2 --path-as-is "http://front:8080$1" || true; }
sign_in() {
  until_ok "service started" 20 '[ "$(api GET /livez)" = ok ]'
  COOKIE=$(curl_in -i -H 'Origin: http://api:8080' -H 'Content-Type: application/json' \
    -d "{\"username\":\"admin\",\"password\":\"$LIVEC_ADMIN_PASSWORD\"}" http://api:8080/api/session | sed -n 's/^set-cookie: \([^;]*\).*/\1/Ip')
  [ -n "$COOKIE" ] || fail "sign-in"
}
new_room() { # sets ROOM and KEY
  ROOM=$(api POST /api/rooms '{"name":"check","mode":"standard"}' | jq -r .id)
  KEY=$(api POST "/api/rooms/$ROOM/stream-key" | jq -r '.url | split("key=")[1]')
}
status() { api GET "/api/rooms/$ROOM" | jq -r .room.status; }
obs() { # obs <key> [size]; publishes like OBS
  docker rm -f "$P-obs" >/dev/null 2>&1 || true
  "${RUN[@]}" -d --network "${P}_default" --name "$P-obs" --entrypoint /usr/local/srs/objs/ffmpeg/bin/ffmpeg "$SRS_IMAGE" \
    -loglevel error -re -f lavfi -i "testsrc=size=${2:-640x360}:rate=30" -f lavfi -i sine=sample_rate=48000 \
    -c:v libx264 -preset ultrafast -bf 0 -g 30 -c:a aac -f flv "rtmp://srs/live/$ROOM?key=$1" >/dev/null
}

# Without these, Chrome slows down pages that are not in front
FULL_SPEED="--disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows"
start_chrome() { # start_chrome <name> [docker argument]...; CHROME_FLAGS replaces FULL_SPEED, and an empty FAKE_UI offers the real tabs for sharing
  local name=$1; shift
  "${RUN[@]}" -d --name "$name" "$@" --shm-size 1g --entrypoint google-chrome "$CHROME_IMAGE" \
    --headless=new --no-sandbox --remote-debugging-port=9222 --user-data-dir=/dev/shm/profile --lang=zh-CN --window-size=1280,800 \
    --use-fake-device-for-media-stream ${FAKE_UI---use-fake-ui-for-media-stream} --autoplay-policy=no-user-gesture-required ${OWN_CERTIFICATE:+--ignore-certificate-errors} \
    ${CHROME_FLAGS-$FULL_SPEED} about:blank >/dev/null
  for _ in $(seq 40); do docker logs "$name" 2>&1 | grep -q 'DevTools listening' && return; sleep 0.5; done
  echo "Chrome did not start"; exit 1
}
# Starts Chrome in the network of the private copy, and waits until that serves the web app. Usage: start_chrome_inside [docker argument]...
start_chrome_inside() {
  # Browsers allow cameras and the session cookie only over HTTPS
  # OWN_CERTIFICATE makes the browser accept one that no public authority signed
  export SITE=https://site.internal OWN_CERTIFICATE=1
  start_chrome "$P-chrome" --network "${P}_default" "$@"
  until_ok "site is up" 20 'curl_in -fk -o /dev/null https://site.internal/ && [ "$(api GET /livez)" = ok ]'
}
# Runs a script against a Chrome container. Usage: drive <chrome> <script> <seconds> [docker argument]...
drive() {
  local chrome=$1 script=$2 seconds=$3 modules=$OUT/check-modules; shift 3
  npm install --prefix "$modules" --no-save --silent "playwright-core@$PLAYWRIGHT"
  timeout -k 2 "$seconds" "${RUN[@]}" --rm --name "$chrome-driver" --network "container:$chrome" \
    -e SITE -e OWN_CERTIFICATE -e LIVEC_ADMIN_USERNAME -e LIVEC_ADMIN_PASSWORD "$@" -v "$OUT:/out" -v "$PWD/checks:/check:ro" \
    -v "$modules/node_modules:/node_modules:ro" "$NODE_IMAGE" node "/check/$script.mjs"
}
