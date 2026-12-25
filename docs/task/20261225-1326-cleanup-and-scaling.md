# 20261225-1326-cleanup-and-scaling Remove duplication and leftovers, and serve 500 viewers

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261225-1326-cleanup-and-scaling
- **createdAt**: 2026-12-25 13:26

## Description

Apply the findings of the repository audit of 23b30e5. The product is not released, so nothing stays for compatibility.

Acceptance criteria:

- Watching a room causes no database query per poll.
- The reconciler needs a fixed number of queries per round, however many streams there are.
- Guests are identified by their account, with one request at a time; the seat secret and `/api/seats` are gone.
- Streamers see all own rooms however many rooms exist. Admins manage all rooms on one page; the studio lists own rooms only.
- Errors have codes instead of sentences that the web app matches.
- One initial migration; `deploy/dev/reset.sh` resets and seeds the development database.
- Unused files, fields, parameters, services and finished documents are deleted.

## ActiveForm

Removing duplication and preparing for 500 viewers

## Dependencies

- **blocked by**: (none)
- **blocks**: 20261225-1320-security-hardening

## Notes

- Plan: [20261225-1326-cleanup-and-scaling](../plan/20261225-1326-cleanup-and-scaling.md)
