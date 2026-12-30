#!/usr/bin/env bash
# Installs a copy of the repository like on a server, upgrades it, restores a backup, and removes everything.
# Builds the images instead of downloading them. The certificate comes from Caddy's own authority.
source "$(dirname "$0")/lib.sh"
P=livec-install DOMAIN=live.localhost COPY=$OUT/install
export COMPOSE_PROJECT_NAME=$P HOME=$COPY/home
COMPOSE=(docker compose)
clean() { [ ! -d "$COPY" ] || { cd "$COPY" && stop; cd /; rm -rf "$COPY"; }; }
clean
trap clean EXIT
mkdir -p "$HOME/bin"
git ls-files -z --cached --others --exclude-standard | xargs -0 sh -c 'for f; do [ ! -e "$f" ] || printf "%s\0" "$f"; done' - | xargs -0 cp --parents -t "$COPY"
cd "$COPY"
run() { "$@" >"$OUT/$P.log" 2>&1; }
must() { run "$@" || { tail -20 "$OUT/$P.log"; fail "$*"; }; } # must <command>
setting() { sed -n "s/^$1=//p" .env; }

! run ./install.sh && ! run ./install.sh missing.invalid && grep -q 'no IPv4 address' "$OUT/$P.log" && ! run ./install.sh $DOMAIN && grep -q "not public" "$OUT/$P.log" && [ ! -e .env ] \
  && pass "without a public address nothing changes" || fail "arguments: $(tail -3 "$OUT/$P.log")"

# Stand in for DNS, and for a commit whose images nobody has published
VERSION=0000000000000000000000000000000000000000
printf '#!/bin/sh\necho "192.0.2.10 STREAM $2"\n' >"$HOME/bin/getent"
printf '#!/bin/sh\necho %s\n' $VERSION >"$HOME/bin/git"
chmod +x "$HOME"/bin/*
export PATH=$HOME/bin:$PATH
! run ./install.sh $DOMAIN && grep -q 'are not published' "$OUT/$P.log" && [ -z "$(setting LIVEC_VERSION)" ] && ! docker compose config -q 2>/dev/null \
  && pass "without the images of this commit nothing can start" || fail "missing images: $(tail -3 "$OUT/$P.log")"
rm .env

# Labels what the check starts, and publishes no ports of this machine
sed 's/=$/=x/' .env.example >.env.x
services=$(docker compose --env-file .env.x config --format json)
ports() { jq -r '.services[] | .ports // [] | .[] | "\(.host_ip):\(.published)/\(.protocol)"' | LC_ALL=C sort | tr '\n' ' '; }
default=$(ports <<<"$services") cohost=$(COMPOSE_PROFILES=database,monitoring,cohost docker compose --env-file .env.x config --format json | ports)
[ "$default" = "0.0.0.0:443/tcp 0.0.0.0:80/tcp 0.0.0.0:8000/udp 127.0.0.1:3000/tcp " ] \
  && [ "$cohost" = "0.0.0.0:443/tcp 0.0.0.0:7881/tcp 0.0.0.0:7882/udp 0.0.0.0:80/tcp 0.0.0.0:8000/udp 127.0.0.1:3000/tcp " ] \
  && pass "only the intended ports are public" || fail "ports: $default, with cohost: $cohost"
{
  jq -r '"services:", (.services | keys[] | "  \(.): {labels: {ai-agent: \"true\"}, ports: !reset []\(if . == "api" or . == "front" then ", pull_policy: never, image: ai-agent/livec-\(.), build: {labels: {ai-agent: \"true\"}}" else "" end)}"),
    "volumes:", (.volumes | keys[] | "  \(.): {labels: {ai-agent: \"true\"}}"), "networks: {default: {labels: {ai-agent: \"true\"}}}"' <<<"$services"
} >docker-compose.override.yml
must docker compose --env-file .env.x build api front

must ./install.sh $DOMAIN
[ "$(setting SRS_CANDIDATE)" = 192.0.2.10 ] && [ "$(setting LIVEC_VERSION)" = $VERSION ] || fail "address or version"
[ "$(stat -c %a .env)" = 600 ] || fail "others can read .env"
for name in LIVEC_ADMIN_PASSWORD LIVEC_GRAFANA_PASSWORD LIVEC_HOOK_SECRET LIVEC_PLAYBACK_SECRET LIVEKIT_API_SECRET POSTGRES_PASSWORD; do
  value=$(setting $name); [ ${#value} = 48 ] && ! grep -qF "$value" "$OUT/$P.log" || fail "$name is missing or was printed"
done
pass "installing creates secrets and does not print them"
before=$(grep -v ^LIVEC_GRAFANA_PASSWORD= .env | sort)
sed -i '/^LIVEC_GRAFANA_PASSWORD=/d' .env
must ./install.sh
[ -n "$(setting LIVEC_GRAFANA_PASSWORD)" ] && [ "$(grep -v ^LIVEC_GRAFANA_PASSWORD= .env | sort)" = "$before" ] \
  && pass "an older .env gets new settings" || fail "new settings"
must docker compose up --wait
pass "everything starts"
"${RUN[@]}" -d --network "${P}_default" --name "$P-tools" --entrypoint sleep "$CURL_IMAGE" 900 >/dev/null

LIVEC_ADMIN_PASSWORD=$(setting LIVEC_ADMIN_PASSWORD)
site() { curl_in --cacert /tmp/root.crt --connect-to "$DOMAIN:443:front:443" --connect-to "$DOMAIN:80:front:80" "$@"; }
docker exec "$P-front-1" cat /certificates/caddy/pki/authorities/local/root.crt | docker exec -i "$P-tools" sh -c 'cat >/tmp/root.crt'
site "https://$DOMAIN/" | grep -q '<div id="root">' && pass "HTTPS serves the web app" || fail "HTTPS"
[ "$(site -o /dev/null -w '%{http_code} %{redirect_url}' "http://$DOMAIN/")" = "308 https://$DOMAIN/" ] && pass "HTTP leads to HTTPS" || fail "redirect"
COOKIE=$(site -i -H "Origin: https://$DOMAIN" -H 'Content-Type: application/json' \
  -d "{\"username\":\"admin\",\"password\":\"$LIVEC_ADMIN_PASSWORD\"}" "https://$DOMAIN/api/session" | sed -n 's/^set-cookie: \([^;]*\).*/\1/Ip')
[ -n "$COOKIE" ] && pass "the admin signs in" || fail "sign-in"
new_room
room() { [ "$(site -H "Cookie: $COOKIE" "https://$DOMAIN/api/rooms/$ROOM" | jq -r .room.id)" = "$ROOM" ]; }

certificate() { docker exec "$P-front-1" sh -c 'cat /certificates/caddy/certificates/*/*/*.crt' | md5sum; }
settings=$(md5sum .env) before=$(certificate)
must ./install.sh
must docker compose up --wait --force-recreate
room && [ "$(md5sum .env)" = "$settings" ] && [ "$(certificate)" = "$before" ] && pass "an upgrade keeps data, certificate and secrets" || fail "upgrade"

docker exec "$P-api-1" sh -c "head -c 100000 /dev/urandom >/recordings/older"
must scripts/backup.sh
[ "$(api_code DELETE "/api/rooms/$ROOM")" = 204 ] || fail "delete room"
docker exec "$P-api-1" sh -c 'rm /recordings/older; touch /recordings/newer'
BACKUP=$(echo "$HOME"/livec-backups/*)
cp -r "$BACKUP" "$HOME/damaged"; truncate -s 50000 "$HOME/damaged/recordings.tar"
! run scripts/restore.sh "$HOME/damaged" && grep -q 'nothing was changed' "$OUT/$P.log" && docker exec "$P-api-1" test -e /recordings/newer \
  && pass "a damaged backup changes nothing" || fail "damaged backup: $(tail -3 "$OUT/$P.log")"
must scripts/restore.sh "$BACKUP"
room && [ "$(docker exec "$P-api-1" sh -c 'cd /recordings && touch x && ls -d older newer 2>/dev/null')" = older ] \
  && pass "a backup brings everything back" || fail "restore"
