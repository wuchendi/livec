# 20261230-0917-announcements-and-figures Announce broadcasts, show covers and figures

- **status**: completed
- **priority**: P2
- **owner**: l1-h8pqhr7q-20261230092030/shows
- **createdAt**: 2026-12-30 09:17

## Description

Fulfil ROOM-17, ROOM-18, STAT-1 to STAT-3 of [requirements.md](../requirements.md). Workstream `shows` of plan [20261230-0917-live-extension-and-meetings](../plan/20261230-0917-live-extension-and-meetings.md).

Acceptance criteria:

- Covers are checked for type and size, re-encoded or served so that they cannot run scripts, and follow ROOM-15.
- Announcements with countdown and reminder.
- Figures after each broadcast, stored once a minute.

## ActiveForm

Announce broadcasts, show covers and figures

## Dependencies

- **blocked by**: 20261230-0917-room-access
- **blocks**: 20261230-0917-meeting-service

## Notes

People online are known from the chat connections; players already report the time played, but without the broadcast.

- complete: Verified in Chrome with short broadcasts. Not verified: Safari and iPhone, covers in HEIC, and long shows.
