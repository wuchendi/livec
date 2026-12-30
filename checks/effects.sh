#!/usr/bin/env bash
# Runs a broadcast with effects from Chrome against a real SRS, then removes everything.
# There is no graphics card here, so it tells nothing about speed.
source "$(dirname "$0")/lib.sh"
# The camera shows a person in front of shutters, and a box that moves along the top. The photo is in the public domain (CC0)
PHOTO='https://upload.wikimedia.org/wikipedia/commons/2/23/Sitting_And_Smiling_%28Unsplash%29.jpg'
PHOTO_SHA256=50dbe9c66d22f5f1f271de67887b659687252679d0c7cd0d0583d956b240e385
CAMERA=$OUT/check-camera
mkdir -p "$CAMERA"
is_photo() { echo "$PHOTO_SHA256  $CAMERA/person.jpg" | sha256sum --check --status; }
is_photo 2>/dev/null || curl -fsSL --retry 3 --max-time 60 -o "$CAMERA/person.jpg" "$PHOTO"
is_photo || { echo "The photo has changed"; exit 1; }
"${RUN[@]}" --rm -v "$CAMERA:/camera" --entrypoint /usr/local/srs/objs/ffmpeg/bin/ffmpeg "$SRS_IMAGE" -loglevel error -y \
  -loop 1 -framerate 30 -t 4 -i /camera/person.jpg -f lavfi -t 4 -i color=magenta:size=80x48:rate=30 -f lavfi -t 4 -i sine=frequency=1000:sample_rate=48000 \
  -filter_complex "[0]scale=640:-2,crop=640:360:0:0[person];[person][1]overlay=x='280*(1-cos(PI*t/2))':y=0[camera]" \
  -map '[camera]' -q:v 3 /camera/camera.mjpeg -map 2 /camera/tone.wav

start livec-effects database srs front
export SITE=https://site.internal OWN_CERTIFICATE=1
devices="--use-file-for-fake-video-capture=/camera/camera.mjpeg --use-file-for-fake-audio-capture=/camera/tone.wav"
# WebGL without a graphics card
devices+=" --enable-unsafe-swiftshader"
CHROME_FLAGS="$FULL_SPEED $devices" start_chrome "$P-chrome" --network "${P}_default" -v "$CAMERA:/camera:ro"
# A second one that treats tabs in the background like the Chrome of a user
CHROME_FLAGS="$devices --remote-debugging-port=9223" start_chrome "$P-chrome-hidden" --network "container:$P-chrome" -v "$CAMERA:/camera:ro"
until_ok "site is up" 20 'curl_in -fk -o /dev/null https://site.internal/ && [ "$(api GET /livez)" = ok ]'
drive "$P-chrome" effects 420
