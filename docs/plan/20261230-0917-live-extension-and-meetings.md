# 20261230-0917-live-extension-and-meetings Extend live shows and add meetings

- **status**: completed
- **createdAt**: 2026-12-30 09:17
- **approvedAt**: 2026-12-30 09:20
- **relatedTask**: 20261230-0917-realtime-network, 20261230-0917-low-delay-playback, 20261230-0917-playback-qualities, 20261230-0917-camera-effects, 20261230-0917-room-access, 20261230-0917-moderation, 20261230-0917-announcements-and-figures, 20261230-0917-clips-and-downloads, 20261230-0917-meeting-service, 20261230-0917-meeting-web

## Context

Report of the investigation on 2026-12-30.

| Subject | Finding |
|---|---|
| Delay | Camera to viewer on one host: FLV 0.78 s, 0.42 s with low-delay settings of SRS; HLS 7 to 8 s, which iPhones use; WHEP 0.04 s. After two failures a player stays on HLS until the page is loaded again |
| Qualities | SRS passes the picture on unchanged and only converts Opus to AAC, so everybody needs the full 4 Mbps. 720p and 480p together take 0.74 cores for one 1080p30 broadcast |
| Effects | A prototype smooths skin, changes colours, and blurs or replaces the background in the browser with WebGL and a small segmentation model. Not yet tried on real phones, in Safari, or with a graphics card |
| Co-hosting | Works through the public address on UDP 443, but then SRS cannot receive OBS or browser broadcasts. LiveKit needs its own ports |
| Rooms | Every signed-in user sees every room; the link is enough for guests. No covers, announcements or figures per broadcast |
| Moderation | Deleting messages, mutes and bans exist; no blocked words and no reports |
| Meetings | LiveKit, accounts, chat, mute and removal can be used again. Joining, the number of people, the end, the layout and screen sharing differ from the stage. The product owner decided to build meetings on LiveKit instead of running a separate conferencing system |

## Proposal

Five workstreams. Each merges into `main` only after its checks pass.

| Wave | Workstream | Tasks | Write scope | Starts after |
|---|---|---|---|---|
| 1 | `media` | realtime-network, low-delay-playback, playback-qualities | `docker-compose.yml`, `deploy/srs`, media routes of `deploy/front`, `features/player`, modules `playback` and `hook`, `servers` | approval |
| 1 | `effects` | camera-effects | new `features/effects`, `features/studio`, `features/stage`, security policy in `deploy/front` | approval |
| 1 | `safety` | room-access, moderation | modules `room`, `chat`, new `report`; `migrations`; `features/rooms`, `features/chat`, admin pages | approval |
| 2 | `shows` | announcements-and-figures, clips-and-downloads | modules `room`, `recording`, `broadcast`; `migrations`; `features/rooms`, `features/replay`, `features/studio` | `media`, `effects` and `safety` merged |
| 3 | `meetings` | meeting-service, meeting-web | new module `meeting`, new `features/meeting`, `migrations`, `servers/livekit.rs`, new check | `shows` merged |

- The initial migration is rewritten; the development database is reset once after each wave that changes it.
- Each task updates the architecture document and the changelog where it changes what they say.
- Measuring checks (`core`, `cohost`, `recording`, `install`) run one after the other over all workstreams, because they share an image tag and measure times.

## Risks

- **Access** touches every way to content; a forgotten one leaks a private room. One rule, and a test for each way in.
- **HLS addresses live 12 h**, so a removed viewer could go on watching. `room-access` has to shorten them or check access for each file.
- **Transcoding** can take the processor from everything else on a shared server. Limit, and start on demand.
- **Effects** may be too slow or look poor on phones. The product owner tries the prototype meanwhile; results change defaults, not the structure.
- **Ports**: UDP 7882 and TCP 7881 stay closed on the development server for now, so co-hosting and meetings are only tested inside its network. Trying them from outside is part of the acceptance.
- **Bandwidth** of meetings grows with the square of the people; MEET-4 and MEET-12 limit it.
- **Opening to the public** needs an answer to question 8 of the requirements first.

## Scope

Service, web app, schema, Compose file, front and checks. Not included: review of picture and sound, reshaping faces, native apps, and MEET-15.

## Alternatives

| Option | Why not chosen |
|---|---|
| Effects on the server | Needs a graphics card for each few broadcasts, adds delay, and the preview would come back late |
| Always transcode every broadcast | Costs processors when nobody watches the lower qualities |
| Bend the co-host stage into meetings | Other rules for joining, host and end; both would break each other |
| Run a separate conferencing system | Second set of accounts, chat and rules, 4 to 5 more containers, and no shared effects |

## Annotations

- The product owner asked on 2026-12-30 for the requirements, the tasks, and the start of the coordination.
- Approved with unattended merges into the local `main`. The features come first; the public ports are not opened, and everything that needs them is verified at the acceptance.
- All ten tasks are merged on 2026-12-31. Open for the acceptance: milestone M7, co-hosting and meetings through the public ports, real devices, Safari and Firefox.
