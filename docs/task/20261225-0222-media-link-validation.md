# 20261225-0222-media-link-validation Validate standard and co-host media links

- **status**: in_progress
- **priority**: P1
- **owner**: livec/session-20261225-0222
- **createdAt**: 2026-12-25 02:22

## Description

Prove both media paths before any business code is written (milestones M1a and M1b in [requirements.md](../requirements.md)).

Acceptance criteria:

- An RTMP test source and a browser WHIP source both reach SRS.
- HTTP-FLV, HLS and WHEP play in desktop Chrome.
- HLS carries H.264 and AAC for both RTMP and WHIP input.
- HTTP-FLV delay is 3 s or less.
- Two to four browser participants talk through LiveKit with under 500 ms delay and no echo.
- An OBS or RTMP source joins the LiveKit room through Ingress.
- Egress pushes the composite to SRS and it plays over HTTP-FLV and HLS.
- Real OBS publishing and real iPhone playback are confirmed by the product owner for both modes.
- CPU and memory per composite, and the audience delay of a composite, are recorded.

## ActiveForm

Validating standard and co-host media links

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- Plan: [20261225-0222-media-link-validation](../plan/20261225-0222-media-link-validation.md)

### M1a automated results (2026-12-25 02:45 UTC)

Run with `bash deploy/check/m1a.sh`: SRS 7.0-r0, headless Chrome 158, one host, private Docker network. All checks passed. Inputs are an FFmpeg RTMP source (1080p30, 4 Mbps, no B-frames) and a Chrome WHIP source (720p30 canvas and tone).

| Input | HTTP-FLV delay | HLS delay | WHEP delay | FLV and HLS codecs |
|---|---|---|---|---|
| RTMP | 1.5 s (1.4 to 2.3 s over all runs) | 8.8 s (7.1 to 11.8 s) | 0.8 s | H.264 High, AAC-LC |
| WHIP | 0.5 s | 9.6 s | 0.05 s | H.264 Constrained Baseline, AAC-LC |

Three SRS defaults had to change for WHIP input:

- `guess_has_av off`: SRS sometimes wrote an FLV header without the audio flag, and mpegts.js then played no sound. Seen in 356 of 656 connections before the change, 0 of 656 after.
- `init_rate_from_sdp on`: audio started seconds after video, so the first HLS segments had no audio track and hls.js stopped with a fatal error. Early joins failed 6 of 6 times before the change, 0 of 6 after.
- `pli_for_rtmp 2.0`: requests a keyframe every 2 s instead of 6 s, which shortened HLS segments from 4.2 s to 2 s.

Still open for M1a:

- Real OBS publishing, including OBS defaults with B-frames.
- Real iPhone playback, and camera or screen capture from a real browser over HTTPS. This needs a reachable address and publish protection.
- Lip sync was not measured; check it by eye with a real camera because `init_rate_from_sdp` affects early sync.
- The development page is served by `deploy/dev/server.js` behind nsl, not nginx. HTTP-FLV and HLS work over public HTTPS.
- Publishing in development needs a key, checked by an SRS `on_publish` hook. RTMP and WHIP were rejected without a key and with a wrong key, and accepted with the right one.
- Of the ports tried on the public address, only UDP 443 was reachable besides the existing HTTPS port. Development WebRTC therefore uses UDP 443, and TCP 1935 is no longer published.
- A headless Chrome on the same host published through the public page and address over UDP 443, and FLV, HLS and WHEP played it back. A client outside the host has not been tested yet.
- Real OBS published over WHIP from outside at 05:29 UTC (x264, 720p30, about 4.4 Mbps, no B-frames). FLV and a sampled HLS segment decoded with H.264 Constrained Baseline and AAC-LC, and a WHEP viewer connected. Testing OBS over RTMP (PUB-1) from outside still needs a reachable TCP path.

### M1b automated results (2026-12-25 05:54 UTC)

Run with `bash deploy/check/m1b.sh`: LiveKit 1.14.1, Egress 1.16.0, Ingress 1.7.0, SRS 7.0-r0, one 8-core host shared with other work, private Docker network. All checks passed. The stage held four publishers: three Chrome pages (720p30 test clock) and one RTMP source through Ingress.

| Measurement | Result |
|---|---|
| Browser to browser delay | about 50 to 70 ms |
| RTMP source through Ingress to a guest | about 950 ms |
| Composite to audience, HTTP-FLV | 1.6 s |
| Composite to audience, HLS | 9.1 s |
| Composite output | 1080p30 H.264 Main, AAC-LC 48 kHz |
| Egress load for one composite | 1.6 to 2.1 cores, about 860 MB |
| Ingress load for one source | about 0.7 cores, 125 MB |

- Set the Egress keyframe interval to 2 s. With the default preset the HLS delay was 15.5 s and FLV 2.4 s.
- Keep the SRS `hls_fragment` (1.5 s) below the keyframe interval. With 2 s, jitter could merge two intervals into a first segment of 3.9 s, and viewers who joined early stayed 15 s behind.
- The grid layout showed all four publishers after they joined one by one.
- The test pictures are simple, so real cameras will cost more CPU. Do not size servers from these figures alone.
- The Egress README shows a `session_limits` option for stream outputs. Check that no limit applies before the two-hour soak test (NFR-5).

Still open for M1b:

- Echo and sound quality with real microphones, at least two people.
- Real OBS as a stage source, and composite playback on a real iPhone.
- NFR-2 target for an OBS source. RTMP through Ingress is near 1 s, above the 500 ms browser target; WHIP ingress was not tried.
- Access from outside: LiveKit needs its own UDP port, and only UDP 443 is reachable today, which SRS uses.
