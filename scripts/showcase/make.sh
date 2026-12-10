#!/usr/bin/env bash
# Builds the showcase video, out/showcase/shuppatsu-showcase.mp4 (3840x2160, 60 fps): the three
# scenes of the README's screenshots (docs/recomplauncher-listing.md, "Screenshots"), each side
# by side. Everything is made again from the code and the user's own game data each time, so the
# video follows the port as it improves. The video shows game data: it stays in out/
# (gitignored) and is never committed.
#
# Run inside `nix develop`, with the game data found as for `shuppatsu play`
# (SHUPPATSU_DATA_DIR) and, for the original's side, the original installed in the Wine prefix
# as for scripts/run-original.sh.
#
# Usage: scripts/showcase/make.sh [--reuse-original]
#   --reuse-original   keep the last capture of the original for a scene if it was made from
#                      the same replay (a capture takes a few minutes; the port's side is quick)
#
# Each scene is driven as the README's screenshots are: power notch 5 from tick 200, shown
# around play tick 3000.
#   same   stage 15, Tōkaidō Line near Amagasaki: the original beside the port with every
#          setting at the original's value, both at the original's 30 frames a second
#   wide   stage 9, Hokuhoku Line at 131 km/h: the original beside the port at 16:9 in
#          English, interpolated to 60 frames a second
#   look   stage 18, Akita Shinkansen in snow: the port with original settings beside the
#          README's enhanced settings (60 frames a second)
#
# How (work files in out/showcase/work/):
#   1. For the scenes with the original, the port drives the inputs headless and writes the
#      run as a REPLAY.DAT (`play --inputs --replays --keep-failed-replay`); both sides then
#      play that replay, so they show the same run (with the replay's "Auto" mark).
#   2. The port renders every tick of the scene (`play --record`; `/2` adds the frame halfway
#      between ticks, for 60 fps with `interpolate`).
#   3. The original plays the same replay under Wine (original.sh); align.sh picks its screen
#      for each of the port's ticks by the stage clock.
#   4. ffmpeg puts the two sides together at 60 fps, a 30 fps side showing each frame twice,
#      and adds the captions, title and end cards.
set -euo pipefail
: "${WINEPREFIX:?run inside nix develop}"
cd "$(dirname "$0")/../.."
reuse=0
[[ ${1:-} == --reuse-original ]] && reuse=1

out=out/showcase
work=$out/work
mkdir -p "$work"
range=2820-3179 # 12 s around the screenshots' tick 3000
font=$PWD/assets/fonts/Mplus2-Medium.otf
ffmpeg() { env -u LD_LIBRARY_PATH nix shell nixpkgs#ffmpeg-full -c ffmpeg -loglevel error -y "$@"; }

printf '0 0 0\n200 5 0\n' >"$work/go.keys" # power notch 5 from tick 200
# Every setting at the original's value (docs/settings.md).
original_settings=(--lang ja --hud-layout original --no-msaa --draw-distance original
  --no-wide-visibility --no-far-traffic --no-max-lod --no-even-track-width --no-early-activation
  --no-distance-fade --no-fine-depth --no-wide-weather --no-fog --no-interpolate)
# The README screenshots' settings.
enhanced=(--lang en --hud-layout enhanced --msaa 8 --draw-distance max --hud-upscale
  --anisotropic 16)

echo "== build"
cargo build -q --release -p shuppatsu
bin=$PWD/target/release/shuppatsu

# replay <stage>: the inputs driven headless, written as work/s<stage>.dat
replay() {
  rm -f "$work/s$1.dat"
  "$bin" play "$1" --inputs "$work/go.keys" --replays "$work/s$1.dat" --keep-failed-replay \
    --mute --shot 999999:"$work/s$1-end.ppm" >"$work/s$1-run.log" 2>&1
  [[ -s $work/s$1.dat ]] || { echo "stage $1 wrote no replay ($work/s$1-run.log)" >&2; exit 1; }
}

# record <name> <stage> <WxH> <frames a tick> <source: replay|inputs> <flags...>
record() {
  local name=$1 stage=$2 size=$3 n=$4 source=$5
  shift 5
  local last=${range#*-} drive
  rm -rf "${work:?}/$name"
  if [[ $source == replay ]]; then
    cp "$work/s$stage.dat" "$work/$name.dat"
    drive=(--replay --replays "$work/$name.dat")
  else
    drive=(--inputs "$work/go.keys")
  fi
  "$bin" play "$stage" "${drive[@]}" --mute --size "$size" "$@" \
    --shot "$((last + 1))":"$work/$name-end.ppm" --record "$range/$n:$work/$name" \
    >"$work/$name.log" 2>&1
  echo "  $name: $(find "$work/$name" -name '*.ppm' | wc -l) frames"
}

# original <name> <stage> <group> <row> <port recording>: the original's side of a scene
original() {
  local name=$1 stage=$2 group=$3 row=$4 port=$5
  local clocks sum
  clocks=$(awk -F, 'NR == 2 { a = $2 } END { print a "-" $2 }' "$work/$port/frames.csv")
  sum="$(sha256sum "$work/s$stage.dat" | cut -d' ' -f1):$clocks"
  if ((reuse)) && [[ -f $work/$name/replay.sha256 && $(cat "$work/$name/replay.sha256") == "$sum" ]]; then
    echo "  reusing the last capture of stage $stage"
  else
    scripts/showcase/original.sh "$work/s$stage.dat" "$group" "$row" "$clocks" "$work/$name"
    echo "$sum" >"$work/$name/replay.sha256"
  fi
  scripts/showcase/align.sh "$work/$name" "$work/$port" "$work/$name-aligned"
}

text() { # drawtext of $1 at x $2, y $3, size $4 (x may be an expression)
  # ffmpeg's quoting has no way to put ' inside the quoted text.
  if [[ $1 == *\'* ]]; then echo "text() cannot draw an apostrophe: $1" >&2; exit 1; fi
  local t=${1//\\/\\\\}
  t=${t//:/\\:}
  printf "drawtext=fontfile=%s:text='%s':x=%s:y=%s:fontsize=%s:fontcolor=0xe8ebf0" \
    "$font" "$t" "$2" "$3" "$4"
}
bg=0x14181f
# pair <out> <left dir> <left fps> <right dir> <right fps> <heading> <left caption>
#      <right caption> <layout>
#   layout 43: two 4:3 panels 1824x1368; wide: a 4:3 panel 1440x1080 and a 16:9 one 1920x1080.
#   A side at 30 fps shows each frame twice in the 60 fps result.
pair() {
  local o=$1 l=$2 lr=$3 r=$4 rr=$5 head=$6 lc=$7 rc=$8 layout=$9 f
  if [[ $layout == 43 ]]; then
    f="[0:v]scale=1824:1368:flags=lanczos,setsar=1[l];[1:v]scale=1824:1368:flags=lanczos,setsar=1[r];"
    f+="color=c=$bg:s=3840x2160:r=60[b];[b][l]overlay=64:420:shortest=1[x];[x][r]overlay=1952:420:shortest=1[y];"
    f+="[y]$(text "$head" '(w-text_w)/2' 170 112),$(text "$lc" "64+(1824-text_w)/2" 1846 66),"
    f+="$(text "$rc" "1952+(1824-text_w)/2" 1846 66),format=yuv420p"
  else
    f="[0:v]scale=1440:1080:flags=lanczos,setsar=1[l];[1:v]scale=1920:1080:flags=lanczos,setsar=1[r];"
    f+="color=c=$bg:s=3840x2160:r=60[b];[b][l]overlay=160:540:shortest=1[x];[x][r]overlay=1760:540:shortest=1[y];"
    f+="[y]$(text "$head" '(w-text_w)/2' 240 112),$(text "$lc" "160+(1440-text_w)/2" 1676 66),"
    f+="$(text "$rc" "1760+(1920-text_w)/2" 1676 66),format=yuv420p"
  fi
  ffmpeg -framerate "$lr" -pattern_type glob -i "$work/$l/*.ppm" \
    -framerate "$rr" -pattern_type glob -i "$work/$r/*.ppm" \
    -filter_complex "$f" -r 60 -c:v libx264 -crf 21 -preset medium "$work/$o.mp4"
}

echo "== Tōkaidō Line (stage 15)"
replay 15
record same-port 15 1824x1368 1 replay "${original_settings[@]}"
original same-orig 15 3 1 same-port
pair 2-same same-orig-aligned 30 same-port 30 "The same game" \
  "The original (2000), under Wine" "Shuppatsu, every setting as in the original" 43
rm -rf "${work:?}/same-port"

echo "== Hokuhoku Line (stage 9)"
replay 9
record wide-port 9 1920x1080 2 replay "${enhanced[@]}"
original wide-orig 9 0 3 wide-port
pair 3-wide wide-orig-aligned 30 wide-port 60 "Widescreen, English, 60 fps" \
  "The original" "Shuppatsu: 16:9, enhanced HUD, English, interpolated" wide
rm -rf "${work:?}/wide-port"

echo "== Akita Shinkansen (stage 18)"
record look-before 18 1824x1368 1 inputs "${original_settings[@]}"
record look-after 18 1824x1368 2 inputs "${enhanced[@]}"
pair 4-look look-before 30 look-after 60 "Sharper, farther, smoother" \
  "Shuppatsu, original settings" "MSAA, anisotropic, far view, upscaled HUD, 60 fps" 43
rm -rf "${work:?}/look-before" "${work:?}/look-after"

echo "== cards"
# card <out> <seconds> <filter text...>
card() {
  local o=$1 s=$2
  shift 2
  local IFS=,
  ffmpeg -f lavfi -i "color=c=$bg:s=3840x2160:r=60:d=$s" -i "$work/logo.png" \
    -filter_complex "[0:v][1:v]overlay=(W-w)/2:500,$*,fade=t=in:d=0.5,fade=t=out:st=$((s - 1)).5:d=0.5,format=yuv420p" \
    -r 60 -c:v libx264 -crf 21 -preset medium "$work/$o.mp4"
}
version=$(git describe --tags --always --dirty)
nix shell nixpkgs#librsvg -c rsvg-convert -w 1920 assets/logo/header-dark.svg -o "$work/logo.png"
card 1-title 5 \
  "$(text 'A new engine for Densha de GO! 2 Kōsoku-hen 3000-bandai (PC, 2000)' '(w-text_w)/2' 1120 88)" \
  "$(text 'Bring your own disc. Both sides of each scene play the same drive.' '(w-text_w)/2' 1280 64)" \
  "$(text "$version" '(w-text_w)/2' 1960 52)"
card 5-end 4 \
  "$(text 'github.com/shuppatsu/shuppatsu' '(w-text_w)/2' 1200 96)" \
  "$(text 'Linux, Windows and (experimental) macOS' '(w-text_w)/2' 1380 64)" \
  "$(text 'An unofficial fan project, not affiliated with the publishers of the game.' '(w-text_w)/2' 1500 56)"

printf "file '%s'\n" 1-title.mp4 2-same.mp4 3-wide.mp4 4-look.mp4 5-end.mp4 >"$work/parts.txt"
ffmpeg -f concat -safe 0 -i "$work/parts.txt" -c copy "$out/shuppatsu-showcase.mp4"
echo "wrote $out/shuppatsu-showcase.mp4 ($version)"
