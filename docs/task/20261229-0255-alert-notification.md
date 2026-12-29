# 20261229-0255-alert-notification Notify somebody about alerts

- **status**: completed
- **priority**: P2
- **owner**: livec/session-20261229
- **createdAt**: 2026-12-29 02:55

## Description

Prometheus evaluates the alert rules, but nobody is notified. Add Alertmanager in `compose.alerting.yml`, which Prometheus sends its alerts to. Grafana cannot notify about rules of Prometheus by itself, so using it would mean a second copy of the rules.

Acceptance criteria:

- An alert that starts and one that ends each reach the chosen channel once; repeated ones are grouped.
- The secret of the channel is only in `deploy/.env`.
- `alerts.sh` checks the configuration of Alertmanager.
- The README and `docs/architecture.md` no longer say that nobody is notified.

The product owner chose Telegram, and wants it optional: the site has to run without it.

## ActiveForm

Adding notification about alerts

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

(none)

- complete: Tested from Prometheus to a stand-in for Telegram, not with a real bot. The development site runs without it.
