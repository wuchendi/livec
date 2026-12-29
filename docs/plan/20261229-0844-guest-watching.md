# 20261229-0844-guest-watching Let guests watch a room from its link

- **status**: completed
- **createdAt**: 2026-12-29 08:44
- **approvedAt**: 2026-12-29 08:54
- **relatedTask**: 20261229-0844-guest-watching

## Context

- `LoginGate` in `apps/web/src/app/routes/__root.tsx` hides every page without a session.
- Four handlers that watching needs take a `User`: `room::get`, `recording::list`, `chat::follow` and `playback::report`. Media needs no session: FLV, HLS and replays only check the signature in their address.
- The id of the user has two uses while watching: `Presence` counts people by it, and `chat_limit` allows 5 chat connections for each.
- Room ids are random UUIDs, so a link cannot be guessed.

### Fingerprints

| Option | Finding |
|---|---|
| `@fingerprintjs/fingerprintjs` 5.3.0, MIT | The browser computes the id, so a client can send any. Equal phones often get the same id, so they would count as one person. |
| fingerprintd 0.1.0 | The service decides the id and matches changed devices. It needs another service, two more requests for each visitor, and a key. The native server keeps everything in memory with a new salt after each start, so ids do not survive a restart; the lasting version needs Cloudflare Workers. It is meant for risky actions such as registering. |
| Random id in a cookie | Exact for each browser, no dependency. A client gets a new one by deleting the cookie. |

Watching has no decision that depends on who somebody is. The only gain of a fingerprint is to recognize somebody who deleted the cookie, which matters for muting guests who can write. It is also personal data and would need a notice.

## Proposal

1. **Service**: handlers can take `Option<User>`, which is nothing without a valid session. `room::get` and `chat::follow` use it, and `playback::report` needs no user. `RoomSummary` gives guests `can_manage: false`. Replays, the list of rooms and all changes still need a session.
2. **Guest id**: the browser computes the fingerprint with `@fingerprintjs/fingerprintjs` for each visit and sends it as `visitor` when it opens the chat. Nothing stores it. The service only counts people by it.
3. **Limit**: guests share 200 chat connections for each network (IPv4 address or IPv6 /64). There is no limit for each fingerprint, because equal phones have the same one and would lock each other out.
4. **Web app**: without a session, `/rooms/$roomId` shows only that broadcast: no navigation, no list of rooms, no replays, no request for a seat. The chat has a sign-in button instead of the input. Signing in happens in place, so the address stays. Every other page shows the sign-in.
5. **Documents**: roles, ROOM-11, ROOM-14, CHAT-1 and question 4 in the requirements; the architecture and the changelog.

Verification: Rust tests for what guests may and may not do, the count and the limit; web tests for the page of a guest; `m2.sh` and `web.sh` with a browser without a session.

## Risks

- A banned user can still watch as a guest. A ban then only takes away writing, the stage and broadcasting.
- Guests see the usernames in the chat, which are also the names for signing in.
- SRS allows 1000 connections in total. Anybody with a link can get addresses and open many, which only accounts could do before. The front cannot limit connections without a plugin; a CDN solves it.
- Equal phones have the same fingerprint and count as one person, so the number of people online can be too low. A client can also send any id.
- Guests can falsify the playback measurements, as users already can.
- The service becomes viewable without an account, so question 1 (filing, content review) gets more urgent.

## Scope

About 6 files of the service, 8 of the web app, tests, checks and documents. No change of the schema, one new dependency.

## Alternatives

- Let guests write in the chat with a nickname. Then muting needs an identity that survives deleted cookies; fingerprintd would be worth another look.
- Show the list of rooms to guests as well.
- A switch for each room between public and signed-in only.

## Annotations

- 2026-12-29: The product owner chose the fingerprint of `@fingerprintjs/fingerprintjs`, computed each time and never stored, over the cookie that was proposed first. Guests only read the chat, see only the one broadcast and not the list of rooms, and every room is open.
- 2026-12-29: After trying it, the product owner missed a change of the address on signing in, and the theme toggle. Signing in moved from "in place" to `/login?from=`, and guests got the toggle and a sign-in button in the header.
