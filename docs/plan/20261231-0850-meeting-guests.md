# 20261231-0850-meeting-guests Let people without an account join meetings

- **status**: implementing
- **createdAt**: 2026-12-31 08:50
- **approvedAt**: 2026-12-31 08:52
- **relatedTask**: 20261231-0850-meeting-guests

## Context

The product owner wants meetings to be shared like broadcasts: whoever has the link joins after entering a name. MEET-2 asks for a sign-in, MEET-15 has participants without an account for later, and question 9 says no.

Stays, host, screen, messages, mutes and reports refer to `users`. The page of a meeting is behind the sign-in, while the page of a room is not.

## Proposal

- A guest is a row in `users` with the role `guest`, a name and the meeting it belongs to, without a password. So stays, chat, mutes, screen and reports work unchanged.
- A cookie of its own for each meeting holds the guest. Only the requests of that meeting accept it, so no other request takes a guest for a signed-in user. Lists of users and invitations leave guests out, and names of guests need not be unique.
- A guest enters a name of 1 to 20 characters, which the blocked words check, then the password where there is one, and gets to the preparation. A reload keeps the same person. Guests have a mark beside their name everywhere, so nobody passes for a user.
- Guests have camera, microphone, screen, chat and reports like everybody. They may come before the others. When the host leaves, signed-in people take over first, and the guest who has been there longest only when there are none.
- The limits stay: 10 people, lock, removal, and joining by address for guests. Guests are deleted a day after the session; the audit log keeps the name and the address.
- When the host presses the button to leave, a dialog asks first. Alone: end the meeting, which is the first choice, or only leave. With signed-in people: leave, which names who becomes host, or end it for all. With guests only: end it for all first, or leave it to them. Others leave without a question. Closing the page or losing the network keeps the present rules.
- Creating meetings stays with streamers and admins.

## Risks

- A removed guest can come back with another browser. The host can lock the meeting or set a password.
- A request that takes a guest for a user would open more than the meeting. A test tries every route with the cookie of a guest.
- Outside the network of the server, people see and hear each other only when UDP 7882 or TCP 7881 is open.

## Scope

Schema, modules `meeting`, `chat`, `report`, `account` and `audit`, sign-in extractors, the page of a meeting, `checks/meeting.sh`, requirements and architecture. The development database is reset.

## Alternatives

| Option | Why not chosen |
|---|---|
| A table of its own for guests | Six references to `users` and all their queries would need two cases |
| Recognise guests by the fingerprint of the browser | Equal phones have the same one, so one person could take the place of another |

## Annotations

- The product owner approved the proposal with the dialog for leaving, and the reset of the development site afterwards.
