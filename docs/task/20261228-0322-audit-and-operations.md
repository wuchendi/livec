# 20261228-0322-audit-and-operations Record more in the audit log, limit sign-in by address, and build for production

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261228-0322
- **createdAt**: 2026-12-28 03:22

## Description

Acceptance criteria:

- An audit entry tells who, with which role, from which address and device, in which room of which owner, and what changed from what to what.
- The log also has sign-outs, refused sign-ins, requests of guests, and what the service does by itself: connected, live, interrupted, resumed, ended, replay ready, failed or deleted.
- The page 操作记录 filters by kind and text, and shows every field of an entry.
- Entries are deleted after 180 days.
- Too many wrong passwords from one address pause sign-in for that address, with every username. Nobody can lock out another address.
- The image holds an optimized build of the service. Every service has a health check, and services start when those they need are ready.
- Images are pinned by digest, and Dependabot proposes updates every week.

## ActiveForm

Extending the audit log and hardening operation

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- Plan: [20261228-0322-audit-and-operations](../plan/20261228-0322-audit-and-operations.md)
