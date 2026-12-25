#!/usr/bin/env bash
# Runs a co-host show with the web app in Chrome against real LiveKit, Egress and SRS servers, then removes everything.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -x ../target/debug/livec-api ] || { echo "build first: bash deploy/check/rust.sh"; exit 1; }
(cd ../web && bun run build >/dev/null)

P=livec-show
NODE=mcr.microsoft.com/playwright:v1.66.1-noble
secret() { openssl rand -hex 24; }
export SRS_CANDIDATE='*' POSTGRES_PASSWORD=check LIVEC_DATABASE_URL=postgres://livec:check@postgres/livec
export LIVEKIT_API_KEY=check LIVEKIT_PUBLIC_URL=ws://front:3000/livekit
LIVEC_HOOK_SECRET=$(secret) LIVEC_PLAYBACK_SECRET=$(secret) LIVEKIT_API_SECRET=$(secret)
export LIVEC_HOOK_SECRET LIVEC_PLAYBACK_SECRET LIVEKIT_API_SECRET
COMPOSE=(docker compose -p "$P" -f compose.yml -f compose.core.yml -f compose.postgres.yml -f compose.cohost.yml)
RUN=(docker run --label ai-agent=true --network "${P}_default")
OUT=$(mkdir -p ../.tmp && cd ../.tmp && pwd)
TMP=$OUT/show-$$

cleanup() {
  docker rm -f "$P-front" "$P-chrome" "$P-driver" >/dev/null 2>&1 || true
  "${COMPOSE[@]}" logs --no-color >"$OUT/show-services.log" 2>&1 || true
  "${COMPOSE[@]}" down -v -t 1 >/dev/null 2>&1 || true
  rm -rf "$TMP"
}
trap cleanup EXIT
mkdir -p "$TMP"
npm install --prefix "$TMP" --no-save --silent playwright-core@1.66.1
cp check/m3-cohost.mjs ../web/node_modules/livekit-client/dist/livekit-client.umd.js "$TMP/"

"${COMPOSE[@]}" up -d srs api livekit egress >/dev/null 2>&1
"${RUN[@]}" -d --name "$P-front" --network-alias front -v "$PWD:/app/deploy:ro" -v "$PWD/../web/dist:/app/web/dist:ro" -e PORT=3000 \
  -e API_URL=http://api:8080 -e SRS_URL=http://srs:19850 -e LIVEKIT_URL=http://livekit:7880 oven/bun:1.4.4-alpine bun /app/deploy/dev/server.js >/dev/null
"${RUN[@]}" -d --name "$P-chrome" --shm-size 1g --entrypoint google-chrome zzci/chrome:latest \
  --headless=new --no-sandbox --remote-debugging-port=9222 --user-data-dir=/dev/shm/profile --lang=zh-CN --window-size=1280,800 \
  --use-fake-device-for-media-stream --use-fake-ui-for-media-stream --autoplay-policy=no-user-gesture-required --unsafely-treat-insecure-origin-as-secure=http://front:3000 \
  --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows about:blank >/dev/null
for i in $(seq 40); do docker logs "$P-chrome" 2>&1 | grep -q 'DevTools listening' && break; sleep 0.5; done

# The driver asks for a crash of the composite or the service by creating a file
mkdir "$TMP/signal"
timeout -k 2 110 docker run --rm --label ai-agent=true --name "$P-driver" --network "container:$P-chrome" \
  -v "$TMP:$TMP:ro" -v "$TMP/signal:/signal" -v "$OUT:/out" -w "$TMP" "$NODE" node m3-cohost.mjs &
driver=$!
while kill -0 "$driver" 2>/dev/null; do
  if [ -e "$TMP/signal/crash" ]; then rm "$TMP/signal/crash"; docker restart -t 0 "$P-egress-1" >/dev/null; fi
  if [ -e "$TMP/signal/api" ]; then rm "$TMP/signal/api"; docker restart -t 0 "$P-api-1" >/dev/null; fi
  sleep 0.5
done
wait "$driver"
