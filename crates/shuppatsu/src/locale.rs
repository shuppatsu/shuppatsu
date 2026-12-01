//! Localisation of the original's text sprites (docs/localisation.md).
//!
//! The original draws every string as tile art (docs/re/hud.md §4, menus.md §1.2), so the
//! Japanese "source text" is the art itself, read from the user's `tbl.rom`/`cg.rom` at runtime.
//! A catalogue (`locales/<lang>.toml`) maps a sprite's identity to replacement text:
//!
//! * `[tbl]`: a `tbl.rom` tilemap id (the whole map, or one `rect` of it);
//! * `[sheet.<tbl>]`: a label cut out of a string sheet, keyed by its index in the sheet's
//!   descriptor table in the exe ([`SHEETS`]), or by a name plus an explicit `rect` for sheets
//!   without a known table.
//!
//! `ja` is the identity (no overrides), and any sprite missing from a catalogue falls back to
//! the original art. Overrides are drawn by `shuppatsu_render::text` with a font the user supplies
//! (`SHUPPATSU_FONT` / `--font`); nothing changes unless a language other than `ja` and a font are
//! both configured.

// Not wired into the game yet; see docs/localisation.md for the integration calls.
#![allow(dead_code)]

use anyhow::{Context, Result, bail, ensure};
use shuppatsu_formats::exe::Exe;
use shuppatsu_render::label::LabelFont;
use shuppatsu_render::lettering::ShadowMode;
use shuppatsu_render::sprites::SpriteBank;
use shuppatsu_render::text::{
    Align, Backdrop, FontGlyphs, FontRole, Fonts, Style, SubRect, TextOverlay, TextOverride,
    TextPart,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Catalogues compiled into the binary (our own translations; no game data).
const BUILTIN: &[(&str, &str)] = &[
    ("en", include_str!("../../../locales/en.toml")),
    // Only the port's own strings (`[ui]`): `ja` draws the original art.
    ("ja", include_str!("../../../locales/ja.toml")),
];

/// The original language: the art as it is.
pub const IDENTITY_LANG: &str = "ja";

/// String sheets with descriptor tables in the exe: `(sheet tbl, [(table VA, entries)])`.
/// A sheet's descriptor index counts through its tables in order. Each descriptor is
/// `{u16 tbl, i8 col, row, w, h}` (menus.md §1.2).
pub const SHEETS: &[(u16, &[(u32, usize)])] = &[
    // Title menu items, 6 tiles high each (0x47c778, menus.md §3).
    (0x513, &[(0x47c778, 5)]),
    // Options labels and values, selected / normal colouring (0x47c584 / 0x47c664, §4).
    (0x4fa, &[(0x47c584, 37)]),
    (0x4fb, &[(0x47c664, 37)]),
    // Pause and dialog texts (0x48bbb0, §8).
    (0x544, &[(0x48bbb0, 29)]),
    // Screen headers: 路線選択 (0x48c584), 電車選択 (0x48c58a) (§6.1).
    (0x54d, &[(0x48c584, 1), (0x48c58a, 1)]),
    // Name-entry legends, keyboard (0x486184) and lever (0x48618a) (§11.2).
    (0x53f, &[(0x486184, 1), (0x48618a, 1)]),
    // Legend words 選択 / キャンセル / 決定 / おわり / モード切替 of the menu header 0x42a820
    // (0x47c538, §1.2); the route-select header's table 0x47cac4 holds the same five.
    (0x50b, &[(0x47c538, 5)]),
];

/// The Dreamcast's own sheets where the PC has one of [`SHEETS`], as the import numbers them:
/// `(sheet, PC sheet, descriptors)`. The import puts the Dreamcast's descriptors at the PC
/// table's address, naming its sheet (docs/re/dreamcast.md §3.5, §12). The ids are the
/// import's: PC sprite count 0x555 plus the place in the map's `extra` list.
pub const DREAMCAST_SHEETS: &[(u16, u16, usize)] = &[
    // Legend words 選択 / キャンセル / 決定 / おわり of the menu headers (DC sheet 0x4a9, DC
    // 0x98080; the route select's DC 0x996e8 holds the same four).
    (0x55f, 0x50b, 4),
    // Title items 1 アーケードモード … 5 LOVE特急こまち (DC sheet 0x4b1, table DC 0x982a8).
    (0x560, 0x513, 5),
    // Name-entry legends, pad and lever (DC sheet 0x4cf, DC 0xd09d8).
    (0x561, 0x53f, 2),
    // Pause and dialog texts (DC sheet 0x4d4, DC 0xcc3cc): the PC's indices, with 画面位置調整
    // at 10 / 11 for the PC's 終了しますか?, and no 28 (0x1 ends the table).
    (0x564, 0x544, 28),
];

fn sheet_len(tbl: u16) -> Option<usize> {
    SHEETS
        .iter()
        .find(|(t, _)| *t == tbl)
        .map(|(_, tables)| tables.iter().map(|(_, n)| n).sum())
        .or_else(|| {
            DREAMCAST_SHEETS
                .iter()
                .find(|(t, ..)| *t == tbl)
                .map(|&(.., n)| n)
        })
}

/// A sheet with a descriptor table on either release ([`SHEETS`], [`DREAMCAST_SHEETS`]).
fn is_sheet(tbl: u16) -> bool {
    sheet_len(tbl).is_some()
}

/// The descriptor sub-rectangles of every sheet in [`SHEETS`], read from the user's exe.
#[derive(Debug, Clone, Default)]
pub struct SheetTables {
    pub descriptors: HashMap<u16, Vec<SubRect>>,
    /// The exe is the import of the Dreamcast release's: the catalogues' `[dreamcast]`
    /// entries apply ([`Catalogue::entries_for`]).
    pub dreamcast: bool,
}

impl SheetTables {
    pub fn read(exe: &Exe<'_>) -> Result<Self> {
        let mut descriptors = HashMap::new();
        // Data from the Dreamcast release names its own sheets where the PC has some
        // ([`DREAMCAST_SHEETS`]): those are read under the Dreamcast's id, with its count. A
        // table the import has no counterpart for (zeros) is left out, and its art shows as
        // it is.
        let dreamcast = crate::input::is_dreamcast(exe);
        'sheets: for &(pc_sheet, tables) in SHEETS {
            let (sheet, mut left) = if dreamcast {
                let first = exe.reader_at(tables[0].0, 2, "sheet descriptors")?.u16(0)?;
                match DREAMCAST_SHEETS
                    .iter()
                    .find(|(t, p, _)| *t == first && *p == pc_sheet)
                {
                    Some(&(t, _, n)) => (t, n),
                    None if first == pc_sheet => (pc_sheet, usize::MAX),
                    None => continue 'sheets,
                }
            } else {
                (pc_sheet, usize::MAX)
            };
            let mut rects = Vec::new();
            for &(va, n) in tables {
                let n = n.min(left);
                left -= n;
                let r = exe.reader_at(va, 6 * n, "sheet descriptors")?;
                for i in 0..n {
                    let tbl = r.u16(6 * i)?;
                    ensure!(
                        tbl == sheet,
                        "descriptor {va:#x}+{i} names tbl {tbl:#x}, expected sheet {sheet:#x}"
                    );
                    rects.push(SubRect {
                        col: r.i8(6 * i + 2)?,
                        row: r.i8(6 * i + 3)?,
                        w: r.i8(6 * i + 4)?,
                        h: r.i8(6 * i + 5)?,
                    });
                }
            }
            descriptors.insert(sheet, rects);
        }
        Ok(Self {
            descriptors,
            dreamcast,
        })
    }

    /// Whether `key` applies to this data: a descriptor of a sheet the other release has
    /// (or one the import left out) does not.
    fn applies(&self, key: &Key) -> bool {
        match key {
            Key::Sheet { tbl, .. } => !is_sheet(*tbl) || self.descriptors.contains_key(tbl),
            Key::Rect { .. } | Key::Tbl { .. } => true,
        }
    }
}

/// Where a catalogue entry applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    /// A tilemap, as a whole or one explicit rectangle of it.
    Tbl { tbl: u16, rect: SubRect },
    /// Descriptor `index` of a sheet in [`SHEETS`].
    Sheet { tbl: u16, index: usize },
    /// A named rectangle of a sheet.
    Rect {
        tbl: u16,
        name: String,
        rect: SubRect,
    },
}

impl Key {
    pub fn tbl(&self) -> u16 {
        match self {
            Key::Tbl { tbl, .. } | Key::Sheet { tbl, .. } | Key::Rect { tbl, .. } => *tbl,
        }
    }

    /// The tilemap and canonical source rectangle the entry applies to; sheet descriptors are
    /// looked up in `sheets`.
    pub fn resolve(&self, sheets: &SheetTables) -> Result<(u16, SubRect)> {
        Ok(match self {
            Key::Tbl { tbl, rect } | Key::Rect { tbl, rect, .. } => (*tbl, *rect),
            Key::Sheet { tbl, index } => {
                let rect = sheets
                    .descriptors
                    .get(tbl)
                    .and_then(|d| d.get(*index))
                    .with_context(|| format!("sheet {tbl:#x} descriptor {index} not read"))?;
                (*tbl, rect.canonical())
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub key: Key,
    pub text: TextOverride,
    /// From `[dreamcast]`: for data imported from the Dreamcast release only, where it
    /// replaces an entry for the same sprite.
    pub dreamcast: bool,
}

/// The sprite entries of a `[tbl]` or `[sheet]` section (`section`), for the Dreamcast
/// release only when `dreamcast` (`[dreamcast.tbl]`, `[dreamcast.sheet]`).
fn parse_sprites(
    section: &str,
    value: &toml::Value,
    dreamcast: bool,
    entries: &mut Vec<Entry>,
) -> Result<()> {
    if section == "tbl" {
        let t = value.as_table().context("[tbl] must be a table")?;
        for (k, v) in t {
            let tbl = parse_id(k).with_context(|| format!("tbl key {k:?}"))?;
            // `[dreamcast.tbl]` `0x49a = false`: the Dreamcast's art differs and stays, the
            // shared entry does not apply to it (no parts).
            if dreamcast && v.as_bool() == Some(false) {
                entries.push(Entry {
                    key: Key::Tbl {
                        tbl,
                        rect: SubRect::WHOLE.canonical(),
                    },
                    text: TextOverride { parts: Vec::new() },
                    dreamcast,
                });
                continue;
            }
            let (text, rect) = parse_entry(v).with_context(|| format!("tbl.{k}"))?;
            let rect = rect.unwrap_or(SubRect::WHOLE).canonical();
            entries.push(Entry {
                key: Key::Tbl { tbl, rect },
                text,
                dreamcast,
            });
        }
        return Ok(());
    }
    let sheets = value.as_table().context("[sheet] must be a table")?;
    for (sk, sv) in sheets {
        let tbl = parse_id(sk).with_context(|| format!("sheet key {sk:?}"))?;
        let t = sv.as_table().with_context(|| format!("sheet.{sk}"))?;
        for (k, v) in t {
            let ctx = || format!("sheet.{sk}.{k}");
            let (text, rect) = parse_entry(v).with_context(ctx)?;
            let key = if let Ok(index) = k.parse::<usize>() {
                let len = sheet_len(tbl).with_context(|| {
                    format!("{}: sheet {tbl:#x} has no descriptor table", ctx())
                })?;
                ensure!(index < len, "{}: index ≥ {len}", ctx());
                ensure!(rect.is_none(), "{}: rect on a descriptor", ctx());
                Key::Sheet { tbl, index }
            } else {
                let rect =
                    rect.with_context(|| format!("{}: a named sheet entry needs a rect", ctx()))?;
                Key::Rect {
                    tbl,
                    name: k.clone(),
                    rect: rect.canonical(),
                }
            };
            entries.push(Entry {
                key,
                text,
                dreamcast,
            });
        }
    }
    Ok(())
}

/// A parsed `locales/<lang>.toml`.
#[derive(Debug, Clone, PartialEq)]
pub struct Catalogue {
    pub language: String,
    pub name: String,
    pub entries: Vec<Entry>,
    /// `[station_plate]`: translated station names of the plates by station-name id (the index
    /// of the plate table 0x46645c, hud.md §3.7), shown by the horizontal plate layout
    /// (`hud::plates_en`), not as sprite overrides. On Dreamcast data, which has no plates, the
    /// stations named here are the ones that get one (`dreamcast_plates`).
    pub station_plates: Vec<(u16, String)>,
    /// `[landmark]`: translated landmark names by landmark sprite tilemap (0x466a20, hud.md
    /// §3.13), shown on a line under the original caption (`captions::LandmarkLines`), not as
    /// sprite overrides.
    pub landmarks: Vec<(u16, String)>,
    /// `[caption]`: one-line phrases of the station captions and banners by kind
    /// ([`CAPTION_KINDS`]), with `{name}` for the station name (docs/localisation.md,
    /// "Captions and banners").
    pub captions: Vec<(String, String)>,
    /// `[caption]` `font` and `banner_font`: the font roles of the one-line captions and of
    /// the banners (body unless set).
    pub caption_fonts: [FontRole; 2],
    /// `[caption]` `staff_kanji`: how a staff-roll name's kanji follow it, `{kanji}` for them
    /// (setting `staff_kanji`; `play/staff_roll.rs`), `None` = the kanji alone.
    pub staff_kanji: Option<String>,
    /// `[subtitle]`: templates and lines of the subtitles for the Japanese voice lines, by key
    /// (`subtitles.rs`, docs/localisation.md "Subtitles").
    pub subtitles: Vec<(String, String)>,
    /// `[ui]`: the port's own screens (the settings screen), by string ID
    /// ([`crate::front::port_settings::known_ui_key`]).
    pub ui: Vec<(String, String)>,
}

/// The `[caption]` keys, by caption kind 0–6 (hud.md §3.13: 出発進行, 出発減速, 出発注意,
/// 出発警戒, 通過, 停車, none).
pub const CAPTION_KINDS: [&str; 7] = [
    "depart_clear",
    "depart_reduce",
    "depart_caution",
    "depart_restrict",
    "pass",
    "stop",
    "name",
];

impl Catalogue {
    /// The sprite entries for the data `sheets` was read from, each with the tilemap and
    /// rectangle it applies to. On data from the Dreamcast release a `[dreamcast]` entry
    /// replaces the shared ones for its sprite; on the PC's, `[dreamcast]` is left out. A
    /// descriptor of a sheet the data lacks is left out too.
    pub fn entries_for(&self, sheets: &SheetTables) -> Result<Vec<(&Entry, (u16, SubRect))>> {
        let mut out = Vec::with_capacity(self.entries.len());
        for e in self
            .entries
            .iter()
            .filter(|e| e.dreamcast && sheets.dreamcast)
        {
            out.push((e, e.key.resolve(sheets)?));
        }
        let own: std::collections::HashSet<(u16, SubRect)> = out.iter().map(|(_, k)| *k).collect();
        // An entry without parts (`false`) only keeps the shared one off.
        out.retain(|(e, _)| !e.text.parts.is_empty());
        for e in self.entries.iter().filter(|e| !e.dreamcast) {
            if !sheets.applies(&e.key) {
                continue;
            }
            let key = e.key.resolve(sheets)?;
            if !own.contains(&key) {
                out.push((e, key));
            }
        }
        Ok(out)
    }

    /// `<dir>/<lang>.toml` when a directory is given and the file exists, else the built-in
    /// catalogue of `lang`.
    pub fn load(lang: &str, dir: Option<&Path>) -> Result<Self> {
        let file = dir.map(|d| d.join(format!("{lang}.toml")));
        let src = match file.filter(|f| f.is_file()) {
            Some(f) => {
                std::fs::read_to_string(&f).with_context(|| format!("reading {}", f.display()))?
            }
            None => BUILTIN
                .iter()
                .find(|(l, _)| *l == lang)
                .map(|(_, s)| (*s).to_owned())
                .with_context(|| format!("no catalogue for language {lang:?}"))?,
        };
        let cat = Self::parse(&src).with_context(|| format!("catalogue {lang}"))?;
        ensure!(
            cat.language == lang,
            "catalogue for {lang:?} says language {:?}",
            cat.language
        );
        Ok(cat)
    }

    /// [`Catalogue::load`], parsed once per process while the file stays the same (its size
    /// and modification time): a run start reads it five times (plates, landmarks, captions,
    /// subtitles, the port's strings), about 3 ms each.
    pub fn shared(lang: &str, dir: Option<&Path>) -> Result<std::sync::Arc<Self>> {
        type Key = (
            String,
            Option<(PathBuf, u64, Option<std::time::SystemTime>)>,
        );
        static KEPT: std::sync::Mutex<Vec<(Key, std::sync::Arc<Catalogue>)>> =
            std::sync::Mutex::new(Vec::new());
        let file = dir.map(|d| d.join(format!("{lang}.toml"))).and_then(|f| {
            let m = std::fs::metadata(&f).ok().filter(|m| m.is_file())?;
            Some((f, m.len(), m.modified().ok()))
        });
        let key = (lang.to_owned(), file);
        if let Some((_, c)) = KEPT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(k, _)| *k == key)
        {
            return Ok(c.clone());
        }
        let cat = std::sync::Arc::new(Self::load(lang, dir)?);
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|(k, _)| k.0 != key.0);
        kept.push((key, cat.clone()));
        Ok(cat)
    }

    /// Parses and checks a catalogue. Every key must be a valid tbl id or a known sheet
    /// descriptor; unknown fields are errors, so typos do not silently fall back to the art.
    pub fn parse(src: &str) -> Result<Self> {
        let root: toml::Table = src.parse().context("catalogue is not valid TOML")?;
        let mut language = None;
        let mut name = None;
        let mut entries = Vec::new();
        let mut station_plates = Vec::new();
        let mut landmarks = Vec::new();
        let mut captions = Vec::new();
        let mut caption_fonts = [FontRole::Body; 2];
        let mut staff_kanji = None;
        let mut subtitles = Vec::new();
        let mut ui = Vec::new();
        for (section, value) in &root {
            match section.as_str() {
                "meta" => {
                    let t = value.as_table().context("[meta] must be a table")?;
                    for (k, v) in t {
                        let s = v
                            .as_str()
                            .with_context(|| format!("meta.{k} must be a string"));
                        match k.as_str() {
                            "language" => language = Some(s?.to_owned()),
                            "name" => name = Some(s?.to_owned()),
                            _ => bail!("unknown field meta.{k}"),
                        }
                    }
                }
                "tbl" | "sheet" => parse_sprites(section, value, false, &mut entries)?,
                "dreamcast" => {
                    // Entries for data imported from the Dreamcast release, which replace
                    // the ones above for the same sprite (docs/localisation.md).
                    let t = value.as_table().context("[dreamcast] must be a table")?;
                    for (k, v) in t {
                        ensure!(
                            matches!(k.as_str(), "tbl" | "sheet"),
                            "unknown section dreamcast.{k}"
                        );
                        parse_sprites(k, v, true, &mut entries)
                            .with_context(|| format!("dreamcast.{k}"))?;
                    }
                }
                "station_plate" => {
                    let t = value
                        .as_table()
                        .context("[station_plate] must be a table")?;
                    for (k, v) in t {
                        let id = parse_id(k).with_context(|| format!("station_plate key {k:?}"))?;
                        ensure!(
                            usize::from(id) < shuppatsu_formats::hud::STATION_NAME_COUNT,
                            "station_plate.{k}: not a station-name id"
                        );
                        let s = v.as_str().with_context(|| format!("station_plate.{k}"))?;
                        ensure!(!s.trim().is_empty(), "station_plate.{k}: empty text");
                        station_plates.push((id, s.to_owned()));
                    }
                }
                "landmark" => {
                    let t = value.as_table().context("[landmark] must be a table")?;
                    for (k, v) in t {
                        let tbl = parse_id(k).with_context(|| format!("landmark key {k:?}"))?;
                        let s = v.as_str().with_context(|| format!("landmark.{k}"))?;
                        ensure!(!s.trim().is_empty(), "landmark.{k}: empty text");
                        landmarks.push((tbl, s.to_owned()));
                    }
                }
                "caption" => {
                    let t = value.as_table().context("[caption] must be a table")?;
                    for (k, v) in t {
                        let ctx = || format!("caption.{k}");
                        match k.as_str() {
                            "font" => {
                                caption_fonts[0] = parse_role(v).with_context(ctx)?;
                                continue;
                            }
                            "banner_font" => {
                                caption_fonts[1] = parse_role(v).with_context(ctx)?;
                                continue;
                            }
                            "staff_kanji" => {
                                let s = v.as_str().with_context(ctx)?;
                                ensure!(s.contains("{kanji}"), "caption.staff_kanji: no {{kanji}}");
                                staff_kanji = Some(s.to_owned());
                                continue;
                            }
                            _ => {}
                        }
                        ensure!(
                            CAPTION_KINDS.contains(&k.as_str()),
                            "unknown caption kind {k:?}"
                        );
                        let s = v.as_str().with_context(|| format!("caption.{k}"))?;
                        ensure!(!s.trim().is_empty(), "caption.{k}: empty text");
                        captions.push((k.clone(), s.to_owned()));
                    }
                }
                "subtitle" => {
                    let t = value.as_table().context("[subtitle] must be a table")?;
                    for (k, v) in t {
                        ensure!(crate::subtitles::known_key(k), "unknown subtitle key {k:?}");
                        let s = v.as_str().with_context(|| format!("subtitle.{k}"))?;
                        ensure!(!s.trim().is_empty(), "subtitle.{k}: empty text");
                        subtitles.push((k.clone(), s.to_owned()));
                    }
                }
                "ui" => {
                    let t = value.as_table().context("[ui] must be a table")?;
                    for (k, v) in t {
                        ensure!(
                            crate::front::port_settings::known_ui_key(k),
                            "unknown ui key {k:?}"
                        );
                        let s = v.as_str().with_context(|| format!("ui.{k}"))?;
                        ensure!(!s.trim().is_empty(), "ui.{k}: empty text");
                        ui.push((k.clone(), s.to_owned()));
                    }
                }
                _ => bail!("unknown section [{section}]"),
            }
        }
        Ok(Self {
            language: language.context("meta.language missing")?,
            name: name.context("meta.name missing")?,
            entries,
            station_plates,
            landmarks,
            captions,
            caption_fonts,
            staff_kanji,
            subtitles,
            ui,
        })
    }

    /// The text of every whole-tilemap entry with a single part, by tilemap id (the station
    /// names of the name sprites, among others).
    pub fn tbl_texts(&self, dreamcast: bool) -> HashMap<u16, String> {
        self.whole_tilemaps(dreamcast)
            .filter_map(|e| match (&e.key, e.text.parts.as_slice()) {
                (Key::Tbl { tbl, rect }, [p]) if *rect == SubRect::WHOLE.canonical() => {
                    Some((*tbl, p.text.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// The parts of every whole-tilemap entry, by tilemap id (the ending's staff credits read
    /// their texts, regions and shared groups: `staff_roll`).
    pub fn tbl_parts(&self, dreamcast: bool) -> HashMap<u16, Vec<TextPart>> {
        self.whole_tilemaps(dreamcast)
            .filter_map(|e| match &e.key {
                Key::Tbl { tbl, .. } if !e.text.parts.is_empty() => {
                    Some((*tbl, e.text.parts.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// The whole-tilemap entries for data from the Dreamcast release (`dreamcast`) or the
    /// PC's: `[dreamcast.tbl]` ones replace the shared ones for the same tilemap there and are
    /// left out here ([`Catalogue::entries_for`]).
    fn whole_tilemaps(&self, dreamcast: bool) -> impl Iterator<Item = &Entry> {
        let whole = |e: &&Entry| matches!(e.key, Key::Tbl { rect, .. } if rect == SubRect::WHOLE.canonical());
        let own: std::collections::HashSet<u16> = self
            .entries
            .iter()
            .filter(whole)
            .filter(|e| e.dreamcast && dreamcast)
            .map(|e| e.key.tbl())
            .collect();
        self.entries.iter().filter(whole).filter(move |e| {
            if e.dreamcast {
                dreamcast
            } else {
                !own.contains(&e.key.tbl())
            }
        })
    }
}

/// One-line captions for a translation: phrases by kind and texts by tilemap id.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CaptionPhrases {
    pub by_kind: [Option<String>; 7],
    pub tbl_texts: HashMap<u16, String>,
    /// Every whole-tilemap entry's parts (the ending's staff credits: `staff_roll`).
    pub tbl_parts: HashMap<u16, Vec<TextPart>>,
    /// Font roles of the captions and of the banners.
    pub fonts: [FontRole; 2],
    /// How a staff-roll name's kanji follow it (`{kanji}`; `[caption]` `staff_kanji`).
    pub staff_kanji: String,
}

/// The `[caption]` phrases of `cfg`'s catalogue, or `None` unless text overrides are drawn
/// ([`LocaleConfig::active`]) and the catalogue has them; `dreamcast` for data from the
/// Dreamcast release.
pub fn caption_phrases(cfg: &LocaleConfig, dreamcast: bool) -> Result<Option<CaptionPhrases>> {
    if !cfg.active() {
        return Ok(None);
    }
    let cat = Catalogue::shared(&cfg.lang, cfg.dir.as_deref())?;
    if cat.captions.is_empty() {
        return Ok(None);
    }
    let mut by_kind: [Option<String>; 7] = Default::default();
    for (k, v) in cat.captions.iter() {
        if let Some(i) = CAPTION_KINDS.iter().position(|c| c == k) {
            by_kind[i] = Some(v.clone());
        }
    }
    Ok(Some(CaptionPhrases {
        by_kind,
        tbl_texts: cat.tbl_texts(dreamcast),
        tbl_parts: cat.tbl_parts(dreamcast),
        fonts: cat.caption_fonts,
        staff_kanji: cat
            .staff_kanji
            .clone()
            .unwrap_or_else(|| "{kanji}".to_owned()),
    }))
}

/// `0x206` or `518`.
fn parse_id(s: &str) -> Result<u16> {
    Ok(match s.strip_prefix("0x") {
        Some(hex) => u16::from_str_radix(hex, 16)?,
        None => s.parse()?,
    })
}

fn parse_rect(v: &toml::Value) -> Result<SubRect> {
    let a = v.as_array().context("rect must be [col, row, w, h]")?;
    ensure!(a.len() == 4, "rect must have 4 numbers");
    let n = |i: usize| -> Result<i8> {
        let x = a[i].as_integer().context("rect values must be integers")?;
        Ok(i8::try_from(x)?)
    };
    Ok(SubRect {
        col: n(0)?,
        row: n(1)?,
        w: n(2)?,
        h: n(3)?,
    })
}

/// A plain string, or a table with `text`/`parts` and options.
fn parse_entry(v: &toml::Value) -> Result<(TextOverride, Option<SubRect>)> {
    if let Some(s) = v.as_str() {
        ensure!(!s.trim().is_empty(), "empty text");
        return Ok((
            TextOverride {
                parts: vec![part_with_text(s)],
            },
            None,
        ));
    }
    let t = v.as_table().context("entry must be a string or a table")?;
    let mut rect = None;
    let mut defaults = TextPart {
        outline: true,
        ..TextPart::default()
    };
    let mut text = None;
    let mut parts_value = None;
    for (k, v) in t {
        match k.as_str() {
            "rect" => rect = Some(parse_rect(v)?),
            "text" => text = Some(v.as_str().context("text must be a string")?.to_owned()),
            "parts" => parts_value = Some(v),
            _ => apply_option(&mut defaults, k, v)?,
        }
    }
    let parts = match (text, parts_value) {
        (Some(text), None) => vec![TextPart { text, ..defaults }],
        (None, Some(p)) => {
            let list = p.as_array().context("parts must be an array of tables")?;
            ensure!(!list.is_empty(), "parts is empty");
            list.iter()
                .map(|p| {
                    let t = p.as_table().context("each part must be a table")?;
                    let mut part = defaults.clone();
                    let mut text = None;
                    for (k, v) in t {
                        match k.as_str() {
                            "text" => text = Some(v.as_str().context("text")?.to_owned()),
                            _ => apply_option(&mut part, k, v)?,
                        }
                    }
                    part.text = text.context("part without text")?;
                    ensure!(part.region.is_some(), "a part needs a region");
                    Ok(part)
                })
                .collect::<Result<Vec<_>>>()?
        }
        (Some(_), Some(_)) => bail!("give either text or parts, not both"),
        (None, None) => bail!("entry without text"),
    };
    // A part (it has a region) may be empty: its lettering is erased and nothing is written
    // there (a word that runs past a divider; the rest of it is another part's English).
    ensure!(
        parts.iter().any(|p| !p.text.trim().is_empty()),
        "empty text"
    );
    for p in &parts {
        ensure!(
            p.region.is_some() || !p.text.trim().is_empty(),
            "empty text"
        );
        if let Some(k) = &p.kanji {
            ensure!(
                k.split(" · ").count() == p.text.split(" · ").count(),
                "kanji {k:?}: not one per name of {:?}",
                p.text
            );
        }
    }
    Ok((TextOverride { parts }, rect))
}

fn part_with_text(s: &str) -> TextPart {
    TextPart {
        text: s.to_owned(),
        outline: true,
        ..TextPart::default()
    }
}

/// A drop shadow: `true` (as found in the art, the default), `false` (none), `[dx, dy]` (a copy
/// that many original pixels away) or `[dx, dy, "extrude"]` (the strokes swept there).
fn parse_shadow(v: &toml::Value) -> Result<ShadowMode> {
    const MSG: &str = "shadow must be true, false, [dx, dy] or [dx, dy, \"extrude\"]";
    if let Some(b) = v.as_bool() {
        return Ok(if b { ShadowMode::Auto } else { ShadowMode::Off });
    }
    let a = v.as_array().context(MSG)?;
    ensure!(a.len() == 2 || a.len() == 3, MSG);
    let n = |i: usize| -> Result<i8> {
        let d = a[i].as_integer().context(MSG)?;
        ensure!((-8..=8).contains(&d), "shadow offsets must be -8 to 8");
        Ok(d as i8)
    };
    let (dx, dy) = (n(0)?, n(1)?);
    ensure!((dx, dy) != (0, 0), "shadow offset (0, 0)");
    let extrude = match a.get(2) {
        None => false,
        Some(s) if s.as_str() == Some("extrude") => true,
        Some(_) => bail!(MSG),
    };
    Ok(ShadowMode::At { dx, dy, extrude })
}

/// A font role: `"body"` or `"display"`.
fn parse_role(v: &toml::Value) -> Result<FontRole> {
    v.as_str()
        .and_then(FontRole::parse)
        .context("font must be body or display")
}

/// A `[x, y, w, h]` pixel rectangle option (`region`, `ink`).
fn pixel_rect(v: &toml::Value, name: &str) -> Result<[u16; 4]> {
    let a = v
        .as_array()
        .with_context(|| format!("{name} must be [x, y, w, h] in pixels"))?;
    ensure!(a.len() == 4, "{name} must have 4 numbers");
    let mut r = [0u16; 4];
    for (o, x) in r.iter_mut().zip(a) {
        let n = x
            .as_integer()
            .with_context(|| format!("{name} values must be integers"))?;
        *o = u16::try_from(n)?;
    }
    ensure!(r[2] > 0 && r[3] > 0, "empty {name}");
    Ok(r)
}

fn apply_option(p: &mut TextPart, k: &str, v: &toml::Value) -> Result<()> {
    match k {
        "region" => p.region = Some(pixel_rect(v, "region")?),
        "ink" => p.ink = Some(pixel_rect(v, "ink")?),
        "align" => {
            p.align = match v.as_str() {
                Some("left") => Align::Left,
                Some("center") => Align::Center,
                Some("right") => Align::Right,
                _ => bail!("align must be left, center or right"),
            }
        }
        "style" => {
            p.style = match v.as_str() {
                Some("auto") => Style::Auto,
                Some("plain") => Style::Plain,
                Some("boxed") => Style::Boxed,
                _ => bail!("style must be auto, plain or boxed"),
            }
        }
        "vertical" => p.vertical = v.as_bool().context("vertical must be a boolean")?,
        "layout" => {
            p.cell = match v.as_str() {
                Some("ink") => false,
                Some("cell") => true,
                _ => bail!("layout must be ink or cell"),
            }
        }
        "outline" => p.outline = v.as_bool().context("outline must be a boolean")?,
        "shadow" => p.shadow = parse_shadow(v)?,
        "shadow_ink" => p.shadow_ink = Some(pixel_rect(v, "shadow_ink")?),
        "gradient" => p.flat = !v.as_bool().context("gradient must be a boolean")?,
        "group_outline" => {
            p.group_outline = v.as_bool().context("group_outline must be a boolean")?;
        }
        "group" => {
            let g = v.as_str().context("group must be a string")?;
            ensure!(!g.is_empty(), "empty group");
            p.group = Some(g.to_owned());
        }
        "shared_group" => {
            let g = v.as_str().context("shared_group must be a string")?;
            ensure!(!g.is_empty(), "empty shared_group");
            p.shared_group = Some(g.to_owned());
        }
        "line_height" => {
            let em = v
                .as_float()
                .or_else(|| v.as_integer().map(|i| i as f64))
                .context("line_height must be a number")?;
            ensure!((0.5..=3.0).contains(&em), "line_height must be 0.5 to 3");
            p.line_height = Some(em as f32);
        }
        "font" => p.font = parse_role(v)?,
        "kanji" => {
            let k = v.as_str().context("kanji must be a string")?;
            ensure!(!k.trim().is_empty(), "empty kanji");
            p.kanji = Some(k.to_owned());
        }
        "backdrop" => {
            p.backdrop = match v.as_str() {
                Some("art") => Backdrop::Art,
                Some("solid") => Backdrop::Solid,
                Some("grid") => Backdrop::Grid,
                _ => bail!("backdrop must be art, solid or grid"),
            }
        }
        _ => bail!("unknown field {k}"),
    }
    Ok(())
}

/// The overrides of one language, keyed by sprite identity.
#[derive(Debug, Clone, Default)]
pub struct Locale {
    pub language: String,
    map: HashMap<(u16, SubRect), TextOverride>,
}

impl Locale {
    /// The original art everywhere.
    pub fn identity() -> Self {
        Self {
            language: IDENTITY_LANG.to_owned(),
            map: HashMap::new(),
        }
    }

    /// Resolves sheet descriptors to rectangles. Two entries for the same sprite are an error.
    pub fn from_catalogue(cat: &Catalogue, sheets: &SheetTables) -> Result<Self> {
        let mut map = HashMap::new();
        for (e, (tbl, rect)) in cat.entries_for(sheets)? {
            ensure!(
                map.insert((tbl, rect), e.text.clone()).is_none(),
                "two entries for tbl {tbl:#x} {rect:?} ({:?})",
                e.key
            );
        }
        Ok(Self {
            language: cat.language.clone(),
            map,
        })
    }

    /// Loads `lang`: `<dir>/<lang>.toml` when a directory is given and the file exists, else
    /// the built-in catalogue. `ja` keeps the original art: its catalogue names only the
    /// port's own cells ([`crate::front::add_port_art`]), never an original sprite.
    pub fn load(lang: &str, dir: Option<&Path>, sheets: &SheetTables) -> Result<Self> {
        Self::from_catalogue(&*Catalogue::shared(lang, dir)?, sheets)
    }

    pub fn is_identity(&self) -> bool {
        self.map.is_empty()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// The override for a slot showing `rect` of tilemap `tbl`; `None` = draw the art.
    pub fn lookup(&self, tbl: i16, rect: SubRect) -> Option<&TextOverride> {
        let tbl = u16::try_from(tbl).ok()?;
        self.map.get(&(tbl, rect.canonical()))
    }

    pub fn overrides(&self) -> impl Iterator<Item = (u16, SubRect, &TextOverride)> {
        self.map.iter().map(|(&(t, r), o)| (t, r, o))
    }
}

/// Language and font selection. Off (`ja`, no font) unless configured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocaleConfig {
    pub lang: String,
    /// `lang` came from a flag, the environment or `config.toml` (else the first-run
    /// language screen asks, `crate::config`).
    pub lang_chosen: bool,
    /// TTF/OTF font files, `:`-separated like `PATH`: the primary font, then fallbacks for
    /// characters it lacks. No font ships with the project.
    pub font: Option<PathBuf>,
    /// The display font list (same form), for text marked `font = "display"`: screen
    /// headers, menu titles, banners. `None` draws those in `font` too.
    pub display_font: Option<PathBuf>,
    /// Extra catalogue directory (`<dir>/<lang>.toml` overrides the built-in one).
    pub dir: Option<PathBuf>,
    /// The canvas multiple in use: the 2D layer is composed at 640×480 × this (1 = the
    /// original). The art is enlarged with nearest neighbour; translated text gets the extra
    /// pixels. Follows the window ([`LocaleConfig::multiple_for`]) unless `ui_scale_fixed`.
    pub ui_scale: usize,
    /// `--ui-scale N` / `SHUPPATSU_UI_SCALE`: a fixed canvas multiple instead of the window's.
    pub ui_scale_fixed: Option<usize>,
    /// `--hud-layout` / `SHUPPATSU_HUD_LAYOUT` (enhancement `hud_layout`).
    pub hud_layout: crate::presentation::HudLayout,
    /// `--ui-scaling` / `SHUPPATSU_UI_SCALING`: how the canvas reaches the window.
    pub ui_scaling: shuppatsu_render::overlay::UiScaling,
    /// `--texture-pack` / `SHUPPATSU_TEXTURE_PACK` (enhancement `texture_pack`, docs/texture-packs.md):
    /// a directory of replacement 3D texture pages; `None` = the original textures.
    pub texture_pack: Option<PathBuf>,
    /// `--draw-distance` / `SHUPPATSU_DRAW_DISTANCE` (enhancement `draw_distance`, the 3D view's
    /// far plane; kept here with the other valued settings).
    pub draw_distance: crate::scene::DrawDistance,
    /// `--audio-resampler` / `SHUPPATSU_AUDIO_RESAMPLER` (`audio_resampler`: how each voice is resampled
    /// to the device rate; `sinc` is an enhancement, docs/settings.md).
    pub audio_resampler: shuppatsu_audio::Interpolation,
    /// `--movie-scaling` / `SHUPPATSU_MOVIE_SCALING` (`movie_scaling`: the Komachi movie's filter,
    /// docs/re/movie.md).
    pub movie_scaling: crate::movie::MovieScaling,
}

impl Default for LocaleConfig {
    fn default() -> Self {
        Self {
            lang: IDENTITY_LANG.to_owned(),
            lang_chosen: false,
            font: None,
            display_font: None,
            dir: None,
            ui_scale: 1,
            ui_scale_fixed: None,
            hud_layout: Default::default(),
            ui_scaling: Default::default(),
            texture_pack: None,
            draw_distance: Default::default(),
            audio_resampler: Default::default(),
            movie_scaling: Default::default(),
        }
    }
}

impl LocaleConfig {
    /// The canvas multiple for a window `height` pixels high: the fixed one, else
    /// [`shuppatsu_render::overlay::auto_multiple`].
    pub fn multiple_for(&self, height: u32) -> usize {
        self.ui_scale_fixed
            .unwrap_or_else(|| shuppatsu_render::overlay::auto_multiple(height, self.ui_scaling))
    }

    /// Sets [`LocaleConfig::ui_scale`] for a window `height` pixels high (at startup; a
    /// resize goes through `presentation::rescale`).
    pub fn fit_height(&mut self, height: u32) {
        self.ui_scale = self.multiple_for(height);
    }

    /// Whether the enhanced HUD layout is on (enhancement `hud_layout enhanced`).
    pub fn enhanced_hud(&self) -> bool {
        self.hud_layout == crate::presentation::HudLayout::Enhanced
    }

    /// `SHUPPATSU_LANG`, `SHUPPATSU_FONT`, `SHUPPATSU_DISPLAY_FONT`, `SHUPPATSU_LOCALE_DIR`, `SHUPPATSU_TEXTURE_PACK`,
    /// `SHUPPATSU_UI_SCALE`, `SHUPPATSU_HUD_LAYOUT`, `SHUPPATSU_UI_SCALING`, `SHUPPATSU_DRAW_DISTANCE`, `SHUPPATSU_AUDIO_RESAMPLER`, `SHUPPATSU_MOVIE_SCALING` over what is set (the defaults or
    /// `config.toml`; unknown values are ignored with a warning).
    pub fn apply_env(&mut self) {
        self.apply_vars(|k| std::env::var_os(k));
    }

    /// [`LocaleConfig::apply_env`] with the variables looked up by `get` (tests).
    pub fn apply_vars(&mut self, get: impl Fn(&str) -> Option<std::ffi::OsString>) {
        let var = |k: &str| get(k).filter(|v| !v.is_empty());
        let c = self;
        if let Some(l) = var("SHUPPATSU_LANG") {
            c.lang = l.to_string_lossy().into_owned();
            c.lang_chosen = true;
        }
        if let Some(f) = var("SHUPPATSU_FONT") {
            c.font = Some(f.into());
        }
        if let Some(f) = var("SHUPPATSU_DISPLAY_FONT") {
            c.display_font = Some(f.into());
        }
        if let Some(d) = var("SHUPPATSU_TEXTURE_PACK") {
            c.texture_pack = Some(d.into());
        }
        if let Some(d) = var("SHUPPATSU_LOCALE_DIR") {
            c.dir = Some(d.into());
        }
        if let Some(s) = var("SHUPPATSU_UI_SCALE").and_then(|v| v.to_str()?.parse().ok()) {
            c.ui_scale_fixed = Some(clamp_scale(s));
        }
        if let Some(v) = var("SHUPPATSU_HUD_LAYOUT") {
            match crate::presentation::HudLayout::parse(&v.to_string_lossy()) {
                Some(l) => c.hud_layout = l,
                None => eprintln!("SHUPPATSU_HUD_LAYOUT: expected original or enhanced"),
            }
        }
        if let Some(v) = var("SHUPPATSU_UI_SCALING") {
            match shuppatsu_render::overlay::UiScaling::parse(&v.to_string_lossy()) {
                Some(s) => c.ui_scaling = s,
                None => eprintln!("SHUPPATSU_UI_SCALING: expected smooth, integer or nearest"),
            }
        }
        if let Some(v) = var("SHUPPATSU_DRAW_DISTANCE") {
            match crate::scene::DrawDistance::parse(&v.to_string_lossy()) {
                Some(d) => c.draw_distance = d,
                None => eprintln!("SHUPPATSU_DRAW_DISTANCE: expected original, 2x, 3x or max"),
            }
        }
        if let Some(v) = var("SHUPPATSU_AUDIO_RESAMPLER") {
            match shuppatsu_audio::Interpolation::parse(&v.to_string_lossy()) {
                Some(m) => c.audio_resampler = m,
                None => eprintln!("SHUPPATSU_AUDIO_RESAMPLER: expected linear, nearest or sinc"),
            }
        }
        if let Some(v) = var("SHUPPATSU_MOVIE_SCALING") {
            match crate::movie::MovieScaling::parse(&v.to_string_lossy()) {
                Some(m) => c.movie_scaling = m,
                None => eprintln!("SHUPPATSU_MOVIE_SCALING: expected smooth, sharp or nearest"),
            }
        }
        c.ui_scale = c.ui_scale_fixed.unwrap_or(1);
    }

    /// Takes `--lang <code>`, `--font <files>`, `--display-font <files>`, `--locale-dir <dir>`,
    /// `--texture-pack <dir>`, `--ui-scale <n>`, `--hud-layout <original|enhanced>` and
    /// `--ui-scaling <smooth|integer|nearest>` out of `args` (they override the environment)
    /// and leaves everything else.
    pub fn take_args(&mut self, args: &mut Vec<String>) -> Result<()> {
        let mut rest = Vec::with_capacity(args.len());
        let mut it = std::mem::take(args).into_iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--lang" => {
                    self.lang = it.next().context("--lang needs a code")?;
                    self.lang_chosen = true;
                }
                "--font" => self.font = Some(it.next().context("--font needs a file")?.into()),
                "--display-font" => {
                    let v = it.next().context("--display-font needs a file")?;
                    self.display_font = Some(v.into());
                }
                "--texture-pack" => {
                    let v = it.next().context("--texture-pack needs a dir")?;
                    self.texture_pack = Some(v.into());
                }
                "--locale-dir" => {
                    self.dir = Some(it.next().context("--locale-dir needs a dir")?.into())
                }
                "--ui-scale" => {
                    let n = it.next().context("--ui-scale needs 1..=4")?;
                    let s = clamp_scale(n.parse().context("--ui-scale needs 1..=4")?);
                    self.ui_scale_fixed = Some(s);
                    self.ui_scale = s;
                }
                "--hud-layout" => {
                    let v = it.next().unwrap_or_default();
                    self.hud_layout = crate::presentation::HudLayout::parse(&v)
                        .context("--hud-layout needs original or enhanced")?;
                }
                "--ui-scaling" => {
                    let v = it.next().unwrap_or_default();
                    self.ui_scaling = shuppatsu_render::overlay::UiScaling::parse(&v)
                        .context("--ui-scaling needs smooth, integer or nearest")?;
                }
                "--draw-distance" => {
                    let v = it.next().unwrap_or_default();
                    self.draw_distance = crate::scene::DrawDistance::parse(&v)
                        .context("--draw-distance needs original, 2x, 3x or max")?;
                }
                "--audio-resampler" => {
                    let v = it.next().unwrap_or_default();
                    self.audio_resampler = shuppatsu_audio::Interpolation::parse(&v)
                        .context("--audio-resampler needs linear, nearest or sinc")?;
                }
                "--movie-scaling" => {
                    let v = it.next().unwrap_or_default();
                    self.movie_scaling = crate::movie::MovieScaling::parse(&v)
                        .context("--movie-scaling needs smooth, sharp or nearest")?;
                }
                _ => rest.push(a),
            }
        }
        *args = rest;
        Ok(())
    }

    /// Whether text overrides will be drawn (any language but the original; the bundled font
    /// is used when none is given).
    pub fn active(&self) -> bool {
        self.lang != IDENTITY_LANG
    }
}

/// The bundled body font, M+ 2 Medium (SIL OFL 1.1, assets/fonts/OFL-Mplus.txt; docs/localisation.md
/// "Decided: a font"). Used when no `--font` is given, and appended as the last fallback of a
/// user-supplied list so Japanese and macron vowels always render.
const BUNDLED_FONT: &[u8] = include_bytes!("../../../assets/fonts/Mplus2-Medium.otf");

/// Canvas multiples beyond [`shuppatsu_render::overlay::MAX_MULTIPLE`] only cost memory.
fn clamp_scale(s: usize) -> usize {
    s.clamp(1, shuppatsu_render::overlay::MAX_MULTIPLE)
}

/// Builds the overlay for `cfg` and installs it on `bank`. Returns the number of sprites
/// overridden: for `ja` only the port's own cells (`ja.toml`, the options' seventh label),
/// the original art everywhere else. Without `--font` the bundled M+ 2 Medium is used.
pub fn install(cfg: &LocaleConfig, exe: &Exe<'_>, bank: &mut SpriteBank) -> Result<usize> {
    install_with(cfg, exe, bank, Text::Build)
}

/// [`install`] with the text overlay left [`TextOverlay::pending`]: a window's first fit
/// ([`crate::presentation::fit_layer`]) builds it for its canvas multiple. Built at start-up for
/// the configured multiple, it was built again for the full-screen window's (about 170 ms of
/// a 570 ms start).
pub fn install_deferred(cfg: &LocaleConfig, exe: &Exe<'_>, bank: &mut SpriteBank) -> Result<()> {
    install_with(cfg, exe, bank, Text::Pending).map(|_| ())
}

/// [`install`] with the overlay [`build_overlay`] made for `cfg` (on another thread, beside
/// the GPU set-up).
pub fn install_built(
    cfg: &LocaleConfig,
    exe: &Exe<'_>,
    bank: &mut SpriteBank,
    overlay: TextOverlay,
) -> Result<usize> {
    install_with(cfg, exe, bank, Text::Built(overlay))
}

/// The overlay [`install`] builds for `cfg`, without installing it (`None`: `ja` without
/// overrides, nothing to build). Reads `bank`'s art only.
pub fn build_overlay(
    cfg: &LocaleConfig,
    exe: &Exe<'_>,
    bank: &SpriteBank,
) -> Result<Option<TextOverlay>> {
    let sheets = SheetTables::read(exe)?;
    let locale = Locale::load(&cfg.lang, cfg.dir.as_deref(), &sheets)?;
    if cfg.lang == IDENTITY_LANG && locale.is_identity() {
        return Ok(None);
    }
    let (font, display) = install_fonts(cfg)?;
    let fonts = Fonts {
        body: &font,
        display: display.as_ref().map(|d| d as _),
    };
    Ok(Some(TextOverlay::build_with(
        bank,
        locale.overrides(),
        fonts,
        cfg.ui_scale,
    )))
}

/// The text overlay [`install_with`] puts on the bank.
enum Text {
    Build,
    Pending,
    Built(TextOverlay),
}

/// The body font of `cfg` (its `font` list with the bundled one behind, or the bundled one)
/// and its display font.
fn install_fonts(cfg: &LocaleConfig) -> Result<(FontGlyphs, Option<FontGlyphs>)> {
    // A `:`-separated list (`;` on Windows), like PATH: the primary font, then fallbacks.
    let load = |list: &Path| {
        let paths: Vec<PathBuf> = std::env::split_paths(list).collect();
        FontGlyphs::load_all(&paths)
    };
    let font = match &cfg.font {
        Some(list) => load(list)?.with_fallback(bundled_font()?),
        None => bundled_font()?,
    };
    // The display role (headers, menu titles, banners): its own list, else the body font.
    let display = cfg.display_font.as_deref().map(load).transpose()?;
    Ok((font, display))
}

fn install_with(
    cfg: &LocaleConfig,
    exe: &Exe<'_>,
    bank: &mut SpriteBank,
    text: Text,
) -> Result<usize> {
    let sheets = SheetTables::read(exe)?;
    let locale = Locale::load(&cfg.lang, cfg.dir.as_deref(), &sheets)?;
    let identity = cfg.lang == IDENTITY_LANG;
    if identity {
        // Data from the Dreamcast release has port-lettered cells (the exit dialog's title,
        // title menu items) in every language.
        if crate::input::is_dreamcast(exe) {
            install_label_font(bank)?;
        } else {
            bank.set_label_font(None);
        }
        bank.set_display_label_font(None);
        if locale.is_identity() {
            bank.set_text(None);
            return Ok(0);
        }
    }
    let (font, display) = install_fonts(cfg)?;
    let fonts = Fonts {
        body: &font,
        display: display.as_ref().map(|d| d as _),
    };
    let overlay = match text {
        Text::Build => TextOverlay::build_with(bank, locale.overrides(), fonts, cfg.ui_scale),
        Text::Pending => TextOverlay::pending(),
        Text::Built(overlay) => overlay,
    };
    let n = overlay.len();
    bank.set_text(Some(overlay));
    if identity {
        return Ok(n);
    }
    // The same fonts for the free text of port-only widgets (captions, banners, plates).
    bank.set_label_font(Some(LabelFont::new(Box::new(font))));
    bank.set_display_label_font(display.map(|d| LabelFont::new(Box::new(d))));
    Ok(n)
}

/// The bundled body font ([`BUNDLED_FONT`]), parsed once per process (28 ms; start-up asked
/// for it three times: the text, the controller hints and the text again for the window).
pub fn bundled_font() -> Result<FontGlyphs> {
    static FONT: std::sync::OnceLock<Result<FontGlyphs, String>> = std::sync::OnceLock::new();
    FONT.get_or_init(|| FontGlyphs::from_bytes(BUNDLED_FONT).map_err(|e| e.to_string()))
        .clone()
        .map_err(anyhow::Error::msg)
}

/// Only the bundled font as the label font, no text overrides: the first-run language screen
/// draws its port-only text with it before any language is installed.
pub fn install_label_font(bank: &mut SpriteBank) -> Result<()> {
    let font = bundled_font()?;
    bank.set_label_font(Some(LabelFont::new(Box::new(font))));
    Ok(())
}

/// The translated station names of the plates (`[station_plate]`), by station-name id; empty
/// unless text overrides are drawn ([`LocaleConfig::active`]).
pub fn station_plate_names(cfg: &LocaleConfig) -> Result<HashMap<u16, String>> {
    if !cfg.active() {
        return Ok(HashMap::new());
    }
    let cat = Catalogue::shared(&cfg.lang, cfg.dir.as_deref())?;
    Ok(cat.station_plates.iter().cloned().collect())
}

/// The translated landmark names (`[landmark]`), by landmark sprite tilemap id; empty unless
/// text overrides are drawn ([`LocaleConfig::active`]).
pub fn landmark_names(cfg: &LocaleConfig) -> Result<HashMap<u16, String>> {
    if !cfg.active() {
        return Ok(HashMap::new());
    }
    let cat = Catalogue::shared(&cfg.lang, cfg.dir.as_deref())?;
    Ok(cat.landmarks.iter().cloned().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en() -> Catalogue {
        Catalogue::parse(BUILTIN[0].1).expect("en.toml parses")
    }

    /// Descriptor tables with plausible rectangles, for tests without the exe.
    fn fake_sheets() -> SheetTables {
        let descriptors = SHEETS
            .iter()
            .map(|&(t, tables)| {
                let n: usize = tables.iter().map(|(_, n)| n).sum();
                let rects = (0..n)
                    .map(|i| SubRect {
                        col: 0,
                        row: (2 * i) as i8,
                        w: -1,
                        h: 2,
                    })
                    .collect();
                (t, rects)
            })
            .chain(DREAMCAST_SHEETS.iter().map(|&(t, _, n)| {
                let rects = (0..n)
                    .map(|i| SubRect {
                        col: 0,
                        row: (2 * i) as i8,
                        w: -1,
                        h: 2,
                    })
                    .collect();
                (t, rects)
            }))
            .collect();
        SheetTables {
            descriptors,
            dreamcast: false,
        }
    }

    fn fake_dreamcast_sheets() -> SheetTables {
        SheetTables {
            dreamcast: true,
            ..fake_sheets()
        }
    }

    #[test]
    fn every_catalogue_key_parses() {
        let cat = en();
        assert_eq!(cat.language, "en");
        assert!(cat.entries.len() > 300, "{} entries", cat.entries.len());
        // Resolving catches duplicate sprites.
        let l = Locale::from_catalogue(&cat, &fake_sheets()).unwrap();
        let shared = cat.entries.iter().filter(|e| !e.dreamcast).count();
        assert_eq!(l.len(), shared);
        // On data from the Dreamcast release `[dreamcast]` adds its sheets and replaces
        // some entries.
        let dc = Locale::from_catalogue(&cat, &fake_dreamcast_sheets()).unwrap();
        assert!(dc.len() > shared && dc.len() < cat.entries.len());
        let rect = |index| (0x4fa, fake_dreamcast_sheets().descriptors[&0x4fa][index]);
        let text = |l: &Locale, (t, r): (u16, SubRect)| {
            l.lookup(t as i16, r).unwrap().parts[0].text.clone()
        };
        assert_eq!(text(&l, rect(14)), "On");
        assert_eq!(text(&dc, rect(14)), "Stereo");
        // The control modes keep the PC's names (docs/re/dreamcast.md §15).
        assert_eq!(text(&dc, rect(26)), "Gamepad");
        // Spot checks: a HUD label, a sheet descriptor, a named sheet rect.
        assert!(l.lookup(0x206, SubRect::WHOLE).is_some());
        // The plates are named by station-name id for the horizontal layout: the 65 stations
        // with a plate on the PC (0x46645c), 5 Akita … 89 Shin-Hanamaki.
        assert_eq!(cat.station_plates.len(), 65);
        let plates: HashMap<u16, String> = cat.station_plates.iter().cloned().collect();
        assert_eq!(plates[&5], "Akita");
        assert_eq!(plates[&89], "Shin-Hanamaki");
        assert!(!plates.contains_key(&14), "passed, no plate");
        // The landmark captions keep their kanji; their names go on a line underneath.
        assert_eq!(
            cat.landmarks.len(),
            shuppatsu_formats::cab_hud::LANDMARK_COUNT
        );
        for (tbl, _) in &cat.landmarks {
            assert!((0x222..=0x23f).contains(tbl), "{tbl:#x}");
            assert!(l.lookup(*tbl as i16, SubRect::WHOLE).is_none(), "{tbl:#x}");
        }
        assert!(
            cat.entries
                .iter()
                .any(|e| matches!(e.key, Key::Sheet { tbl: 0x544, .. }))
        );
        assert!(
            cat.entries
                .iter()
                .any(|e| matches!(e.key, Key::Rect { tbl: 0x54d, .. }))
        );
        for e in &cat.entries {
            for p in &e.text.parts {
                assert!(!p.text.contains('\t'), "{:?}", e.key);
            }
        }
        // Every caption kind has a one-line phrase naming the station, except kind 6 only
        // naming it.
        for k in CAPTION_KINDS {
            let p = cat.captions.iter().find(|(c, _)| c == k);
            assert!(p.is_some_and(|(_, t)| t.contains("{name}")), "caption {k}");
        }
        assert_eq!(cat.tbl_texts(false)[&0xe6], "Higashi-Kanagawa");
    }

    /// Every character of the built-in catalogues is in the bundled font: a missing one draws
    /// as an empty box (the name-entry legend's ← → once did; ◀ ▶ are in M+ 2).
    #[test]
    fn bundled_font_draws_every_catalogue_character() {
        let font = FontGlyphs::from_bytes(BUNDLED_FONT).unwrap();
        for (lang, src) in BUILTIN {
            let cat = Catalogue::parse(src).unwrap();
            let texts = cat
                .entries
                .iter()
                .flat_map(|e| e.text.parts.iter())
                .flat_map(|p| std::iter::once(p.text.as_str()).chain(p.kanji.as_deref()))
                .chain(cat.station_plates.iter().map(|(_, t)| t.as_str()))
                .chain(cat.landmarks.iter().map(|(_, t)| t.as_str()))
                .chain(cat.staff_kanji.as_deref())
                .chain(
                    [&cat.captions, &cat.subtitles, &cat.ui]
                        .into_iter()
                        .flatten()
                        .map(|(_, t)| t.as_str()),
                );
            let missing: Vec<String> = texts
                .flat_map(|t| {
                    t.chars()
                        .filter(|&ch| !font.draws(ch))
                        .map(move |ch| format!("{ch:?} ({:#x}) in {t:?}", ch as u32))
                })
                .collect();
            assert!(missing.is_empty(), "{lang}: {missing:#?}");
        }
    }

    #[test]
    fn rejects_bad_catalogues() {
        let head = "[meta]\nlanguage = \"xx\"\nname = \"X\"\n";
        for bad in [
            "[tbl]\nzz = \"a\"",
            "[tbl]\n0x10 = { text = \"a\", colour = 3 }",
            "[tbl]\n0x10 = { parts = [{ text = \"a\" }] }",
            "[sheet.0x10]\n0 = \"a\"",
            "[sheet.0x544]\n99 = \"a\"",
            "[sheet.0x54d]\nheader = \"a\"",
            "[tbl]\n0x10 = \"\"",
            "[tbl]\n0x10 = { text = \"\" }",
            "[tbl]\n0x10 = { parts = [{ region = [0, 0, 4, 4], text = \"\" }] }",
            "[tbl]\n0x10 = { text = \"a\", backdrop = \"dots\" }",
            "[other]\n",
            "[caption]\nleave = \"{name}\"",
        ] {
            assert!(Catalogue::parse(&format!("{head}{bad}")).is_err(), "{bad}");
        }
        // An empty part (with its region) erases, beside a part with text.
        let erase = "[tbl]\n0x10 = { parts = [{ region = [0, 0, 4, 4], text = \"a\" }, \
                     { region = [4, 0, 4, 4], backdrop = \"grid\", text = \"\" }] }";
        assert!(Catalogue::parse(&format!("{head}{erase}")).is_ok());
        let dup = format!(
            "{head}[tbl]\n0x10 = \"a\"\n[sheet.0x10]\nx = {{ rect = [0, 0, 0, 0], text = \"b\" }}"
        );
        let cat = Catalogue::parse(&dup).unwrap();
        assert!(Locale::from_catalogue(&cat, &fake_sheets()).is_err());
    }

    #[test]
    fn fallback_to_the_art() {
        let sheets = fake_sheets();
        let en = Locale::load("en", None, &sheets).unwrap();
        // Uncatalogued sprites (digits, pictures) and hidden slots draw the art.
        assert!(en.lookup(0x401, SubRect::WHOLE).is_none());
        assert!(en.lookup(-1, SubRect::WHOLE).is_none());
        // A catalogued map shown through a different sub-rect is not the catalogued sprite.
        let other = SubRect {
            col: 1,
            row: 0,
            w: 1,
            h: 1,
        };
        assert!(en.lookup(0x206, other).is_none());
        // Every spelling of "the whole map" matches.
        let whole = SubRect {
            col: -1,
            row: 0,
            w: -1,
            h: 0,
        };
        assert!(en.lookup(0x206, whole).is_some());
        // Japanese is the identity for the original's sprites: it names only the port's own
        // cells, the options sheets' rows from 38 (`front::options::add_port_rows`) and, on
        // data from the Dreamcast release, its title sheet's from 30
        // (`front::title::add_port_title_cells`) and the control modes 22–27 of the options
        // sheets, which name the Dreamcast pad's layouts (docs/re/dreamcast.md §15).
        assert_eq!(Locale::load("ja", None, &sheets).unwrap().len(), 2);
        let dc_sheets = fake_dreamcast_sheets();
        let ja = Locale::load("ja", None, &dc_sheets).unwrap();
        assert_eq!(ja.len(), 5 + 12);
        for (tbl, rect, _) in ja.overrides() {
            let ok = match tbl {
                0x4fa | 0x4fb => {
                    rect.row >= 38 || dc_sheets.descriptors[&tbl][22..28].contains(&rect)
                }
                0x560 => rect.row >= 30,
                _ => false,
            };
            assert!(ok, "{tbl:#x} {rect:?}");
        }
        assert!(ja.lookup(0x206, SubRect::WHOLE).is_none());
        assert!(Locale::load("xx", None, &sheets).is_err());
    }

    #[test]
    fn font_roles_parse() {
        let head = "[meta]\nlanguage = \"xx\"\nname = \"X\"\n";
        let cat = Catalogue::parse(&format!(
            "{head}[tbl]\n0x10 = \"plain\"\n0x11 = {{ text = \"head\", font = \"display\" }}\n\
             0x12 = {{ font = \"display\", parts = [{{ region = [0, 0, 8, 8], text = \"a\" }}, \
             {{ region = [8, 0, 8, 8], text = \"b\", font = \"body\" }}] }}\n\
             [caption]\nstop = \"{{name}}\"\nbanner_font = \"display\"\n"
        ))
        .unwrap();
        let fonts = |tbl: u16| -> Vec<FontRole> {
            let e = cat.entries.iter().find(|e| e.key.tbl() == tbl).unwrap();
            e.text.parts.iter().map(|p| p.font).collect()
        };
        assert_eq!(fonts(0x10), [FontRole::Body]);
        assert_eq!(fonts(0x11), [FontRole::Display]);
        // An entry's role is its parts' default; a part can set its own.
        assert_eq!(fonts(0x12), [FontRole::Display, FontRole::Body]);
        assert_eq!(cat.caption_fonts, [FontRole::Body, FontRole::Display]);
        assert_eq!(cat.captions.len(), 1);
        for bad in [
            "[tbl]\n0x10 = { text = \"a\", font = \"heading\" }",
            "[tbl]\n0x10 = { text = \"a\", font = 1 }",
            "[caption]\nfont = \"bold\"",
        ] {
            assert!(Catalogue::parse(&format!("{head}{bad}")).is_err(), "{bad}");
        }
        // en.toml: headers and titles are display, HUD labels body, banners display.
        let en = en();
        let role = |tbl: u16, name: &str| {
            en.entries
                .iter()
                .find(|e| matches!(&e.key, Key::Rect { tbl: t, name: n, .. } if *t == tbl && n == name))
                .map(|e| e.text.parts[0].font)
        };
        assert_eq!(role(0x54d, "main_menu"), Some(FontRole::Display));
        let tbl = |id: u16| {
            en.entries
                .iter()
                .find(|e| {
                    e.key
                        == Key::Tbl {
                            tbl: id,
                            rect: SubRect::WHOLE.canonical(),
                        }
                })
                .map(|e| e.text.parts[0].font)
        };
        assert_eq!(tbl(0x1af), Some(FontRole::Display));
        assert_eq!(tbl(0x1a0), Some(FontRole::Display));
        assert_eq!(tbl(0x206), Some(FontRole::Body));
        assert_eq!(en.caption_fonts, [FontRole::Body, FontRole::Display]);
    }

    #[test]
    fn display_font_from_args() {
        let mut c = LocaleConfig::default();
        let mut args: Vec<String> = ["--display-font", "/a.ttf:/b.ttf", "--lang", "en"]
            .map(String::from)
            .to_vec();
        c.take_args(&mut args).unwrap();
        assert!(args.is_empty());
        assert_eq!(c.display_font, Some(PathBuf::from("/a.ttf:/b.ttf")));
        // English is on with the bundled body font; Japanese never is.
        assert!(c.active());
        c.lang = IDENTITY_LANG.to_owned();
        assert!(!c.active());
        assert!(c.take_args(&mut vec!["--display-font".into()]).is_err());
    }

    #[test]
    fn config_from_args() {
        let mut c = LocaleConfig::default();
        assert!(!c.active());
        let mut args: Vec<String> = ["play", "3", "--lang", "en", "--font", "/f.ttf", "--hud"]
            .map(String::from)
            .to_vec();
        c.take_args(&mut args).unwrap();
        assert_eq!(args, ["play", "3", "--hud"]);
        assert_eq!(c.lang, "en");
        assert!(c.active());
        assert!(c.take_args(&mut vec!["--font".into()]).is_err());
    }

    /// `--hud-layout`, `--ui-scaling` and `--ui-scale` (docs/localisation.md, "UI scaling").
    #[test]
    fn layout_and_scaling_from_args() {
        use crate::presentation::HudLayout;
        use shuppatsu_render::overlay::UiScaling;
        let mut c = LocaleConfig::default();
        assert_eq!(c.hud_layout, HudLayout::Original);
        assert_eq!(c.ui_scaling, UiScaling::Smooth);
        // The multiple follows the window by default.
        assert_eq!((c.multiple_for(800), c.multiple_for(1080)), (2, 3));
        let mut args: Vec<String> = ["--hud-layout", "enhanced", "--ui-scaling", "integer", "x"]
            .map(String::from)
            .to_vec();
        c.take_args(&mut args).unwrap();
        assert_eq!(args, ["x"]);
        assert!(c.enhanced_hud());
        assert_eq!(c.ui_scaling, UiScaling::Integer);
        assert_eq!((c.multiple_for(800), c.multiple_for(1080)), (1, 2));
        // A fixed multiple overrides the window's, and nothing else.
        let mut args: Vec<String> = ["--ui-scale", "3"].map(String::from).to_vec();
        c.take_args(&mut args).unwrap();
        assert_eq!((c.multiple_for(800), c.ui_scale), (3, 3));
        assert!(c.enhanced_hud());
        let mut c = LocaleConfig::default();
        c.take_args(&mut vec!["--ui-scale".into(), "2".into()])
            .unwrap();
        assert!(
            !c.enhanced_hud(),
            "the multiple no longer switches the layout"
        );
        for bad in [["--hud-layout", "wide"], ["--ui-scaling", "blurry"]] {
            assert!(c.take_args(&mut bad.map(String::from).to_vec()).is_err());
        }
    }

    /// Against the user's data: every catalogued tbl id exists in `tbl.rom`, every sheet
    /// descriptor resolves, and every region lies inside its sprite.
    #[test]
    fn catalogue_matches_the_data() {
        let Some(root) = std::env::var_os("SHUPPATSU_DATA_DIR") else {
            eprintln!("skipped: SHUPPATSU_DATA_DIR not set");
            return;
        };
        let install = PathBuf::from(root).join("install/Program_Executable_Files");
        let Ok(tbl) = std::fs::read(install.join("DATA/tbl.rom")) else {
            eprintln!("skipped: no tbl.rom under SHUPPATSU_DATA_DIR");
            return;
        };
        let mut bank = shuppatsu_render::sprites::SpriteBank::new(
            &shuppatsu_formats::cg::CgFile::parse(
                &std::fs::read(install.join("DATA/cg.rom")).unwrap(),
            )
            .unwrap(),
            shuppatsu_formats::cg::parse_tbl(&tbl).unwrap(),
        );
        let exe_bytes = std::fs::read(install.join("BIN/dengo3k.exe")).unwrap();
        let exe = Exe::parse(&exe_bytes).unwrap();
        let sheets = SheetTables::read(&exe).unwrap();
        // The movie label numbered 5, composed under sheet 0x513 as the game does, and the
        // options' extra rows.
        let mut front = crate::front::tables::FrontTables::read(&exe).unwrap();
        assert!(crate::front::title::add_movie_label_five(&mut bank, &front));
        assert!(crate::front::options::add_port_rows(&mut bank, &mut front));
        let maps = &bank.tilemaps();
        let locales = [en(), Catalogue::load("ja", None).unwrap()]
            .map(|cat| Locale::from_catalogue(&cat, &sheets).unwrap());
        for (tbl, rect, o) in locales.iter().flat_map(Locale::overrides) {
            let map = maps
                .get(usize::from(tbl))
                .unwrap_or_else(|| panic!("tbl {tbl:#x} not in tbl.rom ({})", maps.len()));
            let (_, _, w, h) = rect
                .resolve(map.width, map.height)
                .unwrap_or_else(|| panic!("tbl {tbl:#x}: {rect:?} outside the map"));
            let (pw, ph) = (u16::from(w) * 16, u16::from(h) * 16);
            for p in &o.parts {
                for r in [p.region, p.ink].into_iter().flatten() {
                    let [x, y, rw, rh] = r;
                    assert!(
                        x + rw <= pw && y + rh <= ph,
                        "tbl {tbl:#x}: rectangle {r:?} outside {pw}×{ph}"
                    );
                }
            }
            // Catalogued sprites have art to replace.
            assert!(map.tiles.iter().any(|&t| t != 0), "tbl {tbl:#x} is empty");
        }
    }
}
