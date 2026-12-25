#!/usr/bin/env bash
# Runs the core flow against a real SRS, PostgreSQL and FFmpeg publisher, then removes everything.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -x ../target/debug/livec-api ] || { echo "build first: bash deploy/check/rust.sh"; exit 1; }

P=livec-core
export SRS_CANDIDATE='*' POSTGRES_PASSWORD=check LIVEC_DATABASE_URL=postgres://livec:check@postgres/livec LIVEC_HOOK_SECRET LIVEC_PLAYBACK_SECRET
# LiveKit does not run here; standard rooms must work without it
export LIVEKIT_API_KEY=check LIVEKIT_API_SECRET=00000000000000000000000000000000 LIVEKIT_PUBLIC_URL=ws://none
TOKEN=
LIVEC_HOOK_SECRET=$(openssl rand -hex 24)
LIVEC_PLAYBACK_SECRET=$(openssl rand -hex 24)
COMPOSE=(docker compose -p "$P" -f compose.yml -f compose.core.yml -f compose.postgres.yml)
mkdir -p ../.tmp

cleanup() {
  docker rm -f "$P-obs" >/dev/null 2>&1 || true
  "${COMPOSE[@]}" logs --no-color >../.tmp/m2-services.log 2>&1 || true
  "${COMPOSE[@]}" down -v -t 1 >/dev/null 2>&1 || true
}
trap cleanup EXIT
"${COMPOSE[@]}" up -d srs >/dev/null 2>&1

# Runs curl inside the test network and prints the body and status
request() { docker exec "$P-tools" curl -s -o - -w '\n%{http_code}' --max-time 3 "$@" || true; }
docker run -d --rm --label ai-agent=true --network "${P}_default" --name "$P-tools" nginx:1.30.9 >/dev/null
trap 'docker rm -f "$P-tools" >/dev/null 2>&1 || true; cleanup' EXIT

fail() { echo "FAIL $1"; exit 1; }
pass() { echo "PASS $1"; }
api() { request -X "$1" -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' ${3:+-d "$3"} "http://api:8080$2"; }
body() { sed '$d'; }
status() { api GET "/api/rooms/$ROOM" | body | jq -r .room.status; }
expect() { # expect <name> <status> <seconds>
  local s
  for _ in $(seq $(($3 * 2))); do s=$(status) || true; [ "$s" = "$2" ] && { pass "$1"; return; }; sleep 0.5; done
  fail "$1: status is $s"
}
obs() { # obs <stream key>
  docker rm -f "$P-obs" >/dev/null 2>&1 || true
  docker run -d --label ai-agent=true --network "${P}_default" --name "$P-obs" --entrypoint /usr/local/srs/objs/ffmpeg/bin/ffmpeg \
    ossrs/srs:v7.0-r0 -loglevel error -re -f lavfi -i testsrc=size=640x360:rate=30 -f lavfi -i sine=sample_rate=48000 \
    -c:v libx264 -preset ultrafast -bf 0 -g 30 -c:a aac -f flv "rtmp://srs/live/$1" >/dev/null
}
rejected() { [ "$(timeout 10 docker wait "$P-obs")" != 0 ]; }

for _ in $(seq 40); do [ "$(request http://api:8080/livez | tail -1)" = 200 ] && break; sleep 0.5; done
TOKEN=$(api POST /api/session '{"username":"admin","password":"admin"}' | body | jq -r .token)
created=$(api POST /api/rooms '{"name":"check"}' | body)
ROOM=$(jq -r .id <<<"$created"); KEY=$(jq -r .stream_key <<<"$created")

obs "$KEY"; rejected && pass "publishing without a broadcast is rejected" || fail "publishing without a broadcast"
[ "$(api POST "/api/rooms/$ROOM/broadcast" | tail -1)" = 201 ] || fail "create broadcast"
[ "$(api POST "/api/rooms/$ROOM/broadcast" | tail -1)" = 409 ] && pass "second active broadcast is refused" || fail "second broadcast"
obs "$ROOM?key=wrong"; rejected && pass "wrong key is rejected" || fail "wrong key"

obs "$KEY"; expect "goes live" live 6
playback=$(api GET "/api/rooms/$ROOM" | body)
sleep 3
for kind in flv hls; do
  url=http://srs:19850$(jq -r ".playback.$kind" <<<"$playback")
  code=$(docker exec "$P-tools" curl -s -o /dev/null -w '%{http_code}' --max-time 2 "$url" || true)
  [ "$code" = 200 ] || fail "signed $kind: $code"
  code=$(docker exec "$P-tools" curl -s -o /dev/null -w '%{http_code}' --max-time 2 "${url%%\?*}" || true)
  [ "$code" = 401 ] || fail "unsigned $kind: $code"
  pass "$kind needs a signed URL"
done

docker rm -f "$P-obs" >/dev/null; expect "lost publisher interrupts" interrupted 5
obs "$KEY"; expect "returning publisher resumes" live 6

docker stop -t 1 "$P-api-1" >/dev/null; docker rm -f "$P-obs" >/dev/null; sleep 1; docker start "$P-api-1" >/dev/null
expect "missed callback is repaired" interrupted 10

docker stop -t 1 "$P-srs-1" >/dev/null; sleep 34
[ "$(status)" = interrupted ] && pass "SRS outage longer than the grace period ends nothing" || fail "SRS outage: $(status)"
docker start "$P-srs-1" >/dev/null; sleep 2; obs "$KEY"; expect "resumes after the outage" live 10

[ "$(api DELETE "/api/rooms/$ROOM/broadcast" | tail -1)" = 204 ] || fail "end broadcast"
rejected && pass "ending disconnects the publisher" || fail "publisher still connected"
[ "$(status)" = ended ] && pass "broadcast stays ended" || fail "status after ending: $(status)"
obs "$KEY"; rejected && pass "publisher cannot return" || fail "publisher returned"
