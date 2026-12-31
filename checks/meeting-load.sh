#!/usr/bin/env bash
# Measures a meeting of 10 people in browsers: breaks, delay, processor time, memory and bytes. Usage: meeting-load.sh [seconds, 600 by default]
source "$(dirname "$0")/lib.sh"
SECONDS_LONG=${1:-600} CHROMES=5
rm -f "$OUT"/meeting-load*
start livec-load database,cohost srs front livekit
trap 'docker rm -f $(seq -f "$P-chrome-%g" 2 $CHROMES) >/dev/null 2>&1 || true; stop' EXIT
until_ok "every service is healthy" 60 '[ "$("${COMPOSE[@]}" ps --format "{{.Health}}" | sort -u)" = healthy ]'

# Two people share a Chrome. The driver is beside the first one and reaches the others through sockets in files
start_chrome_inside -v "$OUT:/out"
for n in $(seq 2 $CHROMES); do
  start_chrome "$P-chrome-$n" --network "${P}_default" -v "$OUT:/out"
  docker exec -d "$P-chrome-$n" socat "UNIX-LISTEN:/out/meeting-load-chrome-$n,fork,mode=666" TCP:127.0.0.1:9222
  docker exec -d "$P-chrome" socat "TCP-LISTEN:$((9221 + n)),bind=127.0.0.1,fork" "UNIX-CONNECT:/out/meeting-load-chrome-$n"
done

# Every 2 s: time, processor time and memory of a container, its bytes in and out, busy and whole processor time of the host
for name in livekit-1 api-1 chrome $(seq -f 'chrome-%g' 2 $CHROMES); do
  docker exec "$P-$name" sh -c 'while :; do awk '\''
    FILENAME == "/proc/uptime" { time = $1 } $1 == "usage_usec" { used = $2 } $1 == "anon" { memory = $2 } $1 == "eth0:" { into = $2; out = $10 }
    $1 == "cpu" { for (i = 2; i <= 9; i++) all += $i; busy = all - $5 - $6 }
    END { printf "%s %.0f %.0f %.0f %.0f %.0f %.0f\n", time, used, memory, into, out, busy, all }
    '\'' /proc/uptime /sys/fs/cgroup/cpu.stat /sys/fs/cgroup/memory.stat /proc/net/dev /proc/stat; sleep 2; done' >"$OUT/meeting-load-$name.txt" 2>/dev/null &
done
drive "$P-chrome" meeting-load $((SECONDS_LONG + 200)) -e "SECONDS_LONG=$SECONDS_LONG" -e "CHROMES=$CHROMES"
