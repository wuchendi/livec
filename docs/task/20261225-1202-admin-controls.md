# 20261225-1202-admin-controls Let admins ban users and stop broadcasts

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261225-1202
- **createdAt**: 2026-12-25 12:02

## Description

Give admins what they need to step in (ADM-1, ADM-2; ADM-3 is done).

Acceptance criteria:

- One page lists every active broadcast with its streamer, and stops any of them.
- The streamer sees that an admin stopped the broadcast.
- Banning a user ends the sessions, the broadcasts in the user's rooms and a place on a stage, and refuses sign-in until the ban is lifted.
- Deleting a user does the same, except that it is final.
- Everything is in the audit log.

## ActiveForm

Adding bans and forced stops

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- `web.sh users` stops a real browser stream from the page 直播管理, bans the streamer and lifts the ban.
- Taking a banned guest off a stage is tested against the database and the reconciler, not with a real LiveKit.
- A banned user whose chat is open stops receiving messages after at most 5 minutes; the web app leaves within seconds.
- Plan: [20261225-1202-admin-controls](../plan/20261225-1202-admin-controls.md)
