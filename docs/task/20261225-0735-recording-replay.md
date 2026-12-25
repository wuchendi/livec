# 20261225-0735-recording-replay Record broadcasts and offer replays

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261225-0735
- **createdAt**: 2026-12-25 07:35

## Description

Record every broadcast and let the audience watch it afterwards.

Acceptance criteria:

- Every broadcast that was live is offered as one replay after it ends (REC-1), also when interruptions split it into several files (REC-5).
- No callback is needed, so a lost one loses nothing; files left by a crash of SRS are used too (REC-2).
- Deleting a room removes its recordings (REC-3), and recordings older than the retention period are deleted (REC-6).
- Replays play in browsers with Media Source Extensions and as native HLS (REC-7), only with a signed URL that expires.

## ActiveForm

Recording broadcasts and offering replays

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- Plan: [20261225-0735-recording-replay](../plan/20261225-0735-recording-replay.md)

### Results (2026-12-25)

- `m4-recording.sh`: a show with an interruption, a change of resolution and a killed SRS becomes one replay of three parts that decode. Wrong signatures are refused, and deleting the room deletes the files.
- `web.sh`: on the public development site a viewer plays the replay to its end, across the interruption.
- 31 Rust and 35 web tests pass; the core and co-host checks still pass.
- FFmpeg refused files cut off by a crash until damaged packets were discarded (`-fflags +discardcorrupt`).

### Open

- Not tested: iPhone, a recording of several hours, a full disk.
- A co-host replay contains up to 30 s per interruption that the live audience did not see.
- Seen once in `m3-cohost.sh`: with a busy disk, a cold Egress needed more than the 20 s after which the service replaces a silent composite. Two reruns passed.
