#!/usr/bin/env bash
# Publishes a test picture whose top row shows the wall clock as 16 cells, matching media.js.
set -euo pipefail
cells=
for i in $(seq 0 15); do
  cells+=",drawbox=x=$((i * 120)):y=0:w=120:h=90:color=white:t=fill:enable='mod(floor(t*1000/$((1 << i)))\,2)'"
done
exec /usr/local/srs/objs/ffmpeg/bin/ffmpeg \
  -hide_banner -loglevel warning -re -f lavfi -i testsrc2=size=1920x1080:rate=30 -f lavfi -i sine=frequency=440:sample_rate=48000 \
  -vf "settb=1/1000000,setpts=time(0)*1000000,drawbox=x=0:y=0:w=1920:h=90:color=black:t=fill$cells,setpts=PTS-STARTPTS,format=yuv420p" \
  -c:v libx264 -preset veryfast -profile:v high -bf 0 -g 60 -b:v 4M -maxrate 4M -bufsize 4M \
  -c:a aac -b:a 128k -ar 48000 -ac 2 -f flv "$RTMP_URL"
