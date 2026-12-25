#!/usr/bin/env bash
# Records a show with an interruption, a change of resolution and an SRS crash, and plays the replay with FFmpeg.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -x ../target/debug/livec-api ] || { echo "build first: bash deploy/check/rust.sh"; exit 1; }

P=livec-recording
export SRS_CANDIDATE='*' POSTGRES_PASSWORD=check LIVEC_DATABASE_URL=postgres://livec:check@postgres/livec LIVEC_HOOK_SECRET LIVEC_PLAYBACK_SECRET
export LIVEKIT_API_KEY=check LIVEKIT_API_SECRET=00000000000000000000000000000000 LIVEKIT_PUBLIC_URL=ws://none
TOKEN=
LIVEC_HOOK_SECRET=$(openssl rand -hex 24)
LIVEC_PLAYBACK_SECRET=$(openssl rand -hex 24)
COMPOSE=(docker compose -p "$P" -f compose.yml -f compose.core.yml -f compose.postgres.yml)
SRS_IMAGE=ossrs/srs:v7.0-r0
FFMPEG=/usr/local/srs/objs/ffmpeg/bin/ffmpeg
mkdir -p ../.tmp

cleanup() {
  docker rm -f "$P-obs" "$P-tools" >/dev/null 2>&1 || true
  "${COMPOSE[@]}" logs --no-color >../.tmp/m4-services.log 2>&1 || true
  "${COMPOSE[@]}" down -v -t 1 >/dev/null 2>&1 || true
}
trap cleanup EXIT
"${COMPOSE[@]}" up -d --quiet-pull srs replay >/dev/null 2>&1
docker run -d --label ai-agent=true --network "${P}_default" --name "$P-tools" --entrypoint sleep "$SRS_IMAGE" 300 >/dev/null

fail() { echo "FAIL $1"; exit 1; }
pass() { echo "PASS $1 [$SECONDS s]"; }
api() { docker run --rm --label ai-agent=true --network "${P}_default" curlimages/curl:8.17.0 -s --max-time 5 -X "$1" -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' ${3:+-d "$3"} "http://api:8080$2"; }
code() { docker run --rm --label ai-agent=true --network "${P}_default" curlimages/curl:8.17.0 -s -o /dev/null -w '%{http_code}' --max-time 5 "http://replay:8080$1"; }
files() { docker exec "$P-api-1" sh -c "ls /recordings/$1 2>/dev/null" || true; }
until_ok() { # until_ok <name> <seconds> <command>
  local end=$((SECONDS + $2))
  while [ "$SECONDS" -lt "$end" ]; do eval "$3" && { pass "$1"; return; }; sleep 0.5; done
  fail "$1"
}
status() { api GET "/api/rooms/$ROOM" | jq -r .room.status; }
obs() { # obs <size>
  docker rm -f "$P-obs" >/dev/null 2>&1 || true
  docker run -d --label ai-agent=true --network "${P}_default" --name "$P-obs" --entrypoint "$FFMPEG" "$SRS_IMAGE" \
    -loglevel error -re -f lavfi -i "testsrc=size=$1:rate=30" -f lavfi -i sine=sample_rate=48000 \
    -c:v libx264 -preset ultrafast -g 30 -c:a aac -f flv "rtmp://srs/live/$KEY" >/dev/null
}

until_ok "service started" 20 '[ "$(api GET /livez)" = ok ]'
TOKEN=$(api POST /api/session '{"username":"admin","password":"admin"}' | jq -r .token)
created=$(api POST /api/rooms '{"name":"check"}')
ROOM=$(jq -r .id <<<"$created"); KEY=$(jq -r .stream_key <<<"$created")
api POST "/api/rooms/$ROOM/broadcast" >/dev/null

obs 640x360; until_ok "live" 10 '[ "$(status)" = live ]'
sleep 5; docker rm -f "$P-obs" >/dev/null; until_ok "interrupted" 8 '[ "$(status)" = interrupted ]'
obs 1280x720; until_ok "live again with another resolution" 10 '[ "$(status)" = live ]'
sleep 4; docker kill "$P-srs-1" >/dev/null; docker start "$P-srs-1" >/dev/null
[[ "$(files "raw/$ROOM")" == *.tmp* ]] && pass "SRS crash leaves an unfinished file" || fail "files: $(files "raw/$ROOM")"
sleep 2; obs 640x360; until_ok "live after the crash" 15 '[ "$(status)" = live ]'
sleep 4; api DELETE "/api/rooms/$ROOM/broadcast"
# Makes the file look abandoned at once instead of after a minute
docker exec "$P-api-1" sh -c 'touch -d "2 minutes ago" "$(ls -tr /recordings/raw/*/*.tmp | head -1)"' 
[ "$(api GET "/api/rooms/$ROOM/recordings" | jq -r '.[0].url')" = null ] && pass "replay is announced while it is prepared" || fail "announcement"

until_ok "replay is ready" 30 'recording=$(api GET "/api/rooms/$ROOM/recordings" | jq -c ".[0]"); [ "$(jq -r .url <<<"$recording")" != null ]'
URL=$(jq -r .url <<<"$recording"); echo "duration $(jq -r .duration_ms <<<"$recording") ms"
playlist=$(docker run --rm --label ai-agent=true --network "${P}_default" curlimages/curl:8.17.0 -s "http://replay:8080$URL")
[ "$(grep -c DISCONTINUITY <<<"$playlist")" = 2 ] && pass "three parts are one replay" || fail "playlist: $playlist"
for part in 0 1 2; do
  file=$(grep -m1 "^$part-" <<<"$playlist")
  docker exec "$P-tools" "$FFMPEG" -v error -i "http://replay:8080${URL%index.m3u8}$file" -f null - || fail "part $part does not decode"
done
pass "every part decodes"
[ "$(code "${URL/index.m3u8/0-00000.ts}")" = 200 ] || fail "segment"
IFS=/ read -r _ _ id expires signature _ <<<"$URL"
[ "$(code "/replay/$id/$((expires + 1))/$signature/index.m3u8")" = 401 ] && pass "changed signature is refused" || fail "signature"
[ "$(code "/$id/index.m3u8")" = 401 ] && pass "unsigned path is refused" || fail "unsigned path"
[ "$(code "/replay/$id/$expires/$signature/../../../../ready/$id/index.m3u8")" != 200 ] || fail "path traversal"
[ -z "$(files "raw/$ROOM")" ] && pass "recorded files are gone" || fail "left: $(files "raw/$ROOM")"

api DELETE "/api/rooms/$ROOM" >/dev/null
until_ok "deleting the room removes the replay" 15 '[ "$(code "$URL")" = 404 ] && [ -z "$(files ready)" ]'
