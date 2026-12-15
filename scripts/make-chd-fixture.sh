#!/usr/bin/env bash
# Rebuilds the CHDs the chd module's unit tests read (crates/shuppatsu-formats/tests/fixtures/),
# made only from generated content (no game data). tiny.chd is a CD of two tracks:
#   track 1  MODE1/2048: an ISO 9660 filesystem (volume SHUPPATSU_TEST) holding HELLO.TXT,
#            2000 lines "Shuppatsu CHD fixture line <i>: <i*i % 9973>"
#   track 2  AUDIO: one second of stereo 16-bit sines and a sweep
# chdman picks a codec per hunk; tiny.chd has cdlz and cdfl hunks, which the test asserts, so a
# rebuild that loses one fails loudly. chdman never picks cdzl for it, so tiny-cdzl.chd is the
# data track alone with cdzl as the only codec.
#
# Usage: scripts/make-chd-fixture.sh   (chdman, xorriso and python3 from nixpkgs)
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
for tool in chdman xorriso python3; do
  if ! command -v "$tool" >/dev/null; then
    exec nix shell nixpkgs#mame-tools nixpkgs#xorriso nixpkgs#python3 -c "${BASH_SOURCE[0]}" "$@"
  fi
done
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
mkdir root
python3 -I - <<'PY'
import math, struct
open('root/HELLO.TXT', 'w').write(
    ''.join(f"Shuppatsu CHD fixture line {i}: {i*i % 9973}\n" for i in range(2000)))
out = bytearray()
for i in range(44100):
    t = i / 44100
    l = int(12000 * math.sin(2 * math.pi * 440 * t) + 3000 * math.sin(2 * math.pi * (200 + 300 * t) * t))
    r = int(10000 * math.sin(2 * math.pi * 660 * t + 1))
    out += struct.pack('<hh', l, r)
open('audio.bin', 'wb').write(out)
PY
xorriso -as mkisofs -quiet -V SHUPPATSU_TEST -o data.iso root
printf 'FILE "data.iso" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\nFILE "audio.bin" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n' >tiny.cue
printf 'FILE "data.iso" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n' >data.cue
chdman createcd -i tiny.cue -o tiny.chd >/dev/null
chdman createcd -c cdzl -i data.cue -o tiny-cdzl.chd >/dev/null
out="$root/crates/shuppatsu-formats/tests/fixtures"
cp tiny.chd tiny-cdzl.chd "$out/"
ls -l "$out"
