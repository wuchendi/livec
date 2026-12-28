# 20261228-0216-browser-publishing Make publishing from the browser work for real shows

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261228-0216
- **createdAt**: 2026-12-28 02:16

## Description

Close the gaps in browser publishing (PUB-2) that a comparison with a similar project showed. `standard` mode only; a co-host stage uses LiveKit.

Acceptance criteria:

- A shared screen carries the microphone together with the sound of the screen.
- Publishing works without a microphone, and the page says what the audience does not hear.
- On a phone, the streamer switches between front and back camera without interrupting viewers.
- On a phone, leaving the page stops publishing, and coming back within 30 s continues without a click. The screen stays on while publishing.
- The page shows resolution, frame rate and bit rate.
- The front closes a connection that does not finish its request headers.

## ActiveForm

Improving browser publishing

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- Plan: [20261228-0216-browser-publishing](../plan/20261228-0216-browser-publishing.md)
