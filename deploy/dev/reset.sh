#!/usr/bin/env bash
# Deletes everything on the development site, creates the database again and adds sample users and rooms. Reads deploy/.env.
set -euo pipefail
cd "$(dirname "$0")/.."
setting() { sed -n "s/^$1=//p" .env; }
for name in LIVEC_DATABASE_URL LIVEC_ADMIN_PASSWORD LIVEC_SEED_PASSWORD LIVEC_GRAFANA_PASSWORD; do
  [ -n "$(setting $name)" ] || { echo "set $name in deploy/.env first"; exit 1; }
done
POSTGRES=$(bash image.sh postgres)
COMPOSE=(docker compose -f compose.yml -f compose.monitoring.yml -f compose.dev.yml)

# postgres://user:password@host:port/database?options; passed as variables because arguments are visible to others
url=$(setting LIVEC_DATABASE_URL) && url=${url#*://}
login=${url%@*} place=${url##*@} password=${login#*:}
address=${place%%/*} database=${place#*/}
PGPASSWORD=$(printf '%b' "${password//%/\\x}")
export PGPASSWORD PGUSER=${login%%:*} PGHOST=${address%:*} PGPORT=${address##*:} PGDATABASE=${database%%\?*}
sql() {
  docker run --rm -i --label ai-agent=true -e PGPASSWORD -e PGUSER -e PGHOST -e PGPORT -e PGDATABASE -e PGSSLMODE=require \
    "$POSTGRES" psql -Xqtv ON_ERROR_STOP=1
}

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

"${COMPOSE[@]}" build --quiet api >/dev/null
"${COMPOSE[@]}" down --remove-orphans
sql <<'SQL'
set client_min_messages = warning;
do $$ declare name text; begin
  for name in select tablename from pg_tables where schemaname = 'public' loop
    execute format('drop table public.%I cascade', name);
  end loop;
end $$;
SQL
docker run --rm --label ai-agent=true -v livec_recordings:/recordings "$POSTGRES" \
  sh -c 'find /recordings -mindepth 1 -delete && chown 10001:10001 /recordings'
"${COMPOSE[@]}" up -d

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
call "$streamer" /rooms -o /dev/null <<<'{"name": "连麦示例", "mode": "cohost"}'
echo "ready: users $(setting LIVEC_ADMIN_USERNAME), streamer and viewer; passwords are in deploy/.env"
