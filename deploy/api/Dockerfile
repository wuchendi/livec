# Runtime for the livec service: FFmpeg prepares replays
FROM mwader/static-ffmpeg:9.1-1 AS ffmpeg
FROM debian:trixie-slim
COPY --from=ffmpeg /ffmpeg /usr/local/bin/
LABEL ai-agent=true
