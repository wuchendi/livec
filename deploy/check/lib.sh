# Shared by the checks; source it from deploy/check/*.sh. Changes to the deploy directory.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
OUT=$(mkdir -p ../.tmp && cd ../.tmp && pwd)
RUN=(docker run --label ai-agent=true)
# Update these by hand; the other images are in the Compose files and the Dockerfile
PLAYWRIGHT=1.66.1
PLAYWRIGHT_IMAGE=mcr.microsoft.com/playwright:v$PLAYWRIGHT-noble@sha256:6e51ecafc37cbc4a35e851b5610767561f89e7f0de7d2e91032b74a24f854199
CHROME_IMAGE=zzci/chrome@sha256:04fd57bfaecc774fcef6c30b9226ca911164de0df204a447b5802838c2ca2e23
CURL_IMAGE=curlimages/curl:8.17.0@sha256:935d9100e9ba842cdb060de42472c7ca90cfe9a7c96e4dacb55e79e560b3ff40
SRS_IMAGE=$(bash image.sh ossrs/srs)
secret() { openssl rand -hex 24; }

# Starts a private copy of the services with an own database. Usage: start <project> <compose file>... -- <service>...
start() {
  [ -e ../web/dist/index.html ] || { echo "build first: cd web && bun run build"; exit 1; }
  P=$1; shift
  COMPOSE=(docker compose -p "$P" -f compose.yml -f compose.postgres.yml)
  while [ "$1" != -- ]; do COMPOSE+=(-f "$1"); shift; done; shift
  export SRS_CANDIDATE='*' POSTGRES_PASSWORD=check LIVEC_DATABASE_URL=postgres://livec:check@postgres/livec
  export LIVEKIT_API_KEY=check LIVEKIT_PUBLIC_URL=wss://site/livekit LIVEC_ADMIN_USERNAME=admin
  LIVEC_HOOK_SECRET=$(secret) LIVEC_PLAYBACK_SECRET=$(secret) LIVEKIT_API_SECRET=$(secret) LIVEC_ADMIN_PASSWORD=$(secret)
  export LIVEC_HOOK_SECRET LIVEC_PLAYBACK_SECRET LIVEKIT_API_SECRET LIVEC_ADMIN_PASSWORD
  trap stop EXIT
  # Docker refuses more processors than its host has; LIVEC_CHECK_CPUS simulates a smaller host
  local cpus=${LIVEC_CHECK_CPUS:-$(docker info --format '{{.NCPU}}')}
  # Only what the checks start has the label. Egress refuses a composite that costs more processors than it has; the default is 4
  "${COMPOSE[@]}" config --format json | jq --argjson cpus "$cpus" '{labels: {"ai-agent": "true"}} as $label
    | .services.egress.environment.EGRESS_CONFIG_BODY as $egress
    | {services: (.services | map_values($label + if .cpus then {cpus: ([.cpus, $cpus] | min)} else {} end)),
      volumes: (.volumes | map_values($label)), networks: (.networks | map_values($label))}
    | if $egress and $cpus < 4 then .services.egress.environment.EGRESS_CONFIG_BODY =
      $egress + "\ncpu_cost:\n  room_composite_cpu_cost: \($cpus)\n" else . end' >"$OUT/$P-check.json"
  COMPOSE+=(-f "$OUT/$P-check.json")
  "${COMPOSE[@]}" build --quiet api >/dev/null
  "${COMPOSE[@]}" up -d --quiet-pull "$@" >"$OUT/$P-start.log" 2>&1 || { tail -5 "$OUT/$P-start.log"; exit 1; }
  "${RUN[@]}" -d --network "${P}_default" --name "$P-tools" --entrypoint sleep "$CURL_IMAGE" 600 >/dev/null
}
stop() {
  docker rm -f "$P-tools" "$P-obs" "$P-site" "$P-chrome" "$P-chrome-driver" >/dev/null 2>&1 || true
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

start_chrome() { # start_chrome <name> [docker argument]...
  local name=$1; shift
  "${RUN[@]}" -d --name "$name" "$@" --shm-size 1g --entrypoint google-chrome "$CHROME_IMAGE" \
    --headless=new --no-sandbox --remote-debugging-port=9222 --user-data-dir=/dev/shm/profile --lang=zh-CN --window-size=1280,800 \
    --use-fake-device-for-media-stream --use-fake-ui-for-media-stream --autoplay-policy=no-user-gesture-required --ignore-certificate-errors \
    --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows about:blank >/dev/null
  for _ in $(seq 40); do docker logs "$name" 2>&1 | grep -q 'DevTools listening' && return; sleep 0.5; done
  echo "Chrome did not start"; exit 1
}
# Runs a script against a Chrome container. Usage: drive <chrome> <script> <seconds> [docker argument]...
drive() {
  local chrome=$1 script=$2 seconds=$3 modules=$OUT/check-modules; shift 3
  npm install --prefix "$modules" --no-save --silent "playwright-core@$PLAYWRIGHT"
  timeout -k 2 "$seconds" "${RUN[@]}" --rm --name "$chrome-driver" --network "container:$chrome" \
    -e SITE -e LIVEC_ADMIN_USERNAME -e LIVEC_ADMIN_PASSWORD "$@" -v "$OUT:/out" -v "$PWD/check:/check:ro" \
    -v "$modules/node_modules:/node_modules:ro" "$PLAYWRIGHT_IMAGE" node "/check/$script.mjs"
}
