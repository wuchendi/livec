# livec

## Project Development

This repository follows the PMA workflow. The rules live in the skills below; do not repeat them here.

- `/pma`: workflow, tasks and plans
- `/pma-rust`: the service (`crates/`)
- `/pma-web`: the web app (`apps/web`)

### Project-specific facts

- The product is in development: keep no compatibility. Delete old interfaces and docs in the same change. After a schema change, rewrite the initial migration and run `deploy/dev/reset.sh`.
- Service: Rust workspace, one crate `livec-api`, PostgreSQL through sqlx. Cargo is not installed on the host; `deploy/check/rust.sh` runs it in Docker.
- Web app: Bun workspace, React and Vite. Biome formats and lints; do not add ESLint.
- Only one instance of the service may run, because it answers from memory.
- Checks and the development site are described in the [README](README.md).
- `m2.sh`, `m3-cohost.sh` and `m4-recording.sh` share names and an image tag, so run them one after the other.

### Documentation

- [Requirements](docs/requirements.md), [architecture](docs/architecture.md), [changelog](docs/changelog.md)
- [Tasks](docs/task/index.md), [plans](docs/plan/index.md)
