# 20261230-0917-clips-and-downloads Cut clips and download replays

- **status**: completed
- **priority**: P2
- **owner**: l1-h8pqhr7q-20261230092030/shows
- **createdAt**: 2026-12-30 09:17

## Description

Fulfil REC-8 to REC-10 of [requirements.md](../requirements.md). Workstream `shows` of plan [20261230-0917-live-extension-and-meetings](../plan/20261230-0917-live-extension-and-meetings.md).

Acceptance criteria:

- MP4 files are made on request, without re-encoding, and removed again.
- Clips are listed, played, renamed and deleted.
- The recorder limits its parallel work, and a full disk leaves no broken files.

## ActiveForm

Cut clips and download replays

## Dependencies

- **blocked by**: 20261230-0917-room-access
- **blocks**: 20261230-0917-meeting-service

## Notes

Replays are MPEG-TS segments of 6 s with a keyframe about every 2 s.

- complete: Verified in Chrome with short broadcasts. Not verified: Safari and iPhone, QuickTime, and long shows. A transfer that has begun may finish; each request is checked.
