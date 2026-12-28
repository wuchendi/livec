#!/bin/sh
# Stands for FFmpeg in tests: writes one segment of 2.5 s, and counts its starts in a file beside the input. The input may
# contain "slow" to run for a minute, "until deleted" to run until the input is gone, "broken" to fail, "no segments" for an
# empty playlist, and "no playlist" for none
for last; do :; done
while [ "$1" != -i ]; do shift; done
echo >>"$2.starts"
name=$(basename "$last" .m3u8)-00000.ts
segment=$(dirname "$last")/$name
cp "$2" "$segment"
if grep -q slow "$segment"; then
  echo $$ >"$2.pid"
  exec sleep 60
fi
if grep -q "until deleted" "$segment"; then
  while [ -e "$2" ]; do sleep 0.01; done
fi
grep -q broken "$segment" && exit 1
grep -q "no playlist" "$segment" && exit 0
grep -q "no segments" "$segment" && echo '#EXTM3U' >"$last" && exit 0
printf '#EXTM3U\n#EXTINF:2.500000,\n%s\n#EXT-X-ENDLIST\n' "$name" >"$last"
