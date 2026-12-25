#!/bin/sh
# Stands for FFmpeg in tests: writes one segment of 2.5 s, or fails when the input contains "broken"
for last; do :; done
while [ "$1" != -i ]; do shift; done
grep -q broken "$2" && exit 1
name=$(basename "$last" .m3u8)-00000.ts
cp "$2" "$(dirname "$last")/$name"
printf '#EXTM3U\n#EXTINF:2.500000,\n%s\n#EXT-X-ENDLIST\n' "$name" >"$last"
