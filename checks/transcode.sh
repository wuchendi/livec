#!/usr/bin/env bash
# Watches lower qualities of three broadcasts against a real SRS and FFmpeg, and measures their cost and delay.
source "$(dirname "$0")/lib.sh"
start livec-transcode database srs front

FFMPEG=/usr/local/srs/objs/ffmpeg/bin/ffmpeg
# 1080p30 at 4 Mbps. A corner changes between white and black every 4 s, which shows the delay
"${RUN[@]}" -d --network "${P}_default" --name "$P-obs" --entrypoint sleep "$SRS_IMAGE" 900 >/dev/null
docker exec "$P-obs" $FFMPEG -v error -y -f lavfi -i "testsrc2=size=1920x1080:rate=30,noise=alls=8:allf=t,drawbox=w=iw/4:h=ih/4:color=black:t=fill,drawbox=w=iw/4:h=ih/4:color=white:t=fill:enable='lt(mod(t,8),4)'" \
  -f lavfi -i sine=sample_rate=48000 -t 16 -c:v libx264 -preset veryfast -tune zerolatency -pix_fmt yuv420p -g 60 -b:v 4M -maxrate 4M -bufsize 4M -c:a aac /tmp/reference.flv
publish() { docker exec -d "$P-obs" $FFMPEG -v error -re -stream_loop -1 -i /tmp/reference.flv -c copy -f flv "$1"; }
refused() { ! docker exec "$P-obs" timeout 10 $FFMPEG -v error -re -i /tmp/reference.flv -t 3 -c copy -f flv "$1" >/dev/null 2>&1; }

transcodes() { # the process, its stream and its processor time in ticks, one line each
  docker exec "$P-api-1" bash -c 'for p in /proc/[0-9]*; do
    [ "$(cat $p/comm 2>/dev/null)" = ffmpeg ] || continue
    address=$(tr "\0" "\n" <$p/cmdline | tail -1); [[ $address = */low/* ]] || continue; stat=($(sed "s/.*) //" $p/stat)); name=${address#*/low/}
    echo "${p#/proc/} ${name%%\?*} $((stat[11] + stat[12]))"; done'
}
running() { transcodes | wc -l; }
ask() { api POST "/api/rooms/$1/playback/$2" --; }
size() { docker exec "$P-obs" timeout 15 $FFMPEG "${@:2}" -i "http://front:8080$1" -frames:v 1 -f null - 2>&1 | grep -m1 -oE '[0-9]{3,4}x[0-9]{3,4}' || true; }
# Middle and longest time of 60 requests in ms
times() { docker exec "$P-tools" sh -c 'for i in $(seq 60); do curl -s -o /dev/null -w "%{time_total}\n" "$@"; sleep 0.05; done' - "$@" | sort -n | awk '{ t[NR] = $1 * 1000 } END { printf "%.0f %.0f", t[int(NR / 2)], t[NR] }'; }
measure_service() {
  local query=${FLV#*\?}
  LIVEZ=$(times http://api:8080/livez)
  CALLBACK=$(times -H 'Content-Type: application/json' "http://api:8081/hooks/srs?secret=$LIVEC_HOOK_SECRET" \
    -d "{\"action\":\"on_play\",\"client_id\":\"check\",\"vhost\":\"__defaultVhost__\",\"app\":\"live\",\"stream\":\"$A\",\"param\":\"?$query\"}")
}

sign_in
ADMIN=$COOKIE
declare -A KEYS OWNERS
for name in a b c; do
  COOKIE=$ADMIN password=$(secret)
  api POST /api/users "{\"username\":\"$name\",\"password\":\"$password\",\"role\":\"streamer\"}" >/dev/null
  COOKIE=$(curl_in -i -H 'Origin: http://api:8080' -H 'Content-Type: application/json' -d "{\"username\":\"$name\",\"password\":\"$password\"}" \
    http://api:8080/api/session | sed -n 's/^set-cookie: \([^;]*\).*/\1/Ip')
  new_room
  api POST "/api/rooms/$ROOM/broadcast"
  OWNERS[$name]=$COOKIE KEYS[$name]=$KEY
  case $name in a) A=$ROOM ;; b) B=$ROOM ;; c) C=$ROOM ;; esac
done
use() { ROOM=$1 COOKIE=${OWNERS[$2]} KEY=${KEYS[$2]}; }

# Everything in a private room, which FFmpeg has to read too
use "$A" a
api PATCH "/api/rooms/$A" '{"access":"private"}'
publish "rtmp://srs/live/$A?key=$KEY"
until_ok "goes live" 10 '[ "$(status)" = live ]'
[ "$(api GET "/api/rooms/$A" | jq -c .qualities)" = '[720,480]' ] && pass "the qualities below the source are offered" || fail "qualities"
FLV=$(api GET "/api/rooms/$A" | jq -r .playback.flv)
measure_service; before="/livez $LIVEZ, callback $CALLBACK"

begin=$(date +%s%N)
low=$(ask "$A" 720); flv=$(jq -r .flv <<<"$low") hls=$(jq -r .hls <<<"$low") whep=$(jq -r .whep <<<"$low")
echo "720p started after $((($(date +%s%N) - begin) / 1000000)) ms"
[ "$(size "$flv")" = 1280x720 ] && pass "720p plays over FLV" || fail "FLV of 720p: $low $(size "$flv")"
until_ok "HLS has a playlist" 10 '[ "$(curl_in -o /dev/null -w "%{http_code}" -H "Cookie: $COOKIE" "http://front:8080$hls")" = 200 ]'
echo "HLS started after $((($(date +%s%N) - begin) / 1000000)) ms"
[ "$(size "$hls" -headers "Cookie: $COOKIE"$'\r\n')" = 1280x720 ] && pass "720p plays over HLS" || fail "HLS of 720p"
[ "$(code "$hls")" = 403 ] && pass "HLS files follow the rule of the room" || fail "HLS without cookies: $(code "$hls")"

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
rtc() { curl_in -o /dev/null -w '%{http_code}' -X POST --data-binary "$offer" "http://front:8080$1" || true; }
[ "$(rtc "$whep")" = 201 ] && pass "WHEP accepts a signed address" || fail "signed WHEP: $(rtc "$whep")"
for path in "${whep/vhost=low&/}" "${whep//720/480}" "${whep/app=low/app=live}" "$whep&vhost=low" "${whep/sig=/sig=00}"; do
  [ "$(rtc "$path")" = 401 ] || fail "WHEP opens ${path%%sig=*}: $(rtc "$path")"
done
for path in "${flv%%\?*}" "${flv//720/480}" "${flv/vhost=low&/}" "${flv/\/low\//\/live\/}" "/live/$A.flv?${flv#*\?}" "/low/$A-720.flv?${FLV#*\?}" "/low/$A-720.flv?vhost=low&${FLV#*\?}" \
  "/api/v1/clients%2f..%2f..%2f..%2flow%2f$A-720.flv" "/api/v1/versions/%2e%2e/%2e%2e/%2e%2e/low/$A-720.flv" "/low/$A-720/index.m3u8" "${hls//-720/-480}" "${hls/\/low\//\/live\/}"; do
  result=$(code "$path"); [[ $result = 40[14] ]] || fail "${path%%sig=*}: $result"
done
pass "an address opens one quality"

echo "== cost and delay of 720p and 480p, 20 s"
ask "$A" 480 >/dev/null
low480=$(ask "$A" 480 | jq -r .flv)
[ "$(size "$low480")" = 854x480 ] && pass "480p plays over FLV" || fail "FLV of 480p: $(size "$low480")"
arrivals() { # when the corner changes; the time of a picture is when it arrived
  docker exec "$P-obs" timeout 24 $FFMPEG -v error -use_wallclock_as_timestamps 1 -copyts -probesize 100k -i "http://front:8080$1" -an \
    -vf "crop=iw/8:ih/8:iw/16:ih/16,signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-" -f null - 2>/dev/null |
    awk -F'[:=]' '/pts_time/ { time = $NF } /YAVG/ { now = $NF > 128; if (NR > 2 && now != last) printf "%.3f %d\n", time, now; last = now }' >"$OUT/$P-$2.txt" || true
}
arrivals "$FLV" original & arrivals "$flv" 720 & arrivals "$low480" 480 &
sleep 3
first=$(transcodes) begin=$(date +%s%N); sleep 20; second=$(transcodes) end=$(date +%s%N); wait
cost=$(join -j 1 <(sort <<<"$first") <(sort <<<"$second") | awk -v ns=$((end - begin)) '{ sum += $5 - $3; n++ } END { printf "%.2f", n == 2 ? sum / 100 / (ns / 1e9) : 99 }')
join -j 1 <(sort <<<"$first") <(sort <<<"$second") | awk -v ns=$((end - begin)) '{ printf "%s: %.2f cores\n", substr($2, 38), ($5 - $3) / 100 / (ns / 1e9) }'
awk "BEGIN { exit !($cost <= 1) }" && pass "both processes take $cost cores" || fail "both processes take $cost cores"
for quality in 720 480; do
  # The first change may be among the older pictures that a new player gets at once
  delay=$(awk 'NR == FNR { at[FNR] = $1; to[FNR] = $2; n = FNR; next } FNR > 1 { for (i = 1; i <= n; i++) if (to[i] == $2 && $1 - at[i] > -1 && $1 - at[i] < 3) print $1 - at[i] }' \
    "$OUT/$P-original.txt" "$OUT/$P-$quality.txt" | sort -n | awk '{ d[NR] = $1 } END { if (NR < 3) exit 1; printf "%.3f %.3f", d[int((NR + 1) / 2)], d[NR] }') || fail "delay of ${quality}p not measured"
  awk "BEGIN { exit !(${delay#* } <= 1.5) }" && pass "${quality}p adds ${delay% *} s of delay, at most ${delay#* } s" || fail "${quality}p adds $delay s"
done

echo "== the limit"
[ "$(docker exec "$P-api-1" ls /recordings/raw | tr '\n' ' ')" = "$A " ] && pass "only the original is recorded" || fail "recorded: $(docker exec "$P-api-1" ls /recordings/raw)"
use "$C" c
for address in "low/$C-720?vhost=low&transcoder=$(secret)" "low/$C-720?vhost=low&key=$KEY" "low/$C-720?key=$KEY" "live/$C?vhost=low&key=$KEY" "low/$C?key=$KEY" "live/$C-720?key=$KEY"; do
  refused "rtmp://srs/$address" || fail "a client publishes ${address%%=*}"
done
[ "$(status)" = ready ] && pass "a client cannot publish a lower quality" || fail "status: $(status)"
publish "rtmp://srs/live/$C?key=$KEY"; until_ok "a third broadcast goes live" 10 '[ "$(status)" = live ]'
use "$B" b
publish "rtmp://srs/live/$B?key=$KEY"; until_ok "a second broadcast goes live" 10 '[ "$(status)" = live ]'
# Viewers, for as long as this file is there
docker exec "$P-tools" touch /tmp/watch
watch() { docker exec -d "$P-tools" sh -c 'curl -sN -o /dev/null "http://front:8080$1" & while [ -e /tmp/watch ]; do sleep 0.2; done; kill $!' - "$1"; }
for quality in 720 480; do watch "$(ask "$B" $quality | jq -r .flv)"; done
use "$A" a
for quality in 720 480; do watch "$(ask "$A" $quality | jq -r .flv)"; done
sleep 2
[ "$(running)" = 4 ] && curl_in http://api:8081/metrics | grep -qx 'livec_transcodes 4' && pass "two broadcasts have both qualities" || fail "running: $(transcodes)"
[ "$(COOKIE=${OWNERS[c]} ask "$C" 720 | jq -r .error)" = quality_busy ] && [ "$(COOKIE=${OWNERS[c]} api GET "/api/rooms/$C" | jq -c .qualities)" = '[]' ] \
  && pass "the third broadcast has only the original" || fail "the limit"
measure_service
echo "middle and longest time in ms without transcodes: $before"
echo "middle and longest time in ms at the limit:       /livez $LIVEZ, callback $CALLBACK"
[ "${LIVEZ% *}" -lt 100 ] && [ "${CALLBACK% *}" -lt 100 ] && [ "${LIVEZ#* }" -lt 1000 ] && [ "${CALLBACK#* }" -lt 1000 ] && pass "the service stays quick" || fail "the service is slow"
echo "most memory of the service with four transcodes: $(($(docker exec "$P-api-1" cat /sys/fs/cgroup/memory.peak) >> 20)) MB"

echo "== failures"
docker exec -d "$P-tools" sh -c "curl -sN --max-time 60 -o /tmp/original.flv 'http://front:8080$(api GET "/api/rooms/$A" | jq -r .playback.flv)'"
received() { docker exec "$P-tools" sh -c 'wc -c </tmp/original.flv 2>/dev/null || echo 0'; }
until_ok "the original plays" 5 '[ "$(received)" -gt 100000 ]'
keys=$(docker exec "$P-api-1" bash -c 'cat /proc/[0-9]*/cmdline 2>/dev/null | tr "\0" "\n" | sed -n "s/^rtmp:.*transcoder=//p" | sort -u')
[ "$(wc -l <<<"$keys")" = 4 ] || fail "every process has a key of its own"
victim=$(transcodes | awk -v name="$A-720" '$2 == name { print $1 }')
docker exec "$P-api-1" bash -c "kill -9 $victim"
size_before=$(received); sleep 3
[ "$(received)" -gt $((size_before + 500000)) ] && [ "$(status)" = live ] && [ "$(running)" = 3 ] && pass "without its FFmpeg only 720p ends" || fail "after killing FFmpeg: $(running) run, $(status)"
[ "$(size "$(ask "$A" 720 | jq -r .flv)")" = 1280x720 ] && pass "the next request starts it again" || fail "restart"
docker exec "$P-tools" rm /tmp/watch; begin=$SECONDS
until_ok "transcodes stop without viewers" 25 '[ "$(running)" = 0 ]'
[ $((SECONDS - begin)) -ge 13 ] && [ "$(status)" = live ] && echo "after $((SECONDS - begin)) s" || fail "stopped after $((SECONDS - begin)) s"

ask "$A" 720 >/dev/null; [ "$(running)" = 1 ] || fail "no transcode"
api DELETE "/api/rooms/$A/broadcast"
until_ok "a transcode ends with its broadcast" 4 '[ "$(running)" = 0 ]'
use "$B" b
ask "$B" 720 >/dev/null; [ "$(running)" = 1 ] || fail "no transcode"
published() { curl_in http://srs:19850/api/v1/streams/ | jq '[.streams[] | select(.app == "low" and .publish.active)] | length'; }
[ "$(published)" = 1 ] || fail "SRS has $(published) lower qualities"
restarts() { docker inspect -f '{{.RestartCount}}' "$P-api-1"; }
docker exec "$P-api-1" bash -c 'for p in /proc/[0-9]*; do [ "$(cat $p/comm)" != livec-api ] || kill -9 ${p#/proc/}; done' 2>/dev/null || true
until_ok "FFmpeg dies with a killed service" 5 '[ "$(published)" = 0 ]'
until_ok "the service is back" 20 '[ "$(api GET /livez)" = ok ]'
[ "$(restarts)" -ge 1 ] && [ "$(running)" = 0 ] && [ "$(status)" = live ] && pass "the broadcast goes on" || fail "restarts $(restarts), $(running) run, $(status)"

logs=$("${COMPOSE[@]}" logs --no-color 2>&1)
grep -q 'transcode failed' <<<"$logs" && pass "a failure is in the log" || fail "no failure in the log"
for value in $keys "${KEYS[@]}" "${flv##*sig=}" "${whep##*sig=}" "$LIVEC_HOOK_SECRET"; do ! grep -qF "$value" <<<"$logs" || fail "a secret is in the logs"; done
pass "no secret is in the logs"
