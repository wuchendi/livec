# 20261228-1132-complete-changes Finish every change that was started, and keep broadcast rules in one place

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261228-1132
- **createdAt**: 2026-12-28 11:32

## Description

Findings F1, F3, F7 and F9, recommendations R1, R2 and R3.

Acceptance criteria:

- A change whose client disconnects or that exceeds the time limit still clears the session cache, writes its audit entry, marks the chat and wakes the reconciler. Tests cover a disconnect during the commit and one during the audit entry.
- A stopping service waits for running changes within the existing 15 s.
- A change and its audit entry are stored together or not at all.
- Taking the streamer role away ends the user's broadcasts, with entries in the audit log and marks in the chat.
- The signature of an HLS or replay address does not open FLV, and the other way round.
- Requests for a seat are limited per user; a refused one writes no audit entry.
- One function ends broadcasts. Status, mode and end reason are enums; the API and the schema stay the same.
- Concurrent changes share a refresh of the memory copy, and each still sees its own change afterwards. Replays are not part of the copy. The duration of a refresh is measured.
- `deploy/check/rust.sh` and `deploy/check/m2.sh` pass.

## ActiveForm

Making changes complete and unifying broadcast rules

## Dependencies

- **blocked by**: (none)
- **blocks**: 20261228-1132-reliable-recordings

## Notes

Findings and design are in plan [20261228-1132-repository-audit](../plan/20261228-1132-repository-audit.md).

- complete: Merged after the Rust tests, m2, m3 and m4 passed. Not verified: load with 500 viewers, and the row locks under concurrent ends, bans, deletions and demotions.
