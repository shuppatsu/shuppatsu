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
#           first shot, each shot's line and train in a caption: stage 11 at sunset, stage 13 at
#           speed through the city, stage 14 from a signal call over a truss bridge into the city
#   same    stage 15, Tōkaidō Line near Amagasaki: the original beside the port with every
#           setting at the original's value, both at the original's 640x480 and 30 frames a
#           second, enlarged the same way
#   wide    stage 9, Hokuhoku Line at 131 km/h: the original beside the port at 16:9 in
#           English, interpolated to 60 frames a second; then the same run on at 21:9, full
#           width
#   menus   the port's menus in English: the main menu, the line select, the train select (the
#           menu music left out, so none of the video's sound is the game's music)
#   look    stage 16, Yamanote Line towards Yūrakuchō (the README's before/after moment), full
#           height: a divider sweeps between the original, scaled up, and the port with the
#           screenshots' settings at 4:3 (both at 30 fps, so the halves show the same tick);
#           Tokyo Tower and the far city appear beyond the original's 320 m
#   more    a card with what the video cannot show: window shapes, refresh rates, controllers
#   end     the call to action: download it from the project's GitHub page
#
# How (work files in out/showcase/work/):
#   1. The port drives the inputs headless and renders every tick of a scene (`play --record`;
#      `/2` adds the frame halfway between ticks, for 60 fps with `interpolate`), mixing its
#      sound into a WAV (SHUPPATSU_SOUND_WAV, 1/30 s a tick). The sound is always the port's:
#      the original runs muted, and its sound commands match the port's in the oracle traces.
#      The scenes' sound has `voice_ducking` on (the rest 5 dB lower while a voice speaks), so
#      the announcements and calls carry; the original's balance puts them a few dB under the
#      motor. Not in "the same game", whose port side has every setting at the original's.
#   2. For the scenes with the original, original.sh drives it with the same levers through
#      the oracle hook (no replay, so no "Auto" mark) and records its screen; align.sh picks
#      its frame for each of the port's ticks by the stage clock, checks that the speeds agree
#      and gives the offset of the original's global tick. The port then renders the scene
#      again with `--global-tick` at the original's value, so the weather and traffic phases
#      match too.
#   3. ffmpeg composes each part (the original's 640x480 frames enlarged 3x with whole pixels,
#      then area-averaged to their panel; a 30 fps side showing each frame twice; captions, the
#      logo in the corner), then joins them with 0.5 s crossfades in one encode to YouTube's
#      recommended settings (H.264 High, 2-frame B, keyframes every 0.5 s, BT.709, AAC 384k),
#      the sound measured first and brought to YouTube's loudness (-14 LUFS, peaks at most
#      -1 dBTP) in the encode.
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
  --no-distance-fade --no-fine-depth --no-wide-weather --no-fog --no-interpolate
  --no-voice-ducking)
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
  SHUPPATSU_SOUND_WAV=$work/$name.wav "$bin" play "$stage" --difficulty "$difficulty" \
    --inputs "$work/go.keys" "${start[@]}" --mute --size "$size" --voice-ducking "$@" \
    --shot "$((last + 1))":"$work/$name-end.ppm" --record "$range/$n:$work/$name" \
    >"$work/$name.log" 2>&1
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
# caption <text> <in> <out>: the text in a dark box at the bottom centre, clear of the HUD's
# speedometer and distance, fading in from <in> s and out from <out> s.
caption() {
  local a="if(lt(t,$2),0,if(lt(t,$2+0.4),(t-$2)/0.4,if(lt(t,$3),1,if(lt(t,$3+0.5),($3+0.5-t)/0.5,0))))"
  text "$1" '(w-text_w)/2' 1990 72 ":box=1:boxcolor=black@0.75:boxborderw=28:alpha='$a'"
}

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
# Whole seconds each. The third starts in the station announcement's last phrase, just before
# the signal call: speech runs on from tick 1518 to the Tsukamoto call at 1922, and a cut in
# a gap would show a subtitle whose voice was cut off.
opener_shots=("11 450-599" "13 1100-1249" "14 1850-2119")
opener_names=("Keihin-Tōhoku Line, 209 series" "Tōkaidō Line, 207 series"
  "Tōkaidō Line, 221 series")
opener_len=0
i=0
for shot in "${opener_shots[@]}"; do
  read -r stage range <<<"$shot"
  len=$(((${range#*-} - ${range%-*} + 1) / 30))
  opener_len=$((opener_len + len))
  record "open$i" "$stage" "$range" 3840x2160 2 - "${enhanced[@]}"
  # The line and train for 3.5 s from the shot's start (on the first, once the title is up).
  cin=0.3
  ((i == 0)) && cin=1.2
  cout=$(awk -v c="$cin" 'BEGIN { print c + 3.5 }')
  # shellcheck disable=SC2046
  ffmpeg -framerate 60 -pattern_type glob -i "$work/open$i/*.ppm" \
    $(sound "${range%-*}" "$len") -i "$work/open$i.wav" \
    -filter_complex "[0:v]$(caption "${opener_names[$i]}" "$cin" "$cout"),format=yuv420p,$(hold)[v];[1:a]apad[a]" \
    -map '[v]' -map '[a]' "${part_codec[@]}" -t "$len" "$work/open$i.mkv"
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

echo "== ultrawide: the same run on at 21:9"
# 3180 on: no subtitle is up at the cut; the limit and station calls start 0.7 s in.
range=3180-3359
record ultra 9 "$range" 3840x1646 2 "$gt" "${enhanced[@]}"
# shellcheck disable=SC2046
ffmpeg -framerate 60 -pattern_type glob -i "$work/ultra/*.ppm" \
  $(sound "${range%-*}" 6) -i "$work/ultra.wav" -i "$work/logo-small.png" \
  -filter_complex "[0:v]pad=3840:2160:0:257:color=$bg,$(text '21:9 ultrawide: the view widens, nothing is cut off' '(w-text_w)/2' 80 96)[t];[2:v]scale=400:-1[lg];[t][lg]overlay=W-w-64:H-h,format=yuv420p,$(hold)[v];[1:a]apad[a]" \
  -map '[v]' -map '[a]' "${part_codec[@]}" -t 6 "$work/3-ultra.mkv"
rm -rf "${work:?}/ultra"

echo "== menus in English"
# The whole game from start-up (app ticks): past the logos and the title, Arcade Mode, two
# lines down to the Kantō lines, a train, down the trains. Recorded from the main menu; the
# menu music is left out of the sound (only the menus' effects), and the 4:3 menus are drawn
# at the frame's height with labels beside them.
printf 'key 330 enter\nkey 400 enter\nkey 460 enter\nkey 520 down\nkey 560 down\nkey 600 enter\nkey 650 down\nkey 680 down\nkey 710 down\nkey 740 down\n' \
  >"$work/menus.keys"
range=430-759
rm -rf "${work:?}/menus"
SHUPPATSU_SOUND_WAV=$work/menus.wav SHUPPATSU_SOUND_WAV_NO_MUSIC=1 "$bin" --lang en \
  --inputs "$work/menus.keys" --mute --size 2880x2160 --record "$range:$work/menus" \
  --shot "$((${range#*-} + 1))":"$work/menus-end.ppm" >"$work/menus.log" 2>&1
f="[0:v]format=yuv420p[m];color=c=$bg:s=3840x2160:r=60[b];[b][m]overlay=480:0:shortest=1,"
left=("Menus" "in English") right=("translated" "from the" "Japanese")
for i in "${!left[@]}"; do
  f+="$(text "${left[$i]}" '(480-text_w)/2' $((1000 + 72 * i)) 50),"
done
for i in "${!right[@]}"; do
  f+="$(text "${right[$i]}" '3360+(480-text_w)/2' $((960 + 72 * i)) 50),"
done
f=${f%,}"[t];[2:v]scale=440:-1[lg];[t][lg]overlay=W-w-20:H-h,format=yuv420p,$(hold)[v];[1:a]apad[a]"
# shellcheck disable=SC2046
ffmpeg -framerate 30 -pattern_type glob -i "$work/menus/*.ppm" \
  $(sound "${range%-*}" 11) -i "$work/menus.wav" -i "$work/logo-small.png" \
  -filter_complex "$f" -map '[v]' -map '[a]' "${part_codec[@]}" -t 11 "$work/3-menus.mkv"
rm -rf "${work:?}/menus"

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
# The sound fades out over the last second: the cards after it are silent.
f+="[2:v]scale=440:-1[lg];[t][lg]overlay=W-w-20:H-h,format=yuv420p,$(hold)[v];[3:a]apad,afade=t=out:st=11:d=1[a]"
# shellcheck disable=SC2046
ffmpeg -framerate 30 -pattern_type glob -i "$work/look-orig-aligned/*.ppm" \
  -framerate 30 -pattern_type glob -i "$work/look-after/*.ppm" -i "$work/logo-small.png" \
  $(sound "${range%-*}" 12) -i "$work/look-after.wav" \
  -filter_complex "$f" -map '[v]' -map '[a]' "${part_codec[@]}" -t 12 "$work/4-look.mkv"
rm -rf "${work:?}/look-after"

echo "== more"
# What the video cannot show, before the call to action (silent, as the end card).
more=("Any window shape from 4:3 to 21:9: a wider view, never stretched"
  "Smooth at 120 Hz and up: the 30 Hz game drawn in between"
  "Menus, text and subtitles in English for every spoken line"
  "Keyboard, gamepads and Densha de GO! controllers"
  "Physics, signals and scoring measured against the original")
f="[0:v]$(text 'Also in Shuppatsu' '(w-text_w)/2' 380 120),"
for i in "${!more[@]}"; do
  f+="$(text "${more[$i]}" '(w-text_w)/2' $((720 + 230 * i)) 80),"
done
f=${f%,}"[t];[1:v]scale=440:-1[lg];[t][lg]overlay=W-w-20:H-h,format=yuv420p[v]"
ffmpeg -f lavfi -i "color=c=$bg:s=3840x2160:r=60:d=6" -i "$work/logo-small.png" \
  -f lavfi -i "anullsrc=r=48000:cl=stereo" \
  -filter_complex "$f" -map '[v]' -map 2:a "${part_codec[@]}" -t 6 "$work/5-more.mkv"

echo "== end card"
# The call to action: the GitHub page on a button, what it runs on, which discs.
button="drawbox=x=(iw-1760)/2:y=1150:w=1760:h=190:color=0x1f58aa@1:t=fill"
ffmpeg -f lavfi -i "color=c=$bg:s=3840x2160:r=60:d=8" -i "$work/logo.png" \
  -f lavfi -i "anullsrc=r=48000:cl=stereo" \
  -filter_complex "[0:v][1:v]overlay=(W-w)/2:330,$(text 'Download it free on GitHub' '(w-text_w)/2' 960 120),$button,$(text 'github.com/shuppatsu/shuppatsu' '(w-text_w)/2' 1192 104),$(text 'Windows, Linux and macOS (experimental). Open source.' '(w-text_w)/2' 1450 64),$(text 'Bring your own disc: the Windows or the Dreamcast release.' '(w-text_w)/2' 1550 64),$(text 'An unofficial fan project, not affiliated with the publishers of the game.' '(w-text_w)/2' 1760 48),format=yuv420p[v]" \
  -map '[v]' -map 2:a "${part_codec[@]}" -t 8 "$work/6-end.mkv"

echo "== joining"
# The parts, their lengths in seconds and the crossfade between parts.
parts=(1-open 2-same 3-wide 3-ultra 3-menus 4-look 5-more 6-end)
lengths=("$opener_len" 12 12 6 11 12 6 8)
xf=0.5
# Chapters: the part each starts with (YouTube wants 0:00 first and at least 10 s each; the
# cards stay in the last chapter).
chapter_parts=(0 1 2 4 5)
names=("Shuppatsu" "The same game" "Widescreen and ultrawide, English, 60 fps"
  "Menus in English" "Farther, sharper 3D")
# Joined piece by piece, so no step holds more than two parts: one graph crossfading all of
# them keeps every later part's 4K frames queued until its turn and runs out of memory. Each
# part is cut to what lies between its crossfades, each crossfade made on its own from the
# end of one part and the start of the next, and the pieces concatenated in order.
n=${#parts[@]} starts=(0) pieces=()
for ((i = 0; i < n; i++)); do
  p=$work/${parts[$i]}.mkv len=${lengths[$i]}
  if ((i > 0)); then
    starts+=("$(awk -v a="${starts[$((i - 1))]}" -v l="${lengths[$((i - 1))]}" -v x="$xf" 'BEGIN { print a + l - x }')")
    q=$work/${parts[$((i - 1))]}.mkv
    ffmpeg -ss "$(awk -v l="${lengths[$((i - 1))]}" -v x="$xf" 'BEGIN { print l - x }')" -i "$q" \
      -t "$xf" -i "$p" \
      -filter_complex "[0:v][1:v]xfade=transition=fade:duration=$xf:offset=0[v];[0:a][1:a]acrossfade=d=${xf}[a]" \
      -map '[v]' -map '[a]' "${part_codec[@]}" -t "$xf" "$work/join-x$i.mkv"
    pieces+=("join-x$i.mkv")
  fi
  from=0 to=$len
  ((i > 0)) && from=$xf
  ((i < n - 1)) && to=$(awk -v l="$len" -v x="$xf" 'BEGIN { print l - x }')
  ffmpeg -ss "$from" -i "$p" -t "$(awk -v a="$from" -v b="$to" 'BEGIN { print b - a }')" \
    "${part_codec[@]}" "$work/join-b$i.mkv"
  pieces+=("join-b$i.mkv")
done
printf "file '%s'\n" "${pieces[@]}" >"$work/join.txt"
joined=(-f concat -safe 0 -i "$work/join.txt")
# The sound fades in over the first second.
fa="[0:a]afade=t=in:d=1"
# YouTube plays everything at about -14 LUFS but turns quiet videos up no further: measure the
# joined sound, then bring it there in one linear step (loudnorm's two passes), true peaks at
# most -1 dBTP.
measured=$(env -u LD_LIBRARY_PATH nix shell nixpkgs#ffmpeg-full -c ffmpeg -hide_banner -nostats \
  "${joined[@]}" -filter_complex "$fa,loudnorm=I=-14:TP=-1:LRA=11:print_format=json[aout]" \
  -map '[aout]' -f null - 2>&1 | sed -n '/^{/,/^}/p')
m() { sed -n "s/.*\"$1\" : \"\([^\"]*\)\".*/\1/p" <<<"$measured"; }
echo "  sound: $(m input_i) LUFS, true peak $(m input_tp) dBTP"
loud="loudnorm=I=-14:TP=-1:LRA=11:measured_I=$(m input_i):measured_TP=$(m input_tp)"
loud+=":measured_LRA=$(m input_lra):measured_thresh=$(m input_thresh):offset=$(m target_offset)"
loud+=":linear=true,aresample=48000"
# Tagged BT.709 limited range in the stream itself (YouTube's recommendation).
f="[0:v]setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv[vout];"
f+="${fa},${loud}[aout]"
version=$(git describe --tags --always --dirty)
# At most 68 Mbit/s, the top of YouTube's recommended range for 2160p at 60 fps.
ffmpeg "${joined[@]}" -filter_complex "$f" -map '[vout]' -map '[aout]' \
  -r 60 -c:v libx264 -profile:v high -preset medium -crf 18 -maxrate 68M -bufsize 136M \
  -g 30 -bf 2 -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 \
  -color_range tv \
  -c:a aac -b:a 384k -ar 48000 -ac 2 -movflags +faststart \
  -metadata comment="Shuppatsu $version" "$out/shuppatsu-showcase.mp4"
rm -f "$work"/join-*.mkv

# Chapters for the description.
{
  echo "Shuppatsu $version"
  for i in "${!names[@]}"; do
    ch=${starts[${chapter_parts[$i]}]}
    printf '%d:%02d %s\n' $((${ch%.*} / 60)) $((${ch%.*} % 60)) "${names[$i]}"
  done
} >"$out/shuppatsu-showcase-chapters.txt"

echo "== thumbnail"
# The port's Hokuhoku shot at tick 3000 full bleed, the original's same tick inset, the logo
# raised clear of the bottom-right corner, where YouTube puts the video's length.
"$bin" play 9 --difficulty "$difficulty" --inputs "$work/go.keys" --mute --size 3840x2160 \
  "${enhanced[@]}" --shot 3000:"$work/thumb-port.ppm" >/dev/null 2>&1
ffmpeg -i "$work/thumb-port.ppm" -i "$work/thumb-orig.ppm" -i "$work/logo.png" \
  -filter_complex "[0:v]scale=1280:720:flags=area[p];[1:v]scale=iw*3:ih*3:flags=neighbor,scale=448:336:flags=area,pad=460:348:6:6:white[o];[2:v]scale=520:-1[l];[p][o]overlay=36:H-h-36[x];[x][l]overlay=W-w-36:H-h-120,$(text 'Original (2000)' 46 280 34 ':box=1:boxcolor=black@0.6:boxborderw=10'),$(text '4K  60 fps  English' 'w-text_w-40' 210 56 ':box=1:boxcolor=black@0.6:boxborderw=16')" \
  -frames:v 1 -q:v 2 "$out/shuppatsu-showcase-thumbnail.jpg"

echo "wrote $out/shuppatsu-showcase.mp4, -thumbnail.jpg and -chapters.txt ($version)"
cat "$out/shuppatsu-showcase-chapters.txt"
