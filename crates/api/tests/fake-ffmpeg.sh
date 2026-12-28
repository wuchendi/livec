#!/bin/sh
# Stands for FFmpeg in tests: writes one segment of 2.5 s with the text of the input, filled up to the 188 bytes of a packet,
# and counts its starts in a file beside the input. The input may contain "slow" to run for a minute, "until deleted" to run
# until the input is gone, and "broken" to fail. With exit status 0, "no segments", "no playlist" and "no frames" stand for
# inputs with nothing playable, and "empty playlist", "cut playlist", "empty segment", "cut segment" and "missing segment"
# for a full disk
for last; do :; done
while [ "$1" != -i ]; do shift; done
echo >>"$2.starts"
name=$(basename "$last" .m3u8)-00000.ts
segment=$(dirname "$last")/$name
text=$(cat "$2")
printf '%-188s' "$text" >"$segment"
if grep -q slow "$segment"; then
  echo $$ >"$2.pid"
  exec sleep 60
fi
if grep -q "until deleted" "$segment"; then
  while [ -e "$2" ]; do sleep 0.01; done
fi
seconds=2.500000
end='#EXT-X-ENDLIST\n'
case $text in
  *broken*) exit 1 ;;
  *"no playlist"*) exit 0 ;;
  *"no segments"*) printf "#EXTM3U\n$end" >"$last"; exit 0 ;;
  *"no frames"*) : >"$segment"; seconds=0.000000 ;;
  *"empty playlist"*) : >"$last"; exit 0 ;;
  *"cut playlist"*) end= ;;
  *"empty segment"*) : >"$segment" ;;
  *"cut segment"*) printf cut >"$segment" ;;
  *"missing segment"*) rm "$segment" ;;
esac
printf "#EXTM3U\n#EXTINF:$seconds,\n$name\n$end" >"$last"
