#!/usr/bin/env bash
# Records a show with an interruption, a change of resolution and an SRS crash, plays the replay with FFmpeg, cuts clips from it,
# and downloads it as MP4.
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

# FFmpeg of the service; reads from the standard input
ffmpeg_in() { docker exec -i "$P-api-1" ffmpeg -nostdin -v error "$@"; }
# Prints the segments of a part of a playlist, given its address
part() { # part <address> <part>
  local address=$1
  curl_in "http://front:8080$address" | awk -v wanted="$2" '/DISCONTINUITY/ {part++} /^[^#]/ && part + 0 == wanted' \
    | while read -r file; do curl_in "http://front:8080${address%index.m3u8}$file" </dev/null; done
}
frames() { ffmpeg_in -f mpegts -i - -map 0:v -f framemd5 - | awk '!/^#/ {print $NF}'; }
# Creates a clip and sets CLIP, with the wanted range and the length that it got
clip() { # clip <name> <start ms> <end ms>
  local id; id=$(api POST "/api/rooms/$ROOM/recordings/$id_of_replay/clips" "{\"name\":\"$1\",\"start_ms\":$2,\"end_ms\":$3}" | jq -r .id)
  [ ${#id} = 36 ] || fail "$1 is refused"
  until_ok "$1 is ready" 15 'CLIP=$(api GET "/api/rooms/$ROOM/recordings" | jq -c --arg id "'"$id"'" ".[0].clips[] | select(.id == \$id)"); [ "$(jq -r .state <<<"$CLIP")" = ready ]'
  LENGTH=$(jq .duration_ms <<<"$CLIP"); echo "wanted $2 to $3 ms, got $LENGTH ms"
}
id_of_replay=$id
FIRST=$(awk -F'[:,]' '/DISCONTINUITY/ {exit} /EXTINF/ {s += $2} END {print int(s * 1000)}' <<<"$playlist")

# The publisher sends a keyframe every second
clip "clip inside a part" 1500 4200
part "$URL" 0 | frames >"$OUT/$P-replay.txt"; part "$(jq -r .url <<<"$CLIP")" 0 | frames >"$OUT/$P-clip.txt"
start=$(grep -nxF "$(head -1 "$OUT/$P-clip.txt")" "$OUT/$P-replay.txt" | cut -d: -f1) end=$(grep -nxF "$(tail -1 "$OUT/$P-clip.txt")" "$OUT/$P-replay.txt" | cut -d: -f1)
echo "frames $start to $end of the part, with 30 per second"
# 1.5 s is frame 46 and 4.2 s is frame 127
[ "$start" -gt 15 ] && [ "$start" -le 46 ] && [ "$end" -ge 126 ] && [ "$end" -lt 157 ] && [ "$(wc -l <"$OUT/$P-clip.txt")" = $((end - start + 1)) ] \
  && [ "$LENGTH" -ge 2700 ] && [ "$LENGTH" -le 4700 ] && pass "it begins and ends within a keyframe interval" || fail "clip: frames $start to $end, $LENGTH ms"

clip "clip across a change of parts" $((FIRST - 1500)) $((FIRST + 1500))
[ "$LENGTH" -ge 3000 ] && [ "$LENGTH" -le 5000 ] && [ "$(curl_in "http://front:8080$(jq -r .url <<<"$CLIP")" | grep -c DISCONTINUITY)" = 1 ] || fail "clip: $CLIP"
for part in 0 1; do [ "$(part "$(jq -r .url <<<"$CLIP")" $part | frames | wc -l)" -ge 44 ] || fail "part $part of the clip"; done
pass "it has both parts"

FILE=/api/rooms/$ROOM/recordings/$id_of_replay/file
[ "$(api GET "$FILE")" = '{"state":"none"}' ] && [ "$(api POST "$FILE" | jq -r .state)" = preparing ] || fail "request for an MP4 file"
until_ok "MP4 file is ready" 20 'file=$(api GET "$FILE"); [ "$(jq -r .state <<<"$file")" = ready ]'
MP4=$(jq -r .url <<<"$file")
download() { curl_in -H "Cookie: $COOKIE" "$@" "http://front:8080$MP4"; }
download -r 0-99999 -D - -o /dev/null | tr -d '\r' >"$OUT/$P-headers.txt"
grep -q ' 206' "$OUT/$P-headers.txt" && grep -qi '^content-disposition: attachment' "$OUT/$P-headers.txt" && grep -qi '^content-type: video/mp4' "$OUT/$P-headers.txt" \
  || fail "answer: $(cat "$OUT/$P-headers.txt")"
{ download -r 0-99999; download -r 100000-; } >"$OUT/$P.mp4"
[ "$(stat -c %s "$OUT/$P.mp4")" = "$(jq .bytes <<<"$file")" ] && pass "it is downloaded in two parts" || fail "size of the download"
# With the times of the file, because times rounded to a frame rate can meet, which FFmpeg reports as invalid
result=$(docker exec -i "$P-api-1" ffmpeg -nostdin -i - -fps_mode passthrough -enc_time_base:v demux -f null - <"$OUT/$P.mp4" 2>&1 | tr '\r' '\n')
decoded=$(sed -nE 's/.*frame= *([0-9]+).*/\1/p' <<<"$result" | tail -1) wanted=$(($(jq .duration_ms <<<"$recording") * 30 / 1000))
echo "$decoded frames of about $wanted, $(sed -nE 's/^ *Duration: ([^,]*).*/\1/p' <<<"$result" | head -1), $(grep -ao avcC "$OUT/$P.mp4" | wc -l) resolutions"
[ "$decoded" -ge $((wanted - 15)) ] && [ "$decoded" -le $((wanted + 30)) ] && ! grep -qiE 'error|invalid' <<<"$result" \
  && [ "$(grep -ao avcC "$OUT/$P.mp4" | wc -l)" = 2 ] && pass "it plays to its end with all parts" || fail "MP4 file: $result"
[ "$(code "$MP4")" = 401 ] && [ "$(code "${MP4/download/replay}")" = 401 ] && [ "$(code "${URL/replay/download}")" = 401 ] \
  && pass "it is only for who manages the room" || fail "access to the MP4 file"

CLIP_URL=$(jq -r .url <<<"$CLIP")
api DELETE "/api/rooms/$ROOM"
until_ok "deleting the room removes the replay, its clips and the MP4 file" 15 '[ "$(code "$URL")" = 404 ] && [ "$(code "$CLIP_URL")" = 404 ] && [ -z "$(files ready)$(files clips)$(files downloads)" ]'
