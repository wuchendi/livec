# 20261225-0222-media-link-validation Validate standard and co-host media links

- **status**: implementing
- **createdAt**: 2026-12-25 02:22
- **approvedAt**: 2026-12-25 02:27
- **relatedTask**: 20261225-0222-media-link-validation

## Context

The repository contains only documents. Findings so far come from documentation and from reading another project, not from tests here:

- LiveKit documents RTMP and WHIP ingest through Ingress, and composite RTMP output through Egress.
- LiveKit recommends at least 4 CPUs and 4 GB of memory per Egress instance and states that a room composite uses 2 to 6 CPUs. Five concurrent composites may therefore need 10 to 30 cores.
- The live-platform project recorded that iPhone Safari failed to decode its LL-HLS stream with Opus audio. The cause was not isolated. livec therefore targets AAC in HLS and tests on a real iPhone first.
- live-platform has no licence file. Its ideas may inform the design; its code must not be copied.

## Proposal

1. Add `deploy/` with a Compose file and configuration for SRS, LiveKit, Ingress, Egress and Redis. Resolve the latest stable versions when the work starts and pin every image.
2. Add a static page under `deploy/test-page/` for WHIP publishing, FLV/HLS/WHEP playback and joining a LiveKit room. It is a test tool, not product UI.
3. M1a: publish a generated H.264/AAC stream with an FFmpeg container, then from a browser. Inspect the codecs of each output and measure delay.
4. M1b: join 2 to 4 participants, start a composite to SRS, then add an RTMP source through Ingress. Measure delay, CPU and memory.
5. Serve the page over HTTPS for browser capture and phone tests. Check whether the existing reverse proxy can be used before adding one.
6. Record results in the task notes and update the architecture if a finding changes it.

Decision points:

| Result | Action |
|---|---|
| WHIP input does not produce AAC in HLS | Route browser publishing through LiveKit and Egress, or add an audio transcoding step |
| Composite HLS fails on iPhone | Isolate codec, segment and container settings before M2 |
| One composite needs more than 6 cores | Reduce resolution, or evaluate a lighter compositor before M2 |

## Risks

- **Composite cost**: CPU may limit co-host rooms more than viewer count does.
- **Container privileges**: Egress runs a browser and may need an added capability. Confirm in its documentation and grant only what is required.
- **Network**: WebRTC needs published UDP ports and a correct public address. Restrictive networks also need TURN.
- **Shared host**: ports may conflict with other projects. Check first; never stop unrelated containers.
- **Exposure**: test services must use generated secrets, and management ports must stay private.

## Scope

About 8 to 10 files under `deploy/`, plus baseline repository files. No Rust code, database or product UI. Test containers are labelled `ai-agent=true`, mount only this project's directories and are removed afterwards.

## Alternatives

| Option | Why not chosen |
|---|---|
| Jitsi for co-hosting | A meeting product. No documented RTMP or WHIP ingest was found, and it brings an XMPP stack and one Jibri instance per composite |
| MediaMTX instead of SRS | Simple to run, but does not offer HTTP-FLV |
| xiu instead of SRS | Pure Rust, but less proven |
| Cloud live and RTC services | Least operation work. Needs accounts and usage fees; remains possible behind the two media traits |
| Write a media server in Rust | High risk and not needed for the product |

## Annotations

(none)
