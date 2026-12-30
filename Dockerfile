# The images of livec: the service (`api`), and the front with the web app (`front`).
FROM rust:1-slim-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY migrations migrations
# Cargo compares times, and the cache may have a newer build of other sources
RUN --mount=type=cache,id=livec-cargo,sharing=locked,target=/usr/local/cargo/registry \
    --mount=type=cache,id=livec-target,sharing=locked,target=/src/target \
    find crates migrations -type f -exec touch {} + && cargo build --release --locked && cp target/release/livec-api /

FROM mwader/static-ffmpeg:9.1 AS ffmpeg

# FFmpeg prepares replays
FROM debian:trixie-slim AS api
COPY --from=ffmpeg /ffmpeg /usr/local/bin/
COPY --from=build /livec-api /usr/local/bin/
# For requests to Telegram
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
# New volumes take their owner from here
RUN install -d -o 10001 -g 10001 /recordings && install -d -o 10001 -g 10001 -m 700 /alerting
USER 10001:10001
LABEL org.opencontainers.image.source=https://github.com/wuchendi/livec
CMD ["livec-api"]

FROM oven/bun:1-slim AS web
WORKDIR /src
COPY package.json bun.lock ./
COPY apps apps
RUN bun install --frozen-lockfile && bun run build

FROM caddy:2-alpine AS front
COPY deploy/front/Caddyfile /etc/caddy/Caddyfile
COPY --from=web /src/apps/web/dist /app
# New volumes take their owner from here
RUN install -d -o 10001 -g 10001 -m 700 /certificates
ENV XDG_CONFIG_HOME=/tmp XDG_DATA_HOME=/certificates
USER 10001:10001
LABEL org.opencontainers.image.source=https://github.com/wuchendi/livec
