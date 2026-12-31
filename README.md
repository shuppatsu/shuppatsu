<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo/header-dark.svg">
  <img alt="Shuppatsu 出発" src="assets/logo/header-light.svg">
</picture>

<a href="https://recomplauncher.com/game/shuppatsu"><picture><source media="(prefers-color-scheme: dark)" srcset="https://recomplauncher.com/assets/press/launcher/badge-light.svg"><img alt="Get it on RecompLauncher" src="https://recomplauncher.com/assets/press/launcher/badge-dark.svg" height="48"></picture></a>

# Shuppatsu

**Shuppatsu** (出発): an open-source engine for playing **Densha de GO! 2 Kōsoku-hen
3000-bandai** (電車でGO！２ 高速編 ３０００番台) from your own disc (Dreamcast or Windows), written from scratch in Rust
for Linux, Windows and (experimental) macOS. The routes, models, textures, sounds, music and the original's own
tables are read from the disc's files at runtime.

It is a new engine. It is not an emulator, not a wrapper around the original exe and not a
patch, and it needs neither Windows nor Wine on Linux. **No game files are included.** It is an
unofficial fan project, not affiliated with the game's publishers (see [Legal](#legal)).

*About the name:* 出発 (*shuppatsu*, "departure") is the first word of 出発進行
(*shuppatsu shinkō*), the call a Japanese driver makes when the starting signal clears.

<!-- Screenshots: images of the running game are derived from game data, so they are not
     committed to this repository (see "Legal"). These are GitHub attachments; how they were
     rendered is in docs/recomplauncher-listing.md, "Screenshots". -->
<p align="center">
  <img src="https://github.com/user-attachments/assets/4e68daed-87f6-476a-a334-3e972b24bbb0" width="42%"
       alt="The original approaching Yūrakuchō: 640×480, in Japanese, the view ends at 320 m">
  <img src="https://github.com/user-attachments/assets/1851e4d5-d8c1-4204-baaf-e655aefc0208" width="56%"
       alt="Shuppatsu at the same moment: 16:9 in English, the city and Tokyo Tower beyond 320 m">
  <br>
  <sub><b>The original</b> at 640×480 &nbsp;·&nbsp; <b>Shuppatsu</b> at 16:9: anti-aliasing,
  four times the draw distance, English</sub>
</p>
<p align="center">
  <img src="https://github.com/user-attachments/assets/a6055cec-2086-42c7-8aa5-773f6d39496b" width="32%"
       alt="Approaching Amagasaki on the Tōkaidō Line, a 223 alongside">
  <img src="https://github.com/user-attachments/assets/0aab6096-eef6-4fbe-88ee-14855c845d85" width="32%"
       alt="The Hokuhoku Line at 131 km/h">
  <img src="https://github.com/user-attachments/assets/2def0eef-6f4e-4da3-aab7-cbd5e5640b6d" width="32%"
       alt="The Akita Shinkansen in snow, a Reduce 70 signal ahead">
</p>
<!-- The video's thumbnail is served by YouTube, not committed (see the screenshots note). -->
<p align="center">
  <a href="https://youtu.be/h2r0K32E-Ww"><img src="https://img.youtube.com/vi/h2r0K32E-Ww/maxresdefault.jpg"
     width="70%" alt="Showcase video on YouTube: Shuppatsu in 4K at 60 fps beside the original"></a>
  <br>
  <sub>▶ <a href="https://youtu.be/h2r0K32E-Ww"><b>Watch the showcase</b></a> on YouTube:
  the original and Shuppatsu side by side</sub>
</p>

## Quick start

1. **Have your disc image ready**: your own *3000-bandai* disc, the Dreamcast release as
   `.gdi`, `.chd` or `.cue`/`.bin`, or the Windows release ripped to `.cue`/`.bin`,
   `.mdf`/`.mds` or `.iso` ([how](#1-make-an-image-of-your-disc)). An image packed in a `.zip`
   or `.rar` has to be extracted first.
2. **Download** the release for your system from
   [Releases](https://github.com/shuppatsu/shuppatsu/releases): Windows (`.zip`), Linux
   (`.AppImage` or `.tar.xz`) or, experimental, macOS (`-macOS.zip`).
   Or install it from [RecompLauncher](https://recomplauncher.com/game/shuppatsu), which does step 3 for you.
3. **Start it and choose the disc image** on the game data screen (keyboard, mouse or
   controller, or drop it onto the window). It is checked and imported once, in a few seconds.
4. **Pick English or 日本語**, then drive.

You need Windows 10 or later, x86-64 Linux or macOS 11 or later, and a GPU with Vulkan,
DirectX 12 or Metal (OpenGL 3.3 works as a fallback). The macOS build is experimental: it
has not been tested on a Mac yet. Details: [Getting started](#getting-started).

**Highlights** (each one a setting; [the full list](#what-this-engine-adds)):

* Driving, signals, scoring and penalties **exactly like the original**, checked against
  recorded runs of it.
* **Widescreen and ultrawide** without pop-in at the edges, and **high refresh rates** with the
  original's 30 Hz simulation interpolated.
* **English** throughout, with subtitles for every voice line; Japanese untouched.
* **Controllers**: gamepads and the Densha de GO! controllers, together with the keyboard.
* **Sharper and farther**: twice the draw distance, anti-aliasing, anisotropic filtering, no LOD
  pop, and [texture packs](docs/texture-packs.md).
* **Native on Linux, Windows and macOS** (experimental), Steam Deck sized (1280×800 by default); no CD in the drive.

## Contents

* [Quick start](#quick-start)
* [The original game](#the-original-game)
* [Why a new engine](#why-a-new-engine): the original's limitations and what this one adds
* [Status](#status)
* [Getting started](#getting-started): imaging your disc, installing a release, choosing the disc
* [Controls](#controls)
* [Settings](#settings): every option, with what the original did
* [Troubleshooting](#troubleshooting)
* [Building from source and development](#building-from-source-and-development)
* [Legal](#legal), [About the use of AI](#about-the-use-of-ai), [Credits](#credits),
  [License](#license)

## The original game

**Densha de GO! 2 Kōsoku-hen 3000-bandai** is the Windows PC version of TAITO's train driving
game, published by **TAITO / Unbalance in 2000**. The *Densha de GO!* series started in the
arcades in 1997; *Densha de GO! 2 Kōsoku-hen* ("high-speed edition") followed in the arcades
in 1998 and came to Windows in 1999. The **3000-bandai** release ("3000 series") is the updated
PC edition this project targets: disc volume label `DENGO3K`, executable `dengo3k.exe`.

You drive real Japanese lines from the cab, keeping to the timetable, obeying signals and speed
limits, and stopping on the mark: the Akita Shinkansen *Komachi* with its coupling at Morioka,
the Tōhoku Shinkansen, the Ōu Main Line and Tazawako Line, the Hokuhoku Line with its 160 km/h
expresses, the Keihin-Tōhoku, Yamanote and Tōkaidō lines, and the EF63 on the Usui pass as a
bonus.

Supported discs:

* **3000-bandai for the Dreamcast (2000)**: supported. The import converts the GD-ROM image
  (`.gdi`, `.chd` or Redump `.cue`/`.bin`) into the same game data; every stage plays from it. Details
  in [docs/re/dreamcast.md](docs/re/dreamcast.md).
* **3000-bandai for Windows (2000)**: supported, developed and tested against it. Your copy can be checked
  against [`data-manifest/3000-bandai.toml`](data-manifest/3000-bandai.toml) (SHA-256 hashes
  only).
* **Kōsoku-hen (1999)**, the first PC release: not supported.

## Why a new engine

### What the original was limited by

The original was written for Windows 98 and the hardware of 1999:

* **4:3 only**, 640×480 by default and 1024×768 at most, in exclusive full screen
  (DirectDraw and Direct3D 6). Its 3D view is horizontally stretched by about 7.9 %.
* **30 frames per second**: the picture is drawn once per 30 Hz simulation tick.
* **16-bit colour and a 16-bit depth buffer**, nearest-neighbour textures without mipmaps, so
  distant ground and track shimmer and overlapping surfaces flicker.
* **Short draw distance and pop-in**: the far plane is about 320 m, the track is built only
  about 160 m ahead, scenery appears 40–200 m in front of the train, and track and trains switch
  to coarser models with distance.
* **Japanese only.**
* **8-bit sound effects and voices**, mixed by Windows 9x DirectSound into a 22 kHz 8-bit
  buffer.
* **One input device at a time**, chosen in the options; no modern gamepads.
* **The CD in the drive** and a Windows 9x-era installer; on current Windows and on Linux it
  needs compatibility workarounds.

### What this engine adds

Driving, signals, speed limits, stop scoring and penalties **behave exactly like the
original**. That was measured, not guessed: recorded runs of the original game are replayed
through the new engine and match value for value (see
[Building from source and development](#building-from-source-and-development)). On top of that,
each improvement below is a setting you can turn off to get the original's behaviour back:

* **Any window and aspect ratio** (4:3, 16:10, 16:9, 21:9): the view widens sideways (Hor+)
  with no pop-in at the edges, the HUD can spread to the window's edges, and menus extend to
  wide screens. Borderless full screen with Alt+Enter or F11.
* **High refresh rates**: the simulation keeps the original's 30 Hz tick; the picture is
  interpolated between ticks at your display's rate.
* **English**: menus, HUD, captions, station names, messages and the staff roll in English
  over the original art, and English subtitles for every Japanese voice line. Japanese remains
  available, untouched.
* **Graphics**: twice the draw distance with a soft far edge, no LOD switching or pop-in,
  stable track without flicker, optional anti-aliasing, anisotropic filtering, ground
  variation, HUD upscaling and texture packs.
* **Sound**: band-limited resampling, so no metallic aliasing on pitched sounds.
* **Input**: keyboard and gamepad at the same time with Xbox button prompts, hot-plugging, and
  the Densha de GO! controllers.
* **The Komachi music video** (LOVE特急こまち) plays with our own MPEG-1 decoder, in the
  attract mode as in the original and from the title menu.
* **Runs natively** on Linux and on current Windows, from extracted files; no CD in the drive.

## Status

Every route is playable from start to finish in English and Japanese.

| | Status |
|---|---|
| Linux (x86-64), AMD GPU, Vulkan | tested, the main platform |
| NixOS, `nix run` | tested |
| Other Linux distributions via Nix | should work; may need [nixGL](https://github.com/nix-community/nixGL) |
| Windows 10/11, DirectX 12 | built and its tests run under Wine; not yet tested on real Windows |
| Xbox-style gamepads | tested with an Xbox controller on Linux |
| Densha de GO! controllers | implemented and unit-tested; not yet tested on hardware |

Reports from real hardware are very welcome (see [Contributing](#contributing)).

## Getting started

You need:

* **Linux** (x86-64) or **Windows 10 or later** (x86-64);
* a GPU with **Vulkan** (Linux) or **DirectX 12 / Vulkan** (Windows); any GPU from the last
  ten years should do. Without them the game falls back to OpenGL (GL 3.3 / GLES 3);
* the **3000-bandai** disc, and about 250 MB of disk space for the game files.

### 1. Make an image of your disc

Rip your disc to an image with any CD ripping tool, as **BIN/CUE**, **MDF/MDS** or **ISO**. A
raw image (BIN/CUE or MDF) is best: it is a 1:1 copy. On Linux, for example (with `cdrdao`;
`/dev/sr0` is your drive):

```sh
cdrdao read-cd --read-raw --datafile dengo3k.bin --device /dev/sr0 dengo3k.toc
toc2cue dengo3k.toc dengo3k.cue
```

An image that came packed in an archive (`.zip`, `.rar`, a self-extracting `.exe`) has to be
extracted with your archive tool first; the game reads the image, not the archive.

### 2. Install and run

**Windows (release zip):** unzip `Shuppatsu-vX.Y.Z-Windows-x64.zip` from the
[releases](https://github.com/shuppatsu/shuppatsu/releases) anywhere and start `shuppatsu.exe`.
There is no console window; each start writes a log to `%APPDATA%\shuppatsu\logs\` (or start
with `--console`). The exe and its window carry Shuppatsu's own icon ([`assets/logo/`](assets/logo/)).

**Linux with Nix:**

```sh
nix run github:shuppatsu/shuppatsu                # or `nix run .` in a checkout
nix profile install github:shuppatsu/shuppatsu    # installs shuppatsu with a desktop entry and icon
```

On NixOS it works as is. On other distributions, Nix's Vulkan loader may not find your GPU
driver; run it through [nixGL](https://github.com/nix-community/nixGL) if it reports no
adapter.

**Linux without Nix:** download `Shuppatsu-vX.Y.Z-Linux-x64.tar.xz` or
`Shuppatsu-vX.Y.Z-Linux-x64.AppImage` from the
[releases](https://github.com/shuppatsu/shuppatsu/releases). They need x86-64 Linux with
glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 or later) and run on Wayland or X11.
Unpack the archive anywhere and start `shuppatsu`, or start the AppImage. You can also build
from source (see [Building from source](#building-from-source-and-development)).

**macOS (experimental):** download `Shuppatsu-vX.Y.Z-macOS.zip` from the
[releases](https://github.com/shuppatsu/shuppatsu/releases), unzip it and start
`Shuppatsu.app` (Apple Silicon or Intel, macOS 11 or later). It is signed ad hoc, not with an
Apple Developer ID, so macOS stops the first start: open it once, then choose **Open Anyway**
under System Settings → Privacy & Security (or run
`xattr -dr com.apple.quarantine Shuppatsu.app`). Saves, settings, logs and the imported game
live in `~/Library/Application Support/shuppatsu`. Nobody has tested this build on a Mac yet:
please report how it goes in an issue.

### 3. Choose your disc

On the first start the game finds no game data and shows its **game data** screen. Pick your
disc image there (`.cue`, `.mds` or `.mdf`, `.bin`, `.iso`) with the keyboard, the mouse or a
controller, or drop it onto the window. A copy of the disc's files, the disc itself in a drive, or an installed copy of the original game work
too: open the folder and choose **Use this folder**.

An image or disc is imported once: the game unpacks the 57 game files (about 214 MB, a few
seconds), checks every one against the hashes of the 3000-bandai release in
[`data-manifest/3000-bandai.toml`](data-manifest/3000-bandai.toml), and keeps them in its own
folder (`~/.local/share/shuppatsu/game` on Linux, `%LOCALAPPDATA%\shuppatsu\game` on Windows,
`~/Library/Application Support/shuppatsu/game` on macOS).
Afterwards it starts straight into the game and the image is no longer needed. An installed
game is used where it is and remembered in `config.toml`.

With [RecompLauncher](https://recomplauncher.com/game/shuppatsu), this step is the launcher's: it asks for the
disc image, checks it is this disc, runs the import with a progress bar and keeps the game data,
saves and settings in the game's own folder there (`recomplauncher.json`, `SHUPPATSU_HOME`). In
its Big Picture mode the game starts full screen.

The same from the command line, or for launchers:

```sh
shuppatsu import /path/to/dengo3k.cue    # import and verify, with progress, then exit
shuppatsu --disc /path/to/dengo3k.cue    # import on the first start, then play (later starts skip it)
```

**Where the game looks for your data**, first match wins:

1. the `SHUPPATSU_DATA_DIR` environment variable;
2. `--data <dir>` on the command line;
3. a folder `data/extracted` or `data` next to the executable;
4. a folder `data/extracted` or `data` in the current directory;
5. `data_dir = "…"` in `config.toml` (see [Settings](#settings));
6. the imported game data.

Each of 1–5 may point at an extracted disc (`install/Program_Executable_Files/{BIN,DATA}`, as
`scripts/extract-disc.sh` writes it for development) or at an installed game folder (`BIN` and
`DATA` directly inside).

### 4. First start

The game asks for the language once: **English** or **日本語** (the original, untouched). The
choice is saved; `--lang` overrides it for one run, and removing the `lang` line from
`config.toml` brings the question back.

Useful command-line options (`shuppatsu --help` lists them all):

```sh
shuppatsu --size 2560x1600         # window size (default 1280x800)
shuppatsu --fullscreen             # borderless full screen (Alt+Enter / F11 toggle it)
shuppatsu --lang en                # language for this run
shuppatsu play 0                   # straight into a stage (0..19), skipping the menus
shuppatsu install-desktop          # Linux: desktop entry with the Shuppatsu icon
```

## Controls

The game's options menu selects a control mode, as in the original: modes 0–3 are keyboard
modes, 4–6 controller modes. With `hybrid_input` (on by default) the keyboard and a gamepad
both work in every mode, and the on-screen button hints follow the device you used last.

**Keyboard** (mode 0, the default):

| Key | Driving | Menus |
|---|---|---|
| ↓ / ↑ | power notch up / down | cursor |
| → / ← | brake apply / release (one more press past B8 = emergency) | left / right |
| Space | horn | |
| Enter | ATS confirm, Pro-mode panel | confirm |
| Esc | pause | cancel |
| Alt+Enter, F11 | full screen on / off | full screen on / off |
| F12 | [issue mark](docs/marks.md) | issue mark |

Modes 1–3 use other layouts (Z/A for power; number keys for direct notches; a single
handle); the in-game controls page shows each.

**Gamepad** (Xbox names, with `hybrid_input`):

| Button | Driving | Menus |
|---|---|---|
| D-pad ↓ / ↑ | power notch up / down | cursor |
| D-pad → / ← | brake apply / release (past B8 = emergency) | left / right |
| Left stick ↓ / ↑ | power notch up / down | cursor |
| Left stick → / ← | | left / right |
| Right stick ↑ / ↓ | brake apply / release (past B8 = emergency) | |
| LT / LB | power notch up / down | |
| RT / RB | brake apply / release | |
| A | ATS confirm, Pro-mode panel | confirm |
| B | | cancel / back |
| X | horn | |
| Y | | automatic run (route select) |
| Menu | pause | resume |
| View (two squares) | [issue mark](docs/marks.md) | issue mark |

The sticks step like the d-pad: push past half way for one notch, hold to repeat. Pulling the
left stick toward you is more power; pushing the right stick away is more brake. The left
shoulders are power and the right ones brake: the trigger is more, the bumper less. The
triggers count from half way. Pressing the same direction on two inputs or devices counts
once. Pads can be plugged in at any time.

**Vibration**: as in the original, the pad gives a short jolt at every rail joint and at the
wheels crossing a set of points, while you drive (not in the demos or when paused). The
options' 振動 (Vibration) item sets it to Off, Low, Mid or High (Mid by default, the
original's default); it shows while a pad that can vibrate is connected, and moving the
cursor on its page plays a jolt at that strength. `shuppatsu pad rumble` tests the pad's
motors from the terminal (`shuppatsu pad rumble 1 0.5 500` for one half-second pulse).

**Densha de GO! controllers:**

* Controllers that report their handles as two axes: mode 6. Calibrate them in the game's
  options (ADJUSTMENT), as in the original.
* The PS1/PS2 two-handle controllers on a USB adapter report notches as button combinations.
  Teach the game once and pass the file when playing:

  ```sh
  shuppatsu pad learn --combo ~/.config/shuppatsu/combo.txt
  shuppatsu --combo ~/.config/shuppatsu/combo.txt
  ```

* With a real lever, the last device used wins: a key or pad press takes over until you move
  the lever again. `shuppatsu pad monitor` shows what the game reads.

## Settings

Change settings on the in-game **Port Settings** screen (title menu → Game Settings → Port
settings), or in `config.toml`:

* Linux: `~/.config/shuppatsu/config.toml` (`$XDG_CONFIG_HOME/shuppatsu/`)
* Windows: `%APPDATA%\shuppatsu\config.toml`

The same folder holds your save (`eeprom.dat`, in the original's format). Every setting can
also be given as an environment variable (`SHUPPATSU_<KEY>`) or a flag (`--<key>` / `--no-<key>`).
Flags win over the environment, which wins over the file.

*Upgrading from a version before the rename* (when the project was called `densha` and the
program `ddg-game`): on the first start the game copies the old `~/.config/ddg/` (or
`%APPDATA%\ddg\`) folder to the new one and says so in the log; the old folder is left in
place. Environment variables are now named `SHUPPATSU_*` (the names with the old prefix are no
longer read). `shuppatsu install-desktop` replaces the old `ddg-game` desktop entry, and
`nix profile` users reinstall from `github:shuppatsu/shuppatsu`.

```toml
lang = "en"
hud_layout = "enhanced"
msaa = 4
anisotropic = 16
```

**Every improvement is a named setting**, so you can go back to the original's behaviour one
thing at a time. The tables give the defaults; [docs/settings.md](docs/settings.md) has every
detail.

### Display

| Setting | Default | What it does |
|---|---|---|
| `hud_layout` | `original` | `original`: the 640×480 HUD centred, as in the original. `enhanced`: the driving HUD spread to the window's edges, with wider bilingual station plates in English. |
| `ui_scaling` | `smooth` | How the 2D layer (HUD, menus) is enlarged: `smooth` (sharp bilinear), `integer` (whole multiples, crispest, with borders) or `nearest`. |
| `ui_scale` | follows the window | A fixed multiple of 640×480 (1–4) instead. |
| `wide_menus` | on | Menu backgrounds and the title picture continue to the edges of a wide window. Off: the 4:3 menus over black. |
| `hud_upscale` | off | Smooths the HUD and menu pixel art with xBRZ at 2×–4×, keeping every colour effect. Off: the original pixels. |
| `interpolate` | on | Camera, trains, wiper, snow and needle drawn between the 30 Hz ticks at your display's rate. Off: 30 distinct pictures per second, as the original. |
| `vsync` | on | Frames in step with the display. Off: uncapped. |
| `fullscreen` | off | Borderless full screen on the current monitor. Alt+Enter and F11 toggle it at any time, and the choice is remembered. |
| `movie_scaling` | `smooth` | Filter for the Komachi movie: `smooth`, `sharp` or `nearest`. |

### 3D and effects

| Setting | Default | What it does |
|---|---|---|
| `wide_visibility` | on | Keeps scenery and side tracks for the wider view, so nothing pops in at the sides. Off: the original's 4:3 visibility. |
| `square_pixels` | off | Drops the original's 7.9 % horizontal stretch of the 3D view. |
| `draw_distance` | `2x` | How far you see: `original` (320 m), `2x` (640 m), `3x` or `max` (1280 m). |
| `distance_fade` | on | The world dissolves into the background before the far edge instead of ending abruptly. |
| `max_lod` | on | Track and trains always use their most detailed model. Off: the original's coarser models at distance (visible switching). |
| `early_activation` | on | Scenery and track appear as soon as they could be in view. Off: the original's pop-in 40–200 m ahead. |
| `fine_depth` | on | Depth precision suited to the longer draw distance, with overlapping track and ground resolved in the original's order. Off: the original's 16-bit depth. |
| `stable_track_variants` | off | Side tracks keep one model instead of flickering between variants as the original does. |
| `even_track_width` | on | Rails and ballast keep one width, so they run straight through the joins. Off: the original's widths, which step slightly from piece to piece. |

| `texture_filtering` | off | Smooth textures with mipmaps. Off: the original's sharp, unfiltered texels. |
| `anisotropic` | off | Anisotropic filtering (2–16): sharp distant ground without shimmer. On its own it keeps close textures pixel-sharp. |
| `msaa` | off | Anti-aliasing (2, 4 or 8 samples) for smooth edges on wires, rails and fences. |
| `ground_variation` | off | Subtle large-scale light and colour variation on fields, snow and ballast, so they don't look uniform. |
| `ground_detiling` | off | Hides the visible grid of repeating ground textures. |
| `texture_pack` | unset | A folder of upscaled textures made with `shuppatsu-tools upscale-textures` from your own disc ([docs/texture-packs.md](docs/texture-packs.md)). |
| `fog` | on | The snow fog, as the original's own fog option. |
| `wide_weather` | on | Rain and snow over the whole width. Off: the original's 4:3 area. |
| `far_traffic` | on | Other trains drawn out to the far plane. Off: up to 150 m, as the original. |
| `wide_coupling_band` | on | The coupling minigame's black panel band spans the whole window width. |
| `cab_fov_fixed` | on | The cab view stays at 45° after a level-crossing scene. Off: the original's 30° until the next station. |

### Language and text

| Setting | Default | What it does |
|---|---|---|
| `lang` | asked on first start | `en` (English) or `ja` (the original Japanese art). |
| `subtitles` | on | English subtitles for every Japanese voice line: station, signal and speed-limit calls, announcements, the navigator and the coupling radio. |
| `one_line_captions` | on | Station captions and banners as one line of text ("Ōmagari · Stop"); also the staff roll as clean text. |
| `landmark_names` | on | English names under the landmark plates. |
| `board_names` | on | Romanised names under the route board's kanji. |
| `staff_kanji` | on | Each staff member's name in kanji after the English in the end credits. |
| `font`, `display_font` | bundled M+ 2 | Your own TTF/OTF fonts for the translated text. |

### Sound

| Setting | Default | What it does |
|---|---|---|
| `master_volume` | 100 | The level of all sound, 10–100 % in steps of 10. 100 is the original's level. |
| `audio_resampler` | `sinc` | How sounds are converted to your device's rate: `sinc` (band-limited, no aliasing), `linear` or `nearest` (the two candidates for what the original's DirectSound did). |
| `smooth_volume` | off | Volume changes (engine and running noise, fades) ramp over 5 ms instead of stepping, so they don't click. Off: the original's steps. |
| `extra_sound_voices` | off | Sound effects get 32 voices instead of 8, so none is dropped when many play at once. Off: the original's 8, which drops a sound when all are busy. |
| `voice_ducking` | off | While a voice speaks (announcements, the driver's calls), the train and the other sounds play 5 dB quieter, so the speech carries. Off: the original's balance, with the voices a few dB under the motor. |

### Saves and controls

| Setting | Default | What it does |
|---|---|---|
| `hybrid_input` | on | Keyboard and gamepad together in every mode, with button hints that follow the last device. Off: one device at a time, as the original. |
| `keyboard_with_controller` | on | With `hybrid_input` off: the keyboard's horn and ATS confirm still work in controller modes. |
| `save_on_change` | on | The save is written after every ranking entry, clear or option change. Off: only at exit, as the original. |
| `save_timed_out_names` | on | A ranking name entry that times out is saved too. |
| `exit_no_to_menu` | on | "No" in the exit dialog returns to the title menu instead of the attract mode. |
| `movie_in_menu` | on | The Komachi movie playable from the title menu (the original's hidden item 6). |

## Troubleshooting

* **`the game data was not found`** (headless runs, which can't show the game data screen): run
  `shuppatsu import <image>` once, or pass `--data <dir>` (see [Choose your disc](#3-choose-your-disc)).
* **The import says a file "differs" or "is not a file of the 3000-bandai disc"**: the image is
  damaged (re-rip it, raw if you can) or it is another release of the game. Only 3000-bandai
  is supported so far.
* **`… not found in …/DATA`** with a folder you set yourself: it is incomplete or laid out
  differently. Check that `DATA` and `BIN/dengo3k.exe` exist, or import the disc image instead.
* **No window, or "no adapter" / Vulkan errors**: check `vulkaninfo --summary`. Outside NixOS,
  run the Nix package through nixGL.
* **No Vulkan: the game falls back to OpenGL.** It logs `graphics: Gl (…): fallbacks: …` and
  runs with the 2D layer composed on the CPU (a little more CPU time per frame); the picture is
  the same apart from a few pixels. `WGPU_BACKEND=vulkan` (or `dx12`) insists on a backend,
  `WGPU_BACKEND=gl` tries the fallback ([docs/building.md](docs/building.md#opengl-fallback)).
* **No sound**: the game plays through ALSA on Linux (PipeWire and PulseAudio provide it).
  `--mute` starts silent.
* **The controller does nothing**: check what arrives with `shuppatsu pad monitor`. It prints the
  pad and its mapping, every button and axis as the gamepad library names it, and the Xbox-layout
  reading (sticks, LT/RT travel 0–1, held buttons) with the notches. With `hybrid_input` off,
  choose a controller mode (4–6) in the options.
* **The controller does not vibrate**: run `shuppatsu pad rumble`. It says whether the pad
  supports vibration and, on Linux, the kernel driver, the node's force-feedback
  capabilities and whether you may write to it (`/dev/input/event*` needs write access).
* **A setting has no effect**: a bad value in `config.toml` is reported in the log and only
  that setting is ignored; a flag or environment variable overrides the file.
* **Start over with the settings**: delete `config.toml` (keep `eeprom.dat`, your save).
* **Reporting a visual or UI issue**: press **F12** (or **View**, the two-squares button, on a pad) the moment you
  see it. The game keeps running and saves a mark: the frame as a PNG, the state of the run,
  the settings and the inputs so far, in `~/.local/share/shuppatsu/marks/` (Windows:
  `%APPDATA%\shuppatsu\marks\`). Attach that folder to the report: its `reproduce.sh` renders
  the same frame again headless. Marks stay on your machine until you share them
  ([docs/marks.md](docs/marks.md)).

## Building from source and development

```sh
nix develop                     # Rust, Vulkan, Wayland/X11, bchunk, 7z, Ghidra, Wine, mingw
cargo build --release -p shuppatsu
target/release/shuppatsu
```

Without Nix you need a recent stable Rust toolchain and, on Linux, the ALSA and libudev
development files plus pkg-config; at run time the Vulkan loader, Wayland or X11 and
libxkbcommon. The Windows zip is cross-compiled from the dev shell with
`scripts/package-windows.sh` ([docs/building.md](docs/building.md)).

```sh
cargo test                      # data tests skip unless SHUPPATSU_DATA_DIR is set
cargo clippy --all-targets -- -D warnings
cargo fmt
nix build                       # the package
```

The workspace:

| Crate | |
|---|---|
| `shuppatsu-formats` | parsers for every original file format, and the MPEG-1 decoders |
| `shuppatsu-engine` | the deterministic simulation: physics, signals, timetable, scoring |
| `shuppatsu-render` | the wgpu renderer: route, scenery, cab, HUD, text |
| `shuppatsu-audio` | mixer, sound effects, music |
| `shuppatsu` | the program: window, input, menus, settings, localisation |
| `shuppatsu-tools` | inspection and export (`shuppatsu-tools` lists the commands) |
| `shuppatsu-hook` | a 32-bit proxy DLL used only to measure the original under Wine |

**How fidelity is checked.** `shuppatsu-hook` runs inside the original game under Wine and logs its
state every tick. `shuppatsu-tools trace-replay` and the tests replay those recordings through the
new engine from the logged inputs alone and compare every value. The reverse-engineering notes,
each claim with its evidence and confidence, are in [docs/re/](docs/re/); the disc analysis is
[docs/recon.md](docs/recon.md).

### Contributing

* **Bug reports**: describe what happened, attach the newest log (`~/.config/shuppatsu/logs/` on
  Linux, `%APPDATA%\shuppatsu\logs\` on Windows) and, if useful, a screenshot. For something seen on
  screen, attach an [issue mark](docs/marks.md) (F12) instead. Reports from real Windows
  machines, gamepads and Densha de GO! controllers are especially welcome.
* **Translations**: the strings live in [`locales/`](locales/);
  [docs/localisation.md](docs/localisation.md) explains the format and how to add a language.
  Corrections to the English are welcome too, as are confirmed readings of the staff names
  marked `reading?` in [`locales/en.toml`](locales/en.toml).
* **Never commit game data**: no disc images, extracted files, executables, decompiler output,
  traces or screenshots of the game. They belong in the gitignored `data/`, `re/`, `out/` and
  `wine/`. [CLAUDE.md](CLAUDE.md) has the project's rules.

## Legal

* This is an unofficial fan project. It is **not affiliated with, endorsed by or connected to
  TAITO Corporation, Square Enix, Unbalance Corporation, East Japan Railway Company, JR East
  Marketing & Communications or any other rights holder.** *Densha de GO!* is a trademark of
  TAITO Corporation; all other trademarks belong to their owners.
* **No game files are included** in this repository, its releases or its Nix package, and the
  program never downloads any. You need your own original disc. All game content (art, sound,
  music, routes, video) comes from that disc at runtime.
* The engine is new code. The original was studied to document its behaviour (in
  [docs/re/](docs/re/)), and the engine was written fresh from those notes, not copied from the
  original program.
* The disc's copy protection is neither analysed nor bypassed: the engine reads the files you
  extracted and does not need the disc in a drive.

## About the use of AI

This project was built with extensive help from an AI coding assistant (Anthropic's Claude,
through Claude Code), working under the direction of the maintainer, who set the goals and the
rules, made the design decisions and reviewed the results. Most of the code, the
reverse-engineering notes and the English translation were written by the assistant.

Correctness was checked rather than assumed: the game rules are verified by replaying
recordings of the original game value for value, there are several hundred automated tests,
and the visual and audio work was compared against the original in screenshots and captures.

Some parts are machine-made and less certain, and corrections are welcome:

* the **English translation** was not written by a professional translator;
* the **subtitles** were transcribed from the voice clips with a speech-recognition model
  (Whisper) and then translated; a few short, radio-filtered lines are best guesses (marked
  in [docs/localisation.md](docs/localisation.md));
* about twenty **staff-name readings** could not be confirmed from any source and are marked
  `reading?` in [`locales/en.toml`](locales/en.toml).

## Credits

* **Densha de GO! 2 Kōsoku-hen 3000-bandai**: © TAITO 1996, 2000; Windows version by
  Unbalance, with the cooperation of JR East Marketing & Communications, Hokuetsu Express and
  others. The original staff are credited in the game's own staff roll, which this engine
  shows in full.
* **M+ FONTS** (M+ 2 Medium), bundled for the translated text, under the SIL Open Font License
  1.1 ([assets/fonts/OFL-Mplus.txt](assets/fonts/OFL-Mplus.txt)).
* Built with Rust and [wgpu](https://wgpu.rs), winit, glam, bytemuck, cpal, gilrs, fontdue,
  encoding_rs, pelite, serde, toml, thiserror and anyhow. Reverse engineering with Ghidra,
  Wine, bchunk, 7-Zip and unshield; subtitles transcribed with
  [whisper.cpp](https://github.com/ggml-org/whisper.cpp).
* Staff names and background: the [shmuplations.com](https://shmuplations.com/densha/)
  developer interview, [MobyGames](https://www.mobygames.com/game/29765/densha-de-go-2/) and
  [raido.moe](https://raido.moe/staff/n64/n64_densha_de_go_64.html).

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). The bundled font is under the SIL OFL 1.1.
