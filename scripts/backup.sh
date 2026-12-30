#!/usr/bin/env bash
# Saves the database and the recordings in a new directory below ~/livec-backups. Usage: scripts/backup.sh
source "$(dirname "$0")/lib.sh"
dir=~/livec-backups/$(date +%Y%m%d-%H%M%S)
check_database
mkdir -p "$dir.partial"
trap 'echo "the backup failed; $dir.partial is incomplete" >&2' ERR
# The database first: a recording added in between is then only an extra file, not a replay without its file
postgres pg_dump -Fc -n public -d "$database" >"$dir.partial/database.dump"
# MP4 files can be made again
recordings tar -cC /recordings --exclude=./downloads . >"$dir.partial/recordings.tar"
mv "$dir.partial" "$dir"
echo "saved in $dir"
