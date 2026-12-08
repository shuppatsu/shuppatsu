# Localisation

Status: infrastructure and an English catalogue are in place. Translated text is **off by
default**; nothing changes unless a language and a font are configured. Not yet wired into the
game loop (see "Integration" below).

## Why it works this way

The original has no text renderer. Every string on screen (HUD labels, messages, signal
captions, menus, station names) is pre-rendered tile art: a `tbl.rom` tilemap of `cg.rom`
tiles, drawn through a sprite slot (docs/re/hud.md §4, menus.md §1.2, audio-text.md §7). Menu
labels are sub-rectangles cut out of large "string sheets" by 6-byte descriptors in the exe.
There are no Japanese strings to translate, so the art itself is the source text, and it is read
from the user's disc at runtime like everything else.

A translation therefore replaces the art of a sprite with text drawn into the same pixel
rectangle. The layout (positions, sizes, timing, palettes) stays the original's.

## Catalogue: `locales/<lang>.toml`

Keyed by the sprite's identity in the original:

* `[tbl]`: a `tbl.rom` tilemap id (`0x206 = "TIME"`), as a whole, or one `rect` of it in
  tiles.
* `[sheet.<tbl>]`: a label on a string sheet. Integer keys are descriptor indices into the
  sheet's table in the exe; the tables are listed with their addresses in `SHEETS`
  (`crates/shuppatsu/src/locale.rs`) and read from the user's exe at runtime. Named keys with an
  explicit `rect` cover labels without a known descriptor (most screen headers, the
  replay mark).
* `[dreamcast.tbl]`, `[dreamcast.sheet.<tbl>]`: the same, for data imported from the
  Dreamcast release only (docs/re/dreamcast.md §12). There such an entry replaces the shared
  entry for the same sprite; with the PC's data `[dreamcast]` is ignored. It holds the
  Dreamcast's own sheets (`DREAMCAST_SHEETS` in `locale.rs`: the title items, the dialog
  texts, the name-entry legends, numbered as the import numbers them) and the shared sprites
  whose Dreamcast art reads differently (options values, two screen headers). In
  `[dreamcast.tbl]`, `0x49a = false` keeps a shared entry off the Dreamcast's different art
  (it draws as it is).
* `[station_plate]`: the English name of each station with a plate, keyed by its station-name
  id, the index of the PC's plate table 0x46645c (`62 = "Yokohama"`, the PC's plate 0x4e1 in a
  comment). These are not sprite overrides: they feed the horizontal plate layout below. On
  Dreamcast data the stations named here are the ones that get a plate (`dreamcast_plates`).
* `[landmark]`: the English name of each landmark caption, keyed by the landmark sprite's
  tilemap id (`0x235 = "Yodo River"`). Not sprite overrides either: the kanji stay and the
  name goes on a line under them ("Landmark captions" below).
* `[ui]`: the port's own screens, which have no original art (the settings screen,
  settings.md "In the game"): string ID → text (`lang = "Language"`, `lang_desc = "…"`). The
  IDs are listed by `known_ui_key` in `crates/shuppatsu/src/front/port_settings.rs`; an
  unknown one is an error. `locales/ja.toml` holds `[meta]` and `[ui]`: the Japanese of
  these strings, written for the port, and the sprite entries of port-made cells: `port_label`,
  the options list's seventh row, and on Dreamcast data the title menu's `quit`, `calibrate`
  and `calibrate_6` (`ja` stays the identity for every sprite of the original). A string
  missing in a language falls back to English.

Values are a string, or a table with `text` and options:

| Option | Meaning |
|---|---|
| `region = [x, y, w, h]` | Replace only these pixels (relative to the sprite); the rest of the art stays. Used where text shares a sprite with gauges, digits, icons or Latin art. |
| `parts = [{ region, text }, ...]` | Several regions in one sprite (e.g. a label and a unit). A part's `text` may be `""` when another part has text: its lettering is erased and nothing is written there (a word that runs past a divider, the shock meter's last ー). |
| `align` | `center` (default), `left`, `right`. |
| `style` | `auto` (default), `plain` (lettering on transparency: the old art is removed), `boxed` (a plate or box: the backdrop is kept, the old lettering painted over). `auto` picks `boxed` when more than 35 % of the region's edge is opaque. |
| `vertical` | Rotate 90° clockwise (reads top to bottom). |
| `layout` | `ink` (default): the text is laid out in the original lettering's ink box with its own ink centred. `cell`: in the whole region, with the baseline set by the font (a capital's top to a descender's bottom centred; a full-height kanji for Japanese text), so the items of a column share a left edge and a baseline whatever the art's margins and whatever letters they have (the options labels and values: "m" under "Normal"). The size still follows the lettering. |
| `outline` | Plain style: 1-px outline in the art's second colour (default on). An outline found in the original lettering ("Shadows, outlines and gradients" below), with its outer outline if any, is drawn instead, in either style; `false` turns them off. |
| `shadow` | The drop shadow under the text: `true` (default: as found in the original lettering), `false` (none), `[dx, dy]` (a copy that many original pixels away, in the shadow colour found in the art, else its second lettering colour) or `[dx, dy, "extrude"]` (the strokes swept there, a solid extrusion like 時間切れ's). |
| `shadow_ink = [x, y, w, h]` | Look for the lettering's shadow and outline in this rectangle of the sprite instead of the part's region. |
| `gradient` | `false`: one text colour even where the original strokes are a vertical gradient (default `true`). |
| `group_outline` | Plain style, with a `shared_group`: the outline takes the commonest outline colour of the group's parts on the same tilemap instead of the art's own (the options values: オン and オフ cast a darker shadow, index 125, than the other values, index 1). |
| `backdrop` | Boxed style: `art` (default, the backdrop as drawn) or `solid` (the backdrop's opaque colour fills the transparent half of a dither too, so the text never sits on the dither; the signal captions) or `grid` (an LED panel whose dots, on a 4-pixel grid, are drawn over the lettering too: the face is the region edge's commonest value, a 4×4 class filled at least 3/4 by one value over the region is a dot, the face counts as backdrop in every class because the dots stop short of the panel's edges, and the dots are drawn over the English too; the EF63 shock meter 0x2da). |
| `group` | Parts of one entry with the same group name are drawn at one size, the smallest any of them fits at (the words of one callout cell). |
| `shared_group` | The same across entries: every part with this name, in any entry of any sheet or tilemap, is drawn at the smallest size any of them fits at (the items of one menu list: the title items `title.items`, the options labels and values, the route select's line names). Names are global, so they carry a screen prefix. |
| `font` | `body` (default) or `display`: which font list draws the text ("Fonts" below). On an entry it is the default of its parts; a part can set its own. |
| `line_height` | Lines this many font sizes apart instead of the font's own line height (e.g. `1.1` for two lines in the signals' caption band). |
| `ink = [x, y, w, h]` | Boxed style: the lettering colour is taken from this rectangle of the sprite instead of the region. For lines whose own lettering is mostly grey antialiasing (small half-width glyphs such as `E311` or `140km/h` in the stage-intro cards, which take the colour of their title). |

`\n` breaks lines; the font size is fitted to the rectangle. Comments in `en.toml` give each
sprite's role, a short Japanese label for identification and the pixel size (decided: these
labels stay, as a translator's reference, the same practice as docs/re).

Colours always come from the slot's palette: a part stores palette *indices* picked from the
original art (for plain text the commonest colour inside the strokes and the second for its
outline, where a drop shadow that outnumbers thin strokes is told from them by lying down and
right of them, オン / オフ in the options; for boxes the backdrop's 2×2 pattern and the
lettering's colour), so the palette swaps the game uses for colour variants (white/yellow/red
digits and labels, highlighted menu items) recolour the text too.

Rules: `ja` is the identity (no overrides of the original's sprites; `ja.toml` names only the
port's own cells). Any sprite that is not in the catalogue, or is shown
through a sub-rectangle the catalogue does not name, draws the original art. A catalogue that
does not parse (unknown fields, bad keys, a descriptor index out of range, two entries for one
sprite) is an error, not a silent fallback.

### Checking the regions

A region must cover the original lettering and nothing else, and the English is sized from the
lettering inside it (its ink box across the reading direction), so three things go wrong with a
region that is a pixel off: lettering left outside it stays visible beside the English (the top
row of 通過駅, the 。 at the end of a navigator hint); a region reaching onto a border, bevel or
dither edge paints it over with the backdrop; and those border pixels count as lettering, so
the English comes out at the size of the panel instead of the size of the kanji.

`shuppatsu_render::text_audit` finds these with the renderer's own reading of the art
(`RegionScan`: the backdrop per 2×2 parity class from the region's edge, lettering = opaque and
not backdrop). Per part it reports, in sprite pixels:

| Class | Meaning |
|---|---|
| `leftover` | lettering strokes cut by the region's edge: the pixels outside stay visible |
| `nearby` | lettering wholly outside the region, level with it and within 4 px (in a box, also on its panel): probably the next character |
| `intrudes` | other art mostly outside the region reaching into it (a sign's post, a gauge): erased inside it |
| `border` | frame pixels inside the region (a run of lettering touching the void, a rule or bevel nearly as long as the panel, a frame round the region, or a thin piece of one) |
| `off-panel` | more than a third of one side of a box region on the void (the art's end, a dither edge) |
| `beyond-art` | a box region past the sprite's opaque extent |
| `backdrop` | the backdrop read from the edge is not the face (the edge lies on a frame), is striped, or is clear (lettering on transparency that `auto` took for a box) |
| `sizing` | the renderer's ink box differs from the lettering's own (frame pixels or foreign art counted) |

`shuppatsu label-audit` runs it over every part of a catalogue (default `locales/en.toml`) and
writes `out/explain/label_audit/report.md` with a magnified crop per flagged part (the
original with the region outlined in cyan and the findings dotted: red leftover, orange nearby,
blue intruding art, yellow frame, magenta off-panel; next to it the English as drawn).
`parts.tsv` lists every part with the ink box its English is sized from (for comparing two
catalogues or renderers). `--only <key>` restricts the crops, `--all-crops` crops unflagged
parts too, `--dump <tbl>` prints a tilemap's palette indices as text with rulers (for
measuring a region), `--palette <n>`
picks the crops' palette (default 4; art the palette draws in too few colours gets false
colours). The data test `english_regions_fit_their_art` keeps the English catalogue at no
findings outside `ALLOW` (`crates/shuppatsu/src/label_audit.rs`), each allowance with its
reason, and fails when an allowance is no longer needed. Measured bounds go in the catalogue's
comments, as for the distance plates.

### Shadows, outlines and gradients

Much of the original lettering is not flat, and the English repeats what it finds
(`crates/shuppatsu-render/src/lettering.rs`), in the art's palette indices (so palette swaps
still recolour it) and at its offsets and widths in original pixels (scaled to the canvas):

* **Drop shadow.** One lettering colour is a copy of the strokes shifted by `(dx, dy)`: at
  least 80 % of its pixels lie `(dx, dy)` from the strokes, at least 80 % of what such a copy
  would add is that colour, at most half as many lie `(−dx, −dy)` from them (an outline lies on
  both sides), and it spans at least 60 % of the strokes' extent with at least a quarter of
  their pixels (a split-flap gap or a rule is not a shadow). The strokes must be at least 20 %
  of the lettering. Where no single offset explains it, the strokes *swept* to the offset (every
  offset in the box from (0, 0)) may: 時間切れ's black is such an extrusion up and left, (−2, −2).
  The English's box gives up the shadow's offset on its side, as the original's ink box
  includes the shadow.
* **Outline.** The fill never touches non-lettering (90 % of its pixels have four lettering
  neighbours), the rim colour fills at least 80 % of the ring of pixels round the fill (grey
  antialiasing does not), and 85 % of the rim lies within `width` (1–3) pixels of the fill. A
  found outline is drawn in boxes too (the station-name and departure banners, 急制動, ATS作動,
  非常ブレーキ使え), and at its width; plain parts with a one-pixel outline keep the plain
  outline above.
* **Outer outline.** A second rim round the outlined strokes in a third colour, found the same
  way round the fill and its outline, with two allowances: at least 60 % of the ring (not 80 %:
  the rim has gaps where strokes meet), and clear pixels within 2 px of the region's edge left
  out (lettering cut by its 32-px row lost the rim there). Only without a shadow. The station
  result's lettering is yellow, a 1-px red outline, then 1–2 px of black (停止位置, 駅構内再加速,
  非常制動停車, 合計, オーバーラン, 減点, なし, 秒, and the time messages' 減点 and 秒). Before,
  such a part got the plain outline in the rim's commonest colour, which was the black where the
  black rim was complete and the red where the art touches the row's edge (非常制動停車), so one
  row of the result came out red and the others black. Both rims are drawn now (`paint`: the
  outer rim over the strokes dilated by both widths, then the outline), and the text keeps both
  widths inside the ink box.
* **Gradient.** Lettering on transparency whose strokes run through bands of colour from top to
  bottom (準備, 開始, 運転評価, 仕業検査, 連結失敗, 危険回避合格, the line-group headers): per
  row, the commonest interior colour in even and in odd columns (dithered bands keep their
  dither), rows in the outline's colour skipped; at least three colours. The rows are stretched
  over the English's own ink rows. Only for one-line text without a shadow or outline found.

`parts.tsv` of `shuppatsu label-audit` lists what was found per part (`effects` column; the
gradient's row colours).

Measured over `en.toml` (867 parts): 52 shadows of (3, 3) (the options' labels in both
colourings, the press-START line), one swept (−2, −2) (時間切れ), 1-px shadows on the line
plates (1, 0), the coupling balloon (1, 1), 乗務記録 (1, 1) and the 難易度 header's highlight
(0, −1); 110 outlines in boxes (now drawn), 128 plain outlines (drawn as before, except the 23
with an outer outline, which draw both rims; counted at 866 parts); 19 gradients.
The thresholds are the constants in `lettering.rs`.

## Configuration

| Setting | Env | Argument |
|---|---|---|
| Language (default `ja`) | `SHUPPATSU_LANG` | `--lang <code>` |
| Body font list (TTF/OTF, `:`-separated: primary, then fallbacks; default: the bundled M+ 2 Medium, which is also appended as the last fallback) | `SHUPPATSU_FONT` | `--font <files>` |
| Display font list (same form; default: the body list) | `SHUPPATSU_DISPLAY_FONT` | `--display-font <files>` |
| Extra catalogue directory | `SHUPPATSU_LOCALE_DIR` | `--locale-dir <dir>` |
| HUD layout: `original` (default) or `enhanced` | `SHUPPATSU_HUD_LAYOUT` | `--hud-layout <layout>` |
| Presentation: `smooth` (default), `integer`, `nearest` | `SHUPPATSU_UI_SCALING` | `--ui-scaling <mode>` |
| Fixed canvas multiple 1..4 (default: follows the window) | `SHUPPATSU_UI_SCALE` | `--ui-scale <n>` |

These and every other port setting (one on/off switch per enhancement: `wide_weather`,
`save_on_change`, `one_line_captions`, …) are listed in one table in [settings.md](settings.md),
with their defaults, flags and what the original does instead.

### Settings: `config.toml` and the first-run language screen

The port's own settings live in `config.toml` next to `eeprom.dat`: `$XDG_CONFIG_HOME/shuppatsu/`
(default `~/.config/shuppatsu/`), `%APPDATA%\shuppatsu\` on Windows. `eeprom.dat` keeps the original's
options byte for byte; `config.toml` holds only what the port adds. Every key is optional; the
full list is [settings.md](settings.md):

```toml
lang = "en"               # en, or ja for the original art
hud_layout = "original"   # original or enhanced
ui_scaling = "smooth"     # smooth, integer or nearest
ui_scale = 2              # fixed canvas multiple 1..4 (omit: follows the window)
font = "/path/a.otf:/path/b.ttf"
display_font = "/path/c.otf"
fog = true                # the snow fog (renderer.md §13.9); false = as a fresh install
wide_weather = true       # and the other switches of settings.md
```

* Precedence: command-line flag > `SHUPPATSU_*` environment variable > `config.toml` > built-in
  default. Play, the front end and `view` read the file.
* Headless runs (`--shot`, the `shot` subcommand) never read it, so checks stay reproducible:
  they use the defaults, the environment and the flags.
* Unknown keys are ignored when read and kept when the game writes the file. A file that does
  not parse is reported and ignored (the defaults apply); a bad value (`hud_layout = "wide"`,
  `ui_scale = 9`) loses only that setting; a `lang` with no catalogue is dropped. The game never
  stops over the file.
* First run: when no language comes from a flag, the environment or the file, `shuppatsu`
  (the front end) opens with a language screen before attract: the Shuppatsu logo board
  (`assets/logo/`, embedded), then "Language / 言語" over
  **English** and **日本語**, the title menu's cursor frame, up/down (or the power lever) and
  Enter / pad confirm, the menu move and decide sounds. The choice is installed at once (`en`,
  or `ja` = the original art) and written to `config.toml` as `lang` (an existing file keeps its
  other lines and comments; a corrupt one is moved to `config.toml.bad`). It sets only the
  language: the HUD layout keeps its own setting (default `original`).
* Changing it later: the settings screen's first item (`lang`, group Text, applied at once),
  `--lang en|ja` for one run, or `lang` in `config.toml` (removing the line brings the screen
  back).
* Checking: the hidden flag `--first-run` forces the screen, also in headless shots
  (`shuppatsu --first-run --size 1280x800 --shot 12:out.ppm`); headless runs never write the file.
* Code: `crates/shuppatsu/src/config.rs` (`PortConfig`, `layered`, `store_lang`),
  `crates/shuppatsu/src/front/language.rs` (the screen, a pure state machine), `App::choose_language`.
* `fog` (decided enhancement `snow_fog`, on by default): the fog that the original draws only
  while it snows and only with DengoSetting's FOGENABLE. `--no-fog` / `--fog` override it for
  one run; headless runs use the default (on). It is one of the switches of
  [settings.md](settings.md), which all work this way (`SHUPPATSU_<KEY>`, `--<key>` / `--no-<key>`).

The bundled M+ 2 Medium draws every catalogue unless `--font` names others (it stays the last
fallback). Any TTF/OTF with Latin glyphs works as a primary font; DejaVu Sans Bold or Noto Sans
Bold are good starting points (on NixOS: `fc-list | grep -i dejavu`). The catalogue uses a few
non-ASCII characters (macrons as in "Ōmagari", the en dash, ◀ ▶ ▲ ▼). M+ 2 has no arrows
(← → ↑ ↓ ↔ draw as empty boxes; the name-entry legend once showed "Select: □ □ keys"), so the
catalogues use the triangles ◀ ▶ ▲ ▼ instead. The test
`locale::tests::bundled_font_draws_every_catalogue_character` checks every text of the built-in
catalogues against the bundled font (a macron vowel may fall back to its plain vowel). Built-in
catalogues (`en`) are compiled into the binary;
`<locale-dir>/<lang>.toml` overrides them, which is how a new language can be tried without a
rebuild.

## Fonts

Two font roles, each a `PATH`-style list (the primary font, then fallbacks for the characters
it lacks, e.g. the Japanese menu subtitles):

* **body** (`--font`): everything not marked otherwise;
* **display** (`--display-font`): text marked `font = "display"` in the catalogue, and the
  station banners (`[caption]` `banner_font = "display"`).

Without a display font, display text is drawn in the body font, so a single `--font` looks
exactly as before. The display list needs its own fallbacks: a Latin-only display font
followed by the body font (`--display-font Michroma-Regular.ttf:MPLUS1p-Black.ttf`) keeps
macrons and kana drawable. Free-text widgets (captions, banners, plates, landmarks, route
board) take the role from their `TextStyle::font`; `SpriteBank::set_display_label_font`
installs the display label font next to the body one.

Size groups (`group`, `shared_group`) span roles: a group's parts share one **capital
height** (the ink height of `H`), not one font size, so a display word and a body word in one
group still read as the same size although the fonts' proportions differ. With a single font
this is the same as one font size.

What `en.toml` marks as display, and why. The original's own Latin lettering (the small
"Arcade Mode" subtitles of the main menu) is a wide, square, technical face in the
Microgramma family, used for **titling**; the rest of its text is heavy Japanese gothic
lettering. The display role follows that split: display for short headings that name a
screen or announce an event, body for anything read as information, at small sizes, or next
to digits.

| Display | Why |
|---|---|
| Screen headers, sheet 0x54d (Select Line, Select Train, Main Menu, Controls, Difficulty, … Brake Lever Setup) | One title per screen, large, on the header bar. |
| Main-menu item titles, sheet 0x513 (Arcade Mode, Game Settings, Rankings, Quit Game, Calibration) | The original pairs them with its Microgramma subtitles. The Japanese subtitles that replace those stay body (the display font has no kana; body has them). |
| Station banners (`[caption]` `banner_font`) | The big centred yellow-on-navy announcement. The small green captions stay body. |
| Time-message headlines: 0x1be, 0x1ac Bonus, 0x1af, 0x1b0, 0x1b1, 0x1b2, 0x1c5, 0x1c6, 0x1c7, 0x1c8, 0x1ce, 0x258, 0x259 On Time | The popup's headline, the event itself. |
| Result header 0x1a0 | The station-result screen's title. |

Kept on the body font: HUD labels (gauges, distance panel, lamps), navigator hints, the
small captions, signal and sign captions, station plates, landmark names, the route board,
legends, options labels and values, dialogs, the report card, and the words around digits in
the time messages (0x1ad "Penalty", 0x1bd "sec"), which sit in the digits' line and are read
with them. A wide display face would also be too wide for most of these boxes and get
shrunk well below its neighbours.

## UI scaling

Decided by the user (enhancements). The 2D layer (sprites, HUD, menus, translated text) is
composed (on the GPU, docs/performance.md §3) into a canvas of 640×480 × the *canvas multiple*
(`SpriteLayer::scale`),
widened to the window's shape in the enhanced HUD while driving and, in every layout, on the
menus (`wide_menus`, menus.md §14). Three settings, independent of
each other (`crates/shuppatsu/src/presentation.rs`, `crates/shuppatsu-render/src/overlay.rs`):

* **Layout** (`hud_layout`). `original`: the original 4:3 layout, centred, at any resolution
  and multiple. `enhanced`: the driving HUD on a canvas of the window's shape with its groups at
  the edges (`wide_hud`, hud.md §6.4) and the wider station plates, horizontal and bilingual
  with a translation (`wide_plates`, below). Until this split, `ui_scale` 2 and up switched
  the enhanced layout on; it no longer does.
* **Canvas multiple.** Follows the window height unless `--ui-scale` fixes it
  (`overlay::auto_multiple`, capped at 4). With `smooth`/`nearest` it is `ceil(h / 480)`, so
  text is always rasterised at or above the window's resolution and the presentation only
  shrinks, by 1/2 to 1 (800 → 2, 1080 → 3, 1440 → 3, 1600 → 4; 2160 → 4, enlarged ×1.125 by the
  cap). With `integer` it is `floor(h / 480)`, the largest canvas that fits whole (800 → 1,
  1080 → 2, 1440 → 3, 2160 → 4). A resize recomputes it every frame (cheap); only when it
  changes are the translated text sprites rasterised again (`presentation::rescale_text`, via
  `locale::install`), the canvas re-made and recomposed and the overlay texture resized, so a
  drag rebuilds at most once per multiple crossed. Label masks are cached per size.
* **Presentation** (`ui_scaling`), one factor for x and y, never stretched:
  * `smooth` (default): sharp bilinear in the overlay shader, no extra pass. Per axis the
    canvas is (conceptually) enlarged with nearest neighbour to the smallest whole multiple
    `p = ceil(target / canvas)` at least the target, then sampled with one bilinear tap: inside
    a canvas pixel the sample is its centre, and within `0.5 / p` of a pixel edge it ramps
    across (`overlay::sharp_bilinear_coord`). When the canvas is larger than the target
    (`p` = 1) this is plain bilinear. Every canvas pixel gets the same size; only edge pixels
    blend. Texels keep the original blit's alpha test (alpha < 0.5 is transparent) and are
    filtered premultiplied, in linear light, so edges blend with the 3D view without fringes.
  * `integer`: the largest whole multiple `k` of the canvas that fits, centred, unfiltered.
    The rest of the window shows the 3D view while driving and black around menus. The
    enhanced HUD canvas is `floor(width / k)` wide, so its edge anchors sit at the edges of the
    integer-scaled area; the 3D view's top edge moves down with the canvas
    (`presentation::band_top`) so the HUD band and the 3D band still meet. A window under
    480 high (k = 0) is fitted like `smooth`.
  * `nearest`: the earlier presentation, nearest neighbour at the fitting factor (uneven pixel
    sizes, dropped detail); kept for comparisons.

Play, the front end, `view --hud` and the headless `--shot` paths all use the same settings
(shots take the multiple from `--size`).

## Code

* `crates/shuppatsu-render/src/text.rs`: `TextOverride`/`TextPart` (what to draw), `rasterise`
  (fontdue, fitted into a rectangle, never writes outside it), `TextOverlay::build` (renders
  every override against the bank's art once, at load), `GlyphSource` (fontdue or a test stub).
* `crates/shuppatsu-render/src/sprites.rs`: `SpriteBank::set_text` installs an overlay. While
  composing, a slot whose `(tbl, resolved sub-rect)` has an override skips the art pixels inside
  the replaced regions and draws the text instead. With no overlay, composing is unchanged.
* `crates/shuppatsu-render/src/lettering.rs`: the shadow, outline and gradient of the original
  lettering, found and painted under the English ("Shadows, outlines and gradients" above).
* `crates/shuppatsu-render/src/text_audit.rs` and `crates/shuppatsu/src/label_audit.rs`: the region
  checker and `shuppatsu label-audit` ("Checking the regions" above).
* `crates/shuppatsu/src/locale.rs`: catalogue parsing, sheet descriptors from the exe,
  `Locale::lookup(tbl, sub_rect)`, `LocaleConfig` (env and arguments) and `install`.
* Free text and widgets: `SpriteLayer::widgets` (`crates/shuppatsu-render/src/sprites.rs`) hold
  port-only elements of enhancements: a fill, a down arrow, a tilemap clipped to a rectangle
  at any uniform scale (original pixels per art pixel; at a fractional number of canvas
  pixels per art pixel each canvas pixel is the area average of the art under it, the art
  enlarged with nearest neighbour and box-filtered, so only edge pixels blend, like the
  `smooth` presentation; at a whole number it is the plain pixel blit), and text.
  `SpriteLayer::add_text(layer, rect, text, Paint { palette, index }, cap)` draws a string
  into a rectangle (original pixels; drawn at the canvas resolution of `ui_scale`) in a
  palette colour, with capitals `cap` pixels high or as large as fits, uniformly scaled.
  Widgets are drawn after the slots of their layer, are cleared with the rect layer every
  tick, and are empty in the arcade default.
  The text uses `crates/shuppatsu-render/src/label.rs` (`LabelFont`: the language's font, installed
  by `install` with `SpriteBank::set_label_font`, masks cached per string and size).
  `SpriteLayer::add_styled_text` takes a `TextStyle` with an alignment, an outline colour
  (one original pixel around the text) and a backdrop colour (a box behind the text), used by
  the one-line captions. Widgets and fans take an edge anchor (`SpriteLayer::anchored`) for the
  wide HUD (hud.md §6.4).

## Station plates by HUD layout (enhancement `wide_plates`)

The original's station plates (hud.md §3.7) are two 32×96 plates with vertical kanji in the
top right, "from" (slot 0x83 at (493, 8)) and "next stop" (slot 0x85 at (552, 8)), with the
arrow 0x4b8 (slot 0x84 at (530, 48)) between them.

Decided by the user (enhancement):

* **The `original` HUD layout**: the original vertical plates with the Japanese art only, in
  every language. No horizontal plates, no romaji; the whole HUD is the original 4:3 layout,
  centred. (Japanese at multiple 1 is pixel-identical to the arcade default.)
* **Japanese keeps the original vertical plates in every layout** (they are its own
  script; only the HUD canvas is larger and, with `wide_hud`, the groups keep to the edges).
* **A translation in the `enhanced` layout** (`LocaleConfig::active`: a language other than
  `ja` with a font): the plates are laid out horizontally
  (`crates/shuppatsu/src/hud/plates_en.rs`), kanji with the translated name under them. The
  boxes grow on a wide canvas (enhancement `wide_hud`, hud.md §6.4). The vehicle picture's
  shift (below) belongs to this layout: with the vertical plates it stays where the layout
  table puts it.

640×480 coordinates, with `extra` = the widening (below):

| Element | Rectangle | Content |
|---|---|---|
| Backdrop | (490 − extra, 7) (98 + extra)×100 | the plates' black |
| "From" box | (492 − extra, 10) (94 + extra)×42 | #303030, the kanji name and the English name under it |
| Arrow | centred on the boxes, y 53, 11×9 | ▼ in the plates' yellow |
| "Next stop" box | (492 − extra, 62) (94 + extra)×42 | as "from" |

* **Width.** The plates are in the right group of the wide HUD. They grow to the left into the
  room that group gains over the centred 4:3 layout, up to 56 px: `extra = min(56,
  floor(side room))`, where the side room is half the canvas widening in 640×480 pixels
  (`SpriteLayer::side_room`). The vehicle picture (slot 0x1e, same group) moves left by the
  same amount, so nothing overlaps the centred remaining-time readout. At 16:10 the side room
  is 64 px, so the boxes are 150 px wide (1.6×); at 21:9 also 150. **At 4:3 there is no room**:
  the boxes stay 94 px wide.
* **Gap to the remaining time** (decided by the user): the vehicle picture keeps at least
  `MIN_GAP` = 4 px (640×480) clear of the remaining-time panel at every aspect from 4:3 up
  (`plates_en::RightGroup::fit`). Both edges are measured in the art at load: the leftmost ink
  of every vehicle picture of the cab table at the picture's 4:3 place, and the rightmost ink
  of 秒 (tilemaps 0x40d and 0x40e at the 秒 slot's x). Relative to the right group the panel is
  `side room` px further left, so the widening is capped at `floor(picture − panel − 4 + side
  room)`; when even the unwidened layout would come closer, the group (picture and plates
  together) is made uniformly smaller about the backdrop's top right corner (588, 7), just
  enough, the picture then drawn as a resampled sprite widget (its slot parked off screen like
  the plates'). Never stretched. With the data this never triggers: the pictures' ink starts
  at x 411 and 秒's ends at 405 (exclusive; the visible border at 403), 6 px at 4:3, and the
  gap only grows with the side room (exactly 6 + the fraction of the side room up to 16:10,
  14 at 16:10, more beyond), so every layout is unchanged. (An earlier version of this note
  said the picture touches 秒 at 4:3; measured, it does not.) A test checks the numbers
  against the data (`hud::tests::right_group_gap_from_the_data`).
* The kanji are the original horizontal station-name sprites (`HudTables::station_names`,
  `plain`, the captions' art), not a font. Their lettering index (0x1c, green in palette 4) is
  recoloured to the plates' yellow (palette 4 index 0xa) in a port-only palette, slot 0x7f,
  rebuilt every tick from palette 4; the box grey goes into an index the name sprites do not
  use. All indices are found in the art at load (the plates' commonest index is the backdrop,
  the second their lettering; the name sprites' commonest other than the backdrop is theirs).
* The sprite has a fixed size relative to the boxes at every canvas multiple (decided by the
  user): `KANJI_SCALE` = 0.5 original px per art pixel (half the original height, 14 px of
  640×480 for the common ink rows, a third of the 42-px box, like the other HUD lettering),
  the size it had at multiple 2. That is 1 canvas pixel per art pixel at multiple 2 and 2 at
  4 (plain pixel blits, unchanged), 1.5 at 3 and 0.5 at 1, drawn with the widget's area
  filter (previously 2 at multiple 3, a third larger, and 1 at multiple 1, twice as large).
  The palette recolouring is unchanged (the filter averages the recoloured palette colours).
  A name wider than the box is centred and clipped at both ends; since the size is relative,
  one list holds at every multiple: **no name is clipped**, even in a 94-px box (the widest,
  Hokuhoku-Ōshima, plate 0x4cf, is 164 art px = 82 of 94 px).
* The English name is `[station_plate]` text under the kanji, capitals 5 px high in a 94-px
  box and up to 7 px in a 150-px one (smaller if a long name needs it), centred, in the
  plates' yellow.
* State: the plate slots are set and cleared exactly as in arcade mode but parked off screen;
  each tick the HUD draws the boxes from the slots' current images, so they appear and
  disappear with the original plates. With neither plate shown nothing is drawn.
* **Dreamcast data** (enhancement `dreamcast_plates`, on by default): the Dreamcast has no
  plates (dreamcast.md §14), so the vertical layouts have none, but the horizontal ones are
  drawn for the stations `[station_plate]` names, the PC's 65. Each gets a port-only plate id
  (`hud::PORT_PLATES` + its name id, a tilemap no bank has) that goes through the same slots,
  set and cleared as on the PC. The boxes take the PC rows' palette 4 and layer 2 and the
  PC's black and yellow indices 1 / 0xa (the Dreamcast's palette 4 has the same colours
  there); the kanji are the Dreamcast's own name sprites (its station captions'). The
  train picture, which the Dreamcast puts where the plates go (x 462), takes the PC's place
  (411, 16); with the Dreamcast's remaining time further right (秒 inked up to 448) the group
  is made 0.77× at 4:3 and widens by 23 px from 16:10 on (test
  `hud::tests::right_group_gap_from_the_data`). Off: the Dreamcast's HUD, the picture at
  its own place.

## Captions and banners (enhancement `one_line_captions`)

Setting `one_line_captions` (on; `--no-one-line-captions` keeps the translated sprites,
[settings.md](settings.md)).

The station captions (slots 0x36–0x38) and banners (0x39–0x3b) are each three sprites:
name + 駅 + word (通過 / 停車 / 出発進行 …), hud.md §3.13. Translated sprite by sprite, each
word is fitted to its own box, so the long name comes out small and "Stn" / "Stop" big.

Decided by the user (enhancement, translations only; Japanese is unchanged): with a
translation and a font, each caption or banner is **one line of text at one size** across the
group's area, e.g. "Higashi-Kanagawa · Stop" ("Stn" is dropped). `crates/shuppatsu/src/
captions.rs` (`OneLine`):

* **Phrases** are `[caption]` in the catalogue, by kind: `depart_clear`, `depart_reduce`,
  `depart_caution`, `depart_restrict`, `pass`, `stop` and `name` (kind 6, the bare name).
  `{name}` is the station's name: the `[tbl]` text of the station's plain name sprite (the
  existing name table, e.g. `0xe6 = "Higashi-Kanagawa"`). A kind without a phrase, or a
  station without a name, keeps the three sprites.
* **Drawing.** The tasks, their timing (6 hidden updates, then distance or tick mode), the
  time-message hiding and the cancelling are the original's; only the drawing differs. The
  three slots stay empty and the task adds a text widget each update it would have drawn
  them. Captions are left-aligned from the caption's x (80) to the same margin on the right;
  banners are centred on the original's centre (x 320), at most 560 px wide.
* **The ending's station plate** (full ending, 0x417ab0, slots 0x36–0x38) is the same caption
  set: plain name sprite (0x4665c4), 駅 (0x465518) and 通過 / 停車 (0x465500); the data test
  `play::ending::tests::plate_is_the_caption_set` checks this. With the setting on it is the caption's line
  (`Captions::plate_line`: same text, size, colours and font), centred on x 320 at the plate's
  y, redrawn every update while the plate shows; off, or in Japanese, the three sprites.
  The clock labels under it (定刻 / 通過時刻, 到着時刻: one sprite each, 0x20a–0x20d) are
  already one sprite per label and stay as they are. No other screen draws the caption
  sprites: the attract demo is a `Play` and gets the setting with the cab HUD; the plain
  ending, the result replay and the bonus game have no station captions.
* **The ending's staff credits** follow the plate: with the setting on they are text in the
  same font, not the credit sprites (see "Staff roll" below).
* **Size**: capitals 0.75 × the original lettering height (`rasterise_sized`'s rule), measured
  from the 駅 sprite of the set; smaller only when the line does not fit.
* **Colours** come from palette 4 at draw time, so palette changes apply as on the art. The
  captions' 駅 art is plain: the line is its commonest colour (green) with a one-pixel outline
  in its second (dark). The banners' art is on a box (most of its edge is opaque): the line is
  the commonest colour that is not the box's (yellow) on a box of the box colour (navy), the
  sprite's full height and as wide as the text plus 4 px each side.
* **Fonts**: captions in the `[caption]` `font` role, banners in `banner_font` (`en.toml`:
  body and display, "Fonts" above).
* The landmark captions have their own enhancement (below); the time messages (word +
  digits) are not changed.

## Landmark captions (enhancement `landmark_names`)

Setting `landmark_names` (on; `--no-landmark-names` shows the plate alone,
[settings.md](settings.md)).

The landmark captions (course event 17, `Landmark_Show` 0x410a70 → task 0x410bd0, slot 0x3c,
hud.md §3.13) are 30 white plates naming bridges, rivers, roads and signal stations, one
sprite each (tbl 0x222–0x23f, widths in the exe table 0x466a20).

Decided by the user (enhancement, translations only; Japanese is unchanged): **Japanese on
top, English below.** With a translation and a font, the original kanji plate is drawn
exactly as in the original, and the `[landmark]` name is drawn on a small line directly under
it (`crates/shuppatsu/src/captions.rs`, `LandmarkLines`):

* **Look.** The plate's colours are read from the art at load (`Look`: most of the sprite's
  edge is opaque, so its commonest edge colour is the plate, white; the commonest other
  colour is the lettering, black), from palette 4 at draw time. The plate is extended
  downwards by the line: a fill of the plate's own columns (its opaque columns in the art),
  starting at its bottom row, and the text on a box of the plate colour (text width + 4 px
  each side), so a name longer than the plate widens the extension around its centre.
* **Size.** Capitals 6.5 original pixels high (13 canvas pixels at `ui_scale` 2), but at
  least 8 canvas pixels (8 original pixels at `ui_scale` 1); the line is the capital height
  + 4.5 px. Drawn at the `ui_scale` resolution with the sprite layer's text widget
  (`SpriteLayer::add_styled_text`), centred under the plate, at most 300 px wide.
* **Timing.** The line belongs to the landmark task: it waits the same 6 updates, is drawn
  every update the sprite is, hides with it under a time message and ends with it (distance
  run out, cancel, arrival or time-up).
* **Anchor.** Drawn with slot 0x3c's anchor (centred; `hud::anchor_slots` leaves the
  captions in the middle on a wide canvas).
* A landmark without a `[landmark]` name, or Japanese, shows the sprite alone.

## Route board (enhancement `board_names`)

Setting `board_names` (on; `--no-board-names` keeps the kanji only, [settings.md](settings.md)).

Before departure the board of hud.md §3.7 / §5 shows the route diagram (slot 0x7b, one sprite
per stage and stations served, e.g. 0x32a 秋田…大曲, 0x31e 直江津…犀潟): a white board with the
line and its station dots, and under each dot the station's name in vertical kanji (black
for stops, grey for stations passed).

With a translation and a font (enhancement, translations only; Japanese is unchanged) the
kanji stay and each station's romaji is drawn under its column
(`crates/shuppatsu/src/board_en.rs`):

* **Columns from the art.** At load every diagram the strip tables name is scanned: the board
  is its commonest colour, rows and columns opaque almost throughout are its frame, the first
  rows inked over half the width are the line, the names start at the first blank row below
  it. Ink columns closer than 6 px are one name. Each column keeps its ink extent, its last
  kanji row and its lettering colour (black or grey), which the romaji uses (palette 4).
* **Stations.** A diagram starts at the segment's start station: column `i` is station
  `station + i` of the stage (checked on stages 0, 5, 10, 12 and 19). The names are the
  station-name texts the one-line captions use (`[tbl]` of the plain name sprites), so a
  passed station without a plate (黒井 Kuroi) has one too.
* **Placement**, left to right: the first line under the column's own kanji, centred on the
  column, that touches no other column's kanji and no name placed before (on a crowded board
  such as 秋田–大曲 neighbouring names step down in turn); else broken at a hyphen or space onto
  two lines (Kita-/Ōmagari); a name whose kanji reach the bottom edge (羽後四ッ屋) is turned
  90° beside them, in the gap to the next column; failing all that it is drawn smaller (down
  to 70 %), and last of all narrowed into the room directly under its kanji.
* **Size.** Capitals 5.5 original pixels high (11 canvas pixels at `ui_scale` 2), at least 6
  canvas pixels; drawn at the `ui_scale` resolution with the sprite layer's text widget.
* **Timing.** Drawn every update while slot 0x7b shows a diagram, with its anchor, so the
  names come and go with the board (removed at departure tick `offset + 100`).

## Integration

Nothing calls this yet. Three edits turn it on for `shuppatsu play`:

1. `main.rs`, `parse_play_args`: take the locale options out of the argument list before the
   option loop, and keep them in the options (`PlayOptions` gets a
   `pub locale: crate::locale::LocaleConfig` field):

   ```rust
   let mut args: Vec<String> = std::env::args().skip(2).collect();
   // config.toml (unless headless), then the environment, then the flags it removes
   let locale = config::locale(&mut args, headless)?;
   // ... PlayOptions { ..., locale, }
   ```

2. `play.rs`, `run`: make the bank mutable and install the overlay right after it is built
   (`exe` is already parsed there):

   ```rust
   let mut bank = SpriteBank::new(/* as now */);
   let n = crate::locale::install(&opts.locale, &exe, &mut bank)?;
   if n > 0 {
       eprintln!("{}: {n} sprites translated", opts.locale.lang);
   }
   ```

3. Optionally the same `install` call in `HudView::load` (`main.rs`, the `view --hud` test
   HUD), and the three options in `USAGE`.

`install` is a no-op for `ja` and for a language without a font, so the call can be
unconditional. Composing stays `layer.compose(&bank, &mut canvas)`. `locale.rs` carries a
module-level `#![allow(dead_code)]` until these calls exist; remove it then.

## Coverage of `en.toml`

617 sprite entries (501 tilemaps and 116 string-sheet labels), 65 station-plate names and 30
landmark names.

* HUD: time labels, remaining time, line/vehicle plates (15), distance-panel headers (m and
  cm), handle labels, ATS lamp, cab-signal lamp, all 15 time messages with their sign and unit
  words, all 34 navigator hints plus the two horn variants, every signal caption (3-lamp,
  4-lamp, repeater, emergency: 37), every sign caption (27), station captions/banners and
  departure words, 85 station names (plain and highlighted), the 30 landmarks (`[landmark]`,
  under the kanji) and 通過, the progress strips, all-clear, emergency-brake, time-up and its
  9 advice balloons, the attract screen's line list (0x122; its blue stripes are not kept, the
  text has a 2-px extruded shadow instead so it reads over the white of the picture), the
  coupling bonus game and the EF63 bonus game's shock meter (衝撃メーター,
  合格範囲, 危険), the 13 stage-intro caption cards (0x39b–0x3a7,
  scene.md §9).
* Screens: station result rows, continue, run end (both grades), report card, lever check,
  departure board (header and all 37 flaps), route select (groups, difficulty, rank badges,
  Shizukuishi tags), records (header, 7 line and 13 series plates, legends), press START,
  the seven control-mode diagrams of Options → Controls (callouts only; the controller
  pictures 0x493–0x498 and 0x4a1 are not text), the controller calibration's 16 step prompts
  (0x52c–0x53b; the A-button picture stays), the ending's staff roll (32 credits, "Staff
  roll" below).
* Sheets: title items (5), options labels and values (2 × 31), pause/dialog texts (27), screen
  headers (13), name-entry legends (3), legend words (5: 選択 / キャンセル / 決定 / おわり /
  モード切替 by descriptor, 0x47c538; the key pictures beside them stay) and the replay mark.

Not catalogued, on purpose:

* Latin art that needs no translation: `great!` 0x1aa, `good` 0x1ab, `Professional` 0x2c7,
  `PRO` 0x2c8, `ATC` 0x3f, `888 km/h` 0x53, `EXCELLENT!` 0x1cd, `PAUSE` (0x544 #1),
  `ALL ROUND CLEAR`/`GAME OVER`/`CONTINUE` parts (kept by regions).
* Pictures and gauges with only numbers or symbols: brake B1–B8, power P1–P5, digits, stars,
  key/pad glyphs (0x4a6, 0x503), the name-entry symbol wheel (its katakana are input symbols),
  `〜` 0x30d.
* Text baked into pictures where replacing it would damage the art: the E3 coupling animation
  0x163–0x166. (The EF63 shock meter 0x2da was here until the `grid` backdrop, which keeps its
  LED dots over the English.)
  The vertical route diagrams of the pre-departure screen (0x31e–0x325, 0x329, 0x32a…) keep
  their kanji and get romaji under them ("Route board" above).
* Arcade-only, unreachable on PC: insert-coin texts 0x253, 0x254.

Regions marked `(est.)` in `en.toml` were measured by eye and should be checked in the running
game.

### Finding untranslated sprites

`SHUPPATSU_SPRITES_SEEN=<file>` (debug aid, headless `--shot` runs: the menus and `play`) writes
every sprite the run showed, one line each: tilemap, sub-rectangle, the first tick and whether
the catalogue translated it (`translated`) or the original art was drawn (`art`). Whole runs of
every stage come from the engine autopilot (`AUTOPILOT_SCRIPT`, dreamcast.md §17); with the
menu scripts and both releases' data, the sprites that were only ever `art` are the list to
look through. Survey 2026-11-30 (all 20 stages at difficulty 0 on PC and Dreamcast data, and on
PC data the attract, title, options, controls, calibration, lever check, route select, records and
name entry; on Dreamcast data, 2026-12-01, the attract, title, every Game Settings page, the
controls list, train select, rankings and the quit dialog, which added nothing new): 444
tilemaps drawn as art, all pictures, digits, gauges, Latin art or the by-design cases above
(station plates and landmark plates with the English under them, the route diagrams, the E3
coupling animation, the name-entry wheel, the records board's flip glyphs 系 / 形 that end a
class name such as 485系, the 3000番台 badge 0x123 / 0x443 of the title logo), except the attract screen's line list 0x122, now catalogued, and
the shock meter 0x2da (the `grid` backdrop). Two left on purpose: 終 (0x289, the name-entry
wheel's end key, whose legend おわり is already "End") and the 3000番台 badge (product
branding, like the title logo).

Survey 2026-12-07, over the paths the first one did not drive: the failure runs (overruns with
EB and re-power, dead stop, failed coupling, short stop with the idle bonus game, 60 m overrun,
derailment, buffer stop), the obstacle runs on stages 10 (all four difficulties), 14 and 15, a
continue, the stage 1 and 7 time-outs, an extra stage-4 run, and from boot the idle attract
with the Komachi movie and its skip, the menu walks, every options value page and a full
controller calibration in control mode 6. 536 tilemaps shown, 341 only as art, every one
checked on contact sheets: all by design as above except the calibration's step prompts
0x52c–0x53b (「マスコンレバーを 切 にして Ⓐボタンを押してください。」), which the first
survey's calibration run never reached (each appears only after the previous step's sample);
now catalogued. Scripts: the port's `SHUPPATSU_SPRITES_SEEN` over `play <stage> --inputs
<autopilot keys>` and front-end `--inputs` runs (keys from oracle captures, input.md).

## Staff roll

The ending's credits (menus.md §12.2) are one tile-art sprite per credit, so they are ordinary
`[tbl]` overrides: 0x3a8–0x3c8 and 0x2ae, in the order of the text tables 0x45811c (full
ending) and 0x457a5c (plain ending), which show the same sprites at other positions. Each
sprite is a black box; a staff card has the name on the left and the role on the right (often a
small category such as ソフト or サウンド above the role itself), and the parts follow that
layout. Everything else stays: the 電車でGO!2 logo, STAFF, the JR mark, the Stack Lab. logo,
GD / ID / GM2 HEAD, the GM R&D SECT#2 and TAITO logos (0x304, 0x15e), all Latin or pictures.

Decided for the roll:

* **Name order: given name first** (Western order), in every credit, since an English reader
  takes the first name as the given name. Hepburn with macrons as everywhere (Saitō, Kōji,
  Bandō, Ōnogi, Yūichi, Seiichirō).
* **Readings.** The credits print the names in kanji only, with no furigana or kana, so every
  reading is ours, taken from the kanji. Common readings are used; where a name has several
  usual readings the catalogue marks it `reading?` with the alternatives. Confirmed from
  published credits: Akira Saitō, Yukihiro Moriyama, Masaya Kinoshita, Masayuki Kikuchi
  (en.wikipedia, the shmuplations.com interview), and from MobyGames' Densha de GO! 2
  PlayStation credits Tetsushi Abe, Yoshikazu Kamata (not Kamada), Yoshikazu Aizu, Takashi
  Matsumoto and Norihiro Furukawa. Uncertain: 晃 of Iwai (Akira; Hikaru, Kō), 英貴 (Hideki;
  Hidetaka), 貴和 (Takakazu; Takawa, Kiwa), 一央 (Kazuhisa; Kazuhiro, Kazuo, Kazunaka), 隆史
  (Takashi; Takafumi; MobyGames romanises the same 隆史 "Takashi" for Takashi Nagao), 久美
  (Kumi; Hisami), 操 (Misao; Midori, Sō), 瓜田 (Urita; Uriuda), 国京 (Kunikyō; Kunigyō), 哲由
  (Tetsuyoshi; Tetsuyuki, Akiyoshi), 村樫 (Murakashi; Muragashi), 河田壮司 (Kawata Takeshi;
  Kawada, Sōji, Masashi; MobyGames gives no romanisation), 寿秋 (Toshiaki; Hisaaki), 山辺 (Yamabe; Yamanobe), 岸雄 (Kishio), 一二 (Kazuji; Ichiji,
  Kazutsugu), 頭島 (Kashirajima; Tōjima, Zushima). A correction from a reliable source (the
  people themselves, a later credit with kana) replaces the reading in `en.toml` only.
* **Roles** are translated: プロジェクトリーダー Project Leader, 企画 Planning, キャラデザイン
  Character Design, MAP設計 / 作成 / 編集 Map Design / Creation / Editing, モデリング・TEXTURE
  Modelling, Textures, ソフト Software, メカ Mechanical, ハード Hardware, デザイン Design,
  サウンド Sound, 作曲 Music, SE SFX, SE指導 SFX Advisor, 音声 Voice, 監修 Supervision,
  筐体設計 Cabinet Design, 高速演算処理 Fast Calculation, 運転特性・演出 Train Handling,
  Effects. おさる on Kinoshita's card is a nickname ("Osaru", monkey) after a small crossed
  mark; the part replaces both. MER on Kikuchi's card is Latin art of unknown meaning and is
  kept as written.
* **Headers and companies**: 企画・資料協力 Planning & Reference Materials, 資料協力 Reference
  Materials, 制作協力 Production Support, 協力 Thanks to (short: the Stack Lab. card leaves it
  84 px). The companies take their English names as MobyGames' PlayStation credits give them:
  株式会社ジェイアール東日本企画 JR East Marketing & Communications, Inc., 北越急行株式会社
  Hokuetsu Express Corporation; 峠の釜めし本舗
  おぎのや is romanised (Tōge no Kamameshi Honpo, Oginoya). 高速編 beside the title logo is
  "Kōsoku-hen", as in the subtitles.
* **Drawn as text** (enhancement `one_line_captions`, with a translation; `play/staff_roll.rs`),
  like the station plate above it: the sprites squeezed the Western names into the kanji boxes
  at half the kanji's height. Each screen (the credits shown together) is laid out alike: the
  credited party in a left column from the original's name position (x 29 on most cards), one
  per line, and the roles in a right column, one line each (multi-line roles stay so: the
  category, ソフト or サウンド, on its own line above the role). Two sizes for the whole roll,
  measured from the art: names 0.75 × the median kanji name (32 px, so 24 px capitals),
  roles and headers 0.75 × the median one-line role (15 px, so 11.25 px), as the captions'
  rule; the names would shrink in 0.5 px steps until every screen of both endings fits, and
  with the bundled font they fit at 24. The role column is one x for the roll, clear of the
  widest name (Kazuhiro Kawabata); a longer left column (a company) pushes it on its own
  screen. Stacked names are 1.7 capitals apart (clear of macrons and descenders), roles 1.6
  (the original's two-line roles). Several names on one card (Kikuchi / Yamaji, the
  協力 cards, the three under Stack Lab., the three JR East people) are stacked one per line,
  the header in the role column. A company without a named person is the credited party: name
  size, its header (Thanks to) above it, as the original; beside names it is their
  affiliation, in the role size, wrapped when too wide (the JR East name, after its mark).
  Logos and Latin art are drawn from the art: the JR mark before its company, the Stack Lab.
  logo under its header, GD / ID under Design, GM2 HEAD in the role column; the title card
  keeps its layout with "Kōsoku-hen" at the name size where 高速編 was; the ・ between
  Kikuchi and Yamaji goes. White (the art's lettering colour, the JR company green) on the
  black band, no outline, the caption font; palette 0x17, so the fades apply. Text stays 16 px
  inside the 640 design and 4 px clear of the 3D view; a screen too wide for its place (the
  plain ending's right-hand credits at x 264) moves left. Wide screens centre the 640 design
  like the credit sprites. The English is the credits' own `[tbl]` entries (parts in
  `ending.name` are names, `ending.role` roles and headers, the rest companies and 高速編; " · "
  separates names in one part); the data tests `play::ending::roll_tests` check that both
  endings fit without overlaps and that every lettering pixel is a part, kept art or dropped.
* **Kanji after the names** (setting `staff_kanji`, on; only with the text roll above), as
  MobyGames writes credits ("Yuji Iwasaki (岩崎 雄二)"): each person's name is followed on its
  line by the name in kanji as the credit art writes it, family name first, at the role size
  (11.25 px capitals), baseline on baseline with the name, one name-size space after it, in a
  dimmer white (palette 0x17 index 78, d0d0d0, beside the lettering's index 7, f8f8f8: the
  credits' fade palette at exe 0x488290). Companies, headers and the title card get none. The
  kanji are data: a `kanji` field on each name part of the credits' `[tbl]` entries (" · "
  between names as in `text`; the catalogue checks the count), checked against the art, which
  has 菊池 正行 (Kikuchi; the shmuplations.com interview writes 菊地). The form is
  `[caption]` `staff_kanji` (`"{kanji}"` in en.toml; `"({kanji})"` gives MobyGames'
  parentheses). The role column still clears the widest name of the roll, now with its kanji
  (Kazuhiro Kawabata 川端 和博), so it moves right; to keep every screen inside the 16 px margins
  with the person's roles unwrapped (Characters, Layout, Editing is 209 px) the names fit at 23
  px instead of 24 (22 with parentheses). Only companies and headers above the names wrap
  (the JR East name; Planning & Reference Materials), and a screen with a logo in the role
  column that still does not fit clears its own names only (the Stack Lab. logo, 235 px,
  beside Shimizu, Tsukano and Yamabe). The data test checks both endings with and without the
  kanji, bare and in parentheses.
* **Sprites** (setting off, or a font without the text): one size for every name and one for
  every role and header across the roll (`shared_group` `ending.name` / `ending.role`), so the
  cards read as one list; the longest name sets the name size, below the kanji's.

Shots: `shuppatsu play 1 --ending full --lang en|ja --size 2560x1440 --shot <tick>:<file>`, one
tick per credit (credit k ≥ 1 is up from tick 180 + 148 (k − 1) for 148 ticks), in
out/explain/staff_roll/ (sprites) and out/explain/staff_roll_v2/ (text; `--no-one-line-captions`
for the sprites); out/explain/staff_roll_kanji/ with the kanji (`--no-staff-kanji` for without).

## Decided: a font, M+ 2 Medium

The user chose a font (option 1 below) after comparing 13 candidates on the enhanced HUD at
2560×1600 (M PLUS 1p, M+ 2, PixelMplus, Archivo Black, Unifont, Michroma, Noto Sans JP, Zen
Kaku Gothic New, BIZ UDPGothic, Inter, Source Sans 3; heavy and regular weights; a Michroma
display hybrid). **M+ 2 Medium** (OFL) is the body font: a humanist sans in the spirit of the
Sony handheld system fonts, compact enough for long station names, with its own Japanese, and
Medium holds up next to the bold 1999 lettering where Regular looked faint. No display font is
set (the display role falls back to the body font); `--display-font` stays available.

The options that were considered:

1. **A font** (what this infrastructure does): any TTF the user supplies, fitted into the
   original rectangles, coloured from the original palettes. Cheap, covers every language,
   but the look is a modern vector font next to 1999 pixel art, and small rectangles (station
   tags 48×32, distance words 24×24, 16-px labels) get very small text.
2. **Redrawn sprite art in the original style**: our own pixel lettering, drawn by hand or by a
   tool, shipped in the repo (it is not derived from game data). Faithful look, but a lot of art
   per language, and every change of wording means redrawing.

Nothing here closes off option 2: the catalogue keys (tbl id / sheet descriptor / region) and
the per-slot hook in `SpriteBank` are exactly what a redrawn-art path needs. It would add an
alternative to `rasterise` that blits a stored indexed bitmap into the same `RenderedPart`
(palette indices plus coverage), so palette swaps keep working. A middle ground is a bitmap
pixel font (our own, in the repo) rendered without antialiasing, which keeps the crisp look and
still covers any language.

Smaller open points:

* Wording style (decided): no all-caps text. Labels, headers, menu items, banners and signal
  captions use title case ("Time Left", "Main Menu"); messages, hints and exclamations use
  sentence case ("Use the emergency brake!"). Only acronyms and model names stay in capitals
  (ATS, ATC, OK, HK100). Railway terms follow JR English usage (Clear, Caution,
  Restricted, Reduce, Stop; home/starting/repeater signals; "series" for rolling stock).
* The time-up advice and hint texts paraphrase the Japanese to fit three short lines.
* Station names use Hepburn with macrons everywhere (decided): Ōmagari, Jingūji, Tōkyō, Ōsaka,
  Kōbe.

## Subtitles (setting `subtitles`)

Decided by the user: the spoken Japanese gets English subtitles, **on by default** with a
translation (`subtitles = true`, `--[no-]subtitles`, `SHUPPATSU_SUBTITLES`; never in Japanese, where
`LocaleConfig::active` is false). Code: `crates/shuppatsu/src/subtitles.rs`, the `[subtitle]`
section of `locales/en.toml`, and the voice log of `shuppatsu_audio::SoundSystem`
(`set_voice_log`, `shuppatsu_audio::voice`).

**How a line's words are found.** Every `effect.rom` clip was transcribed locally with Whisper
(large-v3-turbo and kotoba-whisper; out/stt, not in the repo: the transcripts are derived from
game audio) and each reading was cross-checked with the other model and with where the game
plays the clip. The sound system records every voice line it starts together with the call that
built it (`Origin`: a single code, a table sequence, the approach pair call 0x41ffe0, the speed
call 0x420180, the signal call 0x420320, the announcer call 0x420040), and the subtitle follows
from that (audio-text.md §5, §10):

* station names: the pair table at 0x46c368 has one recording per station-name id (entries
  5..89 the driver's voice, 0x42..0x96; 95..179 the announcer's, 0xff..0x146 and
  0x159..0x167), the same ids as the HUD's name sprites (`0x856d58`), so `{station}` is the name
  sprite's translation. The transcripts confirm the names; the data test checks that every
  station of every stage resolves;
* signal calls: 0x420320's word tables by index (kind 1 home 0xc1 場内, 2 starting 0xc0 出発,
  0 repeater 0xd1 中継; aspect words 0..6 = 0xa7 進行, 0xa8 減速, 0xa9 注意, 0xaa 警戒, 0xd2 停止,
  0xbe 高速進行, 0xc2 制限); prefix 3 is 0xd4 本線, "main line";
* speed calls: 制限 + the number phrase indexed by km/h / 5 (0xae..0xbb = 10..75,
  0xc4..0xcd = 80..125; where the models disagree, 0xb0 = 20, 0xc6 = 90, 0xca = 110, the place
  in the table decides), 0xc3 解除 for 0 km/h;
* numbered calls: table sequences 5..0xb = 第1..7閉塞 (0x9b..0xa1) + aspect, started for
  blocks 3..9 counted down to the home signal (that block 3 is 第1閉塞 is by the recording,
  the numbering of the blocks by JR practice: **likely**); sequences 0xc..0x10 = 第1..5場内
  (0xa2..0xa6) + aspect, not started in a stage;
* sequences (announcements, the navigator's sequences, the result voices) get **a line per
  sentence**: "next" (0x111 / 0x147 / 0x168) + an announcer station + "…に止まります" (0x112 /
  0x148 / 0x169) as 0x420040 builds it; else the longest run of phrases with a key naming its
  first and last code (`0x14e_0x150`: the three phrases of the Shinkansen connection at
  Echigo-Yuzawa make one sentence); else the phrase's own key. Chimes (0x1a4, 0x1a7) and
  fragments have no line of their own.

**Display.** One line per voice line or sentence, white M+ 2 Medium (body font) with a dark outline, in a
port palette (0x7e), centred in the centre group, the newest line's box ending at y 342
(640×480 space), an older one directly above: clear of the speedometer (y ≥ 345), the
navigator's portrait and balloon (y ≥ 376), the distance panel (y ≥ 408), the time-up advice
(y ≥ 344) and the signal (x ≥ 528). Checked in both HUD layouts at 4:3, 16:10 and 21:9
(out/explain/subtitles/). In the coupling minigame its readout panel (slots 0x3f–0x4a, from
y ≈ 293) covers that place, so the lines end 2 pixels above the panel, or above its caption
(slot 0x33) while that is up (`coupling_hud::panel_top`; out/explain/coupling_subs/). A line comes up when its first spoken phrase starts (sequencer
timing, `step_offsets`) and stays for its phrases' length from `effect.rom` + 10 ticks, at
least 30 ticks + 2 per character; at most two lines, the oldest goes; a line already up is
only kept longer; a stop-all or the sequencer switched off (end of a stop, the results)
clears them. Headless and muted runs run a silent sound system for the log.

### Voice codes and their subtitles

Method for every row: transcribed locally with Whisper (out/stt, not in the repo), checked
against where the code plays. Confidence: **confirmed** = both models (or the clear one plus
the table position) agree and the context fits; **likely** = one model, or a garbled transcript
whose gist the context settles.

| Code / call | Plays | Subtitle | Confidence |
|---|---|---|---|
| pair `name` + 0xbd 停車 / 0xbf 通過 | approach call at the banner (0x40c4e0) | "{station}: stopping." / "…passing through." | confirmed |
| 0x42..0x96 | the driver's station names (pairs 5..89) | part of the above | confirmed |
| 0x420040 modes 0 / 2 (次は + name + name / に止まります) | course event 2, ~600 m before | "The next station is {station}." | confirmed |
| 0x420040 mode 1 | course event 2 at 100 m | "{station}. {station}." | confirmed |
| 0xff..0x146, 0x159..0x167 | the announcer's station names (pairs 95..179) | part of the above and of the announcements | confirmed |
| 0x111/0x112, 0x147/0x148, 0x168/0x169 | 次は / に止まります around an announcer name | part of "The next station is …" | confirmed |
| 0x1a4, 0x1a7 | chimes before announcements | — (music) | confirmed |
| 0x420320 kind + aspect | signal sightings and repeaters (0x40c010) | "{Entry signal / Departure signal / Repeater / Entry repeater / Departure repeater}: {Clear / Reduce / Caution / Restricted / Stop / High-speed clear / Limit}." | confirmed |
| 0xd4 本線 (prefix 3) | sightings on passing-station routes when the train passes | "Main-line home signal: …" / "Main-line starting signal: …" | confirmed (word); "main line" by context |
| 0xa8, 0xa9, 0xaa, 0xd2 alone | block signal aspects (0x40c010); 0xd2 also departure at stop | "Signal: Reduce / Caution / Restricted / Stop." | confirmed (0xd2 停止: Whisper heard ティッシュ, the table position decides) |
| 0x97 出発進行 | departure (aspect 0), green at block 0, recovery calls | "Departure signal: Clear." | confirmed |
| 0x99 場内進行 | green at blocks 1–2 | "Entry signal: Clear." | confirmed |
| 0x98 閉塞進行 | green from block 8 on | "Block signal: Clear." | confirmed |
| 0x9a 中継進行 | not played in a stage | "Repeater: Clear." | confirmed |
| sequences 5..0xb (0x9b..0xa1 第1..7閉塞 + 0xa7) | green at blocks 3..9 | "Block signal {n}: Clear." | confirmed (words); n's block by JR numbering likely |
| sequences 0xc..0x10 (0xa2..0xa6 第1..5場内 + 0xa7) | not played in a stage | "Entry signal {n}: Clear." | confirmed |
| 0xbe 高速進行 | green with the high-speed display variant (Hokuhoku) | "Signal: High-speed clear." | confirmed |
| 0xce 出発減速, 0xcf 出発注意, 0xd0 出発警戒 | departure by aspect 1–3 (0x413370) | "Departure signal: Reduce / Caution / Restricted." | confirmed |
| 0xc2 制限 + 0xae..0xbb, 0xc4..0xcd | speed-limit call 10..125 km/h | "Speed limit {kmh} km/h." | confirmed (0xc2: Whisper failed; table position and the limit sign) |
| 0xc2 + 0xc3 解除 | limit lifted | "Speed limit lifted." | confirmed |
| 0xc2 alone | limit kind 4 on stages 0–2, or no number phrase | "Speed limit." | likely |
| 0xbc 定通 | on-time pass (time message 13) | "On-time pass." | confirmed |
| 0xd5 | departure task tick 0x30, stages 3–16 | "The doors are closing. Please be careful." | confirmed |
| sequence 0x18 (0x16a..0x16d) | departure task tick 0x30, first station of the Komachi stages | "The Akita Shinkansen Komachi for Tōkyō will soon depart from track 12." "Please mind the closing doors." | confirmed |
| 0x16d | departure task tick 0x30, their other stations | "Please mind the closing doors." | confirmed |
| 0xd6 | navigator (anims 10, 11; buffer stop) | "Waaah!" | confirmed |
| 0xd7 | navigator (anims 9, 19) | "Somebody stop it!" | confirmed |
| 0xd8 | navigator, overrun (anims 8, 18) | "Open up!" | confirmed |
| 0xda | navigator (anim 12) | "You're slow, aren't you." | confirmed |
| 0xdb, 0xdd (sequence 0x25; 0xdd also anim 14) | navigator, rough handling (anim 1) | "Eek!" "That was close. W-what happened?" | confirmed (0xdb a 0.2 s cry, likely) |
| 0xdc | navigator (anims 2, 15; buffer stop) | "Aaah!" | confirmed |
| 0xe0 | navigator (anim 13) | "We'll be late!" | confirmed |
| 0xe2 | navigator (anims 3, 16; buffer stop) | "What's with this train?!" | confirmed |
| 0xe5 | navigator, EB (anim 5) | "Why?" | confirmed |
| 0xe6 | navigator, buffer stop | "No way!" | confirmed |
| sequence 0x11 (0xe7 ×3) | navigator (anim 6) | "Hey, what do you think you're doing?" | confirmed |
| sequence 0x12 (0xe4 0xe6 0xe8) | navigator, overrun (anim 4) | "Huh?" "No way!" "You're really bad at this." | confirmed |
| 0xd9, 0xde, 0xdf, 0xe1, 0xe3; sequences 0x26, 0x27 | navigator, no caller in a stage found | "Let me off!", "Do it properly, OK?", "You're clumsy.", "Yay!", "Hm?" | confirmed (0xde heard ちゃんとしたよね, read ちゃんとしてよね: likely) |
| 0xef | time-up advice, cause 0 | "You're going too fast." | confirmed |
| 0xf0 / 0xf6 | cause 1 (0xf6 also the default) | "Accelerate quickly, then coast." / "Keep to the timetable." | confirmed |
| 0xf1 | cause 2 | "Save electricity, OK?" | confirmed |
| 0xfb / 0xea | cause 3 (by the last deceleration), 0xfb also cause 0xb | "Your braking is rough." / "Your braking is too hard." | confirmed |
| 0xfc | cause 4 | "Please don't use the emergency brake." | confirmed |
| 0xf2 | cause 5 | "Please obey the speed limits." | confirmed |
| 0xeb / 0xf3 | cause 6 | "Please stop at your stations." / "No reckless driving." | confirmed |
| 0xec | cause 7 | "Please obey the signals." | confirmed |
| 0xf5 | cause 9 | "Trains can't stop suddenly." | confirmed |
| 0xe9, 0xed, 0xee, 0xf4 | no caller in a stage found | "Please press the Start button.", "Watch your speed entering stations, OK?", "Make good use of coasting, OK?", "Use full notch when starting off, OK?" | confirmed |
| sequences 0..4 (0xfa + 0xf7 / 0xf8 / 0xf9 / 0xfd / 0xfe) | result screens (menus.md), which show no subtitles | "Congratulations!" + "You passed the beginner class." / "…intermediate class." / "Aim for a high score." / "Shift complete." / "Good work." | confirmed (0xf7/0xf8 初級/中級…合格) |
| 0x34 | coupling minigame intro, loop tick 30 | "Prepare for coupling. Over." | guess ("coupling preparations" + a request + "over"; the verb garbled) |
| 0x40 | coupling minigame intro, tick 70; E3 coupling (sequence 0x29 with 0x12) | "Coupling preparations complete. Over." | likely (0x35 + "over"; one model reads it whole, the other in the intro's context) |
| 0x36 | coupling minigame intro, tick 130 | "Stop once at 3 metres, then proceed." | likely (one model whole; "3 m" though the mark is 4.5–6.5 m) |
| 0x37 | coupling reminder every 90 ticks (≥ 9 m, or waiting at the mark) | "Clear ahead, keep coming." | likely (heard as まいおら / まおらお / 前を来た: 前オーライ, the ground staff's "clear ahead, come on" call used in real coupling at Morioka, e.g. in the song MOTER MAN 秋田新幹線こまち; a vocabulary-prompted Whisper run, out/stt/coupling/res4.tsv, did not sharpen it further) |
| 0x38 | coupling call at 8 m | "Keep coming." | guess (0.6 s; オーライ by its vowels, the shortened call as the train gets close) |
| 0x39 | coupling call at 6.5 m (the mark) | "Stop, stop!" | confirmed (both models in context) |
| 0x3a | coupling, stopped at the mark | "Now for the coupling." | likely ("next" + "coupling", a word both models garble in every clip) |
| 0x3b, 0x3c, 0x3d | coupling calls at 3, 2, 1 m | "OK, 3 metres." / "OK, 2 metres." / "OK, 1 metre." | confirmed (both models, the clips in a row) |
| 0x3e | coupling minigame, after a successful coupling | "Oh, good." | likely (one model: あらよかった) |
| sequence 0x13 (0x149 0x14a 0x14e..0x150 + next) | Hokuhoku, course event | "Thank you for riding with us." "This is the Limited Express Hakutaka, bound for Echigo-Yuzawa." "At Echigo-Yuzawa, change to the Shinkansen for Tōkyō on track 13." "The next station is Tōkamachi." | confirmed |
| sequence 0x16 (0x151 0x152 + next) | Hokuhoku, course event | "Thank you for taking the Limited Express Hakutaka today." "The next station is Muikamachi." | confirmed |
| sequences 0x14, 0x15, 0x17 (0x14c 0x14d, 0x14e..0x152); 0x14b | not played in a stage | "Thank you for riding with us." "This is Echigo-Yuzawa, the last stop." …; "The next station is Echigo-Yuzawa, the last stop." | confirmed |
| sequences 0x2a..0x2d (0x153..0x158 + next) | Kōbe line, course events (0x2c not played) | "Thank you for riding with us." "This is the rapid service for Aboshi." "It runs rapid to Akashi, then stops at every station." "The next station is {Amagasaki / Ashiya / Kōbe}." "Transfer here for the JR Tōzai and JR Takarazuka lines." | confirmed (0x154 明石まで快速: Whisper 赤島で, likely) |
| sequences 0x19, 0x1a (0x16e..0x172) | Komachi, course event (0x1a not played) | "Thank you for traveling with JR East today." "This is the Akita Shinkansen Komachi, bound for Tōkyō." "At Morioka, this train will be coupled to the Yamabiko." "From Ōmagari, the next station, the train will run in the opposite direction." "The next station is Ōmagari." | confirmed (0x172 heard 伴います, read 止まります) |
| sequences 0x1b, 0x1c (0x173 0x174..0x176) | Komachi, before Ōmagari (0x1b not played) | "We will soon be arriving at Ōmagari." "Transfer here for the Ōu Line." "After Ōmagari, we will stop at Kakunodate." | confirmed (0x175 heard 大雨線, read 奥羽線: likely) |
| sequence 0x1d (0x173 0x177..0x179) | Komachi, before Kakunodate | "We will soon be arriving at Kakunodate." "Transfer here for the Akita Nairiku Jūkan Railway." "After Kakunodate, we will stop at Tazawako." | confirmed |
| sequences 0x1e, 0x2e (0x173 0x17a [0x17b]) | Komachi, before Tazawako | "We will soon be arriving at Tazawako." ["After Tazawako, we will stop at Shizukuishi."] | confirmed |
| sequence 0x1f (0x173 0x17c 0x17d) | Komachi, before Shizukuishi | "We will soon be arriving at Shizukuishi." "After Shizukuishi, we will stop at Morioka." | confirmed |
| sequence 0x20 (0x17e..0x180) | not played in a stage | "We will soon be arriving at Morioka." "Transfer here for the Yamada and Hanawa lines." "After Morioka, we will stop at Shin-Hanamaki." | confirmed |
| sequence 0x21 (0x17e 0x17f 0x181..0x187 0x173 0x189) | Komachi, before Morioka | as 0x20's first two, then "At Morioka, this train will be coupled to the Yamabiko." "We will stop three times: 40 m short, 3 m short, then to couple." "The doors will open after coupling." "We will soon be arriving at Morioka." | confirmed |
| 0x188 | not played | "Please wait until the doors open." | confirmed |
| sequence 0x22 (0x16e 0x18b..0x18e) | Komachi, course event after Morioka | "Thank you for traveling with JR East today." "This is the Yamabiko and Komachi, bound for Tōkyō." "The next station is Shin-Hanamaki." | confirmed |
| sequence 0x23 (0x18a 0x173 0x18f) | Komachi, before Shin-Hanamaki | "Thank you for traveling with us." "We will soon be arriving at Shin-Hanamaki." | confirmed |

**The coupling radio.** Alone, the short radio-filtered clips defeat both models. Normalised,
padded with silence and transcribed in context (the intro clips in a row, the distance calls in a
row) with beam search, they come out (out/stt/coupling/): the 3/2/1 m calls and "stop, stop"
agree in both models; the rest is read from the vowels and the place. Only 0x34, 0x37 and 0x38 are
guesses. 0x35 (0x40 without "over") and 0x41 have no caller and no line. Not in scope: the title calls
0x190 / 0x191 (sequence 0x24, "Densha de GO! Kōsoku-hen") and 0x192..0x194 ("Excellent!") of
the menus and result screens. Sound effects (0x01..0x33 and the non-voice codes; Whisper's
"ご視聴ありがとうございました" there is a hallucination) have no subtitles.
