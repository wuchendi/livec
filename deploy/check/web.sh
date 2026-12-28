#!/usr/bin/env bash
# Runs the web app in Chrome against a running site, by default the development site.
# Usage: web.sh [web|users|publish] [site]. Creates and deletes its own room and users; reads the admin's password from .env.
source "$(dirname "$0")/lib.sh"
CHECK=${1:-web} P=livec-${1:-web}-check
export SITE=${2:-https://livec.example.com}
setting() { sed -n "s/^$1=//p" .env; }
LIVEC_ADMIN_USERNAME=$(setting LIVEC_ADMIN_USERNAME) LIVEC_ADMIN_PASSWORD=$(setting LIVEC_ADMIN_PASSWORD)
export LIVEC_ADMIN_USERNAME=${LIVEC_ADMIN_USERNAME:-admin} LIVEC_ADMIN_PASSWORD
trap 'docker rm -f "$P-chrome" "$P-chrome-driver" >/dev/null 2>&1 || true' EXIT
start_chrome "$P-chrome"
drive "$P-chrome" "$CHECK" 125
