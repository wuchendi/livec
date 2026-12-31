# livec - Task List

> Updated: 2026-12-29

## Usage

Each task is a single line linking to its detail file. All detailed information lives in `docs/task/<timestamp>-<feature-slug>.md`.

### Format

- [ ] [**20260907-1428-add-endpoint Add endpoint**](20260907-1428-add-endpoint.md) `P1`

### Status Markers

| Marker | Meaning |
|--------|---------|
| `[ ]`  | Pending |
| `[-]`  | In progress |
| `[x]`  | Completed |
| `[~]`  | Closed / Won't do |
| `[d]`  | Deleted detail file; index entry retained |

### Priority: P0 (blocking) > P1 (high) > P2 (medium) > P3 (low)

### Rules

- Only update the checkbox marker; never delete the line or change its other content. If the detail file is deleted, mark the entry `[d]`.
- Record change history and deletion reasons in `docs/changelog.md`; update affected dependency and plan references.
- New tasks append to the end.
- See each `<timestamp>-<feature-slug>.md` for full details, except `[d]` entries whose files have been deleted; consult `docs/changelog.md` for their history.

---

## Tasks

- [-] [**20261225-0222-media-link-validation Validate standard and co-host media links**](20261225-0222-media-link-validation.md) `P1`
- [x] [**20261225-0607-backend-core Build the backend core**](20261225-0607-backend-core.md) `P1`
- [d] [**20261225-0638-cohost-core Add co-hosting to the core flow**](20261225-0638-cohost-core.md) `P1`
- [d] [**20261225-0703-web-rooms-playback Add the web app with room management and resilient playback**](20261225-0703-web-rooms-playback.md) `P1`
- [d] [**20261225-0735-recording-replay Record broadcasts and offer replays**](20261225-0735-recording-replay.md) `P1`
- [d] [**20261225-0757-cohost-web Add co-hosting to the web app**](20261225-0757-cohost-web.md) `P1`
- [d] [**20261225-0821-user-operator-sites Split the web app into a user site and an operator site**](20261225-0821-user-operator-sites.md) `P1`
- [d] [**20261225-0841-operator-login-audit Add operator sign-in, audit log and request logs**](20261225-0841-operator-login-audit.md) `P1`
- [d] [**20261225-0940-user-management Add users, roles and room owners**](20261225-0940-user-management.md) `P1`
- [d] [**20261225-1122-room-chat Add room chat and a sign-in limit**](20261225-1122-room-chat.md) `P1`
- [d] [**20261225-1202-admin-controls Let admins ban users and stop broadcasts**](20261225-1202-admin-controls.md) `P1`
- [x] [**20261225-1320-security-hardening Harden sign-in, playback and deployment**](20261225-1320-security-hardening.md) `P1`
- [x] [**20261225-1326-cleanup-and-scaling Remove duplication and leftovers, and serve 500 viewers**](20261225-1326-cleanup-and-scaling.md) `P1`
- [x] [**20261228-0216-browser-publishing Make publishing from the browser work for real shows**](20261228-0216-browser-publishing.md) `P1`
- [x] [**20261228-0322-audit-and-operations Record more in the audit log, limit sign-in by address, and build for production**](20261228-0322-audit-and-operations.md) `P1`
- [x] [**20261228-0350-room-chat-anytime Let people chat before and after a broadcast**](20261228-0350-room-chat-anytime.md) `P1`
- [x] [**20261228-1020-viewer-experience-and-metrics Improve watching and chatting, stop cleanly, and measure the service**](20261228-1020-viewer-experience-and-metrics.md) `P1`
- [x] [**20261228-1132-complete-changes Finish every change that was started, and keep broadcast rules in one place**](20261228-1132-complete-changes.md) `P1`
- [x] [**20261228-1132-reliable-recordings Prepare replays reliably and measure background work**](20261228-1132-reliable-recordings.md) `P2`
- [x] [**20261228-1132-safe-operations Protect the running site, check co-hosting in CI, and prepare for production**](20261228-1132-safe-operations.md) `P2`
- [x] [**20261229-0139-directory-layout Adopt a layout of apps, crates and migrations**](20261229-0139-directory-layout.md) `P2`
- [x] [**20261229-0245-service-modules Split the service into modules by subject**](20261229-0245-service-modules.md) `P2`
- [x] [**20261229-0255-alert-notification Notify somebody about alerts**](20261229-0255-alert-notification.md) `P2`
- [x] [**20261229-0329-alert-settings Set up the Telegram notification on an admin page**](20261229-0329-alert-settings.md) `P2`
- [x] [**20261229-0600-notification-channels Send events to webhooks, Telegram and browsers**](20261229-0600-notification-channels.md) `P2`
- [x] [**20261229-0844-guest-watching Let guests watch a room from its link**](20261229-0844-guest-watching.md) `P1`
- [x] [**20261230-0154-production-deploy Deploy to a production server with two commands**](20261230-0154-production-deploy.md) `P1`
- [x] [**20261230-0633-matching-upgrades Make upgrades use matching images and settings**](20261230-0633-matching-upgrades.md) `P1`
- [x] [**20261230-0917-realtime-network Give LiveKit its own public ports**](20261230-0917-realtime-network.md) `P1`
- [x] [**20261230-0917-low-delay-playback Play with low delay**](20261230-0917-low-delay-playback.md) `P1`
- [x] [**20261230-0917-playback-qualities Offer several qualities**](20261230-0917-playback-qualities.md) `P1`
- [x] [**20261230-0917-camera-effects Add effects to camera and microphone**](20261230-0917-camera-effects.md) `P1`
- [x] [**20261230-0917-room-access Protect rooms with a password or invitations**](20261230-0917-room-access.md) `P1`
- [x] [**20261230-0917-moderation Block words and take reports**](20261230-0917-moderation.md) `P1`
- [x] [**20261230-0917-announcements-and-figures Announce broadcasts, show covers and figures**](20261230-0917-announcements-and-figures.md) `P2`
- [x] [**20261230-0917-clips-and-downloads Cut clips and download replays**](20261230-0917-clips-and-downloads.md) `P2`
- [x] [**20261230-0917-meeting-service Add meetings to the service**](20261230-0917-meeting-service.md) `P2`
- [x] [**20261230-0917-meeting-web Add meetings to the web app**](20261230-0917-meeting-web.md) `P2`
- [x] [**20261230-1325-frozen-flv-picture Notice an FLV picture that stands still**](20261230-1325-frozen-flv-picture.md) `P1`
- [x] [**20261231-0352-still-picture-over-flv Keep a still picture playing over FLV**](20261231-0352-still-picture-over-flv.md) `P2`
- [x] [**20261231-0617-hide-room-after-failure Hide the room when its background fails**](20261231-0617-hide-room-after-failure.md) `P1`
- [-] [**20261231-0850-meeting-guests Let people without an account join meetings**](20261231-0850-meeting-guests.md) `P1`
