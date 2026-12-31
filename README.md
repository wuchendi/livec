# livec

A web live streaming platform. See [requirements](docs/requirements.md) and [architecture](docs/architecture.md).

Streamers go live from OBS or the browser, can announce a broadcast and get a reminder before it, and see afterwards how many people watched. They cut clips from replays and download both as MP4. Viewers watch, chat and open replays and clips. Whoever has the link of an open room can watch it live and read its chat; a room can also have a password or be only for invited users. Everything else needs a sign-in as viewer, streamer or admin, and admins create the users.

**Experimental**: co-hosting with up to three guests, and meetings with a chat for up to 10 people by link, also without an account, with the profile `cohost`. It has public ports of its own, so it works next to other broadcasts, but it has been tried only inside one network, not over the internet yet.

## Install

Needs a Linux server (x86-64) with Git, Docker with Compose, at least 2 processors, and a domain with a DNS record of type A for it, without AAAA. Open TCP 80 and 443 and UDP 8000 in the firewall of the provider, and with the profile `cohost` also UDP 7882 and TCP 7881.

```bash
git clone https://github.com/wuchendi/livec.git && cd livec
./install.sh live.example.com
docker compose up --wait
```

Sign in as `admin` with `LIVEC_ADMIN_PASSWORD` from `.env`. Keep a copy of that file elsewhere: without it nobody can open the database.

- **Upgrade**: end all broadcasts and run `scripts/backup.sh`, then `git pull && ./install.sh && docker compose up --wait --force-recreate`. The site is away for less than a minute. `install.sh` downloads the images of exactly this commit and stops if CI has not published them, which takes about 30 minutes after a push; the site then keeps running as before. To go back, unless the schema has changed: `git checkout <commit>` and the same commands without `git pull`; `git switch main` returns.
- **Settings** are in `.env`. `COMPOSE_PROFILES` chooses the optional services. Co-hosting and meetings need `cohost` there. For another database, remove `database` there and set `LIVEC_DATABASE_URL` before the first start; it needs PostgreSQL 17 or later. The domain must lead to the server itself, not to a CDN. `LIVEC_TRANSCODES` limits the broadcasts that can be watched in 720p and 480p at the same time, 2 by default and 0 for none: each takes about one processor core while somebody watches a lower quality, and the service uses at most two.
- **Own changes** of the services go in `docker-compose.override.yml`, which Git ignores.
- **Status and logs**: `docker compose ps`, `docker compose logs -f api`. If the front stays unhealthy it has no certificate yet: `docker compose logs front` tells why. Never use `down --volumes`: it deletes all data.
- **Measurements**: `ssh -L 3000:127.0.0.1:3000 <server>`, then `http://localhost:3000`, user `admin` with `LIVEC_GRAFANA_PASSWORD`. They stay for 30 days. Alerts show in Grafana under Alerting > Alert rules, and go to the channels that an admin adds on the page 通知.
- A server in mainland China needs a filed domain before ports 80 and 443 work.

### Backup

```bash
scripts/backup.sh                             # saves the database and the recordings below ~/livec-backups
scripts/restore.sh ~/livec-backups/<time>     # replaces ALL data and stops the site meanwhile
```

Back up while nobody is live and no recording is being processed. Only a replay that is deleted during the backup comes back broken; delete it again. The database dump holds the secrets of the notification channels. Measurements, the settings of Grafana, MP4 files for download, and `.env` are not included. On a new server, put the old `.env` in place, set `SRS_CANDIDATE` to the new address, run `./install.sh` and start the site before restoring. Keep the copies on another machine, and try a restore from time to time.

## Checks

```bash
bun install && bun run lint && bun run typecheck && bun run test
bash checks/rust.sh          # format, lint and test the service
bash checks/alerts.sh        # configuration of Prometheus and Alertmanager, and the alert rules
bash checks/core.sh          # core flow against a real SRS
bash checks/cohost.sh        # co-host show in a browser
bash checks/meeting.sh       # meeting beside a co-host show in browsers, with failures of the network and the servers
bash checks/meeting-load.sh  # delay, breaks and load of a meeting with 10 people for 10 min; not in CI, needs 8 cores to itself
bash checks/effects.sh       # effects of camera and microphone in a browser
bash checks/recording.sh     # recording, replay, clips and MP4 files
bash checks/transcode.sh     # lower qualities: playback, limit, cost and delay
bash checks/install.sh       # installation, upgrade, backup and restore
bash checks/web.sh           # web app in a browser, the delay of each format, and the choice of the quality
bash checks/web.sh users     # the same for users and roles
bash checks/web.sh publish   # the same for publishing from a phone and sharing a screen
```

The scripts need Docker, npm and access to the image and npm registries; `effects.sh` also downloads a photo from Wikimedia Commons. They build the images themselves and publish no host ports. `web.sh` can also check a running site: `bash checks/web.sh publish https://live.example.com` reads the password of the admin from `.env`, and creates and deletes its own room and users. On the same site `web` and `publish` cannot run at the same time, because both go live as admin.

After a push to `main`, CI publishes the images as `ghcr.io/wuchendi/livec-api` and `livec-front`.

## Development

Run the environment inside the `station` container. Copy `.env.example` to `.env` and fill it in first, with `LIVEC_VERSION=dev` and the two settings at its end.

```bash
bash deploy/dev/reset.sh              # deletes all data, then starts the services with sample users and rooms
PORT=19851 bun deploy/dev/server.js   # gives the front a local port; keep running, in tmux
nsl route livec-test 19851
PORT=19852 FRONT=livec-grafana-1 bun deploy/dev/server.js   # the same for Grafana
nsl route livec-metrics 19852
for p in api live low rtc livekit replay clip download; do nsl route livec:/$p 19851; done
bun run dev                           # web app; keep running, in tmux
```

- Web app: `nsl get livec`, only for the domain in `LIVEC_DOMAIN`. Its last image, with the security headers: `nsl get livec-test`. Measurements: `nsl get livec-metrics`.
- Users: `admin`, `streamer` and `viewer`. Their passwords are `LIVEC_ADMIN_PASSWORD` and `LIVEC_SEED_PASSWORD` in `.env`.
- OBS 30 or later: service WHIP, with the address the page shows. Turn B-frames off.
- WebRTC uses UDP 443 on the host. RTMP and the SRS management API are not published.
- Logs: `docker logs -f livec-api-1`, one JSON object per line. Successful reads show only with `LIVEC_LOG=livec_api=debug`. Each has the address of the client and the id of the request. What users and the service did is on the page 操作记录, which shows the same id.
- After a change of the service: `docker compose up -d --build`. After a schema change: `reset.sh`.
- Images use the tag of a major version, or of a minor one where there is no other, so a new download brings fixes. SRS has an exact version, because publishing and recording depend on it. Dependabot proposes new versions for `docker-compose.yml` and the `Dockerfile`; the images in `checks/lib.sh` are updated by hand. A new major version of PostgreSQL cannot open the data of the old one: it needs a backup and a restore.
