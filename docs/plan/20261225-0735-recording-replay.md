# 20261225-0735-recording-replay Record broadcasts and offer replays

- **status**: completed
- **createdAt**: 2026-12-25 07:35
- **approvedAt**: 2026-12-25 07:35
- **relatedTask**: 20261225-0735-recording-replay

## Context

SRS can write each publishing session to a file, but nothing keeps, joins or serves these files.

## Proposal

- SRS records each session as FLV on a shared volume. FLV survives a crash; MP4 would not.
- A recorder in the Rust service looks for ended broadcasts without a recording, finds their files by room and start time, and runs FFmpeg to cut them into HLS without re-encoding. One playlist joins all parts with discontinuities, so parts may differ in resolution.
- The same loop deletes files of deleted rooms and files older than `LIVEC_RECORDING_DAYS` (30).
- Caddy serves the files and asks the service to check the signature in each path, so media does not pass through the Rust service.
- The watch page lists replays and plays them.

## Risks

- **Disk**: 4 Mbps needs 1.8 GB per hour, and twice that while a replay is prepared.
- **Co-hosting**: the composite keeps publishing while the streamer is away, so up to 30 s that the live audience did not see are part of the replay.

## Scope

Local storage only; object storage (REC-4) comes later. No download, editing or deletion of single recordings.

## Alternatives

| Option | Why not chosen |
|---|---|
| One MP4 file per broadcast | Joining parts with different resolutions needs re-encoding |
| Keep the live HLS segments | SRS deletes them, and a restart renumbers them |
| Register files through the SRS callback | A lost callback would need the scan anyway |
