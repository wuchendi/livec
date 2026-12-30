# 20261230-0154-production-deploy Deploy to a production server with two commands

- **status**: completed
- **priority**: P1
- **owner**: livec/session-20261230-0154
- **createdAt**: 2026-12-30 01:54

## Description

Two commands turn a Linux server with Docker, and a domain that points at it, into a running site.

Acceptance criteria:

- The server needs only Git and Docker with Compose, builds nothing, and the only required input is the domain.
- The first run creates all passwords and secrets in `.env`, readable only by its owner, and never prints them.
- The site has a valid HTTPS certificate, which renews itself.
- The same commands upgrade the site and keep its data, certificate and secrets.
- Only the ports of HTTP, HTTPS and WebRTC are reachable from outside.

## ActiveForm

Building the production deployment

## Dependencies

- **blocked by**: (none)
- **blocks**: (none)

## Notes

- Plan: [20261230-0154-production-deploy](../plan/20261230-0154-production-deploy.md)

- complete: All checks passed. Not verified: a public certificate and WebRTC from outside, which need a real server.
