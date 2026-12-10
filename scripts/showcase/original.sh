#!/usr/bin/env bash
# Records the ORIGINAL game driving a stage, for the showcase video's side-by-side segments
# (scripts/showcase/make.sh). Run inside `nix develop`, with the original installed in the Wine
# prefix as for scripts/run-original.sh. Measurement only: the game runs unmodified; the oracle
# hook sets the levers from a script and logs a trace.
#
# Usage: scripts/showcase/original.sh <hook script> <difficulty> <group> <row> <ranges> <out>
#   hook script  lever script for the hook (crates/shuppatsu-hook/src/script.rs)
#   difficulty   the difficulty the port drove at; the prefix's save must have the same
#                (BIN/eeprom.dat u16 at 6, bits 14-15; docs/re/menus.md §13.1)
#   group, row   the train's place in the route select (docs/re/menus.md §6.1)
#   ranges       stage-clock ranges (0x8570b0, the trace's stage_clock) to record, ascending:
#                `first-last[,first-last...]`
#   out          output folder: trace.csv, and frames/<µs>.ppm named by their capture time
#
# How: Xvfb :79 at 640x480x16 with the game in a Wine virtual desktop of that size (see
# run-original.sh; eeprom.dat and REPLAY.DAT are put back afterwards), the menus walked with
# xdotool. When the trace's stage clock nears the range, ffmpeg x11grab records the screen
# at 60 fps; each frame's file name is its wall-clock time in µs, the same clock as the trace's
# wall_us column, so align.sh can pick the frame shown after each tick's row.
#
# The original plays its own sound: every stream of dengo3k.exe is muted while it runs, and the
# game is stopped if a stream cannot be muted.
set -euo pipefail
: "${WINEPREFIX:?run inside nix develop}"
script=$(realpath "$1"); difficulty=$2; group=$3; row=$4; ranges=$5; out=$(realpath -m "$6")
cd "$(dirname "$0")/../.."
disp=${SHUPPATSU_SHOWCASE_DISPLAY:-:79}
bin="$WINEPREFIX/drive_c/Program Files (x86)/TAITO/DENGO3K/BIN"
rm -rf "$out"; mkdir -p "$out/frames"

for f in eeprom.dat REPLAY.DAT; do
  if [[ -f "$bin/$f" ]]; then cp "$bin/$f" "$out/$f.saved"; fi
done
pids=()
cleanup() {
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  wineserver -k 2>/dev/null || true
  sleep 2
  for f in eeprom.dat REPLAY.DAT; do
    if [[ -f "$out/$f.saved" ]]; then mv "$out/$f.saved" "$bin/$f"; else rm -f "$bin/$f"; fi
  done
}
trap cleanup EXIT
saved=$(od -An -tu2 -j6 -N2 "$bin/eeprom.dat" | tr -d ' ')
if ((saved >> 14 != difficulty)); then
  echo "original.sh: the prefix's save has difficulty $((saved >> 14)), the port drove at $difficulty" >&2
  exit 1
fi

nix shell nixpkgs#xorg.xorgserver -c Xvfb "$disp" -screen 0 640x480x16 >/dev/null 2>&1 &
pids+=("$!")
sleep 3
export DISPLAY=$disp
unset WAYLAND_DISPLAY

# Mute the game's streams for as long as it runs; stop it if one stays audible.
(
  loud=0
  while sleep 1; do
    ids=$(wpctl status | sed -n '/Streams:/,/^$/p' | sed -n 's/^[^0-9]*\([0-9]\+\)\. dengo3k\.exe.*/\1/p')
    for id in $ids; do
      wpctl get-volume "$id" 2>/dev/null | grep -q MUTED || wpctl set-mute "$id" 1
    done
    sleep 0.5
    bad=0
    for id in $ids; do
      wpctl get-volume "$id" 2>/dev/null | grep -q MUTED || bad=1
    done
    if ((bad)); then loud=$((loud + 1)); else loud=0; fi
    if ((loud >= 3)); then
      echo "original.sh: the game's sound could not be muted; stopping it" >&2
      wineserver -k
      exit 1
    fi
  done
) &
pids+=("$!")

SHUPPATSU_ORACLE_DIR="$out" SHUPPATSU_WINE_DISPLAY=desktop SHUPPATSU_WINE_DESKTOP=640x480 \
  scripts/run-oracle.sh trace oracle/full.schema "$script" >"$out/wine.log" 2>&1 &
pids+=("$!")
for _ in $(seq 300); do grep -q PeekMessageA "$out/trace.log" 2>/dev/null && break; sleep 1; done
sleep 25

key() { nix shell nixpkgs#xdotool -c xdotool key --delay 400 "$@"; sleep 3; }
nix shell nixpkgs#xdotool -c xdotool mousemove 320 240
key Return; key Return; key Return
for _ in $(seq "$group"); do key Down; done
key Return
for _ in $(seq "$row"); do key Down; done
key Return
# Only rows from here on belong to the run (attract demos before it share clock values).
start_row=$(wc -l <"$out/trace.csv")
echo "train chosen at trace row $start_row"

col() { head -1 "$out/trace.csv" | tr ',' '\n' | grep -nx "$1" | cut -d: -f1; }
clock_col=$(col stage_clock)
clock_now() { tail -n +"$((start_row + 1))" "$out/trace.csv" | tail -1 | cut -d, -f"$clock_col"; }
wait_clock() {
  for _ in $(seq 3000); do
    c=$(clock_now)
    if [[ $c =~ ^[0-9]+$ ]] && ((c >= $1)); then return 0; fi
    sleep 0.2
  done
  echo "original.sh: the stage clock never reached $1" >&2
  return 1
}
for range in ${ranges//,/ }; do
  first=${range%-*}; last=${range#*-}
  # About 3 s early: the trace is flushed every 30 rows.
  wait_clock $((first - 90))
  env -u LD_LIBRARY_PATH nix shell nixpkgs#ffmpeg-full -c ffmpeg -loglevel error -f x11grab \
    -framerate 60 -i "$disp" -copyts -fps_mode passthrough -frame_pts 1 -enc_time_base:v demux \
    "$out/frames/%d.ppm" &
  ff=$!
  pids+=("$ff")
  wait_clock $((last + 60))
  kill -INT "$ff"; wait "$ff" || true
  echo "recorded clocks $first..$last: $(ls "$out/frames" | wc -l) frames so far"
done
echo "$start_row" >"$out/start_row"
