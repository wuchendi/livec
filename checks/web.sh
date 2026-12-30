#!/usr/bin/env bash
# Runs the web app in Chrome against real servers, by default a private copy that it removes afterwards.
# Usage: web.sh [web|users|publish] [site]. On a running site it creates and deletes its own room and users, and reads the admin's password from .env.
source "$(dirname "$0")/lib.sh"
CHECK=${1:-web} P=livec-${1:-web}-check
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
# The web check watches how the player returns to WHEP, which takes over a minute
drive "$P-chrome" "$CHECK" "$([ "$CHECK" = web ] && echo 170 || echo 125)"
