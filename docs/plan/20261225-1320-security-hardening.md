# 20261225-1320-security-hardening Harden sign-in, playback and deployment

- **status**: completed
- **createdAt**: 2026-12-25 13:20
- **approvedAt**: 2026-12-25 13:26
- **relatedTask**: 20261225-1320-security-hardening

## Context

- The session token is in `localStorage` (`web/src/shared/lib/session.ts`) and travels as a bearer token. Any script in the page can read it.
- `main.rs` and `compose.core.yml` default the first admin to `admin` / `admin`. Passwords need 8 characters.
- No response has security headers. The only front is `deploy/dev/server.js`; there is none for production.
- `deploy/dev/server.js` forwards `.ts` requests to SRS, which serves them without a check. Playlists and FLV are checked by the `on_play` hook.
- The SRS log of the development site has lines with stream keys, WHIP tokens, playback signatures and callback URLs. Stream keys do not expire.
- Bodies are limited only by the 2 MB default of axum, requests have no time limit, and one user can open any number of chat connections. Request logs already carry an id.
- All containers of the development site run as root without limits. There is no CI.

## Proposal

Four steps; each one passes the checks before the next starts.

### 1. Sign-in

- `POST /api/session` sets the cookie `__Host-livec` (HttpOnly, Secure, SameSite=Lax, 7 days) and no longer returns the token. The web app drops its token store. Guests on a stage keep the secret of their seat as a bearer token.
- Requests other than GET need an `Origin` that matches the host; without one they are refused. SameSite alone is not enough, because other projects share the parent domain. The SRS and LiveKit callbacks are on the internal port and are not affected.
- Without users and without `LIVEC_ADMIN_PASSWORD`, the service stops with a clear message. The configured password follows the same rules as others.
- Passwords need 10 characters and must not be on an embedded list of common ones. The development database is reset and seeded, so no old password remains.

### 2. Front and playback

- `deploy/front/Caddyfile` serves the built app, forwards to the services and sets the content security policy, `nosniff`, the referrer and permissions policies and, outside of tests, HSTS. `deploy/dev/server.js` only passes everything to it, because nsl needs a local port.
- HLS gets the scheme that replays use: `/live/<room>/<expiry>/<signature>/index.m3u8`. The front asks the service about every request, so segments are covered. The check reads no database. The address is valid for 12 hours, like a replay; afterwards the player reconnects with a new one.
- SRS logs warnings only. If a warning can still carry a credential, the log is filtered before it is stored.

### 3. Limits and containers

- 10 seconds per API request except the chat stream, 64 KB per body, 5 chat connections per user.
- The service, SRS, the front and the replay server: own user, read-only root, no capabilities, no new privileges, CPU, memory and process limits. LiveKit, Redis, Ingress and Egress: limits and no new privileges; Egress runs Chrome and keeps the rest of its defaults.

### 4. CI

- GitHub Actions on push and pull request: Rust format, lint and tests with PostgreSQL; web lint, types, tests and build; `cargo deny`; a secret scan. Actions are pinned by commit. The browser and media checks stay manual because they need several minutes and many containers.

## Risks

- **Reset**: the development database loses its rooms, users and audit log; the seed creates new ones.
- **Recordings volume**: its files belong to root. The new user needs a change of ownership of `livec_recordings`. No file is deleted, but the volume holds the product owner's recordings, so this is a separate confirmation.
- **Restarts** of SRS and the service interrupt broadcasts. They happen only while nobody is live.
- **Content security policy** can block the players (blob addresses, workers) or LiveKit. The browser checks must run with it.
- **Secure cookies** do not work in checks that use plain HTTP. These checks move to HTTPS with a local certificate.
- **Old logs** still hold stream keys. After step 2 the log of the SRS container is discarded with the container, and the product owner should reset the stream keys in use.
- **CI minutes**: private repositories have a monthly quota.

## Scope

About 25 files: `crates/api`, `web/src/shared/lib`, `web/src/features/auth`, `web/src/features/chat`, `deploy/`, `.github/workflows`, `deny.toml`. The schema stays the same.

Not included: camera switching and background recovery on phones (own task), the limit of one broadcast per streamer (ROOM-4), a production image and domain, two-factor sign-in.

## Alternatives

| Option | Why not chosen |
|---|---|
| Keep the bearer token and rely on the content security policy | One gap in the policy exposes every session |
| Headers and segment checks in `deploy/dev/server.js` | Production would need them a second time |
| `hls_ctx` of SRS for segments | Identifies players, but does not check segments |

## Annotations

- The product owner approved this plan.
