#!/usr/bin/env bash
# Builds the showcase video, out/showcase/shuppatsu-showcase.mp4: some of the port's options,
# with side-by-side comparisons against the original game. Everything is made again from the
# code and the user's own game data each time, so the video follows the port as it improves.
# The video shows game data: it stays in out/ (gitignored) and is never committed.
#
# Run inside `nix develop`, with the game data found as for `shuppatsu play`
# (SHUPPATSU_DATA_DIR) and, for the original's side, the original installed in the Wine prefix
# as for scripts/run-original.sh.
#
# Usage: scripts/showcase/make.sh [--reuse-original]
#   --reuse-original   keep the last capture of the original if it was made from the same
#                      replay (the capture takes a few minutes; the port's side takes seconds)
#
# Steps (work files in out/showcase/work/):
#   1. The engine's autopilot drives stage 1 (Akita → Ōmagari, difficulty 0) and writes its
#      inputs (test `autopilot_writes_a_script`).
#   2. The port plays those inputs headless and writes the run as a REPLAY.DAT.
#   3. The port plays the replay back headless once per look, rendering every tick of each
#      segment (`play --replay --record`).
#   4. The original plays the same replay under Wine (original.sh); align.sh picks its screen
#      for each of the port's ticks by the stage clock, so both sides show the same tick.
#   5. ffmpeg puts the segments side by side, adds the captions and the title and end cards.
#
# Segments (play ticks of the replay; 30 ticks a second):
#   same   2993-3352  the original beside the port with every setting at its original value
#   wide    100-459   the original beside the port in English, 16:9, the enhanced HUD
#   look  13900-14259 the port with original settings beside its enhanced 3D and HUD
set -euo pipefail
: "${WINEPREFIX:?run inside nix develop}"
cd "$(dirname "$0")/../.."
reuse=0
[[ ${1:-} == --reuse-original ]] && reuse=1

out=out/showcase
work=$out/work
mkdir -p "$work"
stage=1 difficulty=0 group=1 row=5
same=2993-3352 wide=100-459 look=13900-14259
font=$PWD/assets/fonts/Mplus2-Medium.otf
ffmpeg() { env -u LD_LIBRARY_PATH nix shell nixpkgs#ffmpeg-full -c ffmpeg -loglevel error -y "$@"; }

# Every setting at the original's value (docs/settings.md); the rest of the defaults only act
# on a wide window.
original_settings=(--draw-distance original --no-distance-fade --no-fine-depth --no-max-lod
  --no-early-activation --no-far-traffic --no-even-track-width --no-interpolate --no-fog
  --hud-layout original)
# The 3D and HUD enhancements on top of the defaults. Without the snow fog, which hides the far
# view, and without texture_filtering, whose mipmaps fade the snow layers' flakes to nothing
# (the snow quads repeat a small texture many times across the view).
enhanced_look=(--no-fog --msaa 8 --anisotropic 16 --ground-detiling --ground-variation
  --hud-upscale)

echo "== build"
cargo build -q --release -p shuppatsu
bin=$PWD/target/release/shuppatsu

echo "== 1. autopilot inputs for stage $stage"
AUTOPILOT_SCRIPT="$stage/$difficulty:$PWD/$work/run.keys" cargo test -q --release \
  -p shuppatsu-engine --test autopilot autopilot_writes_a_script -- --ignored --nocapture 2>&1 |
  grep '^wrote'

echo "== 2. the run as a replay"
rm -f "$work/replay.dat"
"$bin" play "$stage" --difficulty "$difficulty" --inputs "$work/run.keys" \
  --replays "$work/replay.dat" --mute --shot 999999:"$work/run-end.ppm" >"$work/run.log" 2>&1
[[ -s $work/replay.dat ]] || { echo "the run wrote no replay (see $work/run.log)" >&2; exit 1; }

echo "== 3. the port's recordings"
# record <name> <ticks> <WxH> <flags...>
record() {
  local name=$1 range=$2 size=$3
  shift 3
  local last=${range#*-}
  rm -rf "${work:?}/$name"
  cp "$work/replay.dat" "$work/$name.dat"
  "$bin" play "$stage" --replay --replays "$work/$name.dat" --mute --size "$size" "$@" \
    --shot "$((last + 1))":"$work/$name-end.ppm" --record "$range:$work/$name" \
    >"$work/$name.log" 2>&1
  echo "  $name: $(($(wc -l <"$work/$name/frames.csv") - 1)) frames"
}
record same-port "$same" 912x684 --lang ja "${original_settings[@]}"
record wide-port "$wide" 960x540 --lang en --hud-layout enhanced
record look-before "$look" 912x684 --lang en "${original_settings[@]}"
record look-after "$look" 912x684 --lang en "${enhanced_look[@]}"

echo "== 4. the original playing the same replay"
clocks() { awk -F, 'NR == 2 { a = $2 } END { print a "-" $2 }' "$work/$1/frames.csv"; }
ranges="$(clocks wide-port),$(clocks same-port)"
sum=$(sha256sum "$work/replay.dat" | cut -d' ' -f1)
if ((reuse)) && [[ -f $work/orig/replay.sha256 && $(cat "$work/orig/replay.sha256") == "$sum:$ranges" ]]; then
  echo "  reusing the last capture"
else
  scripts/showcase/original.sh "$work/replay.dat" "$group" "$row" "$ranges" "$work/orig"
  echo "$sum:$ranges" >"$work/orig/replay.sha256"
fi
scripts/showcase/align.sh "$work/orig" "$work/same-port" "$work/same-orig"
scripts/showcase/align.sh "$work/orig" "$work/wide-port" "$work/wide-orig"

echo "== 5. composing"
# Each frame folder as a numbered sequence (the port names frames by tick).
number() {
  local d=$work/seq-$1 i=0
  rm -rf "$d"; mkdir -p "$d"
  for f in "$work/$1"/*.ppm; do # the glob sorts the zero-padded names
    ln -s "$PWD/$f" "$d/$(printf %06d $i).ppm"
    i=$((i + 1))
  done
}
for d in same-port same-orig wide-port wide-orig look-before look-after; do number "$d"; done

text() { # drawtext of $1 at x $2, y $3, size $4 (x may be an expression)
  # ffmpeg's quoting has no way to put ' inside the quoted text.
  if [[ $1 == *\'* ]]; then echo "text() cannot draw an apostrophe: $1" >&2; exit 1; fi
  local t=${1//\\/\\\\}
  t=${t//:/\\:}
  printf "drawtext=fontfile=%s:text='%s':x=%s:y=%s:fontsize=%s:fontcolor=0xe8ebf0" \
    "$font" "$t" "$2" "$3" "$4"
}
bg=0x14181f
# pair <out> <left seq> <right seq> <heading> <left caption> <right caption> <layout>
#   layout 43: two 4:3 panels 912x684; wide: a 4:3 panel 720x540 and a 16:9 panel 960x540
pair() {
  local o=$1 l=$2 r=$3 head=$4 lc=$5 rc=$6 layout=$7 f
  if [[ $layout == 43 ]]; then
    f="[0:v]scale=912:684:flags=lanczos,setsar=1[l];[1:v]scale=912:684:flags=lanczos,setsar=1[r];"
    f+="color=c=$bg:s=1920x1080:r=30[b];[b][l]overlay=32:220:shortest=1[x];[x][r]overlay=976:220[y];"
    f+="[y]$(text "$head" '(w-text_w)/2' 92 56),$(text "$lc" "32+(912-text_w)/2" 928 34),"
    f+="$(text "$rc" "976+(912-text_w)/2" 928 34),format=yuv420p"
  else
    f="[0:v]scale=720:540:flags=lanczos,setsar=1[l];[1:v]scale=960:540:flags=lanczos,setsar=1[r];"
    f+="color=c=$bg:s=1920x1080:r=30[b];[b][l]overlay=80:270:shortest=1[x];[x][r]overlay=880:270[y];"
    f+="[y]$(text "$head" '(w-text_w)/2' 120 56),$(text "$lc" "80+(720-text_w)/2" 838 34),"
    f+="$(text "$rc" "880+(960-text_w)/2" 838 34),format=yuv420p"
  fi
  ffmpeg -framerate 30 -i "$work/seq-$l/%06d.ppm" -framerate 30 -i "$work/seq-$r/%06d.ppm" \
    -filter_complex "$f" -r 30 -c:v libx264 -crf 23 -preset slow "$work/$o.mp4"
}
version=$(git describe --tags --always --dirty)
pair 2-same same-orig same-port "The same game" \
  "The original (2000), under Wine" "Shuppatsu, every setting as in the original" 43
pair 3-wide wide-orig wide-port "Widescreen and English" \
  "The original" "Shuppatsu: 16:9, enhanced HUD, English" wide
pair 4-look look-before look-after "Sharper 3D and HUD" \
  "Shuppatsu, original settings" "MSAA, anisotropic, detail textures, upscaled HUD" 43

# card <out> <seconds> <filter text...>
card() {
  local o=$1 s=$2
  shift 2
  local IFS=,
  ffmpeg -f lavfi -i "color=c=$bg:s=1920x1080:r=30:d=$s" -i "$work/logo.png" \
    -filter_complex "[0:v][1:v]overlay=(W-w)/2:250,$*,fade=t=in:d=0.5,fade=t=out:st=$((s - 1)).5:d=0.5,format=yuv420p" \
    -r 30 -c:v libx264 -crf 23 "$work/$o.mp4"
}
nix shell nixpkgs#librsvg -c rsvg-convert -w 960 assets/logo/header-dark.svg -o "$work/logo.png"
card 1-title 5 \
  "$(text 'A new engine for Densha de GO! 2 Kōsoku-hen 3000-bandai (PC, 2000)' '(w-text_w)/2' 560 44)" \
  "$(text 'Bring your own disc. The same replay plays in every clip.' '(w-text_w)/2' 640 32)" \
  "$(text "$version" '(w-text_w)/2' 980 26)"
card 5-end 4 \
  "$(text 'github.com/shuppatsu/shuppatsu' '(w-text_w)/2' 600 48)" \
  "$(text 'Linux, Windows and (experimental) macOS' '(w-text_w)/2' 690 32)" \
  "$(text 'An unofficial fan project, not affiliated with the publishers of the game.' '(w-text_w)/2' 750 28)"

printf "file '%s'\n" 1-title.mp4 2-same.mp4 3-wide.mp4 4-look.mp4 5-end.mp4 >"$work/parts.txt"
ffmpeg -f concat -safe 0 -i "$work/parts.txt" -c copy "$out/shuppatsu-showcase.mp4"
echo "wrote $out/shuppatsu-showcase.mp4 ($version)"
