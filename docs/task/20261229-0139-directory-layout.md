# 20261229-0139-directory-layout Adopt a layout of apps, crates and migrations

- **status**: completed
- **priority**: P2
- **owner**: livec/session-20261229
- **createdAt**: 2026-12-29 01:39

## Description

The product owner approved the layout: `crates/livec-api`, `migrations`, `apps/web` in a Bun workspace, the page frame in `shared/components/shell`, the `Dockerfile` in the root, and `AGENTS.md`. Behaviour does not change, and no old path stays.

Acceptance criteria:

- Nothing outside the history in `docs/` names an old path.
- No dependency changes its version; only what sqlx needs to read `sqlx.toml` is added.
- The web checks, `rust.sh`, `alerts.sh`, `m2.sh`, `m3-cohost.sh` and `m4-recording.sh` pass, and the development site runs from the new layout.

Not included: modules by subject in the service, which is a separate task, more crates, and `packages/`.

## ActiveForm

Adopting the directory layout

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- complete: All listed checks passed. The workflows have not run on GitHub with the new paths yet.
