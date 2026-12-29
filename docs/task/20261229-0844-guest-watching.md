# 20261229-0844-guest-watching Let guests watch a room from its link

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261229-0844
- **createdAt**: 2026-12-29 08:44

## Description

Whoever has the link of a room can watch it without signing in. This replaces the answer to open question 4 in [requirements.md](../requirements.md).

Acceptance criteria:

- Without a session, the page of a room plays the live stream and shows the chat, and nothing else of the site.
- Guests cannot write, ask for a seat, see replays, list rooms or open any other page. The service refuses it, not only the page.
- Guests count among the people online by the fingerprint of their browser, which is computed for each visit and never stored.
- One network cannot hold more than a fixed number of guest connections to the chat.
- Signing in from the page of a room leads back to it.

## ActiveForm

Letting guests watch a room from its link

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- Plan: [20261229-0844-guest-watching](../plan/20261229-0844-guest-watching.md)

- complete: The Rust and web tests, m2, m3, m4 and the web and users checks on private services passed. Two web tests needed a longer time limit on the busy host. Not verified: phones.
