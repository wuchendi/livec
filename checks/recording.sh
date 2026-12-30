#!/usr/bin/env bash
# Records a show with an interruption, a change of resolution and an SRS crash, and plays the replay with FFmpeg.
source "$(dirname "$0")/lib.sh"
start livec-recording database srs front

files() { docker exec "$P-api-1" sh -c "ls /recordings/$1 2>/dev/null" || true; }

sign_in
new_room
api POST "/api/rooms/$ROOM/broadcast"

obs "$KEY"; until_ok "live" 10 '[ "$(status)" = live ]'
sleep 5; docker rm -f "$P-obs" >/dev/null; until_ok "interrupted" 8 '[ "$(status)" = interrupted ]'
obs "$KEY" 1280x720; until_ok "live again with another resolution" 10 '[ "$(status)" = live ]'
sleep 4; docker kill "$P-srs-1" >/dev/null; docker start "$P-srs-1" >/dev/null
[[ "$(files "raw/$ROOM")" == *.tmp* ]] && pass "SRS crash leaves an unfinished file" || fail "files: $(files "raw/$ROOM")"
sleep 2; obs "$KEY"; until_ok "live after the crash" 15 '[ "$(status)" = live ]'
sleep 4; api DELETE "/api/rooms/$ROOM/broadcast"
# Makes the file look abandoned at once instead of after a minute
docker exec "$P-api-1" sh -c 'touch -d "2 minutes ago" "$(ls -tr /recordings/raw/*/*.tmp | head -1)"'
[ "$(api GET "/api/rooms/$ROOM/recordings" | jq -r '.[0].url')" = null ] && pass "replay is announced while it is prepared" || fail "announcement"

until_ok "replay is ready" 30 'recording=$(api GET "/api/rooms/$ROOM/recordings" | jq -c ".[0]"); [ "$(jq -r .url <<<"$recording")" != null ]'
URL=$(jq -r .url <<<"$recording"); echo "duration $(jq -r .duration_ms <<<"$recording") ms"
playlist=$(curl_in "http://front:8080$URL")
[ "$(grep -c DISCONTINUITY <<<"$playlist")" = 2 ] && pass "three parts are one replay" || fail "playlist: $playlist"
for part in 0 1 2; do
  file=$(grep -m1 "^$part-" <<<"$playlist")
  "${RUN[@]}" --rm --network "${P}_default" --entrypoint /usr/local/srs/objs/ffmpeg/bin/ffmpeg "$SRS_IMAGE" \
    -v error -i "http://front:8080${URL%index.m3u8}$file" -f null - || fail "part $part does not decode"
done
pass "every part decodes"
IFS=/ read -r _ _ room id expires signature _ <<<"$URL"
for path in "/replay/$room/$id/$((expires + 1))/$signature/index.m3u8" "/replay/$id/index.m3u8" "/replay/$room/$id/$expires/$signature/..%2f$id%2findex.m3u8"; do
  result=$(code "$path"); [[ $result = 40[14] ]] || fail "$path: $result"
done
[[ $(curl_in --path-as-is "http://front:8080/replay/$room/$id/$expires/$signature/../../../../ready/$id/index.m3u8") != *EXTM3U* ]] || fail "path with dots"
pass "a wrong or missing signature is refused"
[ -z "$(files "raw/$ROOM")" ] && pass "recorded files are gone" || fail "left: $(files "raw/$ROOM")"

api DELETE "/api/rooms/$ROOM"
until_ok "deleting the room removes the replay" 15 '[ "$(code "$URL")" = 404 ] && [ -z "$(files ready)" ]'
