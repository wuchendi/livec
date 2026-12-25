# Runtime for the livec service: FFmpeg prepares replays
FROM mwader/static-ffmpeg:9.1-1 AS ffmpeg
FROM debian:trixie-slim
COPY --from=ffmpeg /ffmpeg /usr/local/bin/
# A new volume takes its owner from here
RUN install -d -o 10001 -g 10001 /recordings
LABEL ai-agent=true
