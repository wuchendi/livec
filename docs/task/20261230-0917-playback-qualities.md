# 20261230-0917-playback-qualities Offer several qualities

- **status**: completed
- **priority**: P1
- **owner**: l1-h8pqhr7q-20261230092030/media
- **createdAt**: 2026-12-30 09:17

## Description

Fulfil PLAY-8 to PLAY-11, NFR-11 of [requirements.md](../requirements.md). Workstream `media` of plan [20261230-0917-live-extension-and-meetings](../plan/20261230-0917-live-extension-and-meetings.md).

Acceptance criteria:

- A menu offers the original, 720p, 480p and automatic, never above the source.
- Transcodes start with the first viewer of a quality, stop after the last, and are limited by a setting.
- Only the service can publish a transcode, and its stream is not mistaken for a broadcast or recorded.
- Killing a transcode leaves the original playing and brings the viewer back to it.
- NFR-11 is measured.

## ActiveForm

Offer several qualities

## Dependencies

- **blocked by**: 20261230-0917-low-delay-playback
- **blocks**: (none)

## Notes

x264 `veryfast` on the development host: 0.52 cores for 720p, 0.74 for 720p and 480p from 1080p30 at 4 Mbps with synthetic pictures. That host has 8 shared cores and no graphics card, so 4 to 5 broadcasts are a sensible limit. NFR-6 stays: media does not pass through the Rust process.

- complete: Measured: 720p takes 0.47 cores and 480p 0.35, with 0.02 s of added delay.
