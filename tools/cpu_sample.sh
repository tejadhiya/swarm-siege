#!/usr/bin/env bash
# Sample CPU and memory of a running swarm-siege process (macOS and Linux).
#
#   tools/cpu_sample.sh [seconds] [label]      # default 20 s
#
# CPU% is measured from the process's cumulative CPU time over the window
# (100% = one full core), so it is exact, not ps's decaying average.
# Memory: RSS from ps, plus macOS's phys_footprint (what Activity Monitor's
# "Memory" column shows, GPU allocations included) when `footprint` exists.
set -euo pipefail

secs="${1:-20}"
label="${2:-sample}"
pid="$(pgrep -x swarm-siege | head -n1 || true)"
if [ -z "$pid" ]; then
  echo "swarm-siege is not running" >&2
  exit 1
fi

# Cumulative CPU seconds of the process. Linux: /proc (ps only has 1 s
# resolution there). macOS: ps time is [[dd-]hh:]mm:ss.cc, centiseconds.
cpu_secs() {
  if [ -r "/proc/$pid/stat" ]; then
    awk -v hz="$(getconf CLK_TCK)" '{ printf "%.3f\n", ($14 + $15) / hz }' "/proc/$pid/stat"
    return
  fi
  ps -o time= -p "$pid" | awk '{
    t = $1; d = 0
    if (index(t, "-")) { split(t, a, "-"); d = a[1]; t = a[2] }
    n = split(t, p, ":"); s = 0
    for (i = 1; i <= n; i++) s = s * 60 + p[i]
    printf "%.3f\n", s + d * 86400
  }'
}

rss_max=0
c0="$(cpu_secs)"
t0="$(date +%s)"
for _ in $(seq "$secs"); do
  sleep 1
  rss="$(ps -o rss= -p "$pid" | tr -d ' ')"
  [ "$rss" -gt "$rss_max" ] && rss_max="$rss"
done
c1="$(cpu_secs)"
t1="$(date +%s)"

cpu="$(awk -v a="$c0" -v b="$c1" -v s="$((t1 - t0))" 'BEGIN { printf "%.1f", (b - a) / s * 100 }')"
if [ -d "/proc/$pid/task" ]; then
  threads="$(ls "/proc/$pid/task" | wc -l | tr -d ' ')"
else
  threads="$(ps -M -p "$pid" | tail -n +2 | wc -l | tr -d ' ')"
fi
footprint_mb=""
if command -v footprint >/dev/null 2>&1; then
  footprint_mb="$(footprint -p "$pid" 2>/dev/null | awk '/phys_footprint:/ { print $2, $3; exit }' || true)"
fi

echo "$label: cpu=${cpu}% over $((t1 - t0))s  rss_max=$((rss_max / 1024)) MB  threads=$threads${footprint_mb:+  footprint=$footprint_mb}"
