# 20261225-1326-cleanup-and-scaling Remove duplication and leftovers, and serve 500 viewers

- **status**: completed
- **createdAt**: 2026-12-25 13:26
- **approvedAt**: 2026-12-25 13:26
- **relatedTask**: 20261225-1326-cleanup-and-scaling

## Context

Every viewer polls the room every 3 s, and the room list as well on wide screens. Each request takes two database queries of about 0.39 s on a pool of 10 connections, so about 20 viewers fill it. The rest of the findings are in the task.

## Proposal

- **Reads from memory**: the service keeps all rooms with their latest broadcast in memory. It reads them again after every change it makes and after every reconcile round. Sessions are cached for 5 minutes, and dropped at once when a user changes. Polling stays; pushing room state would add a second mechanism without saving queries.
- **Reconciler**: one query each for publishers, stages and seats.
- **Accounts on stage**: `/api/rooms/{id}/stage/seat` for the signed-in user.
- **Pages**: 主播台 for own rooms, 房间管理 for all rooms.
- **Modules**: `http/` and `store/` split by subject, still one crate.
- **Checks**: the early media checks shrink to one delay measurement; browser helpers are shared.

## Risks

- The memory copy and the caches need a single instance of the service. This is documented.
- The development database and the recordings are deleted, as the product owner approved.

## Scope

Service, web app, deployment, checks and documents.

## Alternatives

| Option | Why not chosen |
|---|---|
| Push room state over the chat connection | Still needs the memory copy; polling it costs no query |
| Redis for sessions and rooms | Another service for a load that one process handles |

## Annotations

- The product owner approved this together with 20261225-1320-security-hardening.
