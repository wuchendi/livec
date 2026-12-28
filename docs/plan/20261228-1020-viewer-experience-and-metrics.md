# 20261228-1020-viewer-experience-and-metrics Improve watching and chatting, stop cleanly, and measure the service

- **status**: completed
- **createdAt**: 2026-12-28 10:20
- **approvedAt**: 2026-12-28 10:20
- **relatedTask**: 20261228-1020-viewer-experience-and-metrics

## Context

Players start muted without saying so. The service exits in the middle of requests. The chat has one fixed pace limit. Nothing measures the service or what viewers get.

## Proposal

- People online are the users with an open chat connection to the room, without its owner. A user counts once, and for 5 s after a disconnect, because clients reconnect every few minutes.
- The pause between messages is a column of the room, enforced in memory per user and room. Deleting a message does not shorten it.
- A token stops the servers, the open chats, the reconciler and the recorder between two rounds. After 15 s the service exits anyway.
- Players measure the time to the first picture, playing and stalled time, and report every 30 s. The service accepts at most the time that can have passed.
- The internal port serves `/metrics`. SRS, LiveKit and Egress have exporters of their own. `compose.monitoring.yml` adds Prometheus and Grafana with one dashboard; only Grafana is meant to be reachable, and it needs a sign-in.

## Risks

- Reports come from browsers, so a signed-in user can falsify them.
- A room page in a hidden tab counts as online.

## Scope

`crates/api`, `web/src`, `deploy`. The development database is reset.

## Alternatives

| Option | Why not chosen |
|---|---|
| Count connections in SRS | HLS viewers have none, and people waiting for the start would be missing |
| A status page in the web app | It needs own storage and charts for a history |

## Annotations

- The product owner approved this scope.
