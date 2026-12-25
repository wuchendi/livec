#!/usr/bin/env bash
# Starts a private co-host stage, checks every M1b media path, then removes it.
set -euo pipefail
cd "$(dirname "$0")/.."

CHROME=zzci/chrome:latest
NODE=mcr.microsoft.com/playwright:v1.66.1-noble
NET=livec-stage_default
export SRS_CANDIDATE='*' LIVEKIT_API_KEY=check LIVEKIT_API_SECRET
LIVEKIT_API_SECRET=$(openssl rand -hex 24)
COMPOSE=(docker compose -p livec-stage -f compose.yml -f compose.cohost.yml)
RUN=(docker run --label ai-agent=true)
mkdir -p ../.tmp
OUT=$(cd ../.tmp && pwd)
TMP=$OUT/m1b-$$

cleanup() {
  docker rm -f livec-stage-chrome livec-stage-rtmp livec-stage-driver >/dev/null 2>&1 || true
  "${COMPOSE[@]}" logs --no-color >"$OUT/m1b-services.log" 2>&1 || true
  "${COMPOSE[@]}" down -t 1 >/dev/null 2>&1 || true
  rm -rf "$TMP"
}
trap cleanup EXIT
mkdir -p "$TMP" "$OUT/m1b"

npm install --prefix "$TMP" --no-save --silent playwright-core@1.66.1 livekit-server-sdk@2.21.0
cp check/m1b*.mjs "$TMP/"
"${COMPOSE[@]}" up -d srs redis livekit ingress egress
"${RUN[@]}" -d --name livec-stage-chrome --network "$NET" --shm-size 1g --entrypoint google-chrome "$CHROME" \
  --headless=new --no-sandbox --remote-debugging-port=9222 --user-data-dir=/tmp/profile \
  --autoplay-policy=no-user-gesture-required --unsafely-treat-insecure-origin-as-secure=http://srs:19850 \
  --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows \
  about:blank >/dev/null
for i in $(seq 40); do
  docker logs livec-stage-chrome 2>&1 | grep -q 'DevTools listening' && break
  if [ "$i" = 40 ]; then docker logs livec-stage-chrome 2>&1 | tail -20; exit 1; fi
  sleep 0.5
done

node_run() {
  "${RUN[@]}" --rm --name livec-stage-driver --network container:livec-stage-chrome -e LIVEKIT_API_KEY -e LIVEKIT_API_SECRET \
    -v "$TMP:$TMP:ro" -v "$OUT/m1b:/out" -w "$TMP" "$NODE" node "$1"
}
for i in 1 2 3 4 5; do rtmp=$(node_run m1b-ingress.mjs 2>"$TMP/ingress.err") && break; sleep 1; done
[ -n "$rtmp" ] || { cat "$TMP/ingress.err"; exit 1; }
"${RUN[@]}" -d --name livec-stage-rtmp --network "$NET" -e RTMP_URL="$rtmp" -v "$PWD/srs/clock-source.sh:/clock-source.sh:ro" \
  --entrypoint bash ossrs/srs:v7.0-r0 /clock-source.sh >/dev/null

code=0
timeout -k 2 75 bash -c "$(declare -p RUN TMP OUT NODE); $(declare -f node_run); node_run m1b.mjs" &
driver=$!
sleep 14
for i in 1 2 3; do
  docker stats --no-stream --format '{{.Name}} {{.CPUPerc}} {{.MemUsage}}' livec-stage-{egress,ingress,livekit,srs}-1 livec-stage-chrome
done
echo "== codecs composite"
timeout -k 2 20 "${RUN[@]}" --rm --network "$NET" --entrypoint /ffprobe mwader/static-ffmpeg:latest -v error -rw_timeout 10000000 \
  -show_entries stream=codec_name,profile,width,height,has_b_frames,sample_rate -of compact=p=0 http://srs:19850/live/stage.flv || code=1
wait "$driver" || code=1
exit "$code"
