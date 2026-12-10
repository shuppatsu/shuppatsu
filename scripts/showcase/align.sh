#!/usr/bin/env bash
# Picks, for every frame of a port recording, the original's screen at the same tick.
#
# Usage: scripts/showcase/align.sh <original out> <port recording> <dest> [delay µs]
#   original out    folder written by original.sh (trace.csv, start_row, frames/<µs>.ppm)
#   port recording  a `shuppatsu play --record` folder (frames.csv: tick, stage_clock,
#                   global_tick, speed_kmh)
#   dest            gets 000000.ppm, 000001.ppm, … (links), one per line of frames.csv
#   delay           added to a row's wall time before looking for the frame (default 0)
#
# A tick's row is the first row of the run with its stage clock (0x8570b0); its frame is the
# first screen captured at or after the row's wall_us + delay: the row is written at the
# message pump before that tick's picture is presented.
#
# Checks that both sides drive the same run: the speeds may differ by at most 1 km/h on every
# tick (else it fails). Prints `global_tick_offset=<n>`, the original's global tick (0x84c494)
# minus the port's at the first tick: `play --global-tick` with it gives the port the
# original's phase of the counter (weather and traffic depend on it).
set -euo pipefail
orig=$(realpath "$1"); port=$(realpath "$2"); dest=$(realpath -m "$3"); delay=${4:-0}
rm -rf "$dest"; mkdir -p "$dest"
start=$(cat "$orig/start_row")
ls "$orig/frames" | sed 's/\.ppm$//' | sort -n >"$dest/.captured"
tail -n +"$((start + 1))" "$orig/trace.csv" >"$dest/.rows"
head -1 "$orig/trace.csv" >"$dest/.header"
awk -F, -v delay="$delay" -v dest="$dest" -v frames="$orig/frames" '
  FILENAME ~ /\.header$/ { for (i = 1; i <= NF; i++) col[$i] = i; next }
  FILENAME ~ /\.rows$/ {
    c = $col["stage_clock"]
    if (!(c in wall)) {
      wall[c] = $col["wall_us"]
      gt[c] = $col["global_tick"]
      split($col["speed"], v, ":")
      kmh[c] = v[1] * 3.6
    }
    next
  }
  FILENAME ~ /\.captured$/ { cap[n++] = $1; next }
  FNR == 1 { next } # frames.csv header
  {
    c = $2
    if (!(c in wall)) { printf "no trace row with stage clock %s\n", c > "/dev/stderr"; exit 1 }
    w = wall[c] + delay
    while (k < n && cap[k] < w) k++
    if (k == n) { printf "no capture after clock %s\n", c > "/dev/stderr"; exit 1 }
    printf "ln -s %s/%s.ppm %s/%06d.ppm\n", frames, cap[k], dest, out++
    if (out == 1) offset = gt[c] - $3
    d = kmh[c] - $4; if (d < 0) d = -d
    if (d > worst) worst = d
    if (d > 1) bad++
  }
  END {
    if (bad) {
      printf "the runs differ: %d ticks over 1 km/h apart (worst %.2f)\n", bad, worst > "/dev/stderr"
      exit 1
    }
    printf "echo global_tick_offset=%d\n", offset
  }
' "$dest/.header" "$dest/.rows" "$dest/.captured" "$port/frames.csv" | sh
rm -f "$dest/.captured" "$dest/.rows" "$dest/.header"
echo "aligned $(ls "$dest" | wc -l) frames"
