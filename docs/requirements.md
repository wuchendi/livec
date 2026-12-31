# livec Requirements

- **status**: draft, awaiting review
- **scope**: first release (milestones M1 to M4), and the extension of 2026-12-30 (M5 to M7)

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
| Guest | Without an account: watch the live broadcast of a room from its link and read its chat, or join a meeting from its link with a name; nothing else is visible |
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

A **meeting** is a room of its own kind, not a broadcast: everybody in it takes part, it has no audience, and its media only passes through LiveKit. It has its own rules for joining and ending (section 5.11) and never changes into a broadcast room.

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
| ROOM-11 | Signed-in users can browse a list of rooms with live rooms first; private rooms are missing for those who may not enter (ROOM-15). Guests see no list, only the room whose link they have | Must |
| ROOM-12 | The mode can be changed only while the room has no active broadcast | Must |
| ROOM-13 | A room has a description of up to 500 characters, shown to viewers | Must |
| ROOM-14 | Lists and room pages show how many people are in a room, without its owner. Guests count by the fingerprint of their browser, which is not stored | Must |
| ROOM-15 | A room is open, has a password, or is private with a list of invited users. The rule covers the picture, chat, replays, clips and stage alike, is enforced by the service, and applies at once when it changes: who lost access gets no new address and leaves the chat | Must |
| ROOM-16 | Wrong room passwords are limited by client address, like sign-in; passwords are stored as hashes and never logged | Must |
| ROOM-17 | A room can have a cover of its own; otherwise lists show a picture of the live broadcast at most 1 min old | Must |
| ROOM-18 | The streamer can announce a broadcast with a time. The room page counts down, lists show the time, and the streamer is reminded 10 min before through the browser or a channel of ADM-4. Nothing starts by itself, because a web page cannot open a camera unasked | Must |
| ROOM-19 | A mode that the installation does not offer cannot be chosen, and the service refuses it | Must |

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

| PUB-7 | When publishing from the browser, the streamer can smooth and brighten the skin, choose a colour filter, and blur or replace the background, and sees the result before going live | Must |
| PUB-8 | The browser offers noise suppression, voice enhancement and a volume control for the microphone | Must |
| PUB-9 | All effects run on the device of the user; no picture or sound leaves it for them. Program and model files come from the own site | Must |
| PUB-10 | A device that cannot keep 24 pictures per second gets cheaper effects step by step and is told so. If effects fail, the plain camera goes on; if the chosen background was among them, the picture is hidden instead and the sound goes on, unless the user has agreed to show the room | Must |
| PUB-11 | On computers, effects go on while the tab is in the background | Must |
| PUB-12 | One implementation of the effects serves `standard`, `cohost` and meetings. OBS users use the filters of OBS | Must |

### 5.4 Playback

| ID | Requirement | Priority |
|---|---|---|
| PLAY-1 | Desktop and Android browsers play HTTP-FLV by default and fall back to HLS | Must |
| PLAY-2 | iPhone Safari plays HLS with H.264 video and AAC audio | Must |
| PLAY-3 | Playback URLs are signed and expire | Must |
| PLAY-4 | Rooms in `standard` mode play over WHEP first, also on iPhone, and fall back to HTTP-FLV and HLS. The player returns to a faster format by itself | Must |
| PLAY-5 | The page shows waiting, interrupted and ended states | Must |
| PLAY-6 | The player renews its signed URL before expiry, so long sessions continue without user action | Must |
| PLAY-7 | A live player without sound offers a button for it, and keeps the choice after an interruption | Must |
| PLAY-8 | Viewers choose between the original picture, 720p and 480p, or let the player choose. No quality above the source is offered, and the original is never re-encoded | Must |
| PLAY-9 | The automatic choice goes down before playback stalls repeatedly and up again only after a calm period, without switching back and forth | Must |
| PLAY-10 | Lower qualities are only produced while somebody watches them. A limit on concurrent transcodes protects the server; beyond it only the original is offered | Must |
| PLAY-11 | A failed transcode never interrupts the original | Must |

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
| CHAT-8 | Admins keep a list of blocked words. Messages, room names and descriptions with one are refused, also with other case, width or spaces between the letters | Must |
| CHAT-9 | Signed-in users can report a room, a message or a person with a reason. Admins get an event of ADM-4 and a list where they settle each report; reporting is rate limited | Must |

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
| REC-8 | Whoever manages a room can download a replay or clip as MP4, made without re-encoding | Must |
| REC-9 | Whoever manages a room can cut clips from a replay by start and end, exact to one keyframe interval (about 2 s), name and delete them. Viewers find them beside the replay | Must |
| REC-10 | Clips follow the retention and access rules of their room | Must |

### 5.8 Administration

| ID | Requirement | Priority |
|---|---|---|
| ADM-1 | Stop any live broadcast | Must |
| ADM-2 | Mute or ban a user; a ban also ends the user's broadcast and stage access | Must |
| ADM-3 | Keep an audit log for 180 days: who did what, from where, and what changed; also sign-ins and what the service did by itself | Must |
| ADM-4 | Send chosen events to webhooks, Telegram chats and the browsers of admins: alerts, the course of broadcasts, and finished or failed replays. Test each channel, and list the messages of the last 30 days | Should |

### 5.9 Figures of a broadcast

| ID | Requirement | Priority |
|---|---|---|
| STAT-1 | After each broadcast its room managers see the peak of people online, the total time watched, the length, and people online over time | Must |
| STAT-2 | Figures survive a restart during the broadcast, except for its last minute | Must |
| STAT-3 | The number of different people is not offered, because guests are not stored (ROOM-14) | Must |

### 5.10 Real-time network

| ID | Requirement | Priority |
|---|---|---|
| NET-1 | LiveKit announces the public address of the server and has public ports of its own, UDP 7882 and TCP 7881, so that it and SRS work at the same time | Must |
| NET-2 | The first broadcast after a start of Egress is live as fast as later ones | Should |

### 5.11 Meetings

| ID | Requirement | Priority |
|---|---|---|
| MEET-1 | Streamers and admins create meetings, which have a name, a link and optionally a password. Meetings are not in the list of rooms | Must |
| MEET-2 | Whoever has the link joins, with the password where there is one, without asking. ROOM-16 applies. Without an account people enter a name first, are marked as guests everywhere, and can do the same as others in the meeting | Must |
| MEET-3 | Before joining, people see their picture, choose devices, test the microphone and set effects (PUB-7, PUB-8) | Must |
| MEET-4 | A meeting has at most 10 people; the limit holds under concurrent joins | Must |
| MEET-5 | Tiles arrange themselves by the number of people and the screen; the current speaker is marked | Must |
| MEET-6 | Everybody can switch microphone and camera, change devices, and leave | Must |
| MEET-7 | One person at a time shares a screen, which everybody sees large | Must |
| MEET-8 | The meeting has the chat of the rooms, with the same rules, only for its participants | Must |
| MEET-9 | The host mutes or removes people, locks the meeting against new ones, hands over the role, and ends it for all. A removed person cannot return to the same meeting | Must |
| MEET-10 | When the host leaves, the meeting goes on, and the person with an account who has been in it longest becomes host, or without one the guest. The creator gets the role back on return | Must |
| MEET-11 | A meeting session ends when the host ends it, or when it has been empty for 5 min. The link stays valid for the next one. A host who leaves with the button is asked whether to end it; that is the first choice when nobody or only guests stay | Must |
| MEET-12 | Everybody receives only the pictures shown, in a fitting size | Must |
| MEET-13 | A short network loss reconnects by itself. Banned users leave at once | Must |
| MEET-14 | The audit log holds creating, joining, leaving, removing and ending | Must |
| MEET-15 | Waiting room, raising hands, recording, more than 10 people, and broadcasting a meeting | Later |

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

| NFR-10 | WHEP delay under 500 ms; HTTP-FLV under 1 s | On-screen clock, local network |
| NFR-11 | 720p and 480p of one 1080p30 broadcast together take at most one processor core, and add at most 1.5 s of delay | Measured with the reference stream |
| NFR-12 | Effects keep 24 pictures per second or more at 720p for 10 min on an ordinary laptop and a phone at most 3 years old | Real devices |
| NFR-13 | Delay in a meeting under 300 ms; 10 people with cameras for 10 min without a break | On-screen clock; automated browsers |

Supported browsers: current Chrome and Edge on desktop, Chrome on Android, Safari on macOS and iPhone. Browser publishing requires HTTPS.

## 7. Out of scope

- Gifts, payments and paid rooms
- Cross-room battles and switching mode while live
- Native apps and mini programs
- Search and recommendations
- Reshaping faces, such as slimming
- Review of picture and sound; needs a decision about the provider first (question 8)

## 8. Milestones

| Milestone | Content | Exit criteria |
|---|---|---|
| M1a | OBS and browser -> SRS -> playback | NFR-1 met; picture and sound correct on desktop and a real iPhone |
| M1b | 2 to 4 people -> LiveKit -> Egress -> SRS | NFR-2 met; no echo; composite plays on a real iPhone; CPU per composite and NFR-3 recorded |
| M2 | Accounts, rooms, credentials, state and reconciler | Invalid publishing rejected; reconnect works; a dropped callback is repaired |
| M3 | Product UI, stage control, chat, recording and administration | A full show works end to end in both modes |
| M4 | CDN, monitoring and load test | NFR-4 and NFR-5 met |
| M5 | Playback qualities and low delay, effects, real-time network | NFR-10 to NFR-12 met; OBS and co-hosting work at the same time |
| M6 | Room access, moderation, announcements, covers, figures, downloads and clips | A private show from announcement to clip works; nobody else sees any part of it |
| M7 | Meetings | NFR-13 met with real devices on different networks |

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
| 8 | Which provider reviews picture and sound, and which legal duties apply? | None; no review | Must be settled before opening to the public |
| 9 | Do people join meetings without an account? | Yes, with a name, confirmed on 2026-12-31 | MEET-2, limits and abuse |
| 10 | How many people are in a meeting? | 10 | MEET-4, bandwidth of the server |
| 11 | May admins and streamers alone create meetings? | Yes | MEET-1 |
