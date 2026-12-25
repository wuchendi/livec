# 20261225-1202-admin-controls Let admins ban users and stop broadcasts

- **status**: completed
- **createdAt**: 2026-12-25 12:02
- **approvedAt**: 2026-12-25 12:02
- **relatedTask**: 20261225-1202-admin-controls

## Context

Admins can end a broadcast only by opening its room, and can remove a person only by deleting the account.

## Proposal

- `users.banned_at`. Sessions of a banned user are deleted and never accepted, and the check of a correct password ends with a clear refusal.
- `stage_members.user_id`, so a ban or deletion finds the user's place on a stage. The reconciler already removes people without a seat from LiveKit.
- A new end reason `forced` for broadcasts that somebody other than the owner stopped.
- A page 直播管理 for admins, fed by the existing room list; active rooms come first in that list.

## Risks

- **Stage requests made before this change** have no user, so a ban does not find them. They end with their broadcast.

## Scope

No bans with an end date, no reports by users.

## Alternatives

| Option | Why not chosen |
|---|---|
| A role "banned" | Loses the former role when the ban is lifted |

## Annotations

- The product owner approved this plan.
