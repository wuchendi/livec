# 20261230-0917-meeting-service Add meetings to the service

- **status**: completed
- **priority**: P2
- **owner**: l1-h8pqhr7q-20261230092030/meetings
- **createdAt**: 2026-12-30 09:17

## Description

Fulfil MEET-1, MEET-2, MEET-4, MEET-8 to MEET-14 of [requirements.md](../requirements.md). Workstream `meetings` of plan [20261230-0917-live-extension-and-meetings](../plan/20261230-0917-live-extension-and-meetings.md).

Acceptance criteria:

- A module of its own; the stage is not bent into it.
- Limit, host, lock, removal and end are decided by the database and hold under concurrent requests and after a restart.
- Banned and removed people are disconnected by LiveKit.
- Broadcast rules are unchanged, which their tests prove.

## ActiveForm

Add meetings to the service

## Dependencies

- **blocked by**: 20261230-0917-realtime-network, 20261230-0917-room-access, 20261230-0917-announcements-and-figures, 20261230-0917-clips-and-downloads
- **blocks**: 20261230-0917-meeting-web

## Notes

LiveKit is behind a trait. The four places and the 30 s grace period of the stage do not apply. Rooms, broadcasts and stage members are separate tables, so meetings get their own.

- complete: Verified with real servers inside one host. LiveKit reports a crashed browser about 20 s late, so its tile stays that long.
