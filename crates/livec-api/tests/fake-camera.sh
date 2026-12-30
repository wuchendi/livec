#!/bin/sh
# Stands for FFmpeg that takes a picture: notes its process and the address in a file beside it, and gives a number as
# picture. While there is a file "hang" beside it, it runs for a minute instead
while [ "$1" != -i ]; do shift; done
dir=$(dirname "$0")
echo "start $$ $2" >>"$dir/log"
[ ! -e "$dir/hang" ] || exec sleep 60
sleep 0.1
grep -c start "$dir/log"
echo "end $$ $2" >>"$dir/log"
