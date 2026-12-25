# 20261225-0703-web-rooms-playback Add the web app with room management and resilient playback

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261225-0703
- **createdAt**: 2026-12-25 07:03

## Description

Start the React application in `web/` and complete the room and playback features of the core flow.

Acceptance criteria:

- Rooms can be renamed and deleted; the mode changes only without an active broadcast (ROOM-1, ROOM-12). A deleted room is not listed, watchable or publishable.
- A visitor can browse rooms and watch one; the page shows waiting, interrupted and ended states (ROOM-11, PLAY-5).
- Playback starts with HTTP-FLV and falls back to HLS; browsers without Media Source Extensions use HLS (PLAY-1, PLAY-2).
- Every reconnection uses a fresh signed URL, so playback recovers after the first URL expired (PLAY-6).
- A streamer can manage rooms, start and end a broadcast, publish camera or screen, and get the OBS address.
- Lint, typecheck, tests and build of `web/` pass, and the flow works in a browser against the real service.

## ActiveForm

Adding the web app with room management and resilient playback

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- Plan: [20261225-0703-web-rooms-playback](../plan/20261225-0703-web-rooms-playback.md)

### Results (2026-12-25)

- Rust: 23 integration tests pass, including deletion that races with a new broadcast. The migration for deleted rooms is applied to the development database.
- Web: Biome, typecheck, 29 tests and build pass; about 83% of statements are covered.
- `deploy/check/web.sh`: all 12 steps pass in Chrome on the public development site. A viewer resumes by itself after an interruption, and falls back to HLS when FLV is blocked.
- Phone width and dark mode were checked in screenshots only.

Not tested: a real iPhone, real cameras, and OBS with an address from the new page.
