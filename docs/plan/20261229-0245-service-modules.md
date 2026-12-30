# 20261229-0245-service-modules Split the service into modules by subject

- **status**: completed
- **createdAt**: 2026-12-29 02:45
- **approvedAt**: 2026-12-29 02:45
- **relatedTask**: 20261229-0245-service-modules

## Context

The code of one subject is spread over up to three places: chat, for example, is in `chat.rs`, `http/chat.rs` and `presence.rs`, and rooms are in `http/rooms.rs` and `store/rooms.rs`. All routes are in one list in `http.rs`. The service has about 4900 lines.

## Proposal

One directory for each subject, with only the files that it needs:

| File | Holds |
|---|---|
| `mod.rs` | Routes and handlers |
| `dto.rs` | Types of requests and answers, when there are many |
| `service.rs` | Rules that are neither a handler nor a statement |
| `repo.rs` | Database access: methods of `Store` |

| Module | From |
|---|---|
| `account` | `accounts.rs`, `http/accounts.rs` |
| `audit` | `store/audit.rs`, `http/accounts.rs` |
| `broadcast` | `http/broadcasts.rs`, `store/broadcasts.rs`, the stream key in `store/rooms.rs` |
| `chat` | `chat.rs`, `presence.rs`, `http/chat.rs` |
| `hook` | Callbacks in `http/internal.rs` |
| `playback` | `http/playback.rs`, the check of files in `http/internal.rs` |
| `recording` | `recorder.rs`, `store/recordings.rs`, the list in `http/rooms.rs` |
| `room` | `http/rooms.rs`, `store/rooms.rs` |
| `stage` | `http/stage.rs`, `store/stage.rs` |

Shared parts stay outside: `app.rs` (state of the service), `auth.rs`, `error.rs`, `http.rs` (routers and middleware), `kit/` (client, credentials, limits), `metrics.rs`, `reconciler.rs`, `servers/` (SRS and LiveKit), and `store.rs` (memory copy).

A change, its audit entry and the refresh of the memory copy stay together in one method of `Store`. The service could open the transaction and pass a connection to the statements instead. That would only add a second function for every statement, and make it possible to forget the refresh.

## Risks

- A route may get lost. The tests call them, and the list of routes is compared before and after.
- Names of log targets contain the module path, so a filter such as `livec_api::recorder=debug` has to change. The documented `livec_api=debug` still works.

## Scope

`crates/livec-api`, `docs/architecture.md`. No change of the schema, the web app or the deployment.

## Alternatives

| Option | Why not chosen |
|---|---|
| Keep `http/` and `store/` by layer | A change of one subject touches three places |
| A separate layer for transactions | See above |
| One crate for each module | Only one program uses them |

## Annotations

- The product owner approved the split as the second step after the directory layout.
