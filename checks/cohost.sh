#!/usr/bin/env bash
# Runs a co-host show with the web app in Chrome against real LiveKit, Egress and SRS servers, then removes everything.
source "$(dirname "$0")/lib.sh"
rm -f "$OUT/show-crash" "$OUT/show-api"
start livec-show database,cohost srs front livekit egress
# It starts Chrome once before, which takes long on a slow disk; the limits below are for a show, not for that
until_ok "Egress is warm" 90 '[ "$("${COMPOSE[@]}" ps --format "{{.Health}}" egress)" = healthy ]'
until_ok "every service is healthy" 60 '[ "$("${COMPOSE[@]}" ps --format "{{.Health}}" | sort -u)" = healthy ]'
start_chrome_inside

until_ok "LiveKit and Egress are measured" 15 \
  'curl_in http://livekit:6789/metrics | grep -q "^livekit_" && curl_in http://egress:9091/metrics | grep "^livekit_node_cpu_load"'

# With a token that the server API of LiveKit accepts, so only the front keeps the request away
part() { openssl base64 -A | tr '+/' '-_' | tr -d =; }
token=$(printf '{"alg":"HS256"}' | part).$(printf '{"iss":"livec","exp":%d,"video":{"roomList":true}}' $(($(date +%s) + 600)) | part)
token=$token.$(printf %s "$token" | openssl dgst -sha256 -hmac "$LIVEKIT_API_SECRET" -binary | part)
stage() { curl_in -w '%{http_code}' --path-as-is -X POST -H "Authorization: Bearer $token" -H 'Content-Type: application/json' -d '{}' "$1" || true; }
api=twirp/livekit.RoomService/ListRooms
[[ $(stage "http://livekit:7880/$api") = *200 ]] || fail "the server API of LiveKit: $(stage "http://livekit:7880/$api")"
[[ $(stage http://front:8080/livekit/rtc/validate) = *401 ]] || fail "signalling: $(stage http://front:8080/livekit/rtc/validate)"
for path in "$api" "rtc/../$api" "rtc/%2e%2e/$api" "rtc/..%2f$api" "rtc%2f..%2f$api" "rtc%2f%2e%2e%2f$api" "rtc%2f%2e%2e/$api" "%72tc/%2E%2E%2F$api" \
  "rtc//..//$api" "x%2f..%2f$api" "%2e%2e/$api" "%2e%2e%2f$api" "..%2f..%2f$api" "%2f$api" "/$api" "${api//\//%2f}" "rtc%2e%2e/$api" "rtc/%2e%2e/" "rtc%2f%2e%2e%2fagent" agent ""; do
  result=$(stage "http://front:8080/livekit/$path")
  # The front refuses without a text, LiveKit always has one
  [[ $result = 40[45] ]] || fail "/livekit/$path: $result"
done
pass "only the signalling of LiveKit is open"

# The driver asks for a crash of the composite or the service by creating a file
drive "$P-chrome" cohost 170 -v "$PWD/apps/web/node_modules/livekit-client/dist/livekit-client.umd.js:/livekit.js:ro" &
driver=$!
while kill -0 "$driver" 2>/dev/null; do
  if [ -e "$OUT/show-crash" ]; then rm "$OUT/show-crash"; docker restart -t 0 "$P-egress-1" >/dev/null; fi
  if [ -e "$OUT/show-api" ]; then rm "$OUT/show-api"; docker kill "$P-api-1" >/dev/null; docker start "$P-api-1" >/dev/null; fi
  sleep 0.5
done
wait "$driver"
