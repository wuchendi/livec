# 20261231-0352-still-picture-over-flv Keep a still picture playing over FLV

- **status**: in_progress
- **priority**: P2
- **owner**: l1-h8pqhr7q-20261230092030
- **createdAt**: 2026-12-31 03:52

## Description

A shared screen that stands still sends about one picture per second. Over HTTP-FLV such a broadcast can get into a cycle of stops, and its delay is above the limit of NFR-10. Viewers over WHEP are not affected.

Acceptance criteria:

- 10 viewers over FLV watch a picture with one frame per second for 30 s without a cycle of stops.
- NFR-10 holds for such a picture, or the requirement names the exception and its value.
- `checks/web.sh` covers it.

## ActiveForm

Keeping a still picture playing over FLV

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

Measured on 2026-12-31 with a canvas as the shared screen: 4 of 10 viewers stopped for 12 to 13 of 30 s before the player caught up with the live edge, and 4 of 6 with it, which is too few to compare. No stop followed a change of the speed. The delay was 1.2 to 2.8 s.
