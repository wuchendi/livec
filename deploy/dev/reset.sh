#!/usr/bin/env bash
# Deletes everything on the development site, creates the database again and adds sample users and rooms. Reads .env.
set -euo pipefail
cd "$(dirname "$0")/../.."
source scripts/lib.sh
setting() { sed -n "s/^$1=//p" .env; }
[[ $(setting COMPOSE_FILE) == *deploy/dev/compose.yml ]] && [ -n "$(setting LIVEC_SEED_PASSWORD)" ] ||
  { echo "this is not a development site: .env has no COMPOSE_FILE with deploy/dev/compose.yml, or no LIVEC_SEED_PASSWORD" >&2; exit 1; }
has_profile() { [[ ,$(setting COMPOSE_PROFILES), == *,$1,* ]]; }
# With the profile `database`, the server runs here
start_database() { ! has_profile database || docker compose up --wait postgres; }
sql() { postgres psql -Xqtv ON_ERROR_STOP=1 -d "$database"; }

start_database
live=$(sql <<'SQL'
select to_regclass('public.broadcasts') is not null as ready \gset
\if :ready
select count(*) from broadcasts where status in ('live', 'interrupted');
\else
select 0;
\endif
SQL
)
[ "$((live))" = 0 ] || { echo "somebody is live; end the broadcast first"; exit 1; }

docker compose build --quiet api front >/dev/null
docker compose down --volumes --remove-orphans
start_database
sql <<'SQL'
set client_min_messages = warning;
do $$ declare name text; begin
  for name in select tablename from pg_tables where schemaname = 'public' loop
    execute format('drop table public.%I cascade', name);
  end loop;
end $$;
SQL
docker compose up --wait

SITE=http://livec-front-1:8080
until [ "$(curl -s -o /dev/null -w "%{http_code}" "$SITE/api/me")" = 401 ]; do sleep 1; done
call() { # call <cookie> <path>; reads the body from stdin
  curl -sS --fail-with-body -H "Origin: $SITE" -H "Cookie: $1" -H 'Content-Type: application/json' -d @- "${@:3}" "$SITE/api$2"
}
sign_in() { # sign_in <name> <setting with the password>
  PASSWORD=$(setting "$2") jq -n --arg name "$1" '{username: $name, password: env.PASSWORD}' |
    call '' /session -o /dev/null -D - | sed -n 's/^set-cookie: \([^;]*\).*/\1/Ip'
}
admin=$(sign_in "$(setting LIVEC_ADMIN_USERNAME)" LIVEC_ADMIN_PASSWORD)
for name in streamer viewer; do
  PASSWORD=$(setting LIVEC_SEED_PASSWORD) jq -n --arg name "$name" '{username: $name, password: env.PASSWORD, role: $name}' | call "$admin" /users -o /dev/null
done
streamer=$(sign_in streamer LIVEC_SEED_PASSWORD)
call "$streamer" /rooms -o /dev/null <<<'{"name": "示例房间", "mode": "standard", "description": "用来试播的房间。\n每周五晚上八点开播。"}'
! has_profile cohost || call "$streamer" /rooms -o /dev/null <<<'{"name": "连麦示例", "mode": "cohost"}'
echo "ready: users $(setting LIVEC_ADMIN_USERNAME), streamer and viewer; passwords are in .env"
