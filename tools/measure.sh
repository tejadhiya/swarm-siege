#!/usr/bin/env bash
# One command: update, build, run the game hands-free, and report CPU/RAM for
# the menu, gameplay and pause screens. Works on macOS and Linux (needs a display).
#
#   tools/measure.sh            # pull, build, measure (3 phases x 15 s)
#   tools/measure.sh --no-pull  # skip git pull
#
# The game itself walks Menu -> Playing -> Paused (SWARM_BENCH), so you don't
# have to touch it. Leave the mouse alone and keep the window visible.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ "${1:-}" != "--no-pull" ]; then
  git pull --ff-only || echo "(git pull skipped: local changes or no network)"
fi

if ! command -v cargo >/dev/null; then
  echo "cargo not found. Install Rust from https://rustup.rs and re-run." >&2
  exit 1
fi
echo "rustc: $(rustc --version)"
cargo build --release -p swarm_game --locked

PHASE=15
log="$(mktemp)"
SWARM_BENCH="$PHASE" ./target/release/swarm-siege >"$log" 2>&1 &
game=$!
trap 'kill "$game" 2>/dev/null || true' EXIT

results=""
for phase in menu playing paused; do
  # wait for the game to announce the phase
  for _ in $(seq 120); do
    grep -q "BENCH phase=$phase" "$log" && break
    kill -0 "$game" 2>/dev/null || { echo "game exited early; log:" >&2; tail -20 "$log" >&2; exit 1; }
    sleep 0.5
  done
  sleep 3   # let the phase settle
  line="$(tools/cpu_sample.sh $((PHASE - 5)) "$phase")"
  echo "$line"
  results="$results$line"$'\n'
done
wait "$game" 2>/dev/null || true

# App updates per second in each phase (from the game's own frame counter).
# Reactive screens should be near 0; gameplay should be ~60.
echo
awk -v p="$PHASE" '/^BENCH phase=/ {
  split($2, a, "="); split($3, b, "=")
  if (prev != "") printf "updates/s  %-8s %.1f\n", prev, (b[2] - pf) / p
  prev = a[2]; pf = b[2]
}' "$log"

echo
echo "Targets: playing <25% CPU and <200 MB; menu and paused ~0-2% CPU."
echo "Paste the three lines above back to Claude."
