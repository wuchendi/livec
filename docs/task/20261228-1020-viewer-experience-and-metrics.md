# 20261228-1020-viewer-experience-and-metrics Improve watching and chatting, stop cleanly, and measure the service

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261228-1020
- **createdAt**: 2026-12-28 10:20

## Description

The product owner approved these items after the comparison with a reference project.

Acceptance criteria:

- A viewer without sound sees a button that turns it on, and keeps the sound after an interruption (PLAY-7).
- A shared screen is sent with at most 1080p and 30 pictures per second.
- Stopping the service finishes running requests and writes, and ends chats at once so that clients reconnect.
- The host of a room sets a pause between messages, which does not apply to hosts (CHAT-6).
- Everybody can take back own messages (CHAT-7).
- A room has a description (ROOM-13) and shows how many people are there (ROOM-14).
- Prometheus and Grafana show stream state, people online, stalls, time to the first picture, requests and composite load (NFR-9).

## ActiveForm

Improving watching and chatting, and measuring the service

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)
