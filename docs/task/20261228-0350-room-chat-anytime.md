# 20261228-0350-room-chat-anytime Let people chat before and after a broadcast

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261228-0350
- **createdAt**: 2026-12-28 03:50

## Description

Messages belong to a room instead of a broadcast, so a streamer can warm up the audience. The product owner approved this.

Acceptance criteria:

- Signed-in users write at any time. Mutes, deletion and the pace limit work the same without a broadcast.
- Going live or ending clears nothing. The chat shows the last 200 messages of the room, for 30 days.
- The chat marks where a broadcast went live and ended, for connected clients at once, and where a new day begins.

## ActiveForm

Opening the chat at all times

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)
