#!/usr/bin/env bash
# Builds the showcase video for YouTube, out/showcase/shuppatsu-showcase.mp4 (3840x2160, 60 fps,
# about a minute), its thumbnail (shuppatsu-showcase-thumbnail.jpg, 1280x720) and its chapter
# list (shuppatsu-showcase-chapters.txt, for the description). Everything is made again from the
# code and the user's own game data each time, so the video follows the port as it improves.
# The video shows game data: it stays in out/ (gitignored) and is never committed.
#
# Run inside `nix develop`, with the game data found as for `shuppatsu play`
# (SHUPPATSU_DATA_DIR) and, for the original's side, the original installed in the Wine prefix
# as for scripts/run-original.sh, its save at difficulty 1.
#
# Usage: scripts/showcase/make.sh [--reuse-original]
#   --reuse-original   keep the last capture of the original for a scene if it was made from
#                      the same lever script and clock range (a capture takes a few minutes)
#
# Every drive is the README screenshots' (docs/recomplauncher-listing.md, "Screenshots"): power
# notch 5 from tick 200, difficulty 1.
#   opener  full screen, the port with the screenshots' settings at 60 fps, the title over the
#           first shot: stage 11 at sunset, stage 13 at speed through the city, stage 14 over a
#           truss bridge into the city
#   same    stage 15, Tōkaidō Line near Amagasaki: the original beside the port with every
#           setting at the original's value, both at the original's 640x480 and 30 frames a
#           second, enlarged the same way
#   wide    stage 9, Hokuhoku Line at 131 km/h: the original beside the port at 16:9 in
#           English, interpolated to 60 frames a second
#   look    stage 16, Yamanote Line towards Yūrakuchō (the README's before/after moment), full
#           height: a divider sweeps between the original, scaled up, and the port with the
#           screenshots' settings at 4:3 (both at 30 fps, so the halves show the same tick);
#           Tokyo Tower and the far city appear beyond the original's 320 m
#   end     the call to action: download it from the project's GitHub page
#
# How (work files in out/showcase/work/):
#   1. The port drives the inputs headless and renders every tick of a scene (`play --record`;
#      `/2` adds the frame halfway between ticks, for 60 fps with `interpolate`), mixing its
#      sound into a WAV (SHUPPATSU_SOUND_WAV, 1/30 s a tick). The sound is always the port's:
#      the original runs muted, and its sound commands match the port's in the oracle traces.
#      The speech comes as a stem of its own (SHUPPATSU_SOUND_WAV_SPEECH), and the train and
#      the rest are lowered by about 5 dB while a voice speaks, so the announcements and calls
#      carry in the video. The game's own balance puts them a few dB under the motor.
#   2. For the scenes with the original, original.sh drives it with the same levers through
#      the oracle hook (no replay, so no "Auto" mark) and records its screen; align.sh picks
#      its frame for each of the port's ticks by the stage clock, checks that the speeds agree
#      and gives the offset of the original's global tick. The port then renders the scene
#      again with `--global-tick` at the original's value, so the weather and traffic phases
#      match too.
#   3. ffmpeg composes each part (the original's 640x480 frames enlarged 3x with whole pixels,
#      then area-averaged to their panel; a 30 fps side showing each frame twice; captions, the
#      logo in the corner), then joins them with 0.5 s crossfades in one encode to YouTube's
#      recommended settings (H.264 High, 2-frame B, keyframes every 0.5 s, BT.709, AAC 384k).
set -euo pipefail
: "${WINEPREFIX:?run inside nix develop}"
cd "$(dirname "$0")/../.."
# Stay out of the desktop's way: the lowest CPU and I/O priority for this script and everything
# it starts, and ffmpeg on a quarter of the cores (SHOWCASE_THREADS to change it).
renice -n 19 -p $$ >/dev/null
ionice -c 3 -p $$
threads=${SHOWCASE_THREADS:-$((($(nproc) + 3) / 4))}
reuse=0
[[ ${1:-} == --reuse-original ]] && reuse=1

out=out/showcase
work=$out/work
mkdir -p "$work"
font=$PWD/assets/fonts/Mplus2-Medium.otf
difficulty=1
# ffmpeg with the thread cap (the output file is always the last argument).
ffmpeg() {
  local output=${!#}
  env -u LD_LIBRARY_PATH nix shell nixpkgs#ffmpeg-full -c ffmpeg -loglevel error -y \
    -filter_threads "$threads" -filter_complex_threads "$threads" "${@:1:$#-1}" \
    -threads "$threads" "$output"
}

# The README screenshots' drive, for the port (play ticks) and for the hook (ticks from the
# pre-departure wait, which starts 4 drive ticks into the run: autopilot.rs writes both).
printf '0 0 0\n200 5 0\n' >"$work/go.keys"
printf 'from wait\n0 0 0\n196 5 0\n' >"$work/go.hook"
# Every setting at the original's value (docs/settings.md).
original_settings=(--lang ja --hud-layout original --no-msaa --draw-distance original
  --no-wide-visibility --no-far-traffic --no-max-lod --no-even-track-width --no-early-activation
  --no-distance-fade --no-fine-depth --no-wide-weather --no-fog --no-interpolate)
# The README screenshots' settings.
enhanced=(--lang en --hud-layout enhanced --msaa 8 --draw-distance max --hud-upscale
  --anisotropic 16)
# The wipe's enhanced half: at the original's 30 fps (no interpolation), so both halves show
# the same tick on every frame and meet at the divider.
look_after=("${enhanced[@]}" --no-fog --no-interpolate)

echo "== build"
cargo build -q --release -j "$threads" -p shuppatsu
bin=$PWD/target/release/shuppatsu

# record <name> <stage> <ticks> <WxH> <frames a tick> <global tick or -> <flags...>
record() {
  local name=$1 stage=$2 range=$3 size=$4 n=$5 gt=$6
  shift 6
  local last=${range#*-} start=()
  [[ $gt == - ]] || start=(--global-tick "$gt")
  rm -rf "${work:?}/$name"
  SHUPPATSU_SOUND_WAV=$work/$name-rest.wav SHUPPATSU_SOUND_WAV_SPEECH=$work/$name-speech.wav \
    "$bin" play "$stage" --difficulty "$difficulty" \
    --inputs "$work/go.keys" "${start[@]}" --mute --size "$size" "$@" \
    --shot "$((last + 1))":"$work/$name-end.ppm" --record "$range/$n:$work/$name" \
    >"$work/$name.log" 2>&1
  # The rest ducked under the speech (about 5 dB while a voice speaks, back over 0.5 s).
  ffmpeg -i "$work/$name-rest.wav" -i "$work/$name-speech.wav" -filter_complex \
    "[1:a]asplit[sc][sp];[0:a][sc]sidechaincompress=threshold=0.005:ratio=1.25:attack=30:release=500:knee=2[d];[d][sp]amix=inputs=2:normalize=0" \
    -c:a pcm_s16le "$work/$name.wav"
  rm "$work/$name-rest.wav" "$work/$name-speech.wav"
  echo "  $name: $(find "$work/$name" -name '*.ppm' | wc -l) frames"
}

# original <name> <stage> <group> <row> <ticks>: the original's side of a scene, aligned to a
# port recording at 640x480 with the original's settings started at global tick 0 (align.sh
# matches the pictures). Sets `gt` to the global tick the port must start at to match the
# original; the final recordings of the scene show the same ticks.
original() {
  local name=$1 stage=$2 group=$3 row=$4 range=$5
  local clocks key line
  record "$name-probe" "$stage" "$range" 640x480 1 0 "${original_settings[@]}" >/dev/null
  clocks=$(awk -F, 'NR == 2 { a = $2 } END { print a "-" $2 }' "$work/$name-probe/frames.csv")
  key="$(sha256sum <"$work/go.hook" | cut -d' ' -f1):$stage:$clocks"
  if ((reuse)) && [[ -f $work/$name/key && $(cat "$work/$name/key") == "$key" ]]; then
    echo "  reusing the last capture of stage $stage"
  else
    scripts/showcase/original.sh "$work/go.hook" "$difficulty" "$group" "$row" "$clocks" \
      "$work/$name"
    echo "$key" >"$work/$name/key"
  fi
  line=$(scripts/showcase/align.sh "$work/$name" "$work/$name-probe" "$work/$name-aligned" |
    grep '^global_tick_offset=')
  gt=${line#*=}
  echo "  the original's global tick: port + $gt"
  rm -rf "${work:?}/$name-probe"
}

text() { # drawtext of $1 at x $2, y $3, size $4 (x may be an expression); extra options in $5
  # ffmpeg's quoting has no way to put ' inside the quoted text.
  if [[ $1 == *\'* ]]; then echo "text() cannot draw an apostrophe: $1" >&2; exit 1; fi
  local t=${1//\\/\\\\}
  t=${t//:/\\:}
  printf "drawtext=fontfile=%s:text='%s':x=%s:y=%s:fontsize=%s:fontcolor=0xe8ebf0%s" \
    "$font" "$t" "$2" "$3" "$4" "${5:-}"
}
bg=0x14181f
# Parts are high-quality intermediates with plain PCM; the final encode joins them.
part_codec=(-r 60 -c:v libx264 -crf 12 -preset fast -pix_fmt yuv420p -c:a pcm_s16le -ar 48000
  -ac 2)
# fit <W> <H> <how>: scale filter to a panel; pixel = a 640x480 picture (enlarged with whole
# pixels to the panel's width or more, then area-averaged to it), else the port's frames
# (rendered at the panel's size already).
fit() {
  if [[ $3 == pixel ]]; then
    local k=$((($1 + 639) / 640))
    printf 'scale=iw*%d:ih*%d:flags=neighbor,scale=%s:%s:flags=area,setsar=1' "$k" "$k" "$1" "$2"
  else
    printf 'scale=%s:%s:flags=lanczos,setsar=1' "$1" "$2"
  fi
}
# sound <first tick> <seconds>: input options cutting a recording's WAV to a scene
sound() {
  awk -v t="$1" -v s="$2" 'BEGIN { printf "-ss %.4f -t %d", (t - 1) / 30, s }'
}
# Exactly <seconds> long, the last frame held if a 60 fps source ends one frame short.
hold() { printf 'tpad=stop_mode=clone:stop_duration=1'; }

# pair <out> <ticks> <left dir> <left fps> <left: pixel|port> <right dir> <right fps>
#      <right: pixel|port> <wav> <heading> <left caption> <right caption> <layout>
#   layout 43: two 4:3 panels 1872x1404; wide: a 4:3 panel 1584x1188 and a 16:9 one 2112x1188.
#   A side at 30 fps shows each frame twice in the 60 fps result.
pair() {
  local o=$1 range=$2 l=$3 lr=$4 lhow=$5 r=$6 rr=$7 rhow=$8 wav=$9 head=${10} lc=${11}
  local rc=${12} layout=${13} f s
  s=$(((${range#*-} - ${range%-*} + 1) / 30))
  if [[ $layout == 43 ]]; then
    f="[0:v]$(fit 1872 1404 "$lhow")[l];[1:v]$(fit 1872 1404 "$rhow")[r];"
    f+="color=c=$bg:s=3840x2160:r=60[b];[b][l]overlay=32:300:shortest=1[x];[x][r]overlay=1936:300:shortest=1[y];"
    f+="[y]$(text "$head" '(w-text_w)/2' 110 104),$(text "$lc" "32+(1872-text_w)/2" 1740 64),"
    f+="$(text "$rc" "1936+(1872-text_w)/2" 1740 64)[t];"
  else
    f="[0:v]$(fit 1584 1188 "$lhow")[l];[1:v]$(fit 2112 1188 "$rhow")[r];"
    f+="color=c=$bg:s=3840x2160:r=60[b];[b][l]overlay=48:390:shortest=1[x];[x][r]overlay=1680:390:shortest=1[y];"
    f+="[y]$(text "$head" '(w-text_w)/2' 170 104),$(text "$lc" "48+(1584-text_w)/2" 1614 64),"
    f+="$(text "$rc" "1680+(2112-text_w)/2" 1614 64)[t];"
  fi
  f+="[t][3:v]overlay=W-w-64:H-h,format=yuv420p,$(hold)[v];[2:a]apad[a]"
  # shellcheck disable=SC2046 # sound() gives separate options
  ffmpeg -framerate "$lr" -pattern_type glob -i "$work/$l/*.ppm" \
    -framerate "$rr" -pattern_type glob -i "$work/$r/*.ppm" \
    $(sound "${range%-*}" "$s") -i "$work/$wav" -i "$work/logo-small.png" \
    -filter_complex "$f" -map '[v]' -map '[a]' "${part_codec[@]}" -t "$s" "$work/$o.mkv"
}

nix shell nixpkgs#librsvg -c rsvg-convert -w 1920 assets/logo/header-dark.svg -o "$work/logo.png"
# The station-board logo in the scenes' corner: a standing sign, its posts on the frame's bottom.
nix shell nixpkgs#librsvg -c rsvg-convert -w 720 assets/logo/header-dark.svg -o "$work/logo-small.png"

echo "== opener"
opener_shots=("11 450-599" "13 1100-1249" "14 1970-2119")
i=0
for shot in "${opener_shots[@]}"; do
  read -r stage range <<<"$shot"
  record "open$i" "$stage" "$range" 3840x2160 2 - "${enhanced[@]}"
  # shellcheck disable=SC2046
  ffmpeg -framerate 60 -pattern_type glob -i "$work/open$i/*.ppm" \
    $(sound "${range%-*}" 5) -i "$work/open$i.wav" \
    -filter_complex "[0:v]format=yuv420p,$(hold)[v];[1:a]apad[a]" -map '[v]' -map '[a]' \
    "${part_codec[@]}" -t 5 "$work/open$i.mkv"
  rm -rf "${work:?}/open$i"
  i=$((i + 1))
done
# The title over the first shot: a dark band with the logo and the line under it, faded in and
# out (rendered once as a transparent layer).
ffmpeg -f lavfi -i "color=c=black@0:s=3840x2160:r=60,format=rgba" -i "$work/logo.png" \
  -filter_complex "[0:v]drawbox=x=0:y=600:w=iw:h=960:color=black@0.6:t=fill:replace=1[b];[b][1:v]overlay=(W-w)/2:680,$(text 'A new engine for Densha de GO! 2 Kōsoku-hen 3000-bandai' '(w-text_w)/2' 1250 96),$(text 'Plays from your own disc: the Windows or the Dreamcast release' '(w-text_w)/2' 1400 72)" \
  -frames:v 1 "$work/title.png"
ffmpeg -i "$work/open0.mkv" -loop 1 -t 5 -framerate 60 -i "$work/title.png" \
  -filter_complex "[1:v]format=rgba,fade=t=in:st=0.4:d=0.6:alpha=1,fade=t=out:st=3.9:d=0.6:alpha=1[t];[0:v][t]overlay=0:0:shortest=1,format=yuv420p[v]" \
  -map '[v]' -map 0:a "${part_codec[@]}" -t 5 "$work/open0t.mkv"
mv "$work/open0t.mkv" "$work/open0.mkv"
printf "file '%s'\n" open0.mkv open1.mkv open2.mkv >"$work/open.txt"
ffmpeg -f concat -safe 0 -i "$work/open.txt" -c copy "$work/1-open.mkv"

echo "== the same game: Tōkaidō Line (stage 15)"
range=2820-3179 # 12 s around the screenshots' tick 3000
original same-orig 15 3 1 "$range"
# At the original's own 640x480, enlarged as the original is: the same pixels side by side.
record same-port 15 "$range" 640x480 1 "$gt" "${original_settings[@]}"
pair 2-same "$range" same-orig-aligned 30 pixel same-port 30 pixel same-port.wav "The same game" \
  "The original (2000), under Wine" "Shuppatsu, every setting as in the original" 43
rm -rf "${work:?}/same-port"

echo "== widescreen: Hokuhoku Line (stage 9)"
original wide-orig 9 0 3 "$range"
record wide-port 9 "$range" 2112x1188 2 "$gt" "${enhanced[@]}"
pair 3-wide "$range" wide-orig-aligned 30 pixel wide-port 60 port wide-port.wav \
  "Widescreen, English, 60 fps" "The original" \
  "Shuppatsu: 16:9, enhanced HUD, English, interpolated" wide
cp "$work/wide-orig-aligned/000180.ppm" "$work/thumb-orig.ppm" # tick 3000, for the thumbnail
rm -rf "${work:?}/wide-port"

echo "== the wipe: Yamanote Line (stage 16)"
range=870-1229 # 12 s to the README before/after pair's tick 1200 and on
original look-orig 16 2 3 "$range"
record look-after 16 "$range" 2880x2160 1 "$gt" "${look_after[@]}"
# A divider sweeps across the 4:3 picture (once a 6 s cycle): the port on its right. The mask is
# a white plane slid over black, the divider a thin bar at the same place.
wipe_x='W*(0.5-0.38*sin(2*PI*t/6))'
f="[0:v]$(fit 2880 2160 pixel),format=yuv420p[before];[1:v]$(fit 2880 2160 port),format=yuv420p[after];"
f+="color=c=black:s=2880x2160:r=60[m0];color=c=white:s=2880x2160:r=60[m1];"
f+="[m0][m1]overlay=x='$wipe_x':y=0:shortest=1,format=gray[mask];"
f+="[after][mask]alphamerge[am];[before][am]overlay=0:0:shortest=1[w];"
f+="color=c=white:s=6x2160:r=60[bar];[w][bar]overlay=x='$wipe_x-3':y=0:shortest=1[p];"
f+="color=c=$bg:s=3840x2160:r=60[b];[b][p]overlay=480:0:shortest=1,"
# The labels in the bars beside the picture, clear of the game's captions.
left=("The original" "(2000)," "scaled up") right=("Shuppatsu" "far view" "MSAA 8x" "anisotropic 16x")
for i in "${!left[@]}"; do
  f+="$(text "${left[$i]}" '(480-text_w)/2' $((960 + 72 * i)) 50),"
done
for i in "${!right[@]}"; do
  f+="$(text "${right[$i]}" '3360+(480-text_w)/2' $((920 + 72 * i)) 50),"
done
f=${f%,}"[t];"
f+="[2:v]scale=440:-1[lg];[t][lg]overlay=W-w-20:H-h,format=yuv420p,$(hold)[v];[3:a]apad[a]"
# shellcheck disable=SC2046
ffmpeg -framerate 30 -pattern_type glob -i "$work/look-orig-aligned/*.ppm" \
  -framerate 30 -pattern_type glob -i "$work/look-after/*.ppm" -i "$work/logo-small.png" \
  $(sound "${range%-*}" 12) -i "$work/look-after.wav" \
  -filter_complex "$f" -map '[v]' -map '[a]' "${part_codec[@]}" -t 12 "$work/4-look.mkv"
rm -rf "${work:?}/look-after"

echo "== end card"
# The call to action: the GitHub page on a button, what it runs on, which discs.
button="drawbox=x=(iw-1760)/2:y=1150:w=1760:h=190:color=0x1f58aa@1:t=fill"
ffmpeg -f lavfi -i "color=c=$bg:s=3840x2160:r=60:d=8" -i "$work/logo.png" \
  -f lavfi -i "anullsrc=r=48000:cl=stereo" \
  -filter_complex "[0:v][1:v]overlay=(W-w)/2:330,$(text 'Download it free on GitHub' '(w-text_w)/2' 960 120),$button,$(text 'github.com/shuppatsu/shuppatsu' '(w-text_w)/2' 1192 104),$(text 'Windows, Linux and macOS (experimental). Open source.' '(w-text_w)/2' 1450 64),$(text 'Bring your own disc: the Windows or the Dreamcast release.' '(w-text_w)/2' 1550 64),$(text 'An unofficial fan project, not affiliated with the publishers of the game.' '(w-text_w)/2' 1760 48),format=yuv420p[v]" \
  -map '[v]' -map 2:a "${part_codec[@]}" -t 8 "$work/5-end.mkv"

echo "== joining"
# Part lengths in seconds and the crossfade between parts.
parts=(1-open 2-same 3-wide 4-look 5-end)
lengths=(15 12 12 12 8)
names=("Shuppatsu" "The same game" "Widescreen, English, 60 fps" "Farther, sharper 3D")
xf=0.5
inputs=() f="" at=0 vlast="[0:v]" alast="[0:a]"
for i in "${!parts[@]}"; do inputs+=(-i "$work/${parts[$i]}.mkv"); done
for ((i = 1; i < ${#parts[@]}; i++)); do
  at=$(awk -v a="$at" -v l="${lengths[$((i - 1))]}" -v x="$xf" 'BEGIN { print a + l - x }')
  f+="${vlast}[$i:v]xfade=transition=fade:duration=$xf:offset=${at}[v$i];"
  f+="${alast}[$i:a]acrossfade=d=${xf}[a$i];"
  vlast="[v$i]" alast="[a$i]"
done
# Tagged BT.709 limited range in the stream itself (YouTube's recommendation).
f+="${vlast}setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv[vout];"
# The sound fades in over the first second.
f+="${alast}afade=t=in:d=1[aout]"
version=$(git describe --tags --always --dirty)
# At most 68 Mbit/s, the top of YouTube's recommended range for 2160p at 60 fps.
ffmpeg "${inputs[@]}" -filter_complex "$f" -map '[vout]' -map '[aout]' \
  -r 60 -c:v libx264 -profile:v high -preset medium -crf 18 -maxrate 68M -bufsize 136M \
  -g 30 -bf 2 -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 \
  -color_range tv \
  -c:a aac -b:a 384k -ar 48000 -ac 2 -movflags +faststart \
  -metadata comment="Shuppatsu $version" "$out/shuppatsu-showcase.mp4"

# Chapters for the description (YouTube wants 0:00 first and at least 10 s each; the end card
# stays in the last chapter).
{
  echo "Shuppatsu $version"
  ch=0
  for i in "${!names[@]}"; do
    printf '%d:%02d %s\n' $((${ch%.*} / 60)) $((${ch%.*} % 60)) "${names[$i]}"
    ch=$(awk -v a="$ch" -v l="${lengths[$i]}" -v x="$xf" 'BEGIN { print a + l - x }')
  done
} >"$out/shuppatsu-showcase-chapters.txt"

echo "== thumbnail"
# The port's Hokuhoku shot at tick 3000 full bleed, the original's same tick inset, the logo.
"$bin" play 9 --difficulty "$difficulty" --inputs "$work/go.keys" --mute --size 3840x2160 \
  "${enhanced[@]}" --shot 3000:"$work/thumb-port.ppm" >/dev/null 2>&1
ffmpeg -i "$work/thumb-port.ppm" -i "$work/thumb-orig.ppm" -i "$work/logo.png" \
  -filter_complex "[0:v]scale=1280:720:flags=area[p];[1:v]scale=iw*3:ih*3:flags=neighbor,scale=448:336:flags=area,pad=460:348:6:6:white[o];[2:v]scale=520:-1[l];[p][o]overlay=36:H-h-36[x];[x][l]overlay=W-w-36:H-h-40,$(text 'Original (2000)' 46 280 34 ':box=1:boxcolor=black@0.6:boxborderw=10'),$(text '4K  60 fps  English' 'w-text_w-40' 210 56 ':box=1:boxcolor=black@0.6:boxborderw=16')" \
  -frames:v 1 -q:v 2 "$out/shuppatsu-showcase-thumbnail.jpg"

echo "wrote $out/shuppatsu-showcase.mp4, -thumbnail.jpg and -chapters.txt ($version)"
cat "$out/shuppatsu-showcase-chapters.txt"
