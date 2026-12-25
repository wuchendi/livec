#!/usr/bin/env bash
# Starts the test environment, checks every M1a media path, then removes it.
set -euo pipefail
cd "$(dirname "$0")/.."

CHROME=zzci/chrome:latest
NODE=mcr.microsoft.com/playwright:v1.66.1-noble
NET=livec-check_default
export SRS_CANDIDATE='*'
COMPOSE=(docker compose -p livec-check)
TMP=$PWD/../.tmp/m1a-$$
RUN=(docker run --label ai-agent=true)

cleanup() {
  docker rm -f livec-test-chrome >/dev/null 2>&1 || true
  "${COMPOSE[@]}" logs srs >"$TMP/../m1a-srs.log" 2>&1 || true
  "${COMPOSE[@]}" down -t 1 >/dev/null 2>&1 || true
  rm -rf "$TMP"
}
trap cleanup EXIT
mkdir -p "$TMP"
TMP=$(cd "$TMP" && pwd)

npm install --prefix "$TMP" --no-save --silent playwright-core@1.66.1
cp check/m1a.mjs "$TMP/"
"${COMPOSE[@]}" up -d --wait

"${RUN[@]}" -d --name livec-test-chrome --network "$NET" --shm-size 1g --entrypoint google-chrome "$CHROME" \
  --headless=new --no-sandbox --remote-debugging-port=9222 --user-data-dir=/tmp/profile \
  --autoplay-policy=no-user-gesture-required --unsafely-treat-insecure-origin-as-secure=http://srs:19850 \
  --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows \
  about:blank >/dev/null

for i in $(seq 40); do
  docker logs livec-test-chrome 2>&1 | grep -q 'DevTools listening' && break
  if [ "$i" = 40 ]; then docker logs livec-test-chrome 2>&1 | tail -20; exit 1; fi
  sleep 0.5
done

probe() {
  timeout -k 2 20 "${RUN[@]}" --rm --network "$NET" --entrypoint /ffprobe mwader/static-ffmpeg:latest -v error \
    -rw_timeout 10000000 -show_entries stream=codec_name,profile,width,height,sample_rate -of compact=p=0 \
    "http://srs:19850/live/$1" >"$TMP/$1.txt" 2>&1
}

timeout -k 2 80 "${RUN[@]}" --rm --network container:livec-test-chrome -v "$TMP:$TMP:ro" -w "$TMP" "$NODE" node m1a.mjs &
browser=$!
sleep 15

code=0
declare -A probes
for name in {rtmp,whip}.{flv,m3u8}; do probe "$name" & probes[$name]=$!; done
for name in "${!probes[@]}"; do
  wait "${probes[$name]}" || code=1
  echo "== codecs $name"; cat "$TMP/$name.txt"
  grep -q codec_name=h264 "$TMP/$name.txt" && grep -q codec_name=aac "$TMP/$name.txt" || code=1
done
wait "$browser" || code=1
"${COMPOSE[@]}" logs source | tail -5
exit "$code"
