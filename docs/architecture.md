# livec Architecture

Status: in progress. The core of the Rust API exists for `standard` mode. Requirements are in [requirements.md](requirements.md).

## Overview

```text
standard:  OBS --RTMP--+
           Browser WHIP+--------------------> SRS --> FLV / HLS / WHEP --> audience
                                               ^
cohost:    Browser ----+                       | RTMP
           Guests -----+--> LiveKit --> Egress-+
           OBS -> Ingress -+

           Rust API <-- callbacks / control --> SRS, LiveKit
              |
           PostgreSQL
```

## Components

| Component | Responsibility |
|---|---|
| Rust API (axum) | Accounts, rooms, credentials, state, stage control, chat, recordings |
| PostgreSQL | Source of truth for all business state |
| SRS | Ingest for `standard` mode, protocol conversion, recording, delivery to viewers or the CDN origin |
| LiveKit | Real-time audio and video between people on stage |
| LiveKit Ingress | Brings an OBS stream into a LiveKit room |
| LiveKit Egress | Composites a stage and pushes it to SRS |
| FFmpeg | Cuts recorded files into HLS replays without re-encoding; started by the Rust API |
| Caddy | Serves replays; asks the Rust API to check each signature |
| Redis | Coordination between LiveKit services; not used for business data |
| React web app | Watching, publishing, stage and administration |
| Reverse proxy | HTTPS and routing; exposes only the required media endpoints |

## Code layout

```text
crates/api     state rules, PostgreSQL and SRS access, HTTP and media callbacks
web            React application
deploy         Compose and service configuration
```

The service is one crate, `livec-api`. Split it when a second consumer needs the core.

## Key rules

- **State**: callbacks are hints. Conditional database updates decide every transition, and the reconciler repairs missed ones.
- **Delivery boundary**: a small trait covers publish endpoints, playback URLs, live stream listing and disconnecting. It must not assume one protocol, so SRS can later be replaced by a cloud live service.
- **Stage boundary**: LiveKit has its own trait for tokens, permissions and compositing, because its room model differs from stream delivery.
- **Live signal**: the stream in SRS shows that the audience has a picture. In `cohost` mode the streamer must also be present in the LiveKit room.
- **Chat**: posts use HTTP and delivery uses SSE with a resumable cursor.
- **CDN**: once viewers no longer connect to SRS directly, URL signing moves to the CDN and audience counts come from player heartbeats.
