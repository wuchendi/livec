#!/usr/bin/env bash
# Runs a meeting beside a co-host show with the web app in Chrome against real LiveKit, Egress and SRS servers, then removes everything.
source "$(dirname "$0")/lib.sh"
rm -f "$OUT"/meeting-*
start livec-meeting database,cohost srs front livekit egress
# It starts Chrome once before, which takes long on a slow disk
until_ok "Egress is warm" 90 '[ "$("${COMPOSE[@]}" ps --format "{{.Health}}" egress)" = healthy ]'
until_ok "every service is healthy" 60 '[ "$("${COMPOSE[@]}" ps --format "{{.Health}}" | sort -u)" = healthy ]'

# One person has a Chrome of their own, whose network can be cut. The driver reaches it through a socket in a file
start_chrome_inside -v "$OUT:/out"
start_chrome "$P-chrome-away" --network "${P}_default" -v "$OUT:/out"
docker exec -d "$P-chrome-away" socat UNIX-LISTEN:/out/meeting-chrome,fork,mode=666 TCP:127.0.0.1:9222
docker exec -d "$P-chrome" socat TCP-LISTEN:9223,bind=127.0.0.1,fork UNIX-CONNECT:/out/meeting-chrome

drive "$P-chrome" meeting 330 -e LIVEKIT_API_SECRET \
  -v "$PWD/apps/web/node_modules/livekit-client/dist/livekit-client.umd.js:/livekit.js:ro" &
driver=$!
# The driver asks for a failure by writing its name into a file, and waits until the file is gone
while kill -0 "$driver" 2>/dev/null; do
  if [ -s "$OUT/meeting-failure" ]; then
    case $(cat "$OUT/meeting-failure") in
      cut) docker network disconnect "${P}_default" "$P-chrome-away" ;;
      join) docker network connect "${P}_default" "$P-chrome-away" ;;
      crash) docker kill "$P-api-1" >/dev/null; docker start "$P-api-1" >/dev/null ;;
      stop-livekit) docker stop -t 1 "$P-livekit-1" >/dev/null ;;
      start-livekit) docker start "$P-livekit-1" >/dev/null ;;
    esac
    rm "$OUT/meeting-failure"
  fi
  sleep 0.1
done
wait "$driver"
