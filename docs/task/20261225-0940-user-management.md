# 20261225-0940-user-management Add users, roles and room owners

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261225-0940
- **createdAt**: 2026-12-25 09:40

## Description

Everybody shares one account that can do everything. Give people their own accounts with roles.

Acceptance criteria:

- An admin creates, edits and deletes users and resets passwords on the page 用户. There is no registration.
- Viewers watch and ask to join the stage; streamers also create rooms and manage their own; admins manage everything. The service checks this on every request.
- Everybody can change the own password. A changed or reset password, or a deleted user, ends the affected sessions.
- The first admin is created from the configuration when there is no user, and gets the existing rooms.
- User changes are in the audit log, without passwords.

## ActiveForm

Adding users, roles and room owners

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- The browser check `web.sh users` covers three people with separate sessions; Rust tests cover every managing endpoint for each role.
- A user stays on stage after the account is deleted, until the streamer removes the guest.
- Open: no rate limit on sign-in, and ROOM-4 per streamer.
- Plan: [20261225-0940-user-management](../plan/20261225-0940-user-management.md)
