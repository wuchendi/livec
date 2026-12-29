# 20261229-0600-notification-channels Send events to webhooks, Telegram and browsers

- **status**: completed
- **createdAt**: 2026-12-29 06:00
- **approvedAt**: 2026-12-29 06:00
- **relatedTask**: 20261229-0600-notification-channels

## Context

The product owner refused the page of 20261229-0329-alert-settings and named bkd as the model. There, a channel has a kind, a target, an optional secret, events and a switch; each delivery is recorded, and browsers get events through an open connection of the page.

## Proposal

1. **Events**: `alert.firing`, `alert.resolved`, `broadcast.live`, `broadcast.interrupt`, `broadcast.resume`, `broadcast.end`, `replay.ready` and `replay.fail`. The store announces them after the commit, and a loop delivers them to the channels that want them.
2. **Channels**: tables `notification_channels` and `notification_deliveries`, and a module `notification` that replaces `alerting`. A webhook gets JSON, with the key as bearer token. Addresses that are link-local or reserved are refused, also after a name was resolved, and redirects are not followed. Local addresses are allowed, as in bkd.
3. **Alerts**: Alertmanager sends them to the internal port of the service. Only when the service itself is down does it send directly to webhooks and Telegram, in the same format. The service writes the configuration for that whenever a channel changes, and makes Alertmanager load it.
4. **Web app**: the page 通知 with the form and the cards of bkd. Browsers of admins show events while a page of livec is open.

## Risks

- Secrets are stored unencrypted in the database and in the configuration of Alertmanager. NFR-8 gets an exception.
- The schema changes, so the development site has to be reset.
- Each event is sent once. A receiver that is down misses it, which the list of deliveries shows.
- An open connection cannot reach a closed browser, nor any browser while the service is down.

## Scope

`crates/livec-api`, `apps/web`, `migrations`, `deploy`, `README.md`, `docs`.

## Alternatives

| Option | Why not chosen |
|---|---|
| Web Push, which reaches closed browsers | Needs push services of the browser vendors, keys and a service worker; bkd does without |
| All alerts through the service only | Nobody would learn that the service is down |

## Annotations

- The product owner asked for this directly, so there was no separate approval of the plan.
- The product owner refused the form and cards of bkd, because they did not match the other pages. The page now uses the shared table, dialog and side sheet, and has no switch or tabs.
- The product owner missed a list of messages. Deliveries now keep the text and a copy of the receiver, and show on the page itself instead of in a side sheet for each channel.
