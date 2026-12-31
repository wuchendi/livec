# livec - Plan Index

> Updated: 2026-12-29

## Usage

Each plan is a single line linking to its detail file. All detailed information lives in `docs/plan/<timestamp>-<feature-slug>.md`.

### Format

- [ ] [**20260907-1440-add-endpoint Add endpoint**](20260907-1440-add-endpoint.md) `YYYY-MM-DD`

### Status Markers

| Marker | Meaning |
|--------|---------|
| `[ ]`  | Draft / Pending review |
| `[-]`  | Approved / Implementing |
| `[x]`  | Completed |
| `[~]`  | Rejected / Abandoned |
| `[d]`  | Deleted detail file; index entry retained |

### Rules

- Only update the checkbox marker; never delete the line or change its other content. If the detail file is deleted, mark the entry `[d]`.
- Record change history and deletion reasons in `docs/changelog.md`; update affected task and plan references.
- New plans append to the end.
- See each `<timestamp>-<feature-slug>.md` for full details, except `[d]` entries whose files have been deleted; consult `docs/changelog.md` for their history.

---

## Plans

- [d] [**20261225-0222-media-link-validation Validate standard and co-host media links**](20261225-0222-media-link-validation.md) `2026-12-25`
- [d] [**20261225-0607-backend-core Build the backend core**](20261225-0607-backend-core.md) `2026-12-25`
- [d] [**20261225-0638-cohost-core Add co-hosting to the core flow**](20261225-0638-cohost-core.md) `2026-12-25`
- [d] [**20261225-0703-web-rooms-playback Add the web app with room management and resilient playback**](20261225-0703-web-rooms-playback.md) `2026-12-25`
- [d] [**20261225-0735-recording-replay Record broadcasts and offer replays**](20261225-0735-recording-replay.md) `2026-12-25`
- [d] [**20261225-0757-cohost-web Add co-hosting to the web app**](20261225-0757-cohost-web.md) `2026-12-25`
- [d] [**20261225-0821-user-operator-sites Split the web app into a user site and an operator site**](20261225-0821-user-operator-sites.md) `2026-12-25`
- [d] [**20261225-0940-user-management Add users, roles and room owners**](20261225-0940-user-management.md) `2026-12-25`
- [d] [**20261225-1122-room-chat Add room chat and a sign-in limit**](20261225-1122-room-chat.md) `2026-12-25`
- [d] [**20261225-1202-admin-controls Let admins ban users and stop broadcasts**](20261225-1202-admin-controls.md) `2026-12-25`
- [x] [**20261225-1320-security-hardening Harden sign-in, playback and deployment**](20261225-1320-security-hardening.md) `2026-12-25`
- [x] [**20261225-1326-cleanup-and-scaling Remove duplication and leftovers, and serve 500 viewers**](20261225-1326-cleanup-and-scaling.md) `2026-12-25`
- [x] [**20261228-0216-browser-publishing Make publishing from the browser work for real shows**](20261228-0216-browser-publishing.md) `2026-12-28`
- [x] [**20261228-0322-audit-and-operations Record more in the audit log, limit sign-in by address, and build for production**](20261228-0322-audit-and-operations.md) `2026-12-28`
- [x] [**20261228-1020-viewer-experience-and-metrics Improve watching and chatting, stop cleanly, and measure the service**](20261228-1020-viewer-experience-and-metrics.md) `2026-12-28`
- [x] [**20261228-1132-repository-audit Apply the repository audit**](20261228-1132-repository-audit.md) `2026-12-28`
- [x] [**20261229-0245-service-modules Split the service into modules by subject**](20261229-0245-service-modules.md) `2026-12-29`
- [x] [**20261229-0329-alert-settings Set up the Telegram notification on an admin page**](20261229-0329-alert-settings.md) `2026-12-29`
- [x] [**20261229-0600-notification-channels Send events to webhooks, Telegram and browsers**](20261229-0600-notification-channels.md) `2026-12-29`
- [x] [**20261229-0844-guest-watching Let guests watch a room from its link**](20261229-0844-guest-watching.md) `2026-12-29`
- [x] [**20261230-0154-production-deploy Deploy to a production server with two commands**](20261230-0154-production-deploy.md) `2026-12-30`
- [x] [**20261230-0917-live-extension-and-meetings Extend live shows and add meetings**](20261230-0917-live-extension-and-meetings.md) `2026-12-30`
- [ ] [**20261231-0850-meeting-guests Let people without an account join meetings**](20261231-0850-meeting-guests.md) `2026-12-31`
