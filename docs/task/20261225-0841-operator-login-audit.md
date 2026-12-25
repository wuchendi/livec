# 20261225-0841-operator-login-audit Add operator sign-in, audit log and request logs

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261225-0757
- **createdAt**: 2026-12-25 08:41

## Description

Replace the admin token with one fixed operator account, and show who did what. The mailbank project is the model.

Acceptance criteria:

- Operators sign in with a username and password; `admin` / `admin` unless configured. Sessions last 7 days and end on sign-out.
- The page 操作记录 lists sign-ins and every change to rooms, broadcasts and the stage, with the operator, room and guest. It contains no secrets.
- The service writes JSON lines, one per request, and lines of the same request share an id.

## ActiveForm

Adding operator sign-in and logs

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- No separate plan: the product owner asked for exactly this on 2026-12-25.
- Successful reads are logged at debug level only, because viewers poll every few seconds. Container logs are limited to 5 files of 10 MB.
- Events without an operator (going live, interruptions, refused streams) are in the service log, not in the audit log.
- Verified with `rust.sh`, `m2.sh`, `m3-cohost.sh`, `m4-recording.sh`, the web tests and `web.sh` on the development site.
- Open: the development site is public, so anybody who finds it can sign in with the default password. Sign-in has no rate limit.
