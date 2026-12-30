#!/usr/bin/env bash
# Prepares this server: creates .env with all passwords, and downloads the images of this commit. Starts nothing.
# Run it again after `git pull`; it adds new settings to .env and keeps the others. Usage: ./install.sh [domain], which the first run needs.
set -euo pipefail
cd "$(dirname "$0")"
umask 077
stop() { echo "$*" >&2; exit 1; }

docker compose version >/dev/null 2>&1 || stop "install Docker with the Compose plugin first"
# Sets a value that is empty in .env
fill() {
  local env=$'\n'$(<.env)$'\n'
  env=${env/$'\n'"$1="$'\n'/$'\n'"$1=$2"$'\n'}
  printf '%s' "${env#$'\n'}" >.env
}
secret() { od -An -N24 -tx1 /dev/urandom | tr -d ' \n'; }

if [ ! -e .env ]; then
  [ $# = 1 ] || stop "usage: ./install.sh <domain>"
  address=$(getent ahostsv4 "$1" | awk 'NR == 1 { print $1 }') || stop "$1 has no IPv4 address; add a DNS record of type A for this server first"
  # Servers often list their own name in /etc/hosts
  [[ ! $address =~ ^(0|10|127|169\.254|192\.168|172\.(1[6-9]|2[0-9]|3[01]))\. ]] ||
    stop "$1 is $address here, which is not public; copy .env.example to .env, set LIVEC_DOMAIN and SRS_CANDIDATE there, and run this again"
  cp .env.example .env
  fill LIVEC_DOMAIN "$1"
  fill SRS_CANDIDATE "$address"
fi
chmod 600 .env
# Settings that .env.example got since
[ -z "$(tail -c1 .env)" ] || echo >>.env
while IFS= read -r line; do
  [[ ! $line =~ ^[A-Z_]+= ]] || grep -q "^$BASH_REMATCH" .env || echo "$line" >>.env
done <.env.example
for name in LIVEC_ADMIN_PASSWORD LIVEC_GRAFANA_PASSWORD LIVEC_HOOK_SECRET LIVEC_PLAYBACK_SECRET LIVEKIT_API_SECRET POSTGRES_PASSWORD; do
  fill $name "$(secret)"
done
fill LIVEC_DATABASE_URL "postgres://livec:$(sed -n 's/^POSTGRES_PASSWORD=//p' .env)@postgres/livec"

# The images must fit the configuration in this directory
version=$(git rev-parse HEAD)
LIVEC_VERSION=$version docker compose pull ||
  stop "cannot download everything. Perhaps the images of commit $version are not published: CI does that about 30 minutes after a push, if all checks pass. Do not start the site; run this again later"
sed -i "s/^LIVEC_VERSION=.*/LIVEC_VERSION=$version/" .env
echo
echo "Ready. Start or upgrade the site with: docker compose up --wait --force-recreate"
echo "Sign in as admin; LIVEC_ADMIN_PASSWORD in .env is the password. Keep a copy of .env elsewhere."
