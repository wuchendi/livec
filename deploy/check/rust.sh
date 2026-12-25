#!/usr/bin/env bash
# Formats, lints and tests the Rust code against a disposable PostgreSQL, and builds the service.
set -euo pipefail
cd "$(dirname "$0")/../.."
NET=livec-rust-$$
cleanup() { docker rm -f "$NET-db" >/dev/null 2>&1 || true; docker network rm "$NET" >/dev/null 2>&1 || true; }
trap cleanup EXIT
docker network create --label ai-agent=true "$NET" >/dev/null
docker run -d --label ai-agent=true --name "$NET-db" --network "$NET" --network-alias db --tmpfs /var/lib/postgresql \
  -e POSTGRES_PASSWORD=test postgres:19.0-alpine -c fsync=off >/dev/null
for i in $(seq 30); do docker exec "$NET-db" pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1 && break; sleep 0.5; done
docker run --rm --label ai-agent=true --network "$NET" -e DATABASE_URL=postgres://postgres:test@db/postgres \
  -v livec-cargo:/usr/local/cargo/registry -v livec-rustup:/usr/local/rustup -v "$PWD:$PWD" -w "$PWD" rust:1.100.1-slim-trixie bash -ec '
    rustup component add clippy rustfmt >/dev/null 2>&1
    cargo fmt --all --check
    cargo clippy --quiet --workspace --all-targets
    cargo test --quiet --workspace
    cargo build --quiet --workspace'
