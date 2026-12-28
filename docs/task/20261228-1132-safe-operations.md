# 20261228-1132-safe-operations Protect the running site, check co-hosting in CI, and prepare for production

- **status**: completed
- **priority**: P2
- **owner**: livec/session-20261228-1132
- **createdAt**: 2026-12-28 11:32

## Description

Findings F4, F5 and F6, and the alerts of R5.

Acceptance criteria:

- Services and volumes of the site do not have the label `ai-agent`; everything that the checks start still has it.
- The effect of the changed labels on an existing volume was tested on a throwaway one, and the README has steps that keep the recordings.
- Every service in the base, co-host and monitoring files restarts after a crash.
- CI runs the co-host check every night and when `deploy/` changes.
- Prometheus has alerts for a service that is down, background work that stopped, replays that fail or wait too long, and little free space; `promtool` accepts them and tests them.
- The README explains how to back up and restore the database and the recordings, and the steps were tried on throwaway data.
- `deploy/check/m2.sh`, `m3-cohost.sh` and `m4-recording.sh` pass.

## ActiveForm

Protecting the site and preparing for production

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

Findings and design are in plan [20261228-1132-repository-audit](../plan/20261228-1132-repository-audit.md).

- complete: Merged after m2, m3, m4 and the alert tests passed. Not verified: the co-host workflow on GitHub, the backup steps against the hosted database, and the alerts on measurements that 20261228-1132-reliable-recordings still has to add. The running site keeps its old labels until the README steps are run.
