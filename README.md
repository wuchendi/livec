# livec

A web live streaming platform with co-hosting. See [requirements](docs/requirements.md) and [architecture](docs/architecture.md).

Streamers go live from OBS or the browser, alone or with up to three guests. Viewers watch, chat and open replays. Everything needs a sign-in as viewer, streamer or admin; admins create the users.

## Checks

```bash
(cd web && bun install && bun run lint && bun run typecheck && bun run test && bun run build)
bash deploy/check/rust.sh          # format, lint and test the service
bash deploy/check/alerts.sh        # configuration of Prometheus and its alert rules
bash deploy/check/m2.sh            # core flow against a real SRS
bash deploy/check/m3-cohost.sh     # co-host show in a browser
bash deploy/check/m4-recording.sh  # recording and replay
bash deploy/check/web.sh           # web app in a browser, against the development site
bash deploy/check/web.sh users     # the same for users and roles
bash deploy/check/web.sh publish   # the same for publishing from a phone and sharing a screen
```

The scripts need Docker, npm and access to the image and npm registries. They publish no host ports. `web.sh` and `web.sh publish` cannot run at the same time, because both go live as admin. `m2`, `m3` and `m4` build the image of the service and use the result of `bun run build`.

## Development

Run the environment inside the `station` container. Build the web app with `bun run build`, copy `deploy/.env.example` to `deploy/.env` and fill it in first.

```bash
bash deploy/dev/reset.sh              # deletes all data, then starts the services with sample users and rooms
PORT=19851 bun deploy/dev/server.js   # gives the front a local port; keep running, in tmux
nsl route livec-test 19851
PORT=19852 FRONT=livec-grafana-1 bun deploy/dev/server.js   # the same for Grafana
nsl route livec-metrics 19852
for p in api live rtc livekit replay; do nsl route livec:/$p 19851; done
(cd web && bun run dev)               # web app; keep running, in tmux
```

- Web app: `nsl get livec`. Last build of it, with the security headers: `nsl get livec-test`.
- Measurements: `nsl get livec-metrics`, user `admin` with `LIVEC_GRAFANA_PASSWORD` from `deploy/.env`. They come from `compose.monitoring.yml`, which keeps them for 30 days. Alerts show in Grafana under Alerting > Alert rules; nobody is notified.
- Users: `admin`, `streamer` and `viewer`. Their passwords are `LIVEC_ADMIN_PASSWORD` and `LIVEC_SEED_PASSWORD` in `deploy/.env`.
- OBS 30 or later: service WHIP, with the address the page shows. Turn B-frames off.
- Co-hosting is not available here yet: LiveKit needs its own public UDP port.
- WebRTC uses UDP 443 on the host. RTMP and the SRS management API are not published.
- Logs: `docker logs -f livec-api-1`, one JSON object per line. Successful reads show only with `LIVEC_LOG=livec_api=debug`. Each has the address of the client and the id of the request. What users and the service did is on the page 操作记录, which shows the same id.
- After a change of the service: `docker compose -f compose.yml -f compose.monitoring.yml -f compose.dev.yml up -d --build` in `deploy/`; without `--build` it only starts, and `down` stops. None of them deletes data, unless Compose asks whether to recreate a volume and you answer yes or pass `-y`. After a schema change: `reset.sh`.
- Images are pinned by digest. Dependabot updates those in the Compose files and the Dockerfile, which the scripts read; the ones in `deploy/check/lib.sh` are updated by hand.

### Remove the label `ai-agent` from an existing site

Volumes made by older Compose files have the label `ai-agent`, so a cleanup by that label deletes them while the site is down. `up -d` replaces the containers and the network, but asks whether to recreate the volumes. Answer no, and never pass `-y`: **`up -d -y` deletes the recordings, the measurements and the data of Grafana.** Without a terminal it keeps them, with their label.

These steps, run once with bash in `deploy/`, keep the data. Nobody may be live: the site is down while everything is copied twice and read again to compare it, which took 4 minutes for 2 GB on a busy host. The disk needs free space for one copy.

```bash
compose() { docker compose -f compose.yml -f compose.monitoring.yml -f compose.dev.yml "$@"; }
volumes() {
  docker run --rm -v livec_recordings:/site/recordings -v livec_prometheus:/site/prometheus -v livec_grafana:/site/grafana \
    -v livec-copy:/copy "$(bash image.sh caddy)" sh -ec "$1"
}
same='list() { cd $1; find . -exec stat -c "%a %u:%g %n" {} + | sort; find . -type f -exec sha256sum {} + | sort; }
  list /site >/tmp/site; list /copy >/tmp/copy; cmp /tmp/site /tmp/copy'
compose build api && compose down &&
  volumes "cp -a /site/. /copy/; $same" &&
  docker volume rm livec_recordings livec_prometheus livec_grafana &&
  compose create && volumes "cp -a /copy/. /site/; $same" &&
  compose up -d && echo done
```

If it does not print `done`, the data is still in the old volumes or in `livec-copy`. Afterwards check that replays play, then delete the copy: `docker volume rm livec-copy`.

## Backup

A backup is a dump of the database and a copy of the recordings. The database refers to the files, so keep and restore both together. Measurements, Grafana settings and `deploy/.env` are not included.

Run everything in one Bash shell in `deploy/`, starting with this. It takes the password out of the address, so that no process shows it, and makes new files readable only by you:

```bash
umask 077
url=$(sed -n 's/^LIVEC_DATABASE_URL=//p' .env)
login=${url%@*} password=${login#*://*:}
database=${login%":$password"}@${url##*@}
export PGPASSWORD=$(printf '%b' "${password//%/\\x}")
image=$(bash image.sh postgres)
run() { docker run --rm --label ai-agent=true "$@"; }
```

Back up while nobody is live and no recording is being processed; the service can keep running:

```bash
dir=~/livec-$(date +%Y%m%d-%H%M%S)
mkdir "$dir" &&
  run -e PGPASSWORD "$image" pg_dump -Fc -n public -d "$database" > "$dir/database.dump" &&
  run -v livec_recordings:/recordings:ro "$image" tar -cC /recordings . > "$dir/recordings.tar" &&
  echo "saved in $dir"
```

The database comes first: a recording added in between is then only an extra file, while the other order would give a replay without its file. Only a replay that is deleted in between comes back broken; delete it again.

Restoring **replaces all data** and needs the service stopped. `pg_restore --clean` drops the tables and creates them again, or changes nothing if it fails; `find -delete` then deletes all recordings. Set `dir` to the directory of the backup first; on a new machine, also run `docker compose up --no-start`:

```bash
docker compose stop &&
  run -i -e PGPASSWORD "$image" pg_restore --clean --if-exists --no-owner --no-acl --single-transaction -n public -d "$database" < "$dir/database.dump" &&
  run -i -v livec_recordings:/recordings "$image" sh -c \
    'find /recordings -mindepth 1 -delete && tar -xpC /recordings' < "$dir/recordings.tar" &&
  docker compose start
```

Keep the copies on another machine, and try a restore from time to time.
