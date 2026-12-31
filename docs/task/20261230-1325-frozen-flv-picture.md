# 20261230-1325-frozen-flv-picture Notice an FLV picture that stands still

- **status**: completed
- **priority**: P1
- **owner**: l1-h8pqhr7q-20261230092030/media
- **createdAt**: 2026-12-30 13:25

## Description

When a streamer in the browser changes from the processed track to the plain camera, the picture of viewers over HTTP-FLV can stop for good while the broadcast goes on. The player does not notice, because it measures FLV by `currentTime`, which goes on. FLV is the fallback of standard rooms and carries the original of co-host rooms.

Acceptance criteria:

- The cause is known: the FLV player, what SRS makes of the stream, or both. It is repaired where it lies, if it lies in this repository or in a setting.
- The player notices for FLV and HLS that no new pictures are shown although time goes on, and recovers within 10 s. A hidden tab, a pause, and a broadcast without video do not count as a stop.
- A test fails without the repair, and a browser check changes the track of a WHIP broadcast while a viewer watches over FLV.

## ActiveForm

Noticing an FLV picture that stands still

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

Seen in 2 of 3 runs on 2026-12-30 at a load below 5: the streamer went on from 767 to 3458 encoded pictures at 640x360, while the viewer kept 381 decoded pictures and `currentTime` went on from 34 to 148 s. In the third run it stood for about 27 s. It did not occur in 3 runs over WHEP.

- complete: The time stamps of SRS can go back when the pictures pause, and the browser then holds a picture for good. The player finds it by the decoded pictures. Limit: a second stop within 30 s over HLS, with WHEP and FLV blocked, can take more than 10 s.
