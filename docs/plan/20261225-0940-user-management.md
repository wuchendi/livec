# 20261225-0940-user-management Add users, roles and room owners

- **status**: completed
- **createdAt**: 2026-12-25 09:40
- **approvedAt**: 2026-12-25 09:40
- **relatedTask**: 20261225-0940-user-management

## Context

The site needs a sign-in, but there is one fixed account. Whoever watches can also delete rooms.

## Proposal

- Table `users` with an Argon2id password hash and a role: `viewer`, `streamer` or `admin`. Sessions refer to the user, so role changes work at once.
- `rooms.owner_id`. Deleting a user keeps the rooms; only admins can manage them afterwards.
- Request extractors for "signed in", "may manage this room", "streamer" and "admin", so each handler states its rule in its signature.
- Admins cannot change the own role or delete themselves, so one admin always remains.
- The web app reads the own account once after signing in and shows only the matching areas.

## Risks

- **Password guessing**: sign-in has no rate limit yet; new passwords need at least 8 characters, and only a few password checks run at once.
- **Everybody signs in again** once, because existing sessions have no user.

## Scope

No registration, phone sign-in, bans or chat. One active broadcast per streamer (ROOM-4) stays open.

## Alternatives

| Option | Why not chosen |
|---|---|
| Supabase Auth | Ties sign-in to the hosted database, which also runs locally in checks |

## Annotations

- The product owner approved this plan.
