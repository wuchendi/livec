# 20261225-0821-user-operator-sites Split the web app into a user site and an operator site

- **status**: rejected
- **createdAt**: 2026-12-25 08:21
- **approvedAt**: (pending)
- **relatedTask**: 20261225-0821-user-operator-sites

## Context

One app holds both the viewer pages and the studio, in a tool-like layout. The product owner asked for an operator side and a consumer-facing user side.

## Proposal

1. Two entries in `web/`, each with its own routes, layout and build output. Player, stage, replay and API code stay shared.
2. User site: a new consumer layout, phones first. Operator site: the current appshell layout with the studio.
3. The admin token stays the operator login until accounts exist.

Accounts follow as a separate task: roles checked by the service, consumer registration on the user site, sign-in only on the operator site for streamers and admins.

## Risks

- **Separation is not protection**: the service must check roles on every request; hiding the operator site is not enough.
- **Public service**: phone verification, content review and filing need answers before launch.

## Scope

No accounts, chat or admin functions in this task.

## Alternatives

| Option | Why not chosen |
|---|---|
| One app that hides pages by role | Consumers download operator code, and both sides share one layout |
| Two separate projects | Duplicates the player, stage and tooling |

## Annotations

- Rejected by the product owner on 2026-12-25 as too complex: keep one app now, and offer a standalone user page later.
