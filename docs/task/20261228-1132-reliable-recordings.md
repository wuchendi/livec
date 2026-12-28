# 20261228-1132-reliable-recordings Prepare replays reliably and measure background work

- **status**: completed
- **priority**: P2
- **owner**: livec/session-20261228-1132
- **createdAt**: 2026-12-28 11:32

## Description

Findings F2 and F8, recommendation R4, and the measurements of R5.

Acceptance criteria:

- A part whose conversion fails once is part of the replay after a later attempt. After an hour of failures the replay is published without it, and the audit entry tells how many parts are missing.
- FFmpeg has a time limit, and a slow conversion does not delay the cleanup.
- A recording that cannot be deleted does not stop the cleanup of other recordings, messages, audit entries and raw files.
- `/metrics` has the measurements that the plan names, and tests cover them.
- `deploy/check/rust.sh` and `deploy/check/m4-recording.sh` pass.

## ActiveForm

Making replays reliable and measuring background work

## Dependencies

- **blocked by**: 20261228-1132-complete-changes
- **blocks**: (none)

## Notes

Findings and design are in plan [20261228-1132-repository-audit](../plan/20261228-1132-repository-audit.md).

- complete: Merged after the Rust tests, the alert tests, m2, m3 and m4 passed. Not verified: the service itself on a full disk, and a conversion of many GB. The web app does not show missing_parts yet.
