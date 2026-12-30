# livec Architecture

Requirements are in [requirements.md](requirements.md).

## Overview

```text
standard:  OBS (RTMP, WHIP) --+
           Browser (WHIP) ----+-------------> SRS --> FLV / HLS --> front --> audience
                                               ^
cohost:    Browser of streamer +               | RTMP
           Browsers of guests -+--> LiveKit --> Egress

           Rust service <-- callbacks / control --> SRS, LiveKit
              |
           PostgreSQL
```

## Components

| Component | Responsibility |
|---|---|
| Rust service (axum) | Accounts, rooms, credentials, state, stage control, chat, recordings |
| PostgreSQL | Source of truth for all business state |
| SRS | Ingest for `standard` mode, protocol conversion, recording, delivery |
| LiveKit | Real-time audio and video between people on stage |
| LiveKit Egress | Composites a stage and pushes it to SRS |
| FFmpeg | Cuts recorded files into HLS replays without re-encoding; started by the service |
| Caddy (`front`) | The only public entry besides WebRTC: serves the web app and replays, forwards to the service, SRS and LiveKit, sets the security headers, and hides the management APIs |
| Prometheus, Grafana, Alertmanager | Collect and show measurements, and tell the service about alerts; optional, with the profile `monitoring` |
| Redis | Coordination between LiveKit services; not used for business data |
| React web app | Watching, publishing, stage and administration |

The front gets a certificate for `LIVEC_DOMAIN` and ends HTTPS. It also listens on port 8080 without HTTPS, for the development site or another proxy, which must keep the original `Host`, because the service compares it with `Origin`, and send `X-Forwarded-For` from a private network. It takes the last public address in there and passes it to the service as `X-Real-IP`; what clients claim is ignored.

## Code layout

```text
Cargo.toml, package.json   Rust and Bun workspaces
Dockerfile                 images of the service and the front
crates/livec-api/src       routers, sign-in, the memory copy and the reconciler
  modules/                 by subject: routes, rules and PostgreSQL access
  servers/                 SRS and LiveKit
  kit/                     helpers without knowledge of the product
migrations                 schema
apps/web/src               web app
  app/                     routes and providers
  features/                by subject
  shared/                  components, page frame (components/shell) and helpers
install.sh                 creates .env and downloads the images
docker-compose.yml         all services; profiles for the optional ones
deploy                     configuration of the services, and the development site (dev/)
scripts                    backup and restore
checks                     checks against real servers
```

The service is one crate, `livec-api`. Split it when a second consumer needs the core.

A module has only the files that it needs: `mod.rs` with its routes and handlers, `dto.rs` with the types of requests and answers, `service.rs` with rules, and `repo.rs` with its methods of `Store`. Such a method holds a change together with its audit entry and the refresh of the memory copy, so that no caller can forget one. What several modules need is outside of them.

## Key rules

- **State**: callbacks are hints. Conditional database updates decide every transition; one function ends broadcasts, and its callers choose and lock them in the same transaction. The reconciler repairs missed transitions. A round takes a fixed number of queries.
- **Memory copy**: the service keeps all rooms with their latest broadcast in memory, and reads them again after each change of them and each round. Changes that wait at the same time share the next read, but never one that already runs, because it may miss them. The replays of a room are read when somebody first asks for them, and forgotten after each change that can affect them, also when its commit fails, because it may be stored anyway. Sessions are cached for 5 minutes and dropped at once when the user changes. Polling therefore needs no query. This allows **one instance** of the service only.
- **Changes**: requests that change something finish without their client. Each runs in a task of its own once its body has arrived, so a client that hangs up, or the time limit of 10 s, gives up only the answer. Its log line then has the real status.
- **Live signal**: the stream in SRS shows that the audience has a picture. In `cohost` mode the streamer must also be present in the LiveKit room.
- **Stage**: LiveKit is behind a trait, so rules are tested without it. A guest is a user account with at most one request at a time, and may ask 5 times in 60 s. Leaving always works.
- **Effects**: everything is computed on the device of the user, by one module (`features/effects`) that knows nothing of publishing. A worker draws the camera with WebGL 2; where the browser cannot hand pictures to a worker, a canvas in the page does, with its clock in a worker. Both go on while the tab is in the background; phones stop the camera there. The files that find people come from the own site and load when a background is chosen, those that draw with the first effect. For them the policy of the front allows `wasm-unsafe-eval`, and the build removes the statistics that the library sends to its maker. A device below 24 pictures per second gets cheaper steps one after the other, never back, and none removes a background. After a failure the plain camera goes on and the streamer is told; the next change of a setting tries again. Before the first picture it is different: if a chosen background does not load, nothing is published until the streamer agrees to show the room. Choices, also an own picture, stay in the browser.
- **Chat**: posts use HTTP and delivery uses SSE. Messages belong to the room, so people can write without a broadcast. A new connection gets the last 200, which takes one query. Whatever changes the state also marks in the chat where a broadcast went live or ended.
- **Guests**: without a session, only a room and its chat can be read, by whoever has the link. Guests get the same signed playback addresses as users. Replays, lists and all changes need a session.
- **People online**: users and guests with an open chat connection to the room, without its owner. Guests are told apart by a fingerprint that the browser computes for each visit and nothing stores. It only counts: equal devices share one, and a client can send any. Guests of one network (IPv4 address or IPv6 /64) share 200 connections. Each person counts once, and for 5 s after a disconnect, because clients reconnect every 5 minutes.
- **Losing rights**: banning or deleting a user ends the broadcasts in the user's rooms, takes the user off every stage and ends all sessions. Taking the streamer role away, also from an admin, ends only the broadcasts: viewers may be guests, so a seat on somebody else's stage stays.
- **Sign-in**: the session is in the cookie `__Host-livec`, which scripts cannot read. Requests that change something need an `Origin` equal to the host.
- **Sign-in limit**: 20 wrong passwords in 5 minutes pause sign-in for the address of the client, an IPv6 /64 network counting as one. Usernames are never paused, because then anybody could lock out an admin. An attack from very many addresses is therefore only slowed by the password hash.
- **Audit log**: entries copy names, so they stay readable. The store writes the entry in the transaction of the change, for users and for the service itself, so a change without its entry does not happen. Only what changes nothing in the database, such as a refused sign-in, goes on when its entry cannot be written. Entries never hold passwords, keys, or usernames that do not exist. They stay for 180 days.
- **Recordings**: two independent loops prepare replays and clean up, so a slow conversion delays no deletion, and one failed deletion no other. FFmpeg has 30 minutes for each recorded file; after that the file counts as failed, as after an error of FFmpeg. Exit status 0 is not trusted, because FFmpeg does not report a full disk: the file also counts as failed when its playlist has no end, or a segment is missing, empty or not made of whole MPEG-TS packets. A failed file ends the attempt and nothing is published, because the cause may be temporary. Once the broadcast ended over an hour ago, the replay is published without the failed files, and the audit entry gives their number as `missing_parts`. After an attempt that failed for any reason, the same broadcast pauses for 5 minutes, or until a restart, while others go on. A file that FFmpeg reads without an error but that has nothing playable, such as one without frames, is left out at once and does not count as missing. A broadcast without anything playable is given up after the hour. An attempt starts from the beginning, and recorded files are deleted only after the replay that contains them is stored; the others stay until the retention period ends. The cleanup leaves alone the recorded files of rooms with a broadcast that has not ended or is not processed yet, unless the room was deleted, and unfinished replays, which only the preparing loop removes.
- **Playback addresses**: FLV addresses are checked by SRS asking the service when a player connects. HLS and replay addresses hold an expiry and a signature in the path, and the front asks the service about every file. A signature covers the kind of address (FLV, HLS or replay), so it opens no other.
- **Errors**: the service answers `{"error": "<code>"}`; the web app holds the texts.
- **Containers**: every service has a health check, starts after those it needs and restarts after a crash. Only what the checks start has the label `ai-agent`, so a cleanup by it spares the site. The service, SRS and the front run as user 10001 with a read-only root and limits. Logs hold no keys or signatures: the front drops addresses, and the SRS output is filtered.
- **Measurements**: the internal port serves `/metrics`; SRS, LiveKit and Egress have exporters of their own. `livec_refresh_seconds` is the time of each read of the memory copy. `livec_reconcile_success_timestamp_seconds` is the time of the last complete reconcile round, `livec_recorder_success_timestamp_seconds` that of the last complete round of the cleanup loop; both begin with the start of the service. A reconcile round is complete when the database had no error and SRS gave its streams; an unreachable LiveKit does not matter, because standard rooms work without it, nor does a single request to a media server that failed and is repeated. A cleanup round is complete when every deletion and both of its measurements succeeded. These are `livec_replays_waiting`, the ended broadcasts whose recording is not processed yet, missing until the first count succeeds, and `livec_recordings_free_bytes`, the space that the service may still use on the volume of the recordings, missing while it cannot be read. The cleanup loop takes both, so a stuck preparation does not make the recorder look stopped but shows as waiting replays. `livec_replay_failures_total` counts the failed attempts to convert a recorded file, not conversions that were cut off by a stop or a deleted file, nor files with nothing playable. Players report playing and stalled time and the time to the first picture every 30 s, so a user could falsify them. A stall that lasts until the player closes does not count, because the end of a broadcast looks the same. Prometheus evaluates the alert rules in `deploy/monitoring/alerts.yml`; Grafana shows them, and Alertmanager sends them to the internal port of the service. Nothing reports that Prometheus, Alertmanager or the whole host is down.
- **Notifications**: the store announces an event after its commit, and one loop delivers it to the channels that chose it, once and without a second try. The page lists every message with its text, receiver and result for 30 days, also after the channel is deleted; what Alertmanager sends itself is missing there. An event that the service had not delivered when it stopped is lost. A webhook gets `{event, at_ms, title, text, room}` as JSON, with the key as bearer token. Its host is resolved once and the connection goes to the checked addresses: private ones are allowed, link-local and reserved ones are not, and redirects are not followed. Alertmanager resolves names by itself, so for its one alert only an address given as a number is checked. Browsers of admins get events through a stream while a page is open, so a closed browser gets nothing. When the service is down, Alertmanager sends that alert itself to webhooks and Telegram, in the same format. For this the service writes the configuration of Alertmanager, with the secrets, to a volume that only the two share, whenever a channel changes. Secrets are not encrypted in the database either; the API never returns them, a new address of a webhook needs its key again, and the audit log only has the kind of a channel, because an address may hold a key.
- **Stopping**: on SIGTERM the service ends open chats, which reconnect, and finishes running requests, changes whose client has gone, and what background work is at. Only a conversion by FFmpeg is cut off, and repeated from the beginning after the next start. After 15 s it exits anyway. Background work continues safely after a crash, but a change that is cut off may lack its chat mark.
- **CDN**: once viewers no longer connect to SRS directly, URL signing moves to the CDN and the audience has to be counted without the chat of a single process.

## Measured media behaviour

Measured on 2026-12-25 with SRS 7.0-r0, LiveKit 1.14.1, Egress 1.16.0 and Chrome 158 on one 8-core host. Inputs were 1080p30 at 4 Mbps over RTMP and 720p30 from the browser.

| Path | Delay |
|---|---|
| RTMP to HTTP-FLV / HLS | 1.5 s / 8.8 s |
| Browser to HTTP-FLV / HLS | 0.5 s / 9.6 s |
| Between browsers on a stage | 50 to 70 ms |
| Composite to HTTP-FLV / HLS | 1.6 s / 9.1 s |

One composite of four simple test pictures takes 1.6 to 2.1 cores and about 860 MB. Real cameras cost more.

Settings that these results depend on:

- `guess_has_av off`: otherwise some FLV headers miss the audio flag and mpegts.js plays no sound.
- `init_rate_from_sdp on`: otherwise the first HLS segments of a browser stream have no audio and hls.js stops.
- `pli_for_rtmp 2.0`, an Egress keyframe interval of 2 s, and `hls_fragment` below it: otherwise segments and the HLS delay double.
