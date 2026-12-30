# livec Architecture

Requirements are in [requirements.md](requirements.md).

## Overview

```text
standard:  OBS (RTMP, WHIP) --+
           Browser (WHIP) ----+-------------> SRS --> FLV / HLS --> front --> audience
                                                 `--> WHEP (WebRTC) -----> audience
                                               ^
cohost:    Browser of streamer +               | RTMP
           Browsers of guests -+--> LiveKit --> Egress

lower qualities:                         SRS --> FFmpeg --> SRS --> as above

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
| LiveKit | Real-time audio and video between people on stage; optional like Egress and Redis, with the profile `cohost` |
| LiveKit Egress | Composites a stage and pushes it to SRS |
| FFmpeg | Cuts recorded files into HLS replays without re-encoding, and produces lower qualities of live streams; started by the service |
| Caddy (`front`) | The public entry for everything except WebRTC: serves the web app and replays, forwards to the service, SRS and LiveKit, sets the security headers, and hides the management APIs |
| Prometheus, Grafana, Alertmanager | Collect and show measurements, and tell the service about alerts; optional, with the profile `monitoring` |
| Redis | Coordination between LiveKit services; not used for business data |
| React web app | Watching, publishing, stage and administration |

The front gets a certificate for `LIVEC_DOMAIN` and ends HTTPS. It also listens on port 8080 without HTTPS, for the development site or another proxy, which must keep the original `Host`, because the service compares it with `Origin`, and send `X-Forwarded-For` from a private network. It takes the last public address in there and passes it to the service as `X-Real-IP`; what clients claim is ignored.

WebRTC media does not pass the front. Browsers and OBS send it to SRS on UDP 8000, viewers of standard rooms get it from there over WHEP, and people on stage exchange it with LiveKit on UDP 7882, or on TCP 7881 where UDP is blocked. Each has its own ports, so both work at the same time. Both announce `SRS_CANDIDATE`; LiveKit also announces its internal address, which Egress uses.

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
- **Modes**: Compose passes `COMPOSE_PROFILES` to the service, which offers co-hosting only with the profile `cohost`, and tells the web app in `/api/me`. It does not ask LiveKit, so an outage does not take the mode away. Without the offer it refuses to create a co-host room, to switch one to that mode and to start a broadcast in one, with `mode_unavailable`; other changes of such a room still work.
- **Stage**: LiveKit is behind a trait, so rules are tested without it. A guest is a user account with at most one request at a time, and may ask 5 times in 60 s. Leaving always works.
- **Chat**: posts use HTTP and delivery uses SSE. Messages belong to the room, so people can write without a broadcast. A new connection gets the last 200, which takes one query. Whatever changes the state also marks in the chat where a broadcast went live or ended.
- **Access**: a room is open, has a password, or is private with a list of invited users. One function, `Room::admit`, decides for everything in a room: details and playback addresses, chat, stage, replays, media files and players. It gets a holder, which is what a viewer has: the user, when signed in, and the entry, a short hash of the password hash, when the viewer knew the current password. Who manages the room always enters; an open room admits everybody, a password whoever holds the current entry, and a private room only invited users. Rooms keep their rule and invitations in the memory copy, so this takes no query. The list shows private rooms only to those who may enter, and rooms with a password to everybody.
- **Passes**: the right password gives a cookie for 30 days, `__Host-livec-<room>`, with a signature over the room and its password hash. Nothing is stored for it, and every new password, also the same one set again, makes all passes invalid. Wrong passwords are limited like those of accounts, with a count of their own, and neither passwords nor passes are logged.
- **Losing access**: when a rule, an invitation or the rights of a user change, the store raises one signal. Open chats check the rule again and end when it refuses; the reconciler starts a round and disconnects players. The change itself takes seats and requests in its transaction; as a seat does not tell which password its holder knew, only those who manage the room stay on stage after a new password. Who still may enter is not interrupted. A ban also ends what the account opened in a room with a password, but the person can return as a guest who knows it.
- **Guests**: without a session, only a room and its chat can be read, by whoever has the link and, where there is one, the password. Guests never enter private rooms. Replays, lists and all changes need a session.
- **People online**: users and guests with an open chat connection to the room, without its owner. Guests are told apart by a fingerprint that the browser computes for each visit and nothing stores. It only counts: equal devices share one, and a client can send any. Guests of one network (IPv4 address or IPv6 /64) share 200 connections. Each person counts once, and for 5 s after a disconnect, because clients reconnect every 5 minutes.
- **Losing rights**: banning or deleting a user ends the broadcasts in the user's rooms, takes the user off every stage and ends all sessions. Taking the streamer role away, also from an admin, ends only the broadcasts: viewers may be guests, so a seat on somebody else's stage stays, except when a former admin may no longer enter that room.
- **Sign-in**: the session is in the cookie `__Host-livec`, which scripts cannot read. Requests that change something need an `Origin` equal to the host.
- **Sign-in limit**: 20 wrong passwords in 5 minutes pause sign-in for the address of the client, an IPv6 /64 network counting as one. Usernames are never paused, because then anybody could lock out an admin. An attack from very many addresses is therefore only slowed by the password hash.
- **Audit log**: entries copy names, so they stay readable. The store writes the entry in the transaction of the change, for users and for the service itself, so a change without its entry does not happen. Only what changes nothing in the database, such as a refused sign-in, goes on when its entry cannot be written. Entries never hold passwords, keys, or usernames that do not exist. They stay for 180 days.
- **Recordings**: two independent loops prepare replays and clean up, so a slow conversion delays no deletion, and one failed deletion no other. FFmpeg has 30 minutes for each recorded file; after that the file counts as failed, as after an error of FFmpeg. Exit status 0 is not trusted, because FFmpeg does not report a full disk: the file also counts as failed when its playlist has no end, or a segment is missing, empty or not made of whole MPEG-TS packets. A failed file ends the attempt and nothing is published, because the cause may be temporary. Once the broadcast ended over an hour ago, the replay is published without the failed files, and the audit entry gives their number as `missing_parts`. After an attempt that failed for any reason, the same broadcast pauses for 5 minutes, or until a restart, while others go on. A file that FFmpeg reads without an error but that has nothing playable, such as one without frames, is left out at once and does not count as missing. A broadcast without anything playable is given up after the hour. An attempt starts from the beginning, and recorded files are deleted only after the replay that contains them is stored; the others stay until the retention period ends. The cleanup leaves alone the recorded files of rooms with a broadcast that has not ended or is not processed yet, unless the room was deleted, and unfinished replays, which only the preparing loop removes.
- **Lower qualities**: 720p and 480p, by the short side of the picture, are produced while somebody watches them. `GET /api/rooms/{id}` offers those below the source as `qualities`, from the size that the reconciler sees in SRS each round, and none when the limit leaves no space. `POST /api/rooms/{id}/playback/{quality}` starts one unless it runs, waits for its picture in SRS and gives its addresses; many viewers share one start. It refuses with `quality_unavailable`, also when the start fails, or `quality_busy`. `LIVEC_TRANSCODES` limits the broadcasts, not the qualities of each. Each quality is one FFmpeg process, a child of the service with low priority, so that a second quality never interrupts the first. It reads the original from SRS over RTMP and publishes there again, so no media passes the service. It uses one thread for each step, which takes the least time altogether. A process stops 15 s after its last viewer, who is a connection that SRS counts or a request for an HLS file, and within about a second when the broadcast is not live any more, has another publisher or has become too small. Nothing starts it again except the next request, and the original never depends on it. In the container the service runs below the init process, whose end takes every other process with it, so no FFmpeg outlives a killed service.
- **Streams of lower qualities**: they are in a vhost of their own in SRS, `low`, without recording, with the app `low` and the names `<room>-720` and `<room>-480`. Everything else about them follows from the name: `kit/stream.rs` leads it back to the room, for callbacks, files and players. Each process has a random key, which lets it publish only its own stream and read only the original of its room, also in a closed room. The service knows its connection, so the rule of the room does not disconnect it. Their callbacks never touch a broadcast, and they are not in the list of live streams that the reconciler gets. Their addresses need `vhost=low`, for WHEP too, and are signed, with the quality, like those of the original; WHEP also works for co-host rooms there, because this vhost turns RTMP into WebRTC.
- **Playback addresses**: FLV and WHEP addresses are checked by SRS asking the service when a player connects. SRS passes on no cookies, so the signed parameters also name the holder: `exp`, `user` and `entry` where there are, and `sig`. The query must be exactly the one that the service made: an added, repeated or reordered parameter is refused, also when publishing, because SRS takes the last of repeated parameters. Rooms in `standard` mode have a WHEP address; SRS passes on WebRTC streams unchanged and refuses WHEP for a stream that came over RTMP, such as a composite. The front replaces the path of these requests, because SRS reads encoded paths differently and its management API could be reached that way. HLS and replay addresses hold an expiry and a signature in the path, as `/live/<room>/<expiry>/<signature>/<file>`, `/low/<room>-<quality>/<expiry>/<signature>/<file>` and `/replay/<room>/<broadcast>/<expiry>/<signature>/<file>`. The front asks the service about every file, with the cookies of the viewer, and the service applies the rule of the room each time; only open rooms need no cookies. The files of a deleted room are closed at once. Devices that fetch an address by themselves, as with AirPlay and casting, send no cookies, so they play only open rooms. A signature covers the kind of address (connection for FLV or WHEP, HLS or replay) and the stream, so it opens no other.
- **Formats**: the web player prefers WHEP, then FLV, which needs MediaSource, then HLS. WHEP gets one attempt of at most 5 s, because a network without UDP answers the request but brings no media; the others get two. While a slower format plays, the player prepares a faster one in the background and changes only when it brings media. It does so when the browser is online again, and after pauses that double from 1 to 10 min. A format that played for 30 s and then broke is tried first again. The time of a video element goes on without pictures over WebRTC, so the player counts the decoded pictures to find a stall, also for the measurements.
- **Choice of the quality**: the menu of the player offers 自动, 原画 and the `qualities` of the room, and is hidden without any. A change uses the way back to a faster format: the player prepares the other quality in the background and changes when it brings media, first in the format that works now. A lower quality that is refused or ends is given up at once for the original, and is not asked for again before a new choice or an interruption. The page tells it only to viewers who chose that quality. 自动 starts with the original and is one small module without side effects. It goes one step down after 1 s of stalled time within 30 s or a loss of 5 % of 600 packets, and one step up after 60 s without either. When a step up lasts less than 2 min, the next one needs twice the time, up to 10 min; a lower quality that failed is left alone for periods that grow in the same way. A stall counts when the same connection goes on afterwards, so the end of a broadcast, a pause, a hidden tab and a change of format are none, and a network without UDP changes only the format.
- **Players**: the client list of SRS does not have the parameters of an address, so the service remembers the holder of each player in memory. While a broadcast is active or a player is remembered, each round asks SRS for its clients, applies the rule to all players with at most one query, disconnects those it refuses, and forgets those that are gone. After a restart of the service, running players are unknown and count as guests without a pass: they go on in open rooms, and are disconnected in others, where web players reconnect by themselves if they may: after about 1 s over FLV, and after about 6 s over WHEP, where only the missing pictures tell the end. Lower qualities end with the service, so their viewers need a new request. When SRS or the database does not answer, nobody is disconnected, and the next round decides.
- **Errors**: the service answers `{"error": "<code>"}`; the web app holds the texts.
- **Containers**: every service has a health check, starts after those it needs and restarts after a crash. A new Egress container starts Chrome once before it becomes healthy, because the first start from a cold disk would take longer than a broadcast waits; when that fails or takes over a minute, Egress starts anyway. It does so again only after a reboot of the host, so a restart after a crash does not use up the time that an interrupted broadcast has. Only what the checks start has the label `ai-agent`, so a cleanup by it spares the site. The service, SRS and the front run as user 10001 with a read-only root and limits. Logs hold no keys or signatures: the front drops addresses, and the SRS output is filtered.
- **Measurements**: the internal port serves `/metrics`; SRS, LiveKit and Egress have exporters of their own. `livec_transcodes` is the number of lower qualities that are produced now. `livec_refresh_seconds` is the time of each read of the memory copy. `livec_reconcile_success_timestamp_seconds` is the time of the last complete reconcile round, `livec_recorder_success_timestamp_seconds` that of the last complete round of the cleanup loop; both begin with the start of the service. A reconcile round is complete when the database had no error and SRS gave its streams; an unreachable LiveKit does not matter, because standard rooms work without it, nor does a single request to a media server that failed and is repeated. A cleanup round is complete when every deletion and both of its measurements succeeded. These are `livec_replays_waiting`, the ended broadcasts whose recording is not processed yet, missing until the first count succeeds, and `livec_recordings_free_bytes`, the space that the service may still use on the volume of the recordings, missing while it cannot be read. The cleanup loop takes both, so a stuck preparation does not make the recorder look stopped but shows as waiting replays. `livec_replay_failures_total` counts the failed attempts to convert a recorded file, not conversions that were cut off by a stop or a deleted file, nor files with nothing playable. Players report playing and stalled time and the time to the first picture every 30 s, so a user could falsify them. A stall that lasts until the player closes does not count, because the end of a broadcast looks the same. Prometheus evaluates the alert rules in `deploy/monitoring/alerts.yml`; Grafana shows them, and Alertmanager sends them to the internal port of the service. Nothing reports that Prometheus, Alertmanager or the whole host is down.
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

- `api_as_candidates off`: otherwise SRS looks up the host name of each WHIP and WHEP request, and every stream stands still until the answer; that took up to 4 s where the name server was slow.
- `min_latency on`, `tcp_nodelay on`, `mw_latency 0` and `mw_msgs 0`: without them FLV has 0.78 s of delay from camera to viewer instead of 0.42 s.
- `guess_has_av off`: otherwise some FLV headers miss the audio flag and mpegts.js plays no sound.
- `init_rate_from_sdp on`: otherwise the first HLS segments of a browser stream have no audio and hls.js stops.
- `pli_for_rtmp 2.0`, an Egress keyframe interval of 2 s, and `hls_fragment` below it: otherwise segments and the HLS delay double.
