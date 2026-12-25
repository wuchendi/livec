#!/usr/bin/env bash
# Runs the web app in Chrome against a running site, by default the development site.
# Usage: web.sh [web|users] [site]. Creates and deletes its own room and users; needs the admin's password in .env if it is not `admin`.
set -euo pipefail
cd "$(dirname "$0")/.."
CHECK=${1:-web}
export SITE=${2:-https://livec.example.com}
setting() { sed -n "s/^$1=//p" .env; }
LIVEC_ADMIN_USERNAME=$(setting LIVEC_ADMIN_USERNAME) LIVEC_ADMIN_PASSWORD=$(setting LIVEC_ADMIN_PASSWORD)
export LIVEC_ADMIN_USERNAME=${LIVEC_ADMIN_USERNAME:-admin} LIVEC_ADMIN_PASSWORD=${LIVEC_ADMIN_PASSWORD:-admin}
OUT=$(mkdir -p ../.tmp && cd ../.tmp && pwd)
TMP=$OUT/$CHECK-$$
C=livec-$CHECK-check
trap 'docker rm -f "$C" "$C-driver" >/dev/null 2>&1 || true; rm -rf "$TMP"' EXIT
mkdir "$TMP"
npm install --prefix "$TMP" --no-save --silent playwright-core@1.66.1
cp "check/$CHECK.mjs" "$TMP/"
docker run -d --label ai-agent=true --name "$C" --shm-size 1g --entrypoint google-chrome zzci/chrome:latest \
  --headless=new --no-sandbox --remote-debugging-port=9222 --user-data-dir=/dev/shm/profile --lang=zh-CN \
  --use-fake-device-for-media-stream --use-fake-ui-for-media-stream --autoplay-policy=no-user-gesture-required \
  --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --window-size=1280,800 about:blank >/dev/null
for _ in $(seq 40); do docker logs "$C" 2>&1 | grep -q 'DevTools listening' && break; sleep 0.5; done
timeout -k 2 125 docker run --rm --label ai-agent=true --name "$C-driver" --network "container:$C" -e SITE -e LIVEC_ADMIN_USERNAME -e LIVEC_ADMIN_PASSWORD \
  -v "$TMP:$TMP:ro" -v "$OUT:/out" -w "$TMP" mcr.microsoft.com/playwright:v1.66.1-noble node "$CHECK.mjs"
