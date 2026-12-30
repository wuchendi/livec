#!/usr/bin/env bash
# Replaces ALL data of the site with a backup, and stops the site meanwhile. Usage: scripts/restore.sh <directory of the backup>
[ -s "${1:-}/database.dump" ] && [ -s "$1/recordings.tar" ] || { echo "usage: scripts/restore.sh <directory of the backup>" >&2; exit 1; }
dir=$(realpath "$1")
source "$(dirname "$0")/lib.sh"
check_database
postgres pg_restore -l <"$dir/database.dump" >/dev/null && tar -tf "$dir/recordings.tar" >/dev/null || { echo "the backup is damaged; nothing was changed" >&2; exit 1; }
trap 'echo "the restore failed and the site is stopped; solve the error above and run this again" >&2' ERR
docker compose stop api srs front
# All or nothing
postgres pg_restore --clean --if-exists --no-owner --no-acl --single-transaction -n public -d "$database" <"$dir/database.dump"
recordings find /recordings -mindepth 1 -delete
recordings tar -xpC /recordings <"$dir/recordings.tar"
docker compose up --wait
