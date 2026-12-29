# 20261229-0245-service-modules Split the service into modules by subject

- **status**: completed
- **priority**: P2
- **owner**: livec/session-20261229
- **createdAt**: 2026-12-29 02:45

## Description

Everything about one subject of the service is in one directory under `crates/livec-api/src/modules`, as in bks. Behaviour does not change. The details are in the plan of the same name.

Acceptance criteria:

- Every address, answer and database statement stays the same; in log lines only the module path (`target`) differs.
- All Rust tests pass; only their imports change.
- `m2.sh`, `m3-cohost.sh` and `m4-recording.sh` pass.
- `docs/architecture.md` describes the new layout.

## ActiveForm

Splitting the service into modules

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

(none)

- complete: All listed checks passed.
