# 20261228-0322-audit-and-operations Record more in the audit log, limit sign-in by address, and build for production

- **status**: completed
- **createdAt**: 2026-12-28 03:22
- **approvedAt**: 2026-12-28 03:22
- **relatedTask**: 20261228-0322-audit-and-operations

## Context

The audit log holds a name, an action, a room and a little detail. Sign-in is limited by username, so anybody can lock out an admin with ten wrong passwords. Compose mounts a debug build of the service, and images are named by tags that may change.

## Proposal

- The front derives the address of the client from trusted proxies only and passes it as `X-Real-IP`. A middleware keeps address, device and request id for the duration of a request, so handlers need no extra argument.
- The store writes entries for users and for the service itself. The reconciler, the recorder and the media callbacks add theirs.
- A refused sign-in stores the username only when it exists, because people type passwords into the wrong field. A blocked address gets one entry per pause.
- Sign-in counts wrong passwords by address: 20 in 5 minutes, and an IPv6 /64 network counts as one. A correct password takes back only its own attempt.
- A multi-stage `deploy/api/Dockerfile` builds the service. Checks and development use the same image.
- Compose files and the Dockerfile are the only places that name their images; the scripts read them from there.

## Risks

- An attack on one account from very many addresses is not paused, only slowed by the password hash and visible in the log. Pausing the username would bring the lockout back.
- People behind one shared address share the 20 attempts.
- The release build makes CI slower.

## Scope

`crates/api`, `web/src/features/audit`, `deploy`, `.github`. The development database is reset.

## Alternatives

| Option | Why not chosen |
|---|---|
| Limit by username and address together | One address could try many usernames |
| Publish the image from CI to a registry | There is no server that would pull it yet |

## Annotations

- The product owner approved this scope.
