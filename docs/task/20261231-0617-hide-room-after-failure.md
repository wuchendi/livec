# 20261231-0617-hide-room-after-failure Hide the room when its background fails

- **status**: completed
- **priority**: P1
- **owner**: l1-h8pqhr7q-20261230092030
- **createdAt**: 2026-12-31 06:17

## Description

When the chosen background fails during a broadcast, on the stage or in a meeting, the plain camera goes on and shows the room that should be hidden. The product owner decided to hide the picture and keep the sound.

Acceptance criteria:

- No picture of the camera is sent after such a failure. A black one replaces it, also in a background tab, and the sound goes on.
- The person reads what happened and how to go on. Another choice tries again.
- Who agreed to show the room before the start is not interrupted, and other effects still fall back to the plain camera.
- `checks/effects.sh` covers it.

## ActiveForm

Hiding the room when its background fails

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

A disabled copy of the camera would be black too, but LiveKit enables a track when it unmutes it.

- complete: Verified in Chrome, also in a tab in the background. After an error inside the library that finds people, closing it blocked the page for good where the canvas in the page draws; that was so before and is repaired too. Not verified: Safari, Firefox, and failures of real graphics cards.
