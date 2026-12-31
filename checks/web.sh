#!/usr/bin/env bash
# Runs the web app in Chrome against real servers, by default a private copy that it removes afterwards.
# Usage: web.sh [web|users|publish] [site]. On a running site it creates and deletes its own room and users, and reads the admin's password from .env.
source "$(dirname "$0")/lib.sh"
CHECK=${1:-web} P=livec-${1:-web}-check
# This one shares a real tab
[ "$CHECK" != publish ] || export FAKE_UI= CHROME_FLAGS="$FULL_SPEED --auto-select-tab-capture-source-by-title=still"
if [ $# -lt 2 ]; then
  start "$P" database srs front
  start_chrome_inside
else
  setting() { sed -n "s/^$1=//p" .env; }
  export SITE=$2
  LIVEC_ADMIN_USERNAME=$(setting LIVEC_ADMIN_USERNAME) LIVEC_ADMIN_PASSWORD=$(setting LIVEC_ADMIN_PASSWORD)
  export LIVEC_ADMIN_USERNAME=${LIVEC_ADMIN_USERNAME:-admin} LIVEC_ADMIN_PASSWORD
  trap 'docker rm -f "$P-chrome" "$P-chrome-driver" >/dev/null 2>&1 || true' EXIT
  start_chrome "$P-chrome"
fi
# The driver asks for a crash of the lower quality by creating a file
rm -f "$OUT/web-crash"
# The web check watches how the player returns to WHEP, which takes over a minute, and how it changes the quality
drive "$P-chrome" "$CHECK" "$([ "$CHECK" = web ] && echo 240 || echo 180)" &
driver=$!
while kill -0 "$driver" 2>/dev/null; do
  if [ -e "$OUT/web-crash" ]; then
    rm "$OUT/web-crash"
    docker exec "$P-api-1" bash -c 'for p in /proc/[0-9]*; do [ "$(cat $p/comm 2>/dev/null)" != ffmpeg ] || kill -9 ${p#/proc/}; done' || true
  fi
  sleep 0.5
done
wait "$driver"
