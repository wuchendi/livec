# 20261225-1320-security-hardening Harden sign-in, playback and deployment

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261225-1326-cleanup-and-scaling
- **createdAt**: 2026-12-25 13:20

## Description

Close the security gaps found in the code and in a comparison with a similar project, before the site gets real users.

Acceptance criteria:

- Scripts in the page cannot read the session. A state-changing request from another site or subdomain is refused.
- The service does not start without users unless an admin password is configured. New passwords have at least 10 characters and are not on a list of common passwords.
- The built site answers with a content security policy and the other security headers, and every page still works.
- An HLS segment cannot be fetched without a valid signature.
- SRS logs contain no stream key, token, signature or callback secret.
- API requests have a time limit and a small body limit; chat connections are limited per user.
- The service, SRS and the file servers run without root, with a read-only root file system and resource limits.
- CI runs the format, lint, test, dependency and secret checks on every push.

## ActiveForm

Hardening sign-in, playback and deployment

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- Plan: [20261225-1320-security-hardening](../plan/20261225-1320-security-hardening.md)
- Takes over `.ts` protection, credentials in SRS logs and `cargo deny` from 20261225-0607-backend-core.
