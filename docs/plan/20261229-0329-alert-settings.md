# 20261229-0329-alert-settings Set up the Telegram notification on an admin page

- **status**: completed
- **createdAt**: 2026-12-29 03:29
- **approvedAt**: 2026-12-29 03:30
- **relatedTask**: 20261229-0329-alert-settings

## Context

`compose.alerting.yml` reads the token and the chat from `deploy/.env`, so a change needs access to the server and a restart. Alertmanager reads both from files. A test with version 0.35.1 showed that it reads them again for every message: new files apply without a reload, and alerts that could not be sent before are sent afterwards.

## Proposal

1. **Service**: a module `alerting` with `GET`, `PUT` and `DELETE /api/alerting` and `POST /api/alerting/test`, for admins only. It writes the two files into a volume of their own, readable only by user 10001. `GET` tells the chat and whether there is a token. The test sends a message directly to Telegram and returns its reason for a refusal. Changes get audit entries without the token.
2. **Deployment**: Alertmanager moves into `compose.monitoring.yml`, runs as user 10001 and mounts the volume read-only. `compose.alerting.yml` and the two entries in `.env.example` go away.
3. **Web app**: a page 告警通知 for admins with token, chat, save, test and remove, and the steps to create a bot.

## Risks

- The token is stored unencrypted in a volume. NFR-8 says that secrets come from the environment, so it needs an exception for this one.
- The service connects to the internet for the first time, for the test message only. `reqwest` needs TLS for that.
- `down --volumes`, and so `reset.sh`, deletes the settings.

## Scope

`crates/livec-api`, `apps/web`, `deploy`, `README.md`, `docs`. No change of the schema.

## Alternatives

| Option | Why not chosen |
|---|---|
| The service sends the alerts itself | Nobody would learn that the service is down |
| Contact points of Grafana | Work only for rules of Grafana, so the tested rules would have to be rewritten |
| Settings in the database | Alertmanager cannot read them, so the files would be needed as well |

## Annotations

(none)
