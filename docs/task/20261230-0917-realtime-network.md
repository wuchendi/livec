# 20261230-0917-realtime-network Give LiveKit its own public ports

- **status**: completed
- **priority**: P1
- **owner**: l1-h8pqhr7q-20261230092030/media
- **createdAt**: 2026-12-30 09:17

## Description

Fulfil NET-1, NET-2, ROOM-19 of [requirements.md](../requirements.md). Workstream `media` of plan [20261230-0917-live-extension-and-meetings](../plan/20261230-0917-live-extension-and-meetings.md).

Acceptance criteria:

- `docker-compose.yml` publishes UDP 7882 and TCP 7881 for LiveKit, which announces `SRS_CANDIDATE` and keeps its internal address for Egress. The checks use `*` as candidate and still pass.
- The service tells the web app whether co-hosting is available. Without it the mode cannot be chosen, and the service refuses it.
- Egress is warm before the first broadcast.
- A standard broadcast over WHIP and a co-host show run at the same time inside one network. The same from outside is left for the acceptance, because the ports stay closed until then.

## ActiveForm

Give LiveKit its own public ports

## Dependencies

- **blocked by**: (none)
- **blocks**: 20261230-0917-meeting-service

## Notes

A test on 2026-12-30 with `node_ip` and `advertise_internal_ip: true` on a borrowed UDP 443 worked through the public address. The first composite after a start took 46 s instead of 11 s. The firewall of the development server has to allow the ports; only the product owner can do that.

- complete: Verified inside container networks. The way from outside over UDP 7882 and TCP 7881 is part of the acceptance.
