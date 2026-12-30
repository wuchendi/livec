# 20261230-0633-matching-upgrades Make upgrades use matching images and settings

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261230-0633
- **createdAt**: 2026-12-30 06:33

## Description

The product owner found these problems in the installation and approved the fixes.

- An upgrade took the new configuration at once but the old images until CI had published new ones. `install.sh` now downloads the images of the checked out commit, or stops.
- A quick second push cancelled the build of the commit before it. Every commit of `main` now has its own CI run, and there is no `latest` any more.
- An older `.env` missed new settings. `install.sh` adds them.
- The README presented co-hosting as finished. It is marked as experimental until LiveKit announces a public address.
- Webhooks could reach the metadata of Alibaba Cloud, and of AWS over IPv6. Both are refused.

The browser checks also accept only valid certificates now, except against the private network of `cohost.sh`.

## ActiveForm

Making upgrades use matching images and settings

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

(none)
