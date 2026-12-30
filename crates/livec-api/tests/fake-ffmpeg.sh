#!/bin/sh
# Stands for FFmpeg in tests, and counts its starts in a file beside the input. The output has the text of the input:
# - a replay of a recorded file is one segment of 2.5 s, filled up to the 188 bytes of a packet
# - a clip of a playlist has three segments of 2 s for each segment of the playlist
# - an MP4 file of a list of playlists has only what the service looks at
# The input may contain "slow" to run for a minute, "until deleted" to run until the input is gone, "wait" to run until there
# is a file "go" beside it, and "broken" to fail. With exit status 0, "no segments", "no playlist" and "no frames" stand for
# inputs with nothing playable, and "empty playlist", "cut playlist", "empty segment", "cut segment", "missing segment",
# "no index", "late index", "cut file", "short file" and "no file" for a full disk
for last; do :; done
while [ "$1" != -i ]; do shift; done
echo >>"$2.starts"
directory=$(dirname "$2")
name=$(basename "$last" .m3u8)-00000.ts
segment=$(dirname "$last")/$name
seconds=2.500000
more=
# Prints the segments of a playlist as paths
segments() { sed -n "/^[^#]/s#^#$directory/#p" "$1"; }
case $2 in
  *.txt)
    text=$(for list in $(sed -n 's/^file //p' "$2"); do segments "$directory/$list"; done | xargs cat)
    segment=$directory/text
    ;;
  *.m3u8)
    text=$(segments "$2" | xargs cat)
    seconds=2.000000
    number=0
    for source in $(segments "$2"); do
      for _ in 1 2 3; do
        file=$(basename "$last" .m3u8)-$(printf %05d $number).ts
        cp "$source" "$(dirname "$last")/$file"
        [ $number = 0 ] || more="$more#EXTINF:$seconds,\n$file\n"
        number=$((number + 1))
      done
    done
    ;;
  *) text=$(cat "$2") ;;
esac
case $2 in *.m3u8) ;; *) printf '%-188s' "$text" >"$segment" ;; esac
case $text in
  *slow*)
    echo $$ >"$2.pid"
    exec sleep 60
    ;;
  *"until deleted"*) while [ -e "$2" ]; do sleep 0.01; done ;;
  *wait*) while [ ! -e "$directory/go" ]; do sleep 0.01; done; rm "$directory/go" ;;
esac
case $text in *broken*) exit 1 ;; esac

if [ "${last%.mp4}" != "$last" ]; then
  # Prints a number as four bytes
  number() { printf "\\$(printf %03o $(($1 >> 24 & 255)))\\$(printf %03o $(($1 >> 16 & 255)))\\$(printf %03o $(($1 >> 8 & 255)))\\$(printf %03o $(($1 & 255)))"; }
  length=$(for list in $(sed -n 's/^file //p' "$2"); do grep '^#EXTINF' "$directory/$list"; done | awk -F'[:,]' '{ s += $2 } END { print int(s) }')
  index() { number 36; printf moov; number 28; printf mvhd; number 0; number 0; number 0; number 1; number "$length"; }
  media() { number $((8 + ${#text})); printf 'mdat%s' "$text"; }
  start() { number 8; printf ftyp; }
  case $text in
    *"no file"*) ;;
    *"no index"*) { start; media; } >"$last" ;;
    *"late index"*) { start; media; index; } >"$last" ;;
    *"cut file"*) { start; index; media | head -c 100; } >"$last" ;;
    *"short file"*) length=$((length - 6)); { start; index; media; } >"$last" ;;
    *) { start; index; media; } >"$last" ;;
  esac
  exit 0
fi

end='#EXT-X-ENDLIST\n'
case $text in
  *"no playlist"*) exit 0 ;;
  *"no segments"*) printf "#EXTM3U\n$end" >"$last"; exit 0 ;;
  *"no frames"*) : >"$segment"; seconds=0.000000 ;;
  *"empty playlist"*) : >"$last"; exit 0 ;;
  *"cut playlist"*) end= ;;
  *"empty segment"*) : >"$segment" ;;
  *"cut segment"*) printf cut >"$segment" ;;
  *"missing segment"*) rm "$segment" ;;
esac
printf "#EXTM3U\n#EXTINF:$seconds,\n$name\n$more$end" >"$last"
