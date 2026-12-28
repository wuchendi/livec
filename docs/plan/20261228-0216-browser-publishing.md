# 20261228-0216-browser-publishing Make publishing from the browser work for real shows

- **status**: completed
- **createdAt**: 2026-12-28 02:16
- **approvedAt**: 2026-12-28 02:16
- **relatedTask**: 20261228-0216-browser-publishing

## Context

`capture` in `web/src/features/studio/publish.ts` asks for camera and microphone together, so a missing microphone fails the start. A shared screen has only its own sound. Phones get no camera choice, and a phone stops its camera in the background while the connection stays open.

## Proposal

- `capture.ts` opens devices, mixes screen and microphone with Web Audio, and switches cameras.
- `publish.ts` keeps the connection, replaces the video track without a new connection, and reads the statistics.
- `browser-publisher.tsx` stops on a hidden phone page and starts again on return, within the grace period of the service. Computers keep publishing in the background, because people who share a screen change tabs.
- Timeouts for request headers, bodies and idle connections in `deploy/front/Caddyfile`.

## Risks

- Emulation cannot prove behaviour on real phones; the product owner tests with one.

## Scope

`web/src/features/studio`, `deploy/front/Caddyfile`, `deploy/check`.

## Alternatives

| Option | Why not chosen |
|---|---|
| Keep the connection of a hidden phone page | Viewers may see a frozen picture while the room says live |

## Annotations

- The product owner approved this scope.
