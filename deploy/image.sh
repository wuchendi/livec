#!/usr/bin/env bash
# Prints the image that the Compose files or the Dockerfile name, with its digest. Usage: image.sh <repository>
set -euo pipefail
cd "$(dirname "$0")"
sed -nE "s#^( *image:|FROM) ($1:[^ ]+@sha256:[0-9a-f]{64}).*#\2#p" compose*.yml api/Dockerfile | grep -m1 . || { echo "no image $1" >&2; exit 1; }
