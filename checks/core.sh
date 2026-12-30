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
new_room
[ "$(api GET /api/me | jq .cohost)" = false ] || fail "co-hosting is offered"
refused() { [ "$(api "$1" "$2" '{"name":"check","mode":"cohost"}' | jq -r .error)" = mode_unavailable ]; }
refused POST /api/rooms && refused PATCH "/api/rooms/$ROOM" && pass "co-hosting is refused without its services" || fail "co-hosting without its services"
[ "$(curl_in -o /dev/null -w '%{http_code}' -X POST -H "Cookie: $COOKIE" "http://api:8080/api/rooms/$ROOM/broadcast")" = 403 ] \
  && pass "a change without an origin is refused" || fail "request without an origin"
obs "$KEY"; rejected && pass "publishing without a broadcast is rejected" || fail "publishing without a broadcast"
[ "$(api_code POST "/api/rooms/$ROOM/broadcast")" = 201 ] || fail "create broadcast"
[ "$(api_code POST "/api/rooms/$ROOM/broadcast")" = 409 ] && pass "second active broadcast is refused" || fail "second broadcast"
obs wrong; rejected && pass "wrong key is rejected" || fail "wrong key"

obs "$KEY"; expect "goes live" live 6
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

curl_in http://api:8081/metrics | grep -qx 'livec_broadcasts{status="live"} 1' && pass "the service is measured" || fail "metrics"
background='^livec_(reconcile_success_timestamp_seconds|recorder_success_timestamp_seconds|replay_failures_total|replays_waiting|recordings_free_bytes) [0-9]+$'
until_ok "background work is measured" 15 '[ "$(curl_in http://api:8081/metrics | grep -cE "$background")" = 5 ]'
curl_in http://srs:9972/metrics | grep -q '^srs_streams.* 1$' && pass "SRS is measured" || fail "metrics of SRS"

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

logs=$("${COMPOSE[@]}" logs --no-color 2>&1)
for value in "$KEY" "$signature" "${flv##*sig=}" "${COOKIE#*=}" "$LIVEC_HOOK_SECRET" "$LIVEC_ADMIN_PASSWORD"; do
  ! grep -qF "$value" <<<"$logs" || fail "a secret is in the logs: $(grep -m1 -F "$value" <<<"$logs" | sed "s/$value/<secret>/g" | cut -c1-300)"
done
pass "no secret is in the logs"
