# livec

A web live streaming platform with co-hosting. See [requirements](docs/requirements.md) and [architecture](docs/architecture.md).

The core flow works for `standard` and `cohost` rooms: publishing, co-hosting, playback and recovery. The web app covers rooms, broadcasting, co-hosting, watching and replays. Everything needs a sign-in as viewer, streamer or admin. Admins create the users; there is no registration.

```bash
(cd web && bun install && bun run lint && bun run typecheck && bun run test && bun run build)
bash deploy/check/web.sh    # web app in a browser, against the development site
bash deploy/check/web.sh users  # the same for users and roles
bash deploy/check/rust.sh  # format, lint, test and build the Rust service
bash deploy/check/m2.sh    # core flow against a real SRS; run rust.sh first
bash deploy/check/m3-cohost.sh  # co-host show in a browser; run rust.sh first
bash deploy/check/m4-recording.sh  # recording and replay; run rust.sh first
bash deploy/check/m1a.sh   # OBS and browser to audience
bash deploy/check/m1b.sh   # co-host stage, composite and Ingress
```

The scripts need Docker, npm and access to the image and npm registries. They publish no host ports.

For development, run the environment inside the `station` container. Build with `rust.sh`, copy `deploy/.env.example` to `deploy/.env` and fill it in first.

```bash
(cd deploy && docker compose -p livec -f compose.yml -f compose.core.yml -f compose.dev.yml up -d)
nsl run -n livec-test -p 19851 -- bun deploy/dev/server.js   # forwarding, and the built web app; keep running, in tmux
for p in api live rtc livekit replay; do nsl route livec:/$p 19851; done
(cd web && bun install && bun run dev)                      # web app; keep running, in tmux
```

- Web app: `nsl get livec`. Last build of it (`bun run build` in `web/`): `nsl get livec-test`. The whole site needs a sign-in. When there are no users yet, the service creates the admin `admin` / `admin`, or the one in `LIVEC_ADMIN_USERNAME` and `LIVEC_ADMIN_PASSWORD` of `deploy/.env`; other users are created on the page 用户.
- OBS 30 or later: service WHIP, with the address the page shows. Turn B-frames off.
- Co-hosting is not available here yet: LiveKit needs its own public UDP port.
- WebRTC uses UDP 443 on the host. RTMP and the SRS management API are not published.
- Logs: `docker logs -f livec-api-1`, one JSON object per line. Successful reads show only with `LIVEC_LOG=livec_api=debug`. What users did is on the page 操作记录.
- After a rebuild: `docker restart livec-api-1`. Stop everything with `docker compose -p livec down`.
- Recordings are in the Docker volume `livec_recordings`; `down -v` deletes them.
