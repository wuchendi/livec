# The livec service; FFmpeg prepares replays. Build from the root of the repository
FROM rust:1.100.1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN --mount=type=cache,id=livec-cargo,sharing=locked,target=/usr/local/cargo/registry \
    --mount=type=cache,id=livec-target,sharing=locked,target=/src/target \
    cargo build --release --locked && cp target/release/livec-api /

FROM mwader/static-ffmpeg:9.1-1@sha256:52d9dd0ea1d6521e6205634f27bb187860b1c5a4bb8f7f1279aded27184ae138 AS ffmpeg

FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
COPY --from=ffmpeg /ffmpeg /usr/local/bin/
COPY --from=build /livec-api /usr/local/bin/
# A new volume takes its owner from here
RUN install -d -o 10001 -g 10001 /recordings
LABEL ai-agent=true
USER 10001:10001
CMD ["livec-api"]
