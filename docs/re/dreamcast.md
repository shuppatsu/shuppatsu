# The Dreamcast release as a data source

The Dreamcast release of the 3000-bandai edition (Taito, GD-ROM, product T-1102M, V1.001, built
1999-12-12 by its boot header, released in January 2000, region J) is a **Windows CE build of the
same game**: `DENGO3K.EXE` is an SH-4 PE (machine 0x1a6, subsystem 9 = Windows CE, image base
0x10000) with the CE system DLLs beside it. Its data files mostly keep the PC names and layouts. The goal is that a player who owns only
the Dreamcast disc can play: the import converts that disc once into the PC layout the port
reads, so nothing after the import knows which disc the data came from.

Status: **done** (2026-12-16). The import reads the disc as a `.cue`/`.bin`, `.gdi` or `.chd`
or as a folder (§1, §9) and converts it into the PC layout; the game is played through on it
(§17). Audio (§6), the movie (§7), the front end and HUD (§3.5, §10–§16) and the PC-only values
(§8) are done. Checked on the v0.1.0-rc.5 release builds: the Linux AppImage and the Windows
build under Wine import the `.chd` identically to the redump `.cue`, the Windows one through
`recomplauncher.json`'s own setup command. Nothing is open; the session notes in §10 keep the
history.

Addresses: PC VAs as everywhere in docs/re; Dreamcast VAs are below 0x500000 and say "DC".

## 1. The disc — confirmed

A GD-ROM: a low-density area (track 1, data: a "this is a Dreamcast disc" ISO with three text
files; track 2, audio warning) and the high-density area from disc sector **45000** (track 3,
data, Mode 1/2352). The game's ISO 9660 filesystem (volume `DENGO3K_DREAMCAST`, 130 files, 8.3
names) is on track 3, and its directory records give **absolute** disc sectors, so a reader of
the track file subtracts 45000. Track 3 starts with the system area (`IP.BIN`, "SEGA
SEGAKATANA"), which is how `disc::Track::detect` recognises the base.

- Redump cue sheets mark the area with `REM HIGH-DENSITY AREA`; `disc::parse_cue` takes the
  first data track after it. `.gdi` sheets give each track's start sector; `disc::parse_gdi`
  takes the first data track at or after 45000.
- Evidence: `DENGO3K.EXE` read through `disc` from the redump `.cue` is byte-identical to the
  file 7-Zip extracts from a cooked image of track 3; unit tests in `disc.rs`.
- Copy protection: none on the files. The GD-ROM format itself is the console's protection; a
  dump of it is read as plain sectors, nothing is bypassed.
- CHD images (v5, `cdlz`/`cdzl`/`cdfl`) are read directly with the port's own decoders
  (`chd`, `lzma`, `flac`; docs/re/disc-import.md, "CHD").

## 2. The files against the PC release — confirmed (hash and byte comparisons)

| Dreamcast | PC | Relation |
|---|---|---|
| `*.COM` (19 routes), `PARTS*.ROM` (15) | same names | **Identical** apart from zero padding to a multiple of 32 bytes |
| `TEX*.ROM` (15) | same | same header and rectangle table; pages are PowerVR textures (§4) |
| `TBL.ROM`, `CG1.ROM`, `CG2.ROM` | `tbl.rom`, `cg.rom` | 2D sprites split by colour model (§5) |
| `BGM.ROM`, `EFFECT.ROM`, `EFFECT1.ROM`, `EFFECT2.ROM` | `bgm.rom`, `effect.rom` | same ROM2 containers, ADPCM instead of PCM (§6) |
| `LOVE_DC_F.SFD` | `komachi.dat` | the intro movie, Sofdec (ADX audio) instead of MPEG-1 PS (§7) |
| `DENGO3K.EXE` | `BIN/dengo3k.exe` | SH-4 instead of x86; the data sections hold the same tables (§3) |
| `*.RIL`, `RAIL.ROM` | — | compressed copies of the routes (each `RIL` starts with its `COM`'s size); not needed |
| `CG.ROM`, `VQ_CG.ROM`, `VQ_TBL.ROM`, `PAL.DAT` | — | not named by the exe: leftovers |
| `EFFECT.LST`, `SPRITE.LST`, `TBL.OUT` | — | leftover build files: C source lines naming table entries (`OBJ200`, …) |
| `0WINCEOS.BIN`, `NK.BIN`, `WINCE/*.DLL` | — | the Windows CE system |

## 3. The map between the releases (`data-manifest/dreamcast-map.txt`)

The conversion needs facts that only a comparison of both releases shows: which PC sprite each
Dreamcast sprite is, and where each PC exe table sits in the Dreamcast exe. A player has only
one disc, so the comparison is made once by `shuppatsu-tools dreamcast map <pc-install>
<dc-files>` and its result committed as a map of ids and addresses
(`shuppatsu_formats::dreamcast::map`).

### 3.1 Sprites — confirmed

The Dreamcast `tbl.rom` has 1252 tilemaps against the PC's 1365, in the same order with gaps.
The tool aligns both lists (banded dynamic programme over same-size pairs, scored by content):
**1235 PC sprites have a Dreamcast counterpart**; 926 of them are palette sprites whose pixels
are identical, the direct-colour ones agree on their transparency mask to 98–99.9 %. 130 PC
sprites have none (PC-only screens: controller calibration, replay, …); 13 Dreamcast sprites
have no PC counterpart and are appended after the PC's ids. The converted `tbl.rom` uses the PC
ids, so the port's code and the exe's tables address it unchanged.

### 3.2 Palettes of direct-colour sprites — likely

The PC draws every sprite through a 256-colour palette chosen per draw (hud.md §1.1). The
Dreamcast's direct-colour sprites (§5) are converted back to palette indices: when one of the
PC's palettes reproduces the sprite (mean error under 20 per pixel, summed over R, G, B) and
the Dreamcast exe holds the same palette at the mapped address, the sprite is re-indexed into
it, which recovers the PC's indices and keeps the original's palette fades and animations
working on it. Of 295 direct-colour sprites, 116 fit that way. The others (portraits and
pictures drawn with palettes the PC builds at run time) get a palette of their own.

### 3.3 The exe's data — likely

The engine reads about 180 KB of the PC exe's `.rdata`/`.data` (traced with the data tests and
headless game runs). The tool maps every word of those sections into the Dreamcast exe:
unique 12-byte anchors grown into segments while the words keep matching (equal, both
pointers, or sprite ids related by §3.1), then pointer pairs as new seeds both ways (a pointer
table has no anchors of its own), then gaps between segments of the same offset filled. Objects
may sit in another order on the Dreamcast, so segments need not ascend. Result: 0x33c64 bytes
mapped in 412 segments, with 1074 pointer fields and 854 sprite-id fields to translate.

What does not map, by feature (from the trace):

- the front end's and menus' tables (0x463d78–0x465480, 0x466fa0–0x467680): the Dreamcast's
  menus differ;
- PC-only values: display modes (0x48c1e0), gamepad thresholds (0x48c434), palettes 25 and 26
  (0x48b290);
- smaller tables in 0x4726f0–0x47cbec, 0x484e30, 0x48bbb0.

### 3.4 The image the import builds — likely

`dreamcast::exe::synthesize` writes a PE image with the PC's `.rdata` and `.data` at the PC's
addresses, filled through the map: segments copied, pointer fields translated to PC addresses,
sprite-id fields to PC ids. Beside them it carries the Dreamcast exe's own data sections at their
Dreamcast addresses (below 0x100000), so a pointer the map can't translate (into data the PC
doesn't have, such as the Dreamcast's own strings) still leads to that data. The section
`.shpdc` marks the image; it holds no code.

Constants: the PC keeps the compiler's float and double constants in one pool in `.rdata`
(0x45941c–0x459570); the SH-4 compiler keeps them in each function's literal pool in `.text`, so
they have no data counterpart. Where the port reads such a constant and every word of it occurs
in the Dreamcast's code, the map carries it as a `const` record (31 records, 220 bytes: small
verified constants with their source address, CLAUDE.md rule 4). The port's reads come from the
`exe-trace` feature of `shuppatsu-formats` (`SHUPPATSU_EXE_TRACE=<file>`), run over the data
tests and headless game runs, and are passed to the tool as `--reads`.

Check: the data tests run against the PC data files with this image in place of the PC exe.
Every test of `shuppatsu-engine` passes (rule tables, every stage driven to its end by the
scripted driver, the attract demos). The failures were all in the front end and the HUD (§3.5), since fixed (§10–§16).

### 3.5 The front end and the HUD — done (§10–§16)

**Slot layouts — likely.** The PC keeps slot layouts as rows of four placements, one per
resolution mode (40 bytes, `hud::parse_slot_layout`); the Dreamcast has one mode (640×480) and
10-byte rows. The tool aligns each PC table with every Dreamcast table of rows ended by x = −1
by its (layer, palette, slot) sequence and keeps the longest alignment, then the one with the
most rows at the PC's 640×480 coordinates. `layout` records map each PC row to a Dreamcast row,
or mark it PC-only (placed off the canvas: slots 131–134, the replay indicator and its
neighbours in the HUD table). All four PC tables map: the lever layout (0x463fb0 ← DC 0xae1d4,
every row at the PC's place), the two result layouts (0x464298 ← 0xae3cc, 0x4646a8 ← 0xae4d0)
and the HUD (0x464c18 ← 0xae734, 42 of 46 rows).

The Dreamcast has two HUD tables with the same slots (0xae734, 0xae8e4); the HUD set-up DC
0x3cb00 takes 0xae8e4 when the word at DC 0x491920 is 0, else 0xae734. 0xae734 keeps the PC's
y for every row (x moves 24 px right); 0xae8e4 is 16 px lower, probably the TV-safe variant.
The port takes 0xae734. **guess** for what the flag means.

**Function pairs — confirmed (method).** Tables that differ in every word (sprite-id lists,
whose ids the remap shifts) have no anchors. With `--functions` the tool pairs each PC function
with the Dreamcast function that reads the most of the same (mapped) data, and tries the
unmapped tables one reads against those the other reads (25 tables, among them the departure
board's id lists 0x466fa0… ← DC 0xb02ec…).

**Still unmapped** (traced reads): the PC's dialog system (exit, quit and retry dialogs, title
items: 0x47c778–0x47c848, drawn by 0x42b530–0x42bb90 with frame sprite 0x513) has no Dreamcast
counterpart at all — no function pairs with it and its sprites are PC-only; per-resolution
arrays (origins 0x463d78, prompt and character positions 0x466ec8, 0x466f48, 0x467680, screen
sizes 0x48c1e0), which the Dreamcast keeps as one value or a code constant; and individual
tables of the ending credits (0x457a98…), coupling HUD (0x458fd0), attract posters (0x4578a0),
menus (0x46425c, 0x48766c) and others.

### 3.6 Values in x86 code — done (`stack` records §10, PC values §8)

Some tables are read from the PC exe's code (stack immediates, `code::stack_table`; the
departure HUD; rumble and gamepad tuning). The Dreamcast's SH-4 code keeps its constants in
literal pools instead, so each of these needs its own Dreamcast source or a documented default.

## 4. Textures (`TEX*.ROM`) — confirmed

The PC file's header and rectangle table, byte for byte except in `TEXR3.ROM`; then one `PVRT`
chunk per page (`shuppatsu_formats::pvr`): ARGB1555 or RGB565, twiddled (16² and 32² pages,
lossless) or VQ (64² and up, lossy). Rows are in the PC's order. Every page has the PC page's
size except `TEXR3.ROM` page 0: 1024² (ARGB1555, VQ) where the PC's is 512², with the tiles
repacked and the 48 rectangles of that page rewritten to match (rectangles are in 1/256 of the
page, so each tile keeps the PC's pixel size: rect 200 is (0, 64, 64×64) on the PC's page and
(0, 16, 32×32) on the Dreamcast's). The other pages decode to within VQ noise of the PC's (mean
error under 10 per texel over R+G+B).

`dreamcast::tex::convert` writes the PC format with the Dreamcast's tables and page sizes:

- RGB565 pages: `0x0000` is the PC's colour key on every page, but a 565 page has no
  transparency on the Dreamcast, so such texels become `0x0020` (opaque black). Needed: the
  VQ pages decode dark blocks to `0x0000`, and some twiddled ones hold black; 441 pages had
  949 k texels keyed that way (station roofs and platform skirts showed the sky). No PC page
  that the Dreamcast stores as 565 uses the key.
- ARGB1555 pages: alpha 0 → the key `0x0000`, opaque black → `0x0020`. The key agrees with the
  PC's on 94 % of the PC's keyed texels (VQ blocks at the edges of keyed areas).
- The 1024² page keeps its size (the renderer takes any page size).

Checked 2026-12-03 by rendering every route every 1.5 km from the PC data and from an import
(`shuppatsu shot`, 1215 frame pairs): mean RMSE 0.032, the largest 0.078 (VQ noise in trees
and boards). The speed boards of `TEXR3.ROM` look rough (brown oranges, red specks in the
digits) in the Dreamcast's own texels, so on the Dreamcast too.

## 5. 2D sprites — confirmed (loader DC 0x1d644)

- `tbl.rom`: the PC's tilemap format, but bit 7 of the width byte selects the source. Set (953
  tilemaps): the ids are `cg2.rom` tiles. Clear (299): the ids are `cg1.rom` cells.
- `cg2.rom`: the PC `cg.rom` format exactly (count, offsets, RLE/LZ tiles of palette indices);
  17396 tiles, all decode.
- `cg1.rom`: a ROM2 of 89 `PVRT` textures of 256² (86 VQ, 3 twiddled ARGB1555), uploaded to
  video memory at start-up. Cell id n is the 16×16 block `n & 0xff` (row-major) of texture
  `n >> 8`. Direct colour, no palette.

## 6. Audio — confirmed (`dreamcast::audio`, `dreamcast::adpcm`)

- **`BGM.ROM`**: the PC's ROM2 of 18 tracks, stereo 44.1 kHz in 4-bit Yamaha (AICA) ADPCM, the
  channels in alternating 0x2000-byte blocks (left, right, …), each channel one continuous
  stream (low nibble first; the standard AICA step table). Evidence: decoded tracks correlate
  with the PC's 16-bit PCM at 0.82–0.85 sample by sample (lag about 20 samples) and 0.73–0.98
  by loudness envelope for all 18; resetting the decoder per block, the high nibble first or a
  halved delta all correlate worse. The Dreamcast mix is about twice as loud and clips on 1–2 %
  of samples; track 7 (the menu loop, code 0x19e) starts 7 × 1024 frames later.
- **Effects**: the PC's `effect.rom` (code n at entry n − 1) is split into `EFFECT1.ROM` (184
  entries, `u32 rate` then mono 4-bit ADPCM, one-shot, played through DirectSound buffers) and
  `EFFECT2.ROM` (223 entries in the PC's entry format, 8-bit PCM). The code → entry table is
  408 i16 at DC 0x9830c (−1 none, bit 15 = `EFFECT2`; loader DC 0x1b5e0, player DC 0x1bbe0);
  the leftover `EFFECT.LST` on the disc is its source (`EFFECT_COUNT 408`, `STATIC_COUNT 184`,
  `DYNAMIC_COUNT 223`). Converted, all 407 entries have the PC's rates and lengths; 399
  correlate with the PC's samples at 0.95 or better (the rest 0.76–0.94); 11 loops differ
  slightly (the Dreamcast's values are kept).
- `EFFECT.ROM` (406 entries of 4-bit linear PCM) is not named by the exe: a leftover.

## 7. The intro movie — confirmed

`LOVE_DC_F.SFD` is the PC's `komachi.dat` movie as a Sofdec stream: an MPEG-1 program stream
with MPEG-1 video at 320×144 (display aspect 2.03, letterboxed; 4075 pictures, 135.97 s — the
PC's count and length) and CRI ADX audio (stereo 44.1 kHz, 5996232 samples) in the audio stream
where the PC has Layer II. The port's player decodes it as it is (`mpeg::AudioStream`,
`mpeg::adx`), so the import writes it as `komachi.dat`. Evidence: video 0 decode errors;
the ADX soundtrack correlates with the PC's at 0.999 sample by sample (481 samples earlier).

## 8. PC-only content

The Dreamcast exe has no PC keyboard, DirectInput or rumble code, but its players use PC
devices. For a Dreamcast import (`exe::is_synthesized`) the port uses the PC's values, all
documented in docs/re/input.md: the binding table (0x47c980, §4), the joystick thresholds (the
immediates of 0x4341c0, §4.3–4.5), the default calibration (0x48c434, §5) and the jolt
(0x434064, 0x434993…, §11.1). **decided**

Six sprite ids the port names have no Dreamcast art (converted as empty tilemaps): `TBL_MASCON`,
`TBL_BRAKE`, `TBL_FIRST_TEXT` (controller calibration), `TBL_REPLAY` (route select),
`TBL_PLATE_ARROW` (HUD), `TBL_MONITOR` (result). All have fallbacks now (§10).

## 9. The import — confirmed

`shuppatsu import <cue, gdi, chd or folder>` (and the setup screen) recognises the Dreamcast disc by
its high-density track (§1) or a folder holding `DENGO3K.EXE` and `CG1.ROM`. Every disc file is
checked against `data-manifest/dreamcast.toml` as it is read; `dreamcast::convert_disc` writes
the PC's tree (the exe image, routes and parts — checked against the PC's own hashes, since
they are the PC's files padded —, textures, sprites, music, effects); the marker says
`variant = "dreamcast"`. From the redump image:
177 MB in under a second (warm cache).

Dumps — confirmed (2026-12-15). The TOSEC dump (`… v1.001 (1999)(Taito)(JP)[!]`: a `.gdi`
with `track01.bin`, `track02.raw`, `track03.bin`, all 2352-byte sectors) has the redump's
data tracks byte for byte (track 3 SHA-1 `bc222231…`); only its audio track lacks the 150-sector
pregap, which the import never reads. Imports of the two are identical file for file. The boot
header at the start of track 3 reads `T1102M`, `V1.001`, `19991212` in both, so there is one
pressing.
The redump set's CHD (`chdman createcd` of the redump `.cue`: `cdlz`, `cdzl`, `cdfl`) rebuilds
track 3 to the redump's SHA-256 and imports identically (docs/re/disc-import.md, "CHD").

Sprites (§3.1, §3.2, §5): the converted `tbl.rom` has the PC's ids then the Dreamcast-only
sprites; its `cg.rom` holds the `cg2.rom` tiles, then tiles made from the direct-colour cells:
re-indexed into a PC palette where the map says `quantise`, else into a palette of their own
(median cut, shared by up to 8 consecutive sprites), carried in a trailer of the converted
`cg.rom` (`cg::ArtPalettes`, magic `SHPARTPL`). The renderer draws a tilemap that has an art
palette with it, whatever palette its slot names (`SpriteBank::resolve_art_palettes`; layer
palettes 128..255).

## 10. Session notes (2026-11-26) — where the work stands

- **Per-mode arrays** (`mode` records): origins 0, screen 640×480, and the prompt (0x130,
  0x158), chosen (0xf0, 200) and girl (0x180, 0x30) positions, which the Dreamcast passes as
  call immediates equal to the PC's 640×480 values (DC 0x42d04, 0x42e50, 0x42ef8, 0x43340).
  **confirmed**
- **Dialogs and title items** (tool `HINTS`, found by reading the code): title items DC 0x982a8
  (sheet 0x4b1: 1 アーケードモード, 2 ゲーム設定, 3 ランキングを見る, 4 ロード・セーブ, 5 LOVE特急こまち),
  pause main / quit / retry DC 0x982c8..0x982f8 (the main menu has a fourth item 画面位置調整,
  moving the picture on a TV; decided: hidden, the three others centred in its frame,
  `screens::pause::main_items`), dialog texts DC 0xcc3cc (sheet 0x4d4). **confirmed**
- **Function starts**: the exe's `.pdata` lists all 2092 functions; Ghidra's analysis finds 70 %
  of them. `scripts/ghidra/CreatePdataFunctions.java` adds the rest; the map tool reads `.pdata`
  itself.
- **Exit dialog** (decided: port-drawn): the quit dialog's frame, layout and はい/いいえ with
  the title as port text (`ui.exit_title`). **done**
- **Attract items and code pointers**: the attract table is DC 0xce0e8 (13 function pointers in
  the PC's order); `code` records pair Dreamcast and PC functions wherever a table points
  into code on both sides (27 pairs), so the port still knows the items by their PC function.
  **confirmed**
- **Stack tables** (`stack` records): the intro chase offsets (PC 0x408f40; DC 0x33d78 stores
  the same 20 values in order, **confirmed**) and the star-mark offsets (PC 0x4124f0; DC 0x3f824
  builds each stage's row from immediates, every value of all 21 rows occurs there,
  **likely**) sit in the image as plain i32 at the function's address (`code::stack_values`).
- **The game runs on an imported Dreamcast disc**: attract, the driving view with the full HUD,
  the continue prompt (with the Dreamcast's own 'press the START button' balloon).
- **Title menu and route-select groups**: §11. **done**
- **English catalogue for the Dreamcast's sheets**: §12. **done** (but the control-mode
  diagrams, which wait for the controls page)
- **Menu headers**: §13. **done**
- **Attract, intro, ending and coupling tables**: §14. **done**
- **Controls page**: §15. **done**
- **Data tests**: Dreamcast expectations; all pass on an import but the presentation test of
  the uncommitted work in progress.
- **PC-only sprites**: done or moot: the calibration screen's and the result monitor (§16),
  the plate arrow (no plates, §14; the port's plates, `dreamcast_plates`), the replay mark
  (port-drawn, §16).
- **Play-through**: every screen seen on an import (§17), the station result's monitor view
  and the lever check fixed on the way (§16).
- **Next**: nothing open in the Dreamcast support but the notes above.

## 11. The front end against the PC's

- **Title menu** (DC `0x1a0c4` update, `0x1a29c` draw; items DC 0x982a8 on sheet 0x4b1, converted
  tbl 0x560, the PC's 512×96 label layout): アーケードモード, ゲーム設定, ランキングを見る,
  ロード・セーブ (VMU) and, only once every route-select stage has a clear mark (`0x19f78` walks a
  33-bit mask of the marks), LOVE特急こまち. There is no exit and no calibration item. The cursor
  maximum is 3 or 4, row spacing 0x6a, as the PC's. **confirmed** (code read)
  Port (decided: mixed): the rows keep the Dreamcast's labels and order. ロード・セーブ's row is
  ゲーム終了, on a copy of its cell under the sheet (row 30) that the catalogues letter (§12).
  The movie row follows the Dreamcast unlock or setting `movie_in_menu`. In control mode 6 the
  calibration row comes last, on a copy of the fifth cell (row 36, its "5"), or after the movie
  on another copy (row 42) whose "5" the catalogue letters as 6 (`front/title.rs`
  `add_port_title_cells`).
- **Route select groups** (DC 0x22e90 sets the line count to 4; groups DC 0x99718, 4 × 20 bytes;
  lists DC 0x99768, 4 × 6 × i32): 北陸 5 6 8 9 7, 東北 **0 3 17 4 1 2**, 関東 11 10 20 16, 関西
  13 15 12 14. The PC's fifth group (東北 again, stage 2 four times, menus.md §6.1) does not exist:
  its stage 2 is in the 東北 list instead of the PC's stage 18. The stage table (21 × 32 bytes)
  is the Dreamcast's own; its stage 20 says route 18, which the select code overrides to route
  10 with the variant flag (DC `0x23904`), as the PC's does. **confirmed** (bytes, code read)
  Port: `FrontTables::group_count` is 4 for such data and the map takes the four lists (a tool
  hint).

## 12. Text: the Dreamcast's own sheets and the catalogue

- **Sheets the import renames** — confirmed (descriptor bytes at the PC tables' addresses).
  Three of the PC's string-sheet tables (`SHEETS`, menus.md §1.2) hold descriptors that name
  the Dreamcast's own sheet, which the import numbers after the PC's 0x555 sprites in the order
  of the map's `extra` list:

  | PC table | PC sheet | Dreamcast sheet (import id) | Entries | Differences |
  |---|---|---|---|---|
  | 0x47c778 title items | 0x513 | 0x4b1 (0x560) | 5 | ロード・セーブ for ゲーム終了, LOVE特急こまち 5th, no calibration |
  | 0x486184 / 0x48618a name-entry legends | 0x53f | 0x4cf (0x561) | 2 | pad (方向ボタン, Ⓐ) and brake lever (Ⓑ) |
  | 0x48bbb0 dialog texts | 0x544 | 0x4d4 (0x564) | 28 | 10/11 画面位置調整 for 終了しますか?; no 28 (0x0001 ends the table) |

  The name-entry legends were imported as raw Dreamcast ids (the search left them unmarked);
  a tool hint (PC 0x486184 ← DC 0xd09d8, two sprite fields) fixes that. `SheetTables::read`
  reads such a table under the Dreamcast id with its own count (`DREAMCAST_SHEETS`). The
  legend words (0x47c538) name the Dreamcast's sheet 0x4a9 (import id 0x55f, four words) since
  the header tables are mapped (§13).
- **Shared sprites whose art differs** — confirmed (shape comparison of every catalogued
  sprite between the two banks). With the same id and size: options values 14/15 (ステレオ /
  モノラル for オン / オフ; decided: on such data the port's Sound option mixes in stereo or
  mono, the mixer summing both channels, instead of switching the sound on or off; what the
  Dreamcast does for モノラル is **guess**: its sound library's mono output) and 22–27 (ツーハンドル A–D,
  ワンハンドル A / B for キーボード A–D, ジョイパッド, ジョイスティック); header sheet 0x54d rows 27 / 30
  (ロードする / セーブする for マスコン調整 / ブレーキ調整), with 電車選択 / 路線選択 as rows 33 / 36; the
  control-mode diagrams 0x49a, 0x49b, 0x49f, 0x4a2 (the Dreamcast controller's layouts; the
  Dreamcast's controls page shows a mascot where the PC shows them, not reproduced yet).
  0x25a, 0x445–0x448, 0x545 and 0x546 differ only outside the translated regions.
- **Catalogue**: `[dreamcast.sheet.*]` / `[dreamcast.tbl]` entries (docs/localisation.md)
  replace the shared ones on Dreamcast data. The title menu's port cells (§11) are copies of
  the fourth and fifth labels lettered by named entries in both catalogues (`quit`,
  `calibrate`, `calibrate_6` with a "6" for the copied "5"), so they share the items' size.
  The control-mode diagrams have no Dreamcast entries yet (the label audit on Dreamcast data
  reports them).

## 13. The menu headers

- **Title / options header** (PC 0x42a820, DC 0x195c8) — confirmed (code read, bytes). The
  same tables in the same formats, without the PC's per-mode origins: page titles DC 0x98018
  (11 × 6 bytes on the header sheet) and page bars DC 0x9805c (11 × i16) for PC 0x47c4c8 /
  0x47c50c; the key / pad picture DC 0x98074 (two descriptors where the PC has keys, pad and
  lever), the labels DC 0x98080 (選択, キャンセル, 決定, おわり on the Dreamcast's own sheet 0x4a9;
  the PC's five add モード切替), the button pictures DC 0x98098 (four, the PC's
  0x47c558..0x47c570 order). Slots differ (title 0x83, bar 0x8b, pictures 0x84 / 0x88 / 0x8a,
  labels 0x85 / 0x87 / 0x89, frame 0x86 = tbl 0x4a0, the PC's 0x502); the port keeps its own.
  Tool hints map the four tables.
- **Legend variant** — confirmed. DC 0x20998 returns the controller kind DC 0x20a3c stores:
  1 when two analog bytes of the device state (+0x3c, +0x3d) read ≥ 0xf0 (the Densha de GO!
  controller), else 0. Kind 0 draws the first set (the d-pad, B cancel, A confirm), kind 1 the
  second (the brake lever, C, B). The port uses the second for its lever hint, the first for
  every other (`front::legend_set`).
- **Backdrop** — confirmed (code read), the offset **likely**. Instead of the PC's full-screen
  0x501 the Dreamcast tiles the 224-px picture 0x4ff (DC 0x49f, PC res mode 0's tile) from
  (−224, −112) in 224-px steps to x < 640, y < 480, both offset by the word at DC 0xc87a4,
  which is 0 in the image and which no other code addresses.
- **Route-select header** (PC 0x436210, DC 0x22cf8) — confirmed. The same three tables at
  DC 0x996dc / 0x996e8 / 0x99700 (PC 0x47cab0 / 0x47cac4 / 0x47cae4) and its titles 路線選択 /
  電車選択 at DC 0xcd1ec (PC 0x48c584), bar 0x4b3 (PC 0x515). There is no R-key legend and the
  legends do not move down at the train level; the port follows (`draw_route_header`).

## 14. Attract, intro, ending and coupling tables

- **Ending credits** — confirmed (bytes). The PC's text tables (0x45811c full, 0x457a5c plain)
  hold 0x30-byte records of four per-mode placements `{tbl, x, y, fade kind, n, duration}`;
  the Dreamcast keeps only the 640×480 one, 12 bytes back to back (DC 0xa2dcc full, 0xa2c1c
  plain; literal pools DC 0x29238, 0x29240, 0x2a090). All 36 entries equal the PC's mode-1
  ones but entry 33, the Dreamcast's own logo (its sprite 0x220, an `extra`) at y 0x180. The
  tool's strided hints map each entry (`STRIDED`); its end mark is −1 then zeros.
- **Intro picture frames** — confirmed. PC 0x457a20 (15 × i32 sprite ids, sets B / D / G)
  is DC 0xa2be0, directly before the plain credits on both (pools DC 0x27c68, 0x27e50,
  0x27f80).
- **Attract and intro geometry** — confirmed (code read). The PC's per-mode arrays are
  immediates on the Dreamcast, equal to the PC's 640×480 values: GMQ logo (15, 408) at DC
  0x27340, 3000 badge (75, 106) at DC 0x2722c, the logo animation DC 0x276e8 (locomotive width
  0x80, logo width 640 − 2 × 0xd8, locomotive y 318, logo y 0x66), the intro caption (0x18,
  0x198) at DC 0x33d78 / 0x34070, the ending clock y 0x30 at DC 0x292b4 (its x base is 0xa8,
  the PC's 0xa4: the port keeps the PC's, 4 px left). `mode` records.
- **The video-output flag** — likely. DC 0x491920 is 1 when `GetVideoOutputFormat()` returns 4
  (DC 0x19208), presumably VGA. With it the Dreamcast uses the PC's 640×480 positions (the GMQ
  logo y 0x198, the HUD table 0xae734, the coupling HUD's second set of calls); without it,
  positions moved for a TV (0x180, 0xae8e4).
- **Coupling HUD** — confirmed (code read). The PC's `{x, y}` × 4 tables (13 slots and the
  unit at 0x458fd0, captions at 0x459190) are immediates of DC 0x34424, the VGA set equal to
  the PC's mode-1 pairs: `const` records of those pairs (tool `PAIR_ARRAYS`).
- **Title fade** — confirmed. The PC fades palette 0x17 to palette 25 (0x48b290, PC
  0x4037f0); the Dreamcast has no palettes 25 / 26 (its GAME_INIT DC 0x3b848 sets none) and
  fades to its palette block + 0x2400 (DC 0xcabcc, DC 0x286c8 / 0x276e8), mapped to PC
  0x48b290.
- **Speed display and lamp** — confirmed (code read). DC 0x22490 places the digital speed
  (slot 0x81, tbl 0x53) at x 0x11 and y 0x1e0 − the height of tbl 0x53 (48) with the VGA
  flag: (17, 432), the PC's. The size table at DC 0x4d3dc0 (16 bytes per tilemap,
  width +8, height +0xc, filled by the sprite loader DC 0x1d644) bottom-aligns several HUD
  parts this way. The dial is at (0x10, 345), the PC's (its table 0x47c9e8 was mapped). DC
  0x22364 puts the brake lamp (slot 0x82) at (0x50, 0x91): one pixel below the PC's 144,
  and the map gives the Dreamcast's (`MODE_VALUES`). The f32 pair 0x47ca68 (needle angle) is
  not in the Dreamcast's code and the port does not read it.
- **Rain wipers** — confirmed (bytes). The PC's table 0x47c31c..0x47c3e0 is DC 0xc5268..;
  from 0x47c33c on every i16 is an i32 there (the values equal), and the f64s π/180, π/600
  (PC 0x47c3d0) and π/2 (PC 0x4697b0) are literal-pool constants of the wiper code (DC
  0x711e0, 0x70df8, 0x70bfc). The search had aligned the widened part wrongly (the wiper
  geometry came out garbled); the tool now leaves it out and gives the PC's bytes as `const`
  records (`WIDENED`).
- **Station caption** — likely. The Dreamcast's caption (DC 0x3d7b0, slots 0x36..0x38, the
  PC's 0x410450) is rebuilt like the banner (DC 0x3dabc, the PC's 0x410720: the same word-width
  table and checks): it takes the position as arguments and for x < 0 centres the line (x =
  0x100 − width / 2, + 0x40), at y + 0x18. Arguments (listing of DC 0x3d7b0 and its call at DC
  0x384b4, `scripts/ghidra/ListingAt.java`): r4 the station-name id (≤ 0x5c), r5 the kind with
  flag 0x10, r6 x, r7 y, then the duration on the stack (0x58). At a station (DC 0x3841c) x is
  the train's position − (the stop + 150 m), negative until 150 m past the stop, and y 0x10:
  centred at y 40. The PC places it at the per-mode (80, 112) of 0x466ec8 / 0x466ed8. Port: an
  import's caption position is (−1, 0x10) (`cab_hud`), and a negative x centres the caption as
  the Dreamcast does (`captions`). The other callers (DC 0x31b7c with −1 everywhere, the pool at
  DC 0x388a4) are not read. Setting `pc_station_caption` (on by default, 2026-12-03: on the
  shared HUD layout the centred caption covers the clocks): the PC's place (80, 112) instead
  (`captions::PC_CAPTION_POS`).
- **Station plates** — confirmed. The Dreamcast has none: its HUD table has no rows for the
  PC's slots 0x83..0x86 ("from" plate, arrow 0x4b8, "next stop" plate; the map places them
  off the canvas, §3.5), the vertical plate sprites (PC 0x4b9..) have no Dreamcast
  counterpart, and nothing like the PC's plate update 0x40f780 occurs in its code. An import
  reads every plate as none (`cab_hud`). Enhancement `dreamcast_plates` (on by default) gives
  the horizontal English plates their stations from the catalogue instead (localisation.md,
  "Station plates by HUD layout").

## 15. The controls page

- **Layout** (DC 0x19bdc, the PC's 0x42ad10) — confirmed (code read). Without a Densha de GO!
  controller (DC 0x20998 ≠ 1, §13) it lists six modes, ツーハンドル A–D and ワンハンドル A / B
  (slots 0x8c.., at (0x20, 0xa0 + 0x30·i)), shows one picture for all (DC 0x4aa, PC id 0x50c)
  at (0x150, 0xd0) and the selected mode's diagram (slot 0x96) at (0x110, 0x98). With the
  controller it lists 専用コントローラ alone (descriptor 28, at (0x20, 0x100)) with its two
  pictures (DC 0x490 at (0x138, 0x90), DC 0x494 at (0x180, 0xf8): import ids 0x558 / 0x55a,
  where the PC has 0x49d / 0x4a1). The PC lists all seven from y 0x88 and shows a picture per
  mode at its own place.
- **Diagrams** — confirmed. The table DC 0xc87c0 (the PC's 0x487684) was mapped without its
  sprite ids translated, so the page showed unrelated sprites (the mascot); a hint translates
  them: two-handle A–D 0x49f, 0x4a2, 0x559, 0x55b, one-handle A / B 0x49a, 0x49b. They show the
  Dreamcast pad with L (マスコン切る / ブレーキ解除), R (PROモード ON/OFF), Y (非常ブレーキ), B (警笛)
  and the lever directions of each layout.
- Port (decided): the modes keep the PC's meaning (keyboard A–D, pad, joystick, the Densha de
  GO! controller) and wording, since the port does not implement the Dreamcast pad's layouts:
  all seven are listed whatever is plugged in, their cells read the PC's names (port text in
  `ja` too), and in place of the pictures the page shows a port-drawn panel of the selected
  mode's bindings (`front::options::draw_mode_panel`). The diagrams are not drawn; the shared
  English of 0x49a / 0x49b / 0x49f / 0x4a2 is kept off their Dreamcast art (`false`).

## 16. Screens with the Dreamcast's own sprites

- **Station result monitor** — confirmed (code read). DC 0x4160c sets slot 0x57 to its own
  frame (DC 0x25e, import id 0x557, 160×176) at (0x40 − dx, 0x80 − dy), dx / dy the
  screen-position offsets (0 in the port, the item being hidden: §10); the PC's frame 0x25e
  (PC-only) sits at (0x10 + dx, 0xc0 − dy). `screens::result` picks by release.
- **Controller calibration** — confirmed (absent). The Dreamcast has no calibration screen
  (no counterpart of PC 0x434a00 and none of its art: the lever pictures 0x4a7.. / 0x4b1..,
  the prompts 0x52c..0x53b, the titles 0x48c478). Port (decided: PC-only needs get port-drawn
  UI): the menu backdrop, the Dreamcast's controller photo (import id 0x55a) and port text for
  the titles and the step's instruction (`ui.calibrate_*`, `front::calibrate::PortText`).
- **Controller-mode diagram** — 0x558 gets `[dreamcast.tbl]` English like the six pad
  diagrams (§15).
- **Station result's 3D monitor view** — confirmed (listing of DC 0x73554..0x7364a). The result
  render step calls the view set-up three times, as the PC's 0x425680: the orbit view with the
  PC's (336, 240, 160, 156) (shifted immediates), the full screen with (248, 200, 248, 200),
  and the monitor with (0x5a, 0x54 << 1, 0x4c, 0x50): centre (90, 168) where the PC has (90,
  240), the same 496 × 400 virtual units. Port: `ResultTables::monitor_viewport`. With it the
  view's top meets the Dreamcast frame's (0x40, 0x80); horizontally the view (x 18..214 at
  640 × 480) starts 46 px left of the frame, both as the Dreamcast's code gives them (no mask
  over it found; the 80-px side masks of DC 0x56fb4 belong to another scene, DC 0x55cbc).
  Setting `pc_result_monitor` (on by default, decided by the user 2026-12-01): the PC's place
  instead, the frame at (36, 200) so its 150 × 150 opening is centred on the PC's view (116,
  288 px), the view cut to that opening at the PC's scale (half (58.125, 62.5), FOV 62.3°;
  `play::DC_MONITOR_AT_PC`).
- **Replays** (自動運転, input.md §7) — decided by the user (2026-12-01): they work on an
  import too. The Dreamcast has none: no `REPLAY.DAT` code, no replay mark (0x50b is empty and
  the train rows' 16th record and the HUD's slot 0x86 row are missing), no 運転を記録しますか?
  dialog (0x47c858 is not mapped). The port draws the mark (`replay::draw_port_mark`: the PC
  art's 80 × 29 frame, palette 4 indices 0x39 and 1, the same colours on both releases, and
  `ui.replay_mark`) at the PC's place in the rows (40, 40) and 8 px left of the HUD's train
  picture (the PC's slot 0x86 sits so over its picture), and asks with the quit dialog's frame
  and items and the title as port text (`ui.record_title`), like the exit dialog (§10).
  Recording and playback are the PC's; verified with stage 14 (stops, passes, the bonus game):
  the playback's 197 tick events equal the recording's.

## 17. The rules on the Dreamcast's data

- **Engine soak** — confirmed (the autopilot of `shuppatsu-engine/tests/autopilot.rs` on an
  import, against the PC's data). Every stage at difficulties 0 and 3 runs without a violation;
  difficulty 3 gives the PC's outcomes exactly. At difficulty 0 stages 1, 2 and 7 end in game
  over and every remaining time is lower, from one table only: the start time 0x4599b0 (rows
  4599b0..459a50, every other rules and physics table equals the PC's), whose difficulty-0
  column is 30 / 40 s on the Dreamcast for the PC's 80 / 90 s. Its run start (DC 0x393e4) and
  continue (DC 0x39e10) read that table at `[stage][difficulty]` as the PC's 0x40d040 /
  0x40d930 do, so it is the Dreamcast's own tuning, kept; setting `pc_start_times` (off by
  default) gives the PC's times instead (docs/settings.md).
  2026-12-03, every stage at every difficulty (`AUTOPILOT_DIFFICULTIES=all`, 80 runs a side):
  difficulties 1–3 give the PC's outcomes exactly, difficulty 0 differs only by that table.
- **Whole game, every stage** — confirmed (2026-12-03). The game binary (`shuppatsu play <s>
  --difficulty 1 --inputs <whole-run script>`) on a fresh import and on the PC's data: all 20
  stages end on the same tick on both, with the same station results, no error in the logs; the
  driving screens at tick 3000 differ only in the Dreamcast's own sprites (the train picture in
  its place, no plates in the original layout, the result monitor's frame).
- **Play-through** — `AUTOPILOT_SCRIPT=<stage>/<difficulty>:<file>` writes the autopilot's
  inputs up to its first arrival as a `shuppatsu play --inputs` script; replayed on an import
  (stage 0, difficulty 0) it reaches the line's end ("Full line clear!") and the station
  result. Seen on Dreamcast data so far: attract, title, options, controls, calibration, route
  and train select, the departure board (identical to the PC's), the stage start with the
  tutorial balloon, the HUD, pause, the arrival and the station result; with a whole-run script
  (`dkey` lines) stage 14 at difficulty 0: every station and its result, the second route
  segment, the coupling bonus game, the full ending with the English staff roll and the
  Dreamcast's closing logos, the name entry and the game-over screen; from the menus the stage
  intro, the departure board and (in mode 6) the lever check.
- **Speed dial, ending caption, bonus game** — confirmed (code read). Found by sweeping every
  data address the port reads against the map: the dial position (0x47c9e8 / 0x47c9f8) was
  unmapped (the dial drew at the top left); the Dreamcast places it at (0x10, 345) (DC
  0x22490), the PC's. The full ending's caption y (0x4676b4) is the PC's 16 (DC 0x292b4
  passes it to DC 0x44db8). The coupling bonus game: prize (80, 120) and the needle's x base
  64 are the PC's, the needle (y 0x184) and meter (y 0x144) sit at the PC's mode-0 heights, 32
  px above its mode 1 (DC 0x4ce18), and the distance header is at (0x10 + 0x5f, 0x14 + 5) (DC
  0x4d844 → 0x43e18) where the PC reads (88, 38); the port puts the digits relative to the
  header (+0x18, +0x20) as 0x416ab0 does.
- **Lever check** — confirmed (code read). DC 0x40554 (the PC's 0x4137e0) shows the shared
  title and prompt and its own controller picture (DC 0x4a8, import id 0x55e, the white
  Dreamcast Densha de GO! controller) at the PC's (0x9c, 0xa0), in palette 4 where the PC
  draws its 0x50a in 0x18 (`front::prerun`).
