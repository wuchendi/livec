#!/bin/sh
# Stands for FFmpeg that transcodes: notes its process and its two addresses in a file beside it, and runs for a minute.
# While there is a file "broken" beside it, it fails instead, and tells its addresses like FFmpeg
for last; do :; done
while [ "$1" != -i ]; do shift; done
echo "$$ $2 $last" >>"$(dirname "$0")/starts"
if [ -e "$(dirname "$0")/broken" ]; then
  echo "Error opening $2" >&2
  exit 1
fi
exec sleep 60
