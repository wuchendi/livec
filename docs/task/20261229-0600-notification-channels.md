# 20261229-0600-notification-channels Send events to webhooks, Telegram and browsers

- **status**: completed
- **priority**: P2
- **owner**: livec/session-20261229
- **createdAt**: 2026-12-29 06:00

## Description

The page 告警通知 knows only one Telegram chat and only alerts. Replace it by a list of notification channels as in bkd. The details are in the plan of the same name.

Acceptance criteria:

- Admins add any number of channels of the kinds webhook, Telegram and browser, choose the events of each, switch it on and off, test it, see its last deliveries, and delete it.
- Events are alerts, broadcasts and replays.
- The service never gives a stored secret back, and none is in logs or the audit log.
- Webhooks and Telegram learn that the service is down from Alertmanager directly.

## ActiveForm

Adding notification channels

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

(none)

- complete: Verified on the development site with a stand-in webhook, a browser and a real broadcast; no real Telegram bot was used
