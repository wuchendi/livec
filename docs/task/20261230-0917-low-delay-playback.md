# 20261230-0917-low-delay-playback Play with low delay

- **status**: completed
- **priority**: P1
- **owner**: l1-h8pqhr7q-20261230092030/media
- **createdAt**: 2026-12-30 09:17

## Description

Fulfil PLAY-4, NFR-10 of [requirements.md](../requirements.md). Workstream `media` of plan [20261230-0917-live-extension-and-meetings](../plan/20261230-0917-live-extension-and-meetings.md).

Acceptance criteria:

- SRS uses its low-delay settings.
- Standard rooms play over WHEP first, with the signed address and the check of the service; the management API of SRS stays private.
- The player falls back to FLV and HLS, and returns to the faster format by itself.
- `checks/web.sh` measures the delay of each format against NFR-10.

## ActiveForm

Play with low delay

## Dependencies

- **blocked by**: (none)
- **blocks**: 20261230-0917-playback-qualities

## Notes

Measured camera to viewer on one host: FLV 0.78 s, with `min_latency`, `tcp_nodelay` and no merged writes 0.42 s; HLS 7 to 8 s; WHEP 0.04 s. Streams with B-frames and co-host rooms (AAC) need care with WHEP.

- complete: Measured on one host: WHEP about 0.04 s, FLV 0.64 s, HLS 10 s. Safari on iPhone is part of the acceptance.
