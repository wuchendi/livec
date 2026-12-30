# 20261230-0154-production-deploy Deploy to a production server with two commands

- **status**: completed
- **createdAt**: 2026-12-30 01:54
- **approvedAt**: 2026-12-30 02:03
- **relatedTask**: 20261230-0154-production-deploy

## Context

- `compose.yml` published no port and the front spoke only HTTP, so a server needed a proxy and own configuration.
- Six Compose files had to be combined by hand, the checks were among the files for deployment, and the images were built on the server.
- The goal: one install script and one Compose file in the root, profiles for optional services, finished images, tests apart.

## Proposal

1. `install.sh <domain>` creates `.env` with all passwords and downloads the images. It starts nothing; `docker compose up --wait` does.
2. One `docker-compose.yml` with the profiles `database`, `monitoring` and `cohost`, and one file for the development site.
3. The front gets the certificate itself.
4. CI builds the images and publishes them on ghcr.io after all other jobs.
5. `scripts/backup.sh` and `scripts/restore.sh`, and all checks in `checks/`. `checks/install.sh` installs, upgrades and restores a copy.

## Risks

- Real certificates and WebRTC from outside cannot be tested here. They need the first real server.
- Nothing stops an upgrade during a broadcast or makes a backup before it; the README asks for both.
- The new packages on ghcr.io can be private at first; then the owner has to make them public once.

## Scope

Everything in `deploy/`, the Dockerfile, CI and documents. No change of the behaviour of the service or the web app.

## Alternatives

- A script that also checks ports, refuses during a broadcast and backs up. Built first, and dropped because it was too complicated.
- A second Caddy for HTTPS. Dropped for the same reason.

## Annotations

- 2026-12-30: The product owner found the first version too complicated and asked for this structure, without any compatibility with the old one.
- 2026-12-30: Images use major versions instead of digests, because the product owner prefers readable files and fixes without an update of the repository.
- 2026-12-30: A review found that a damaged backup deleted the recordings, that PostgreSQL 16 cannot restore, and that a server could announce its loopback address. All three are fixed. A CDN in front of the site is not supported, because its visitors would share the limits of one address.
