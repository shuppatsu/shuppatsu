#!/usr/bin/env bash
# Picks, for every frame of a port recording, the original's screen at the same tick.
#
# Usage: scripts/showcase/align.sh <original out> <port recording> <dest>
#   original out    folder written by original.sh (trace.csv, start_row, frames/<µs>.ppm)
#   port recording  a `shuppatsu play --record` folder at 640x480 with every setting at the
#                   original's value, one frame a tick (frames.csv: tick, stage_clock,
#                   global_tick, speed_kmh)
#   dest            gets 000000.ppm, 000001.ppm, … (links), one per line of frames.csv
#
# A tick's row is the first row of the run with its stage clock (0x8570b0). The screen showing
# that tick is among the captures from 1/30 s before the row's wall_us to 1/10 s after it (Wine
# presents frames with some jitter); of those, the one closest to the port's own frame of the
# tick (80x60 grey thumbnails, RMSE) is taken. The port's frame with the original's settings is
# nearly the original's picture, and the HUD's distance and needle change every tick, so the
# closest is the same tick.
#
# Checks that both sides drive the same run: the speeds may differ by at most 1 km/h on every
# tick (else it fails). Prints `global_tick_offset=<n>`, the original's global tick (0x84c494)
# minus the port's at the first tick: `play --global-tick` with it gives the port the
# original's phase of the counter (weather and traffic depend on it).
set -euo pipefail
orig=$(realpath "$1"); port=$(realpath "$2"); dest=$(realpath -m "$3")
rm -rf "$dest"; mkdir -p "$dest"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
start=$(cat "$orig/start_row")
find "$orig/frames" -name '*.ppm' -printf '%f\n' | sed 's/\.ppm$//' | sort -n >"$tmp/captured"
tail -n +"$((start + 1))" "$orig/trace.csv" >"$tmp/rows"
head -1 "$orig/trace.csv" >"$tmp/header"

# Each tick: its index, the port's frame and the candidate captures; then the offset line.
awk -F, -v port="$port" '
  FILENAME ~ /header$/ { for (i = 1; i <= NF; i++) col[$i] = i; next }
  FILENAME ~ /rows$/ {
    c = $col["stage_clock"]
    if (!(c in wall)) {
      wall[c] = $col["wall_us"]
      gt[c] = $col["global_tick"]
      split($col["speed"], v, ":")
      kmh[c] = v[1] * 3.6
    }
    next
  }
  FILENAME ~ /captured$/ { cap[n++] = $1; next }
  FNR == 1 { next } # frames.csv header
  {
    c = $2
    if (!(c in wall)) { printf "no trace row with stage clock %s\n", c > "/dev/stderr"; exit 1 }
    lo = wall[c] - 33333; hi = wall[c] + 100000
    while (k < n && cap[k] < lo) k++
    line = sprintf("%d %06d", out++, $1)
    for (j = k; j < n && cap[j] <= hi; j++) line = line " " cap[j]
    if (j == k) { printf "no capture near clock %s\n", c > "/dev/stderr"; exit 1 }
    print line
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
    printf "offset %d\n", offset
  }
' "$tmp/header" "$tmp/rows" "$tmp/captured" "$port/frames.csv" >"$tmp/plan"

# One store path for the many calls below (a `nix shell` per call would take minutes).
im=$(nix build --no-link --print-out-paths nixpkgs#imagemagick)/bin/magick
magick() { "$im" "$@"; }
# Grey 80x60 thumbnails of the candidates and of the port's frames, made in two passes.
mkdir -p "$tmp/o" "$tmp/p"
grep -v '^offset' "$tmp/plan" | cut -d' ' -f3- | tr ' ' '\n' | sort -u |
  sed "s|.*|$orig/frames/&.ppm|" >"$tmp/o.list"
magick mogrify -path "$tmp/o" -resize '80x60!' -colorspace gray -format pgm @"$tmp/o.list"
magick mogrify -path "$tmp/p" -resize '80x60!' -colorspace gray -format pgm "$port"/*.ppm

while read -r i tick cands; do
  [[ $i == offset ]] && { echo "global_tick_offset=$tick"; continue; }
  best="" best_d=""
  for c in $cands; do
    # compare exits 1 when the pictures differ, which they always do a little.
    d=$({ magick compare -metric RMSE "$tmp/p/$tick.pgm" "$tmp/o/$c.pgm" null: 2>&1 || true; } |
      cut -d' ' -f1)
    if [[ -z $best_d ]] || awk -v a="$d" -v b="$best_d" 'BEGIN { exit !(a < b) }'; then
      best=$c best_d=$d
    fi
  done
  ln -s "$orig/frames/$best.ppm" "$dest/$(printf %06d "$i").ppm"
done <"$tmp/plan"
echo "aligned $(find "$dest" -name '*.ppm' | wc -l) frames" >&2
