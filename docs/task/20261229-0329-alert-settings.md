# 20261229-0329-alert-settings Set up the Telegram notification on an admin page

- **status**: completed
- **priority**: P2
- **owner**: livec/session-20261229
- **createdAt**: 2026-12-29 03:29

## Description

Admins set the bot token and the chat for alerts in the web app instead of `deploy/.env`. The details are in the plan of the same name.

Acceptance criteria:

- Only admins can read and change the settings. The token is never given back, logged or written to the audit log.
- Changed settings apply to the next alert without a restart.
- A test message shows at once whether the settings work, with the reason if they do not.
- Alerts are still sent while the service is down.
- The site starts and runs without the settings.

## ActiveForm

Adding the settings page for alerts

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

(none)

- complete: On the development site, the real Telegram refused a made-up token, both for the test message and for an alert. No real bot was used.
