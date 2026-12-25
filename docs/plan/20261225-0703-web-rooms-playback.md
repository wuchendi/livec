# 20261225-0703-web-rooms-playback Add the web app with room management and resilient playback

- **status**: completed
- **createdAt**: 2026-12-25 07:03
- **approvedAt**: 2026-12-25 07:03
- **relatedTask**: 20261225-0703-web-rooms-playback

## Context

Only a test page exists. The API can create rooms but not change or delete them, and the page asks for a signed URL only when the user presses play.

## Proposal

- API: `PATCH` and `DELETE /api/rooms/{id}`. Deletion marks the row, because broadcasts and later recordings refer to it. Both lock the room row, so a broadcast cannot start at the same time.
- Web: a single app in `web/` with the pma-web stack (React, Vite, TanStack Router and Query, Zustand, shadcn/ui base-nova). Pages: room list, watch page and studio. Chinese copy only, so no i18n library.
- Player: one component owns the connection. On an error, end of stream or stall it asks the API for a new signed URL and reconnects; two failures without a picture switch FLV to HLS.
- The admin token stands for the streamer until accounts exist and stays in session storage.
- Development: Vite serves the site at the `livec` name. The existing Bun front keeps forwarding `/api`, `/live`, `/rtc` and `/livekit`, and serves the test page as `livec-test`.

## Risks

- **Signed URLs**: SRS checks them only when a player connects, so an open connection outlives its URL.

## Scope

No co-host controls in the new app yet; the test page keeps them until the product UI step. No recording, accounts or chat.

## Alternatives

| Option | Why not chosen |
|---|---|
| Delete rows | Loses broadcast history that recordings and the audit log need |
| Renew the URL on a timer | An open connection does not need it, and a reload would interrupt playback |

## Annotations

- The layout uses [appshell](https://github.com/wuchendi/appshell) (MIT), at the product owner's request. Its source lives in `web/src/shell` and is not linted here. One local change must be kept on upgrades: row actions in `collection-table.tsx` are always visible on touch screens.
- Biome replaces the ESLint setup of the pma-web baseline, at the product owner's request.
- The product owner approved this step and asked for a new `web` directory with the pma-web baseline.
