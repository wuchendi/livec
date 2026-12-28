# 20261225-0222-media-link-validation Validate standard and co-host media links

- **status**: in_progress
- **priority**: P1
- **owner**: livec/session-20261225-0222
- **createdAt**: 2026-12-25 02:22

## Description

Finish milestones M1a and M1b in [requirements.md](../requirements.md). The automated part is done; its results are in [architecture.md](../architecture.md#measured-media-behaviour). What remains needs people, devices or a public port.

Acceptance criteria:

- A real iPhone plays a standard and a co-host broadcast and a replay.
- A real iPhone and a real Android phone publish with the camera: switching cameras, locking the screen and returning, and turning the phone during a broadcast.
- Two people with real microphones talk on a stage without echo. Lip sync is checked by eye with a real camera.
- OBS publishes over RTMP from outside. This needs a public TCP port; WHIP from real OBS worked.
- OBS joins a stage (CO-9, CO-10). RTMP through Ingress took about 950 ms to reach a guest, above the 500 ms target for browsers, so NFR-2 needs a target for it. The service has no support for it yet.
- The co-host stage works on the development site. LiveKit needs its own public UDP port; only UDP 443 is reachable, and SRS uses it.

## ActiveForm

Validating standard and co-host media links

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- The Egress README shows a `session_limits` option for stream outputs. Check that no limit applies before the two-hour soak test (NFR-5).
