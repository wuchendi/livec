# livec Requirements

- **status**: draft, awaiting review
- **scope**: first release (milestones M1 to M4)

## 1. Goal

livec is a web live streaming platform. A streamer goes live from OBS or a browser, invites up to three guests to co-host, and an audience watches on desktop and mobile browsers.

Success for the first release: a complete show, from room creation to replay, works in both broadcast modes, and 500 concurrent viewers can watch through a CDN.

## 2. Assumptions

These were not confirmed by the product owner. Section 9 lists the ones that need an answer.

- Viewers and streamers use web browsers; there is no native app.
- The main audience is in mainland China.
- Peak load is 500 concurrent viewers and 5 concurrent co-host rooms.
- A co-host room has at most 4 people on stage, including the streamer.
- The reference stream is 1080p30 H.264 at 4 Mbps with AAC audio; load and cost figures use it.

## 3. Roles

| Role | Can do |
|---|---|
| Guest | Without an account: watch the live broadcast of a room from its link and read its chat; nothing else is visible |
| Viewer | Browse and watch rooms, chat and request to join the stage |
| Streamer | Viewer actions, plus create rooms, go live, manage the stage and own chat |
| Admin | Grant or revoke the streamer role, stop any broadcast, mute or ban users |

An admin creates accounts and chooses the role in the UI, never by editing the database.

## 4. Broadcast modes

The mode is chosen when a room is created and cannot change while it is live, so the audience never switches source mid-show.

| Mode | Media path |
|---|---|
| `standard` | OBS (RTMP) or browser (WHIP) -> SRS -> audience |
| `cohost` | Streamer and guests -> LiveKit -> Egress composite (RTMP) -> SRS -> audience |

In `cohost` mode OBS joins through LiveKit Ingress. An OBS streamer also keeps the room page open to hear the guests.

## 5. Functional requirements

Priority: **Must** is required for the first release; **Should** may slip without blocking it.

### 5.1 Accounts

| ID | Requirement | Priority |
|---|---|---|
| ACC-1 | Log in and log out with a username and password; admins create the accounts, there is no registration | Must |
| ACC-2 | Enforce the roles in section 3 on the server | Must |
| ACC-3 | An admin can grant and revoke the streamer role | Must |
| ACC-4 | The first admin is created from the configuration when there are no users | Must |
| ACC-5 | An admin can set a new password for a user; everybody can change the own password | Must |

### 5.2 Rooms and broadcast state

| ID | Requirement | Priority |
|---|---|---|
| ROOM-1 | A streamer can create, edit and delete own rooms and choose the mode | Must |
| ROOM-2 | A broadcast follows `READY -> LIVE <-> INTERRUPTED -> ENDED` | Must |
| ROOM-3 | A lost publisher makes the broadcast `INTERRUPTED`; returning within 30 s resumes it, otherwise it ends | Must |
| ROOM-4 | A streamer has at most one active broadcast, enforced by the database | Must |
| ROOM-5 | A reconciler compares stored state with the media servers every 5 s and repairs lost callbacks | Must |
| ROOM-6 | An unreachable media server never causes the reconciler to end a broadcast | Must |
| ROOM-7 | Late, duplicate or out-of-order callbacks never revive an ended broadcast | Must |
| ROOM-8 | The streamer creates a `READY` broadcast in the UI; it becomes `LIVE` when the audience stream first appears in SRS | Must |
| ROOM-9 | A `READY` broadcast that receives no stream within 30 min ends automatically | Must |
| ROOM-10 | The streamer or an admin can end a broadcast even when a media server is unreachable; disconnecting the publisher is retried until it succeeds | Must |
| ROOM-11 | Signed-in users can browse a list of rooms with live rooms first; every room is open to all of them in the first release. Guests see no list, only the room whose link they have | Must |
| ROOM-12 | The mode can be changed only while the room has no active broadcast | Must |
| ROOM-13 | A room has a description of up to 500 characters, shown to viewers | Must |
| ROOM-14 | Lists and room pages show how many people are in a room, without its owner. Guests count by the fingerprint of their browser, which is not stored | Must |

### 5.3 Publishing

| ID | Requirement | Priority |
|---|---|---|
| PUB-1 | Publish from OBS over RTMP with a per-room stream key that the streamer can reset | Must |
| PUB-2 | Publish a camera or screen from the browser | Must |
| PUB-3 | A browser WHIP credential is single use and valid for 60 s | Must |
| PUB-4 | Reject publishing with an invalid, revoked or reused credential | Must |
| PUB-5 | Ending a broadcast disconnects its publisher and prevents reconnection | Must |
| PUB-6 | A shared screen is sent with at most 1080p and 30 pictures per second | Must |

The RTMP key is reusable because OBS reconnects to the same address.

### 5.4 Playback

| ID | Requirement | Priority |
|---|---|---|
| PLAY-1 | Desktop and Android browsers play HTTP-FLV by default and fall back to HLS | Must |
| PLAY-2 | iPhone Safari plays HLS with H.264 video and AAC audio | Must |
| PLAY-3 | Playback URLs are signed and expire | Must |
| PLAY-4 | Low-latency WHEP playback can be selected in `standard` mode; not offered now | Should |
| PLAY-5 | The page shows waiting, interrupted and ended states | Must |
| PLAY-6 | The player renews its signed URL before expiry, so long sessions continue without user action | Must |
| PLAY-7 | A live player without sound offers a button for it, and keeps the choice after an interruption | Must |

### 5.5 Co-hosting

| ID | Requirement | Priority |
|---|---|---|
| CO-1 | A signed-in viewer can request to join the stage; the streamer accepts or rejects | Must |
| CO-2 | The streamer can invite a viewer, and mute or remove a guest | Must |
| CO-3 | The 4-person limit holds under concurrent joins | Must |
| CO-4 | A guest stops normal playback on joining and resumes it on leaving | Must |
| CO-5 | The composite updates its layout when people join or leave | Must |
| CO-6 | If the streamer drops while guests remain, ROOM-3 applies | Must |
| CO-7 | If compositing fails, it restarts within the 30 s grace period or the broadcast ends with a clear message | Must |
| CO-8 | Losing publish permission takes effect immediately on the media server | Must |
| CO-9 | The streamer's OBS source and room page count as one person towards the limit | Must |
| CO-10 | When the streamer uses OBS, the room page publishes no media, and the UI warns against capturing desktop audio because it returns guest voices as echo | Must |
| CO-11 | While the streamer is absent, the audience sees the interrupted state and guests stay connected on stage | Must |

### 5.6 Chat

| ID | Requirement | Priority |
|---|---|---|
| CHAT-1 | Everybody in a room can read, and signed-in users can post, at any time, also without a broadcast; the chat of a room goes on and marks where broadcasts went live and ended | Must |
| CHAT-2 | A client that reconnects receives the messages it missed | Must |
| CHAT-3 | Posting is rate limited | Must |
| CHAT-4 | The streamer can delete messages and mute users in own rooms | Must |
| CHAT-5 | Messages are deleted with the retention period of recordings | Must |
| CHAT-6 | The streamer can make people wait up to 5 min between two messages; hosts do not wait | Must |
| CHAT-7 | Everybody can take back own messages | Must |

### 5.7 Recording

| ID | Requirement | Priority |
|---|---|---|
| REC-1 | Record every broadcast and offer it for replay after it ends | Must |
| REC-2 | A periodic scan registers finished files whose callback was lost | Must |
| REC-3 | Deleting a room removes public access to its recordings | Must |
| REC-4 | Store recordings in S3-compatible object storage | Should |
| REC-5 | A broadcast split into several files by interruptions is replayed as one item, in order | Must |
| REC-6 | Recordings are deleted automatically when the retention period ends | Must |
| REC-7 | Replays play on every supported browser, including iPhone Safari | Must |

### 5.8 Administration

| ID | Requirement | Priority |
|---|---|---|
| ADM-1 | Stop any live broadcast | Must |
| ADM-2 | Mute or ban a user; a ban also ends the user's broadcast and stage access | Must |
| ADM-3 | Keep an audit log for 180 days: who did what, from where, and what changed; also sign-ins and what the service did by itself | Must |
| ADM-4 | Send chosen events to webhooks, Telegram chats and the browsers of admins: alerts, the course of broadcasts, and finished or failed replays. Test each channel, and list the messages of the last 30 days | Should |

## 6. Non-functional requirements

| ID | Target | How it is checked |
|---|---|---|
| NFR-1 | HTTP-FLV delay of 3 s or less | On-screen clock, local network |
| NFR-2 | Co-host delay under 500 ms between browser participants; the delay of an OBS source through Ingress is measured in M1 and given a target before M2 | On-screen clock between two participants |
| NFR-3 | Composite audience delay is measured in M1 and given a target before M2 | On-screen clock |
| NFR-4 | Stalling ratio below 3% with 500 concurrent viewers | Load test through the CDN |
| NFR-5 | A two-hour broadcast without unplanned interruption, in each mode | Soak test |
| NFR-6 | Media traffic never passes through the Rust service | Architecture review |
| NFR-7 | Management APIs, callbacks, the database and Redis are not publicly reachable | Port scan |
| NFR-8 | Secrets come from the environment, except those of the channels of ADM-4, and never appear in logs or the repository | Review and secret scan |
| NFR-9 | Structured logs, plus metrics for stream state, stalls, first frame time and composite load | Dashboard review |

Supported browsers: current Chrome and Edge on desktop, Chrome on Android, Safari on macOS and iPhone. Browser publishing requires HTTPS.

## 7. Out of scope

- Gifts, payments and paid rooms
- Cross-room battles and switching mode while live
- Adaptive bitrate transcoding
- Native apps and mini programs
- Search and recommendations

## 8. Milestones

| Milestone | Content | Exit criteria |
|---|---|---|
| M1a | OBS and browser -> SRS -> playback | NFR-1 met; picture and sound correct on desktop and a real iPhone |
| M1b | 2 to 4 people -> LiveKit -> Egress -> SRS | NFR-2 met; no echo; composite plays on a real iPhone; CPU per composite and NFR-3 recorded |
| M2 | Accounts, rooms, credentials, state and reconciler | Invalid publishing rejected; reconnect works; a dropped callback is repaired |
| M3 | Product UI, stage control, chat, recording and administration | A full show works end to end in both modes |
| M4 | CDN, monitoring and load test | NFR-4 and NFR-5 met |

## 9. Open questions

| # | Question | Default until answered | Affects |
|---|---|---|---|
| 1 | Is the service open to the public? | Yes, confirmed on 2026-12-25; the consequences are still open | Domain filing, licences, real-name checks and content review. Accounts (ACC-1) and chat have no such requirements yet; must be settled before M2 |
| 2 | Are 500 viewers, 5 co-host rooms and 4 people on stage enough? | Yes | Server and CDN sizing |
| 3 | How long are recordings kept? | 30 days | Storage cost |
| 4 | Is playback open to guests? | Yes for live broadcasts, confirmed on 2026-12-29; replays need a sign-in | Access rules |
| 5 | Which licence does the repository use? | MIT | Repository setup |
| 6 | What does the audience see when the streamer drops while guests remain? | The interrupted state (CO-11) | Broadcast state, player |
| 7 | Which resolution and bitrate are supported? | 1080p30 at 4 Mbps | CDN bandwidth, composite cost |
