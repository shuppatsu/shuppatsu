# RecompLauncher listing

Shuppatsu was submitted at https://recomplauncher.com/submit?platform=pc on 2026-12-30 (v0.1.1)
and approved on 2026-12-31: https://recomplauncher.com/game/shuppatsu (catalog id `shuppatsu`,
origin `dc`, systems `windows`, `linux`, `macos`).
This records how and what was sent, so later updates and resubmissions match it.

## Account

Since 2026-12 the form only accepts a GitHub project from a signed-in RecompLauncher developer
account, so it can confirm the project is yours. The project uses its own GitHub account,
`shuppatsu-dev`, an owner of the `shuppatsu` org, never a maintainer's personal account:

- RecompLauncher signs in through a GitHub app called "RecompStore" (same service, older name).
  The user sign-in reads the account's email addresses; the developer sign-in reads public data only.
- New developer accounts are approved by hand (about a day), after a short application.
- The repo belongs to the org, so `shuppatsu-dev`'s org membership must be **public**: with a
  private membership the form refuses it ("That repo belongs to shuppatsu, not your GitHub").
- Replies go to the account's email; the submission's status is in the developer hub (/dev).

## Entry

As sent:

| Field | Value |
|---|---|
| Name / made by | Shuppatsu |
| Repo | `github.com/shuppatsu/shuppatsu` |
| Version | 0.1.1 (the form read 0.1.0 at first; check it on every submission) |
| Builds | Windows, Linux, macOS (macOS marked untested in the description) |
| Game | "Densha de GO! 2 3000" (1998) from the form's game list |
| Original console | Dreamcast (the disc most players can get; the Windows disc works too) |
| Features | Widescreen, Ultrawide, 4K, High FPS, HD Textures, Controller, Keyboard & Mouse, Rumble, Multiple Languages, Fan Translation, Subtitles |
| Achievements | Not yet |
| AI tools | Yes: Code, Art, Writing. "Written with Claude (Anthropic): code, docs and translation, and the logo and art." |
| Links | the repo; the showcase video https://youtu.be/h2r0K32E-Ww |
| Use This Game's Art | off (it would fill empty slots with the publisher's box art) |
| Handheld | Steam Deck: not claimed until tested on one |

**Blurb:**

> Densha de GO! 2 3000-bandai as a native PC game: widescreen, high refresh rates, English and
> controllers, from your own Dreamcast or Windows disc.

**Description:**

> Shuppatsu is a new engine for Densha de GO! 2 Kōsoku-hen 3000-bandai, not an emulator. It reads
> the routes, art, sounds and the original's own tables from your disc and drives exactly like the
> original, checked against recorded runs of it.
>
> What it adds:
> - Widescreen and ultrawide, with no scenery popping in at the edges
> - High refresh rates: smooth motion over the original 30 Hz simulation
> - A full English translation with subtitles for the voices (or the original Japanese)
> - Twice the draw distance, anti-aliasing and texture packs
> - Gamepads, keyboard, and the Densha de GO! controllers
>
> What you need: the 3000-bandai disc, Dreamcast or Windows, as an image: .gdi, .chd, .cue/.bin,
> .mdf/.mds or .iso. The game is no longer sold, so that means your own original disc. Easy Setup
> imports it once and checks every file; nothing from the game is included.
>
> Builds for Windows and Linux; the macOS build is new and not yet tested on a real Mac. Open
> source, from github.com/shuppatsu/shuppatsu.

**Credits:**

> Shuppatsu: engine, translation, logo and art, written from scratch (open source). Original game:
> Taito; Windows release: Unbalance. Translation font: M+ 2 (SIL Open Font License).

The final step has a box confirming the project is yours and includes no game files; the
maintainer ticks it and sends the form.

## What the listing gets from the release

`recomplauncher.json` in every release package (docs/building.md, "Continuous integration and
releases") gives the page Easy Setup (the disc input and the import as the setup step), saves,
logs, six settings and the exit-code messages. The input has no `check`: the launcher's `iso9660`
check names one file in the disc's top folder, and the Dreamcast and Windows discs share none
(`DENGO3K.ICO` is Windows-only); the schema also names no `.chd` support for it. The import
verifies every file instead and exits with 11 on another disc. The label names `.cue` and `.gdi` so
the launcher passes the sheet itself, not its first data track: on the Dreamcast disc that is the
low-density track, not the game's. There are no `dumps`: Redump values could not be verified, and a
three-track MDF would not match Redump's per-track files anyway.

On Linux the launcher unpacks the AppImage, deletes it and starts `AppRun` from the folder
(`APPDIR` set, `APPIMAGE` unset), reading `recomplauncher.json` at the folder's root. v0.1.1 was
checked that way: unpacked, `AppRun import --progress --game=<Dreamcast .chd>` run from another
folder imported and verified the game. The form's build step found the file in the Windows zip,
the AppImage and the macOS zip.

## Art

Nothing derived from game data goes into this repository (CLAUDE.md, rule 1), and renders of the
running game are such data, so the pictures are rendered into the gitignored
`out/screenshots/upload/` and uploaded to RecompLauncher, which hosts them. Uploaded through each
picture's "Add Image" dialog, tab "Upload Your Own" (8 MB per picture at most):

| Slot | File | Made from |
|---|---|---|
| Icon | `assets/logo/gen/icon-512.png` | the project's own logo |
| Backdrop (3840×2160) | `recomplauncher-hero-3840x2160.png` | `hero.ppm` below |
| Grid (920×430) | `recomplauncher-grid-920x430.jpg` | the backdrop cropped, darkened at the top, the station-board logo 560 px wide |
| Cover (800×1200) | `recomplauncher-cover-800x1200.jpg` | `cover.ppm` below |
| Logo | `recomplauncher-logo-1280x320.png` | `assets/logo/header-dark.svg` at 1280 px, transparent |
| Screenshots | `shuppatsu-tokaido.jpg`, `shuppatsu-hokuhoku.jpg`, `shuppatsu-akita.jpg`, `compare-shuppatsu-16x9.jpg` | below |

The form's previews crop every picture to a small landscape box; the files arrive whole.

### Screenshots

Large projects keep gameplay images out of their code repositories: on their own website
(Ship of Harkinian, OpenMW) or as a GitHub attachment in the README (devilutionX). Ours are
README attachments, uploaded from an org account (not a personal one), and the art above.
They are rendered headless into the gitignored `out/screenshots/`:

```sh
printf '0 0 0\n200 5 0\n' > go.txt     # power notch 5 from tick 200
E="--lang en --hud-layout enhanced --msaa 8 --draw-distance max --hud-upscale --anisotropic 16 --inputs go.txt"
# the original as it ran: 640×480, Japanese, every enhancement off
O="--lang ja --hud-layout original --no-msaa --draw-distance original --no-wide-visibility
   --no-far-traffic --no-max-lod --no-even-track-width --no-early-activation --no-distance-fade
   --no-fine-depth --no-wide-weather --inputs go.txt"
shuppatsu play 15 $E --size 3840x2160 --shot 3000:tokaido.ppm   # Amagasaki, a 223 passing
shuppatsu play 9  $E --size 3840x2160 --shot 3000:hokuhoku.ppm  # Saigata, 131 km/h
shuppatsu play 18 $E --size 3840x2160 --shot 3000:akita.ppm     # Yarimiuchi, signal, snow
shuppatsu play 16 $O --size 640x480 --shot 1200:compare-original-4x3.ppm   # shown ×2, point-sampled
shuppatsu play 16 $E --size 1708x960 --shot 1200:compare-shuppatsu-16x9.ppm
A="--size 3840x2160 --msaa 8 --draw-distance max --anisotropic 16"         # no HUD
shuppatsu shot keihin1c.com --at 650 $A --out hero.ppm     # Keihin-Tōhoku at sunset, two trains
shuppatsu shot keihin1c.com --at 1450 $A --out cover.ppm   # a crowded platform
```

The cover is the centre 2:3 of `cover.ppm` at 800×1200, darkened at the top, with the
station-board logo (`assets/logo/header-dark.svg`, 720 px wide) over it.

The before/after pair is one moment approaching Yūrakuchō (a Yamanote train coming, a Shinkansen
alongside): the original at its 640×480 against 16:9 with every enhancement on. Past the
original's 320 m, the office towers and Tokyo Tower appear. Uploaded images and where they are used
are listed in the README's top comment once uploaded.

## Since it is listed

- The README badge and links point at https://recomplauncher.com/game/shuppatsu.
- New releases reach the launcher from GitHub; the `recomplauncher.json` in each package is what
  it reads, so changes to inputs, settings or exit codes ship with a release.
- Picture or text changes go through the developer hub.
