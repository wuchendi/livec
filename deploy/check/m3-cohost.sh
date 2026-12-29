#!/usr/bin/env bash
# Runs a co-host show with the web app in Chrome against real LiveKit, Egress and SRS servers, then removes everything.
source "$(dirname "$0")/lib.sh"
rm -f "$OUT/show-crash" "$OUT/show-api"
start livec-show compose.cohost.yml -- srs front livekit egress
until_ok "every service is healthy" 60 '[ "$("${COMPOSE[@]}" ps --format "{{.Health}}" | sort -u)" = healthy ]'
# The first start of its Chrome takes long on a slow disk; the limits below are for a show, not for that
until_ok "Egress can start Chrome" 90 \
  'docker exec "$P-egress-1" timeout 60 google-chrome --headless --no-sandbox --user-data-dir=/tmp/warm-up --dump-dom about:blank >/dev/null 2>&1'
# Browsers allow cameras and the session cookie only over HTTPS
"${RUN[@]}" -d --network "${P}_default" --name "$P-site" --network-alias site "$(bash image.sh caddy)" \
  caddy reverse-proxy --internal-certs --from https://site --to front:8080 >/dev/null
export SITE=https://site
start_chrome "$P-chrome" --network "${P}_default"
until_ok "site is up" 20 'curl_in -fk -o /dev/null https://site/ && [ "$(api GET /livez)" = ok ]'

until_ok "LiveKit and Egress are measured" 15 \
  'curl_in http://livekit:6789/metrics | grep -q "^livekit_" && curl_in http://egress:9091/metrics | grep "^livekit_node_cpu_load"'

# The driver asks for a crash of the composite or the service by creating a file
drive "$P-chrome" m3-cohost 150 -v "$PWD/../apps/web/node_modules/livekit-client/dist/livekit-client.umd.js:/livekit.js:ro" &
driver=$!
while kill -0 "$driver" 2>/dev/null; do
  if [ -e "$OUT/show-crash" ]; then rm "$OUT/show-crash"; docker restart -t 0 "$P-egress-1" >/dev/null; fi
  if [ -e "$OUT/show-api" ]; then rm "$OUT/show-api"; docker kill "$P-api-1" >/dev/null; docker start "$P-api-1" >/dev/null; fi
  sleep 0.5
done
wait "$driver"
