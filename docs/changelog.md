# Changelog

## 2026-12-31 10:13 [progress]

Whoever has the link of a meeting joins with a name, without an account, and has camera, microphone, screen, chat and reports like everybody. Guests have a mark in front of their name everywhere, a reload keeps the same person, and they see nothing else of the site. Limit, password, lock, mute and removal hold for them too. When the host leaves, people with an account take over before guests. Guests are deleted a day after their last session. Breaking: databases need a reset.

A host who presses the button to leave is asked first whether to leave or to end the meeting for all. The dialog names who becomes host. Ending is the first choice when nobody or only guests stay. This completes 20261231-0850-meeting-guests.

## 2026-12-31 08:45 [progress]

When the chosen background fails during a broadcast, on the stage or in a meeting, the audience sees a black picture and still hears the sound, instead of seeing the room. The person is told and can choose another background or show the room. Who agreed to show the room before the start is not interrupted, and other effects still fall back to the plain camera. An error inside the library that finds people could also block the page of the streamer for good in browsers where the page itself draws the effects; it no longer does. This completes 20261231-0617-hide-room-after-failure.

A shared screen that stands still is sent with at least 5 pictures per second where the browser can do that. Over HTTP-FLV, 10 viewers of such a screen had 1.1 to 1.3 s of delay before and have 0.6 to 0.8 s now. This completes 20261231-0352-still-picture-over-flv. Not verified: Safari and Firefox.

## 2026-12-31 06:07 [progress]

Meetings: streamers and admins create meetings with a link and optionally a password. Up to 10 signed-in people meet with camera, microphone, effects and one shared screen at a time. The host mutes and removes people, locks the meeting, hands over the role and ends it for all. When the host leaves, the person who has been there longest takes over, and the creator gets the role back on return. The creator and admins cannot be removed. Meetings have the chat of the rooms, only for the people who are there and only for the current session. Meetings, messages and people can be reported, and the audit log records meetings. They need the profile `cohost`. Breaking: databases need a reset.

`checks/meeting.sh` runs a meeting beside a co-host show with failures of the network and the servers. `checks/meeting-load.sh` measures 10 people for 10 min inside one host: no break, 95 % of the delays within 95 ms, and 27.5 Mbps out of LiveKit with cameras of 640x360. Not verified: real devices, Safari, Firefox and different networks, so milestone M7 stays open. This completes 20261230-0917-meeting-service and 20261230-0917-meeting-web.

## 2026-12-31 03:52 [progress]

Viewers over HTTP-FLV who start late or had a stall now catch up by playing slightly faster, and are below 1 s of delay after at most about 6 s: of 24 viewers, 8 stayed at 1 s or more before, and none does now. Chrome joins the sound with a step of 10 to 20 ms at each change of the speed; nobody has listened to it with speech or music yet. A picture that stands still, such as a shared screen, can still stop over FLV and has more delay; 20261231-0352-still-picture-over-flv follows that up. Not verified: Safari, Firefox and real networks.

## 2026-12-31 02:09 [progress]

Rooms can have a cover as JPEG, PNG or WebP; without one, lists show a picture of the live broadcast that is at most 1 min old. The start page shows rooms as cards, and pictures follow the access rule of the room. Streamers announce a broadcast with a time and a text: viewers see a countdown, and 10 min before, the open pages of the streamer and the channels with the new event get a reminder. After a broadcast, the studio shows its length, the most people online, the total time that people had the page open, and the people over time. Streamers cut clips from replays; clips have a name and an address of their own and follow the access and the retention period of the room. Replays and clips can be downloaded as MP4 without re-encoding; the files are removed after 6 h, and a replay whose sound changed its format is refused with the reason. On phones the header of the studio stays on one line and long forms scroll. The service image is built from the current sources also with a shared build cache. Breaking: databases need a reset. Not verified: Safari and iPhone, covers in HEIC, QuickTime, and long shows. This completes 20261230-0917-announcements-and-figures and 20261230-0917-clips-and-downloads.

The player notices over HTTP-FLV and HLS when the picture stands still while the sound goes on, and shows moving pictures again within seconds. Such stops count as stalled time in the playback statistics. This completes 20261230-1325-frozen-flv-picture.

HTTP-FLV does not keep its limit of 1 s for every viewer: 24 viewers had between 0.3 and 1.5 s, about half of them 1 s or more. The player is being repaired.

## 2026-12-30 13:47 [progress]

Streamers can smooth and brighten the skin, choose a colour filter, and blur or replace the background, and get noise suppression, voice enhancement and a volume control for the microphone. A preview shows the result before going live, and choices stay in the browser. The same effects work in the studio and on the stage. Everything is computed on the device; the files come from the own site and load only when they are used, and the policy of the front additionally allows `wasm-unsafe-eval`. Effects go on in a background tab on computers. Slow devices get cheaper effects step by step. If a chosen background does not load, nothing is published until the streamer agrees to show the room; after a failure during a broadcast the plain camera goes on and the streamer is told. `checks/effects.sh` checks this in Chrome and is part of CI. Not verified: Safari, Firefox and phones, the speed on real devices, and the look on real faces. This completes 20261230-0917-camera-effects.

## 2026-12-30 13:04 [progress]

Standard rooms play over WHEP with less than 0.1 s of delay, fall back to HTTP-FLV and HLS within seconds, and return to the faster format by themselves. Viewers choose between 自动, 原画, 720p and 480p; 自动 goes down when playback stalls and up again after a calm period. Lower qualities are produced on demand while somebody watches, for at most `LIVEC_TRANSCODES` broadcasts, and are not recorded. Who loses access to a room is disconnected by the server within seconds, in every format and quality. LiveKit has its own public ports, UDP 7882 and TCP 7881, so co-hosting and browser broadcasts work at the same time, and rooms offer co-hosting only where the profile `cohost` is installed. `checks/web.sh` runs on a private site and measures the delays, and `checks/transcode.sh` measures the cost of lower qualities; both run in CI. Not verified: co-hosting and WHEP over the internet, and Safari on iPhone. This completes 20261230-0917-realtime-network, 20261230-0917-low-delay-playback and 20261230-0917-playback-qualities.

## 2026-12-30 11:52 [progress]

Rooms are open, have a password, or are private with invited users. One rule covers picture, chat, replays and stage, and a change applies at once, also to people who are watching. Room and replay pages ask for the password or say that an invitation is needed; lists mark such rooms and hide private ones from everybody who is not invited. Wrong room passwords are limited by client address. Admins keep a list of blocked words, and messages, room names and descriptions with one are refused. Signed-in users can report a room, a message or a person; admins get an event and settle reports on the page 内容审核. The chat connects again when access is lost and regained. Breaking: the addresses of replays changed, and databases need a reset. AirPlay and casting work only for open rooms, and a restart of the service disconnects the players in other rooms once. This completes 20261230-0917-room-access and 20261230-0917-moderation.

## 2026-12-30 10:26 [progress]

Security fix: a path with encoded slashes reached the management API of SRS through the front without a sign-in, where somebody could list and disconnect streams and viewers. The front now passes only fixed paths to SRS for FLV and WHIP. Every installation has to be updated. Verified by hand on the development site; a check follows with the low-delay playback.

## 2026-12-30 09:17 [decision]

Meetings are built on LiveKit as a part of the product instead of running a separate conferencing system. Effects run in the browser of the user, several qualities are transcoded on the server on demand, and adaptive quality is no longer out of scope. The requirements have milestones M5 to M7, and plan 20261230-0917-live-extension-and-meetings splits them into ten tasks.

## 2026-12-30 06:33 [progress]

`install.sh` downloads the images of exactly the checked out commit, stops if they are not published, and adds new settings to an older `.env`. CI builds every commit of `main` and no longer publishes `latest`. Webhooks cannot reach the metadata of Alibaba Cloud, or of AWS over IPv6. The browser checks validate certificates. Co-hosting is marked as experimental. This completes 20261230-0633-matching-upgrades.

## 2026-12-30 03:29 [progress]

`./install.sh <domain>` and `docker compose up --wait` install the site on a server. One `docker-compose.yml` in the root replaces the Compose files in `deploy/`, and its profiles choose the optional services. The front gets its certificate itself. CI publishes the images, so a server builds nothing. `scripts/` backs up and restores, and the checks moved to `checks/`. `.env` moved to the root, where `LIVEC_DOMAIN` replaces `LIVEC_SITE` and `LIVEKIT_PUBLIC_URL`. Verified with all checks. Not verified: a public certificate, and WebRTC from outside.

## 2026-12-29 09:44 [progress]

Signing in has its own address, `/login`, for guests and for every page that needs it. It leads back to the page it was opened from, and only to pages of this site. Guests can change the theme and have a sign-in button in the header of the room. Verified with the web tests, and with the web and users checks on private services.

## 2026-12-29 09:12 [progress]

Whoever has the link of a room can watch the live broadcast and read the chat without signing in. Guests see only that room: no navigation, list of rooms, replays or seat on the stage, and a button to sign in instead of the message field. They count among the people online by a fingerprint of `@fingerprintjs/fingerprintjs`, which the browser computes for each visit and nothing stores; equal devices count as one. Guests of one network share 200 chat connections. A banned user can still watch as a guest. Verified with the Rust and web tests and all Compose checks, and with a guest in Chrome on private services; not on phones, and not deployed. This completes 20261229-0844-guest-watching.

## 2026-12-29 06:39 [progress]

The page 通知 replaces 告警通知: admins add webhooks, Telegram chats and browsers, choose the events of each, switch it on and off, and test it. A list shows every message of the last 30 days with its receiver and result. It is built from the same table, dialog and side sheet as the other pages. Besides alerts there are events for broadcasts and replays. Alertmanager gives alerts to the service and sends only the one that the service is down itself, with a configuration that the service writes. The texts of alerts are Chinese. `/api/alerting` and its settings are gone; the schema changed, so the development site was reset. Verified there with a stand-in webhook, a browser and the refusal of a made-up token by the real Telegram, not with a real bot. This completes 20261229-0600-notification-channels.

## 2026-12-29 03:41 [progress]

Admins set the Telegram bot and chat for alerts on the page 告警通知, send a test message, and turn the notification off. The service writes the settings to a volume that Alertmanager reads, so alerts arrive while the service is down. `compose.alerting.yml` and its settings in `deploy/.env` are gone; Alertmanager is part of `compose.monitoring.yml`. NFR-8 has an exception for the stored token. Verified up to the refusal of a made-up token by the real Telegram, not with a real bot. This completes 20261229-0329-alert-settings.

## 2026-12-29 03:18 [progress]

Alertmanager sends the alerts of Prometheus to a Telegram chat: one message for all alerts of a rule when they start and when they end, and once a day while they go on. It is optional: `compose.alerting.yml` adds it and needs `LIVEC_TELEGRAM_BOT_TOKEN` and `LIVEC_TELEGRAM_CHAT_ID`. Verified with a stand-in for Telegram, not with a real bot; the development site runs without it. This completes 20261229-0255-alert-notification.

## 2026-12-29 02:55 [progress]

The service is split into modules by subject, each with its routes, rules and database access. Addresses, answers and database statements did not change; the module path in log lines did. The audit page shows how many recorded files a replay lacks. Verified with the Rust and web tests and all three Compose checks. This completes 20261229-0245-service-modules.

## 2026-12-29 01:47 [progress]

The repository has a new directory layout: `crates/livec-api`, `migrations`, `apps/web` in a Bun workspace, the page frame in `shared/components/shell`, the `Dockerfile` in the root, and `AGENTS.md`. The package files name version, license, repository and the version of Bun. Behaviour did not change. This completes 20261229-0139-directory-layout.

## 2026-12-28 14:51 [progress]

A recorded file whose conversion fails is tried again every 5 minutes. Only when the broadcast ended over an hour ago is the replay published without it, and the audit entry gives the number of missing files. FFmpeg does not report a full disk, so its output is checked, and it has 30 minutes for each file. The cleanup runs beside the conversion, and one failed deletion does not stop the others. `/metrics` has the last complete rounds of the background work, the waiting replays, failed conversions and free space, which the alerts use. Verified with all three Compose checks, not on a full disk with the real service. This completes 20261228-1132-reliable-recordings and plan 20261228-1132-repository-audit; nothing was applied to the running site.

## 2026-12-28 13:17 [progress]

A change that was started finishes, even when its client hangs up or the time limit of 10 s passes, and the service waits for it before it stops. The audit entry is stored together with the change, so one does not exist without the other. Taking the streamer role away ends the user's broadcasts. A signature opens only the kind of address it was made for, so addresses given out before the update stop working until the page is reloaded. A user can ask for a seat 5 times in 60 s. Changes at the same time share one read of the rooms, and the replays of a room are read once until they change. Verified with all three Compose checks, not with many viewers. This completes 20261228-1132-complete-changes.

## 2026-12-28 12:47 [progress]

Every service restarts after a crash, and only what the checks start has the label `ai-agent`. Prometheus has tested alert rules, which Grafana shows; nobody is notified. The README explains how to back up and restore, and how an existing site loses the label without losing data. The co-host check runs in CI every night and when `deploy/` changes. Verified on throwaway data and with all three Compose checks; the workflow has not run on GitHub yet, and the running site was not changed. This completes 20261228-1132-safe-operations.

## 2026-12-28 11:32 [progress]

Audited the repository. Plan 20261228-1132-repository-audit records nine findings, the most serious being that a client that disconnects can leave a change without its audit entry, and a banned user signed in for up to 5 minutes. The product owner approved its three tasks.

## 2026-12-28 10:45 [progress]

A button turns on the sound of a live stream, and the choice survives interruptions. Shared screens are limited to 1080p. Rooms have a description and show how many people are there. Streamers can make people wait between messages, and everybody can take back own messages. The service finishes its work before it stops. Prometheus and Grafana show broadcasts, people online, stalls, the time to the first picture, requests and the load of the media servers. Verified with a 4K page in Chrome that a shared screen is scaled down; the values of players are from test pictures, not from a real audience.

## 2026-12-28 03:50 [progress]

People can chat in a room at any time, for example before a broadcast. Messages belong to the room, and starting or ending a broadcast clears nothing; the chat marks both, and every new day.

## 2026-12-28 03:32 [progress]

The audit log tells role, address, device and request of the user, the owner of the room, and old and new values. It also has sign-outs, refused sign-ins, guest requests, and what the service does by itself, from the first picture to the deleted replay. The page 操作记录 filters and shows every field. Wrong passwords pause the address they come from instead of the username. The service runs as a release build in its image, every service has a health check, images are pinned by digest, and Dependabot proposes updates every week. A replay whose picture starts later than its sound no longer stays at 0:00.

## 2026-12-28 02:22 [progress]

Browser publishing carries the microphone together with a shared screen, works without a microphone, and shows what is sent. On a phone the streamer can switch cameras without interrupting viewers, the screen stays on, and leaving the page pauses publishing until the streamer returns within 30 s. Verified with an emulated phone (`web.sh publish`), not with a real one yet. The front cuts off requests that arrive too slowly.

## 2026-12-28 01:34 [progress]

A streamer can have only one active broadcast over all own rooms (ROOM-4). The database enforces it, and it counts for the owner of the room even when an admin starts the broadcast. This completes 20261225-0607-backend-core.

## 2026-12-25 14:10 [progress]

Hardened the platform. The session is in a cookie that scripts cannot read, and changes from other sites are refused. There is no default admin password any more, and new passwords need 10 characters. Every HLS file needs a signature. A Caddy front replaces the replay server and sets the security headers. The service, SRS and the front run without root. CI runs the tests, the core and recording checks, and the dependency and secret scans.

## 2026-12-25 14:05 [progress]

Applied the repository audit. Rooms, replays and sessions are read from memory, and the reconciler needs a fixed number of queries. Guests are identified by their account instead of a nickname and secret. Admins manage all rooms on the page 房间管理, which replaces 直播管理. The migrations are one file; `deploy/dev/reset.sh` resets and seeds the development site. WHEP playback, Ingress, the test page and the early media checks are gone.

## 2026-12-25 14:00 [decision]

Finished and rejected tasks and plans no longer describe the code, so their detail files were deleted and marked `[d]`; the history has them. The measurements moved to `architecture.md`. The open tasks 20261225-0222 and 20261225-0607 list only what remains. 20261225-0638-cohost-core is done except for tests with real devices, which 20261225-0222 covers.

## 2026-12-25 12:07 [progress]

Admins can ban users and lift bans, and stop any broadcast on the page 直播管理. A ban or deletion ends the user's sessions, broadcasts and place on a stage. The streamer sees when an admin stopped the broadcast.

## 2026-12-25 11:31 [progress]

Added a chat to every room, with deleting and muting for whoever manages it. Messages are kept for 30 days. After 10 wrong passwords in 5 minutes, sign-in with that username is refused for a while.

## 2026-12-25 09:48 [progress]

Added users with the roles viewer, streamer and admin. Admins create accounts on the page 用户; there is no registration. Rooms have an owner, and streamers manage only their own. The existing rooms belong to `admin`.

## 2026-12-25 08:45 [decision]

The whole site needs a sign-in, including watching and replays. The service refuses room, replay and stage requests without a session. This replaces the earlier rule that visitors can watch.

## 2026-12-25 08:41 [progress]

Operators now sign in with a username and password (`admin` / `admin` by default) instead of a token, and the page 操作记录 shows what they did. The service writes JSON logs with one line per request. Viewer accounts and roles are still open.

## 2026-12-25 08:26 [decision]

The service is open to the public. Viewer and operator pages stay in one app for now; a standalone user page comes later. Plan 20261225-0821-user-operator-sites was rejected as too complex.

## 2026-12-25 08:05 [progress]

Added co-hosting to the web app: the streamer goes on stage and handles guests in the studio, and viewers ask to join on the room page. The co-host check now drives the web app, and the old room test page is gone. Outside access still needs a UDP port for LiveKit.

## 2026-12-25 07:52 [progress]

Every broadcast is now recorded and offered as a replay on the watch page. Recordings stay on the server for 30 days (`LIVEC_RECORDING_DAYS`) and are deleted with their room. Caddy serves the files with signed, expiring paths.

## 2026-12-25 07:28 [progress]

Added the web app in `web/`, built on appshell: room list, watch page, and a studio to manage rooms and broadcast. Rooms can be renamed, switched between modes and deleted. Playback reconnects with a new signed URL and falls back from FLV to HLS. The test page moved to `livec-test` and keeps the co-host controls.

## 2026-12-25 06:56 [progress]

Added co-hosting to the service and the test page: requests, seats, mute, removal, and a composite that is replaced when it fails. All automated checks pass. The development site runs this version, but co-hosting there waits for a public UDP port for LiveKit. Shortened HLS segments, which removes a 15 s delay for viewers who join early.

## 2026-12-25 06:36 [decision]

The development database moved from a local container to a Supabase project, at the product owner's request. Connections use TLS and business tables have row level security without policies, so the Supabase data API cannot read them. Automated checks still use a disposable local PostgreSQL.

The project is in eu-west-1, about 200 ms per query from the server. The core flow works, but changes take 0.6 to 2.3 s. Moving it to a region near the server is recommended while it holds no real data.

## 2026-12-25 06:20 [progress]

Built the core flow in Rust: rooms, broadcasts, publish and playback credentials, and the reconciler. Accounts were postponed at the product owner's request; an admin token protects changes until then. The test site now uses this service. HLS segments are removed 15 s after a stream stops.

## 2026-12-25 05:54 [progress]

Added the co-host test environment and its check. The automated M1b checks pass; results are in task 20261225-0222-media-link-validation. Tests with real people, OBS and an iPhone remain.

## 2026-12-25 03:24 [progress]

Moved development WebRTC to UDP 443 because the public firewall blocks TCP 1935 and UDP 8000. RTMP is no longer published on the host.

## 2026-12-25 03:21 [progress]

Replaced nginx in the media test environment with a small development server behind nsl, added a publish key, and published TCP 1935 and UDP 8000 on the host.

## 2026-12-25 02:45 [progress]

Added the media test environment under `deploy/` and the repository baseline files. The automated M1a checks pass; results and the required SRS settings are in task 20261225-0222-media-link-validation. Real OBS, iPhone and camera tests remain.

## 2026-12-25 02:27 [decision]

Approved plan 20261225-0222-media-link-validation. Extended the requirements with broadcast start and forced end, URL renewal, OBS co-host rules, split recordings, retention and first-admin setup. Moved the public-service question from M4 to M2 because it affects accounts. Questions 1, 6 and 7 still use defaults and await the product owner.

## 2026-12-25 02:22 [decision]

Drafted the first-release requirements. Co-hosting is in scope, so the design uses LiveKit for the stage and SRS for audience delivery. Jitsi was considered and not chosen; the reasons are in plan 20261225-0222-media-link-validation.
