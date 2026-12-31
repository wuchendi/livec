#!/usr/bin/env bash
# Runs the core flow against a real SRS, PostgreSQL and FFmpeg publisher, then removes everything.
source "$(dirname "$0")/lib.sh"
# LiveKit does not run here; standard rooms must work without it
start livec-core database srs front

expect() { until_ok "$1" "$3" "[ \"\$(status)\" = $2 ]"; } # expect <name> <status> <seconds>
rejected() { [ "$(timeout 10 docker wait "$P-obs")" != 0 ]; }

sign_in
until_ok "every service is healthy" 15 '[ "$("${COMPOSE[@]}" ps --format "{{.Health}}" | sort -u)" = healthy ]'
# Like a proxy that ends HTTPS; the client itself claims the other addresses
curl_in -o /dev/null -H 'Origin: http://front:8080' -H 'Content-Type: application/json' -H 'X-Real-IP: 192.0.2.66' \
  -H 'X-Forwarded-For: 192.0.2.66, 203.0.113.7, 127.0.0.1' -d '{"username":"admin","password":"wrong"}' http://front:8080/api/session
entry=$(api GET '/api/audit?kind=session&search=admin' | jq -r '.items[] | select(.action == "session.refuse") | .ip')
[ "$entry" = 203.0.113.7 ] && pass "the log has the real address of a client" || fail "address: $entry"

# Before anything is published over RTMP, because SRS refuses WebRTC players of such a stream without asking the service
new_room
offer='v=0
o=- 1 1 IN IP4 0.0.0.0
s=-
t=0 0
a=group:BUNDLE 0
m=video 9 UDP/TLS/RTP/SAVPF 106
c=IN IP4 0.0.0.0
a=ice-ufrag:abcd
a=ice-pwd:abcdefghijklmnopqrstuvwx
a=fingerprint:sha-256 AB:AB
a=setup:actpass
a=mid:0
a=recvonly
a=rtcp-mux
a=rtpmap:106 H264/90000
a=fmtp:106 packetization-mode=1;profile-level-id=42e01f'
rtc() { curl_in -o /dev/null -w '%{http_code}' -X "$1" --data-binary "${3:-$offer}" "http://front:8080$2" || true; } # rtc <method> <path> [body]
whep=$(api GET "/api/rooms/$ROOM" | jq -r .playback.whep) unsigned="app=live&stream=$ROOM"
[ "$(rtc POST "$whep")" = 201 ] && pass "WHEP accepts a signed address" || fail "signed WHEP: $(rtc POST "$whep")"
for path in "/rtc/v1/whep/?$unsigned" "/rtc/v1/whep/?$unsigned&action=publish" "/rtc/v1/whip/?$unsigned&action=play" "${whep/sig=/sig=00}" \
  "${whep/exp=/exp=9}" "${whep/app=live/app=other}" "$whep&vhost=other" "$whep&stream=$(cat /proc/sys/kernel/random/uuid)" "$whep&stream=$ROOM" "$whep&exp=9999999999" "$whep&sig=00"; do
  result=$(rtc POST "$path"); [ "$result" = 401 ] || fail "${path%%sig=*}: $result"
done
pass "WHEP refuses every address that is not signed"
for method in GET PUT PATCH DELETE OPTIONS; do [ "$(rtc $method "$whep")" = 404 ] || fail "$method for WHEP: $(rtc $method "$whep")"; done
for path in play publish whip-play whep/x; do [ "$(rtc POST "/rtc/v1/$path/?$unsigned")" = 404 ] || fail "/rtc/v1/$path/ is open"; done
for path in whep whip; do [ "$(rtc POST "/rtc/v1/$path/?$unsigned" "$(printf %070000d 0)")" = 413 ] || fail "a large body for $path"; done
for path in clients%2f..%2f..%2f..%2flive%2f versions/%2e%2e/%2e%2e/%2e%2e/live/; do
  [ "$(code "/api/v1/$path$ROOM.flv")" = 401 ] || fail "an encoded path opens the management API"
done
pass "only POST at WHEP is open, and nothing else of SRS"

new_room
[ "$(api GET /api/me | jq .cohost)" = false ] || fail "co-hosting is offered"
refused() { [ "$(api "$1" "$2" '{"name":"check","mode":"cohost"}' | jq -r .error)" = mode_unavailable ]; }
refused POST /api/rooms && refused PATCH "/api/rooms/$ROOM" && pass "co-hosting is refused without its services" || fail "co-hosting without its services"
[ "$(curl_in -o /dev/null -w '%{http_code}' -X POST -H "Cookie: $COOKIE" "http://api:8080/api/rooms/$ROOM/broadcast")" = 403 ] \
  && pass "a change without an origin is refused" || fail "request without an origin"
obs "$KEY"; rejected && pass "publishing without a broadcast is rejected" || fail "publishing without a broadcast"
[ "$(api_code POST "/api/rooms/$ROOM/broadcast")" = 201 ] || fail "create broadcast"
[ "$(api_code POST "/api/rooms/$ROOM/broadcast")" = 409 ] && pass "second active broadcast is refused" || fail "second broadcast"
# The key of a composite is only there for the log
COMPOSITE=$(secret)
obs "wrong&composite=$COMPOSITE"; rejected && pass "wrong key is rejected" || fail "wrong key"

obs "$KEY"; expect "goes live" live 6
# Somebody to count; long enough for two looks
docker exec "$P-tools" curl -sN --max-time 12 "http://api:8080/api/rooms/$ROOM/messages?visitor=$(cat /proc/sys/kernel/random/uuid)" >/dev/null &
playback=$(api GET "/api/rooms/$ROOM")
flv=$(jq -r .playback.flv <<<"$playback") hls=$(jq -r .playback.hls <<<"$playback")
sleep 3
[ "$(code "$flv")" = 200 ] || fail "signed FLV: $(code "$flv")"
[ "$(code "${flv%%\?*}")" = 401 ] && pass "FLV needs a signed address" || fail "unsigned FLV: $(code "${flv%%\?*}")"
playlist=$(curl_in "http://front:8080$hls")
segment=$(grep -m1 '^[0-9]*\.ts$' <<<"$playlist") || fail "playlist: $playlist"
[ "$(code "${hls/index.m3u8/$segment}")" = 200 ] && pass "HLS plays" || fail "segment: $(code "${hls/index.m3u8/$segment}")"
IFS=/ read -r _ _ _ expires signature _ <<<"$hls"
for path in "/live/$ROOM/$((expires + 1))/$signature/$segment" "/live/$(cat /proc/sys/kernel/random/uuid)/$expires/$signature/$segment" \
  "/live/$ROOM/$segment" "/live/$ROOM/index.m3u8" "/live/$ROOM/$expires/$signature/..%2f..%2findex.m3u8" "/rtc/v1/whep/" "/livekit/twirp/x"; do
  result=$(code "$path"); [[ $result = 40[14] ]] || fail "$path: $result"
done
pass "HLS files need a signature, and the media APIs are hidden"

# Somebody read the list; then the first picture comes within seconds
cover() { api GET /api/rooms | jq -r --arg room "$ROOM" '.[] | select(.id == $room) | .cover // empty'; }
cover >/dev/null
until_ok "a live room gets a picture" 8 'address=$(cover); [ -n "$address" ]'
stranger() { curl_in -o /dev/null -w '%{http_code}' "http://front:8080$address"; }
size=$(curl_in "http://front:8080$address" | docker exec -i "$P-api-1" ffmpeg -f mjpeg -i - -f null - 2>&1 | grep -m1 -oE 'mjpeg.* 480x270' || true)
[ -n "$size" ] && pass "everybody in an open room gets the JPEG" || fail "picture: $(stranger)"
api PATCH "/api/rooms/$ROOM" '{"access":"private"}'
[ "$(stranger)" = 403 ] && [ "$(api_code GET "$address")" = 200 ] && pass "a stranger gets no picture of a private room" || fail "picture of a private room: $(stranger)"
api PATCH "/api/rooms/$ROOM" '{"access":"open"}'

curl_in http://api:8081/metrics | grep -qx 'livec_broadcasts{status="live"} 1' && pass "the service is measured" || fail "metrics"
background='^livec_(reconcile_success_timestamp_seconds|recorder_success_timestamp_seconds|replay_failures_total|replays_waiting|recordings_free_bytes) [0-9]+$'
until_ok "background work is measured" 15 '[ "$(curl_in http://api:8081/metrics | grep -cE "$background")" = 5 ]'
# The room of the WHEP player above counts too until its session ends after 30 s
curl_in http://srs:9972/metrics | grep -q '^srs_streams.* [12]$' && pass "SRS is measured" || fail "metrics of SRS"

# Through the front as a guest, whose cookie is in PASS
as_guest() { curl_in -o /dev/null -w '%{http_code}' --max-time 2 -H "Cookie: $PASS" "http://front:8080$1" || true; }
enter() { # enter <password>; sets PASS
  PASS=$(curl_in -i -H 'Origin: http://front:8080' -H 'Content-Type: application/json' -d "{\"password\":\"$1\"}" \
    "http://front:8080/api/rooms/$ROOM/entry" | sed -n 's/^set-cookie: \([^;]*\).*/\1/Ip')
}
ROOM_PASSWORD=$(secret) NEW_ROOM_PASSWORD=$(secret) PASS=
set_password() { api PATCH "/api/rooms/$ROOM" "{\"access\":\"password\",\"password\":\"$1\"}"; }
set_password "$ROOM_PASSWORD"
[ "$(as_guest "/api/rooms/$ROOM")$(as_guest "$hls")" = 403403 ] && pass "a room with a password refuses a guest" || fail "guest in a room with a password"
enter "$ROOM_PASSWORD"; [ -n "$PASS" ] || fail "no pass for the right password"
guest_flv=$(curl_in -H "Cookie: $PASS" "http://front:8080/api/rooms/$ROOM" | jq -r .playback.flv)
[ "$(as_guest "$hls")" = 200 ] && pass "the password opens the room and its HLS files" || fail "HLS with a pass: $(as_guest "$hls")"
docker exec "$P-tools" sh -c "curl -sN --max-time 40 -o /tmp/guest.flv 'http://front:8080$guest_flv'" &
player=$!
until_ok "FLV plays with the pass" 5 '[ "$(docker exec "$P-tools" sh -c "wc -c </tmp/guest.flv" 2>/dev/null || echo 0)" -gt 20000 ]'
# Longer than a round, which must leave the player alone
sleep 6; kill -0 "$player" 2>/dev/null && pass "a player with access goes on" || fail "a player with access was disconnected"
set_password "$NEW_ROOM_PASSWORD"; changed=$SECONDS
until_ok "a new password ends the running FLV" 5 '! kill -0 "$player" 2>/dev/null'
echo "FLV ended after $((SECONDS - changed)) s"
[ "$(as_guest "/api/rooms/$ROOM")$(as_guest "$hls")" = 403403 ] && pass "the old pass opens nothing" || fail "the old pass still works"
[ "$(as_guest "$guest_flv")" != 200 ] && pass "the old FLV address is refused" || fail "the old FLV address still works"
api PATCH "/api/rooms/$ROOM" '{"access":"open"}'

docker rm -f "$P-obs" >/dev/null; expect "lost publisher interrupts" interrupted 5
obs "$KEY"; expect "returning publisher resumes" live 6

docker exec "$P-tools" curl -sN --max-time 30 -H "Cookie: $COOKIE" "http://api:8080/api/rooms/$ROOM/messages" >/dev/null &
chat=$! before=$SECONDS
sleep 1; docker stop "$P-api-1" >/dev/null
wait "$chat" && [ $((SECONDS - before)) -lt 8 ] && docker logs "$P-api-1" 2>&1 | tail -1 | grep -q '"message":"stopped"' \
  && pass "stopping finishes the work and ends chats" || fail "stopping took $((SECONDS - before)) s"
docker rm -f "$P-obs" >/dev/null; sleep 1; docker start "$P-api-1" >/dev/null
expect "missed callback is repaired" interrupted 10

docker stop -t 1 "$P-srs-1" >/dev/null
docker exec "$P-api-1" timeout 20 bash -c 'exec 3<>/dev/tcp/front/8080; printf "GET / HTTP/1.1\r\nHost: x\r\n" >&3; cat <&3' >/dev/null &
slow=$!
sleep 34
wait "$slow" && pass "an unfinished request is cut off" || fail "unfinished request stays open"
[ "$(status)" = interrupted ] && pass "SRS outage longer than the grace period ends nothing" || fail "SRS outage: $(status)"
docker start "$P-srs-1" >/dev/null; sleep 2; obs "$KEY"; expect "resumes after the outage" live 10

[ "$(api_code DELETE "/api/rooms/$ROOM/broadcast")" = 204 ] || fail "end broadcast"
rejected && pass "ending disconnects the publisher" || fail "publisher still connected"
[ "$(status)" = ended ] && pass "broadcast stays ended" || fail "status after ending: $(status)"
obs "$KEY"; rejected && pass "publisher cannot return" || fail "publisher returned"
figures=$(api GET "/api/rooms/$ROOM/figures")
jq -e 'length == 1 and (.[0] | .duration_ms > 0 and .peak >= 1 and .watched_ms > 0)' <<<"$figures" >/dev/null \
  && pass "the broadcast has figures, also after a restart" || fail "figures: $figures"

# What the service refuses must be in no log and not in the audit log either
refused() { # refused <code> <method> <path> <body>; through the front
  local answer
  answer=$(curl_in -X "$2" -H "Cookie: $COOKIE" -H 'Origin: http://front:8080' -H 'Content-Type: application/json' -d "$4" "http://front:8080$3")
  [ "$(jq -r .error <<<"$answer")" = "$1" ] || fail "$2 $3 is not refused with $1: $answer"
}
audited() { docker exec "$P-postgres-1" psql -U livec -XAtc "SELECT count(*) FROM audit_log a WHERE strpos(a::text, '$1') > 0"; }
WRONG_PASSWORD=$(secret) MESSAGE=$(secret) NAME=$(secret) DESCRIPTION=$(secret) ACCEPTED=$(secret)
set_password "$NEW_ROOM_PASSWORD"
api PUT /api/blocked-words '{"words":["verboten"]}'
refused wrong_room_password POST "/api/rooms/$ROOM/entry" "{\"password\":\"$WRONG_PASSWORD\"}"
refused blocked_word POST "/api/rooms/$ROOM/messages" "{\"text\":\"Verboten $MESSAGE\"}"
refused blocked_word POST /api/rooms "{\"name\":\"Verboten $NAME\",\"mode\":\"standard\"}"
refused blocked_word PATCH "/api/rooms/$ROOM" "{\"description\":\"Verboten $DESCRIPTION\"}"
api PUT /api/blocked-words '{"words":[]}'
api PATCH "/api/rooms/$ROOM" "{\"name\":\"$ACCEPTED\"}"
[ "$(audited "$ACCEPTED")" -gt 0 ] && [ "$(audited room.refuse_password)" -gt 0 ] || fail "the audit log lacks a name or a refused password"
for value in "$WRONG_PASSWORD" "$MESSAGE" "$NAME" "$DESCRIPTION"; do
  [ "$(audited "$value")" = 0 ] || fail "a refused text is in the audit log"
done
pass "no refused text is in the audit log"

logs=$("${COMPOSE[@]}" logs --no-color 2>&1)
grep -qF "$ROOM" <<<"$logs" || fail "the logs lack the room"
for value in "$WRONG_PASSWORD" "$MESSAGE" "$NAME" "$DESCRIPTION" "$KEY" "$COMPOSITE" "$signature" "${whep##*sig=}" "${flv##*sig=}" "${COOKIE#*=}" "${PASS#*=}" "$ROOM_PASSWORD" "$NEW_ROOM_PASSWORD" "${guest_flv##*sig=}" "$LIVEC_HOOK_SECRET" "$LIVEC_ADMIN_PASSWORD"; do
  ! grep -qF "$value" <<<"$logs" || fail "a secret is in the logs: $(grep -m1 -F "$value" <<<"$logs" | sed "s/$value/<secret>/g" | cut -c1-300)"
done
pass "no secret is in the logs"
