# 20261228-1132-repository-audit Apply the repository audit

- **status**: implementing
- **createdAt**: 2026-12-28 11:32
- **approvedAt**: 2026-12-28 11:33
- **relatedTask**: 20261228-1132-complete-changes, 20261228-1132-reliable-recordings, 20261228-1132-safe-operations

## Context

Audit of commit `93e0995` on 2026-12-28. The Rust format, lint and 53 tests, the web lint, type check, tests and `bun audit --prod` passed. The service, migration and deployment files were read completely, the main web features as well; tests and `web/src/shell` were sampled. The co-host and browser checks were not run.

"Reproduced" means that a test or a private copy of the services showed the problem. The others follow from reading the code.

| # | Severity | Finding | Evidence |
|---|---|---|---|
| F1 | P1 | A client that disconnects, or the 10 s limit, drops the handler (`http.rs:145`). The database may have the change, but clearing the session cache, the audit entry, the chat mark and the wake-up are skipped. This breaks ADM-2 and ADM-3. | Reproduced. Through the front, a ban was stored without an entry in `audit_log`. With a disconnect during the commit, the banned user still got 200 from `/api/me` and created a room; the cache lasts up to 5 min. |
| F2 | P2 | Every FFmpeg failure counts as a broken file (`recorder.rs:96-98`, `138-140`). After a temporary one, such as a full disk, the replay is published without that part and never repaired. | Code and the test `skips_and_keeps_a_broken_part` |
| F3 | P2 | Taking the streamer role away does not end the broadcast (`accounts.rs:167`). The old key still publishes, and the owner gets 403 when ending it. | Reproduced |
| F4 | P2 | The services that keep running and their volumes have the label `ai-agent` (`compose.yml`, `compose.cohost.yml`, `compose.monitoring.yml`). A cleanup by that label deletes the development site with its recordings. | Configuration |
| F5 | P2 | CI runs `m2.sh` and `m4-recording.sh`, but not `m3-cohost.sh`, while Dependabot updates LiveKit and Egress every week. | Configuration |
| F6 | P2 | Only `compose.dev.yml` has restart policies. There are no alert rules, no instructions for backups, and no measurement of the space for recordings, which take about 1.8 GB per hour at 4 Mbps and twice that while a replay is prepared. | Configuration |
| F7 | P3 | The signature covers only id and expiry (`credential.rs:30`), so that of an HLS address opens FLV for 12 h instead of 5 min. | Reproduced: 200 |
| F8 | P3 | One recording that cannot be deleted stops the cleanup of messages, audit entries and raw files (`recorder.rs:68-74`). | Code |
| F9 | P3 | Asking for a seat and leaving has no limit, and each writes an audit entry (`http/stage.rs:75`). | Code |

Recommended changes of the structure:

| # | Recommendation |
|---|---|
| R1 | Store the audit entry in the transaction of the change, so a crash cannot separate them. Refresh the memory copy and notify the chat after the commit. |
| R2 | End broadcasts in one place instead of three statements (`accounts.rs:124`, `store/broadcasts.rs:55` and `:207`), and use enums for status, mode and end reason. |
| R3 | Join concurrent refreshes of the memory copy, read the replays of a room when first asked for and keep them until they change, and measure the refresh. |
| R4 | Separate preparing replays from the cleanup, and give FFmpeg a time limit. |
| R5 | Measure background work: last successful rounds, waiting replays and free space, with alerts. `/livez` does not show a failing reconciler. |
| R6 | Decide how a CDN checks signatures and how people are counted before NFR-4 is tested. |

Checked and fine: SRS refuses a second RTMP publisher with the same key before it asks the service, and the first one stays live. The same case over WHIP was not tested.

## Proposal

Three workstreams. Every fix starts with a failing test that shows the finding.

1. **20261228-1132-complete-changes** (F1, F3, F7, F9, R1, R2, R3): requests that change something run in tasks of their own, which a disconnect or the time limit does not stop, and which a stopping service waits for. The other items follow the tables above.
2. **20261228-1132-reliable-recordings** (F2, F8, R4, and the measurements of R5): starts after 1 is merged, because both change `store/recordings.rs`. A failed part is tried again for up to an hour; only then is the replay published, and the audit entry tells how many parts are missing.
3. **20261228-1132-safe-operations** (F4, F5, F6, and the alerts of R5): runs beside 1. The label moves to an override file that only the checks use. CI runs the co-host check every night and when `deploy/` changes.

Merge order: 1, 3, 2. The alerts of 3 use the names that 2 provides:

| Measurement | Meaning |
|---|---|
| `livec_reconcile_success_timestamp_seconds` | Last complete reconcile round |
| `livec_recorder_success_timestamp_seconds` | Last complete recorder round |
| `livec_replays_waiting` | Ended broadcasts without a processed recording |
| `livec_replay_failures_total` | Failed attempts to convert a part |
| `livec_recordings_free_bytes` | Free space on the volume for recordings |

## Risks

- Docker Compose may offer to recreate a volume whose labels changed, which deletes the recordings. This has to be tested on a throwaway volume, and the steps for the existing site written down, before anybody applies it there.
- A change may finish after its client was told about a timeout. Repeating it must stay harmless.
- The checks `m2`, `m3` and `m4` use fixed project names and one image tag. They must never run at the same time, not even from different worktrees.
- The co-host check needs more processors than a CI runner may have, and only a push shows whether it works there.

## Scope

`crates/api`, `deploy`, `.github/workflows/ci.yml`, `README.md`, `docs`. No change of the schema and none of the web app is expected. Codes of errors stay the same, except for a new limit on seat requests, which reuses `too_many_requests`.

Not included: R6, which depends on the choice of a CDN; the load, soak and device tests of 20261225-0222-media-link-validation; applying the result to the development site.

## Alternatives

| Option | Why not chosen |
|---|---|
| Only shield the bans and deletions from disconnects | Every other change has the same gap |
| Keep the label and exclude the project in the cleanup command | Depends on everybody using the changed command |
| Start all workstreams at once | Two of them change the same store functions |

## Annotations

- The product owner approved this scope, including the exception for the label `ai-agent`. Reviewed work may be merged into the local `main` without asking; pushing and changing the development site need a separate approval.
