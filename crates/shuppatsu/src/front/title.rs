//! Title menu (`TitleMenu_Create` / `_Update` / `_Draw` 0x42b210 / 0x42b2f0 / 0x42b530,
//! menus.md §3).
//!
//! Items: アーケードモード, ゲーム設定, ランキングを見る, ゲーム終了 and, with the Densha de GO!
//! controller (control mode 6) only, 専用コントローラー設定. The sixth label on the sheet,
//! LOVE特急こまち (the Komachi movie), has no descriptor and no cursor position: the cursor
//! maximum is 3 or 4, so the menu cannot reach it (the dispatch in 0x42a1c0 still has a case 5:
//! BGM off, the movie, BGM on, the menu again on that item). Setting `movie_in_menu` (port)
//! adds it as the last row with its own label from the sheet ([`FrontTables::movie_item`]); off,
//! the menu is the original's.

use super::tables::FrontTables;
use super::{Env, PAL_MENU, ScrollList, snd};
use crate::screens::tables::TextDesc;
use crate::screens::{MenuInput, Sfx};
use shuppatsu_formats::cg::{TILE_PIXELS, TILE_SIZE, Tilemap};
use shuppatsu_render::sprites::SpriteLayer;
use shuppatsu_render::sprites::{Paint, SpriteBank, TextStyle, WidgetKind};
use shuppatsu_render::text::{Align, FontRole};

/// Header page of the title (0x42a820(0)).
const HEADER_PAGE: usize = 0;
/// Ticks the cursor frame blinks after a decision.
pub const BLINK_TICKS: i32 = 30;
/// Item slots 0x93.. (0x42b530).
const SLOT_ITEMS: usize = 0x93;
/// Item x offset from the centred cursor frame and y of the first item.
const ITEM_DX: i16 = 0x14;
const ITEM_Y: i32 = 0x8e;
const LAYER: u8 = 3;

/// The title menu's result (`0x816834`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleChoice {
    /// 0: アーケードモード → route select.
    Arcade,
    /// 1: ゲーム設定 → options.
    Options,
    /// 2: ランキングを見る → records viewer.
    Ranking,
    /// 3: ゲーム終了 → exit confirmation.
    Exit,
    /// 4: 専用コントローラー設定 → calibration (control mode 6 only).
    Calibrate,
    /// 5: LOVE特急こまち → the Komachi movie (setting `movie_in_menu` only).
    Movie,
    /// −2: cancel → `Game_MainFlow` shows the attract title again.
    Back,
}

/// Port: the number box of a 512×96 title label, `[x0, y0, x1, y1)` in art pixels: inside
/// the frame (x 0..=2, y 0..=1 and 94..=95) and left of the colour bar (x 56..=87). The
/// digits lie in x 11..=46, y 15..=80; the box's background is the same index in every label
/// (sheet 0x513 dumped, rows 24 and 30).
const NUMBER_BOX: [usize; 4] = [3, 2, 56, 94];

/// Port (setting `movie_in_menu`): the movie label with the "5" of the fifth label for its
/// "6", for the menu without the Densha de GO! controller, where it is the fifth row. Built
/// by [`add_movie_label_five`] in the rows under the sheet.
pub fn movie_label_five(t: &FrontTables) -> TextDesc {
    let m = t.movie_item();
    TextDesc {
        row: m.row + m.h,
        ..m
    }
}

/// Composes [`movie_label_five`] into the bank: the movie label (sheet 0x513 row 30) with its
/// number box taken from the fifth label (row 24), appended as new rows of the sheet, so it
/// is original art in the frame and colours of the movie item. Call it once, before the
/// translations are installed (their `rect` names the new rows). `false` when the sheet is not
/// the expected shape (left as it is).
pub fn add_movie_label_five(bank: &mut SpriteBank, t: &FrontTables) -> bool {
    let (movie, five) = (t.movie_item(), t.title_items[4]);
    let Ok(tbl) = u16::try_from(movie.tbl) else {
        return false;
    };
    let Some(map) = bank.tilemaps().get(usize::from(tbl)).cloned() else {
        return false;
    };
    let (Ok(row), Ok(h), Ok(five_row)) = (
        u8::try_from(movie.row),
        u8::try_from(movie.h),
        u8::try_from(five.row),
    ) else {
        return false;
    };
    // Once, and only if the movie label is the sheet's last (rows 30..36 of 36).
    if u16::from(row) + u16::from(h) != u16::from(map.height)
        || five.h != movie.h
        || usize::from(map.width) * TILE_SIZE < NUMBER_BOX[2]
    {
        return false;
    }
    let cols = NUMBER_BOX[2].div_ceil(TILE_SIZE);
    let pw = cols * TILE_SIZE;
    let mut px = bank.render_rect(tbl, (0, row, cols as u8, h));
    let src = bank.render_rect(tbl, (0, five_row, cols as u8, h));
    for y in NUMBER_BOX[1]..NUMBER_BOX[3].min(usize::from(h) * TILE_SIZE) {
        let r = y * pw;
        px[r + NUMBER_BOX[0]..r + NUMBER_BOX[2]]
            .copy_from_slice(&src[r + NUMBER_BOX[0]..r + NUMBER_BOX[2]]);
    }
    let w = usize::from(map.width);
    let mut tiles = map.tiles.clone();
    for ty in 0..usize::from(h) {
        for tx in 0..w {
            let id = if tx < cols {
                let mut cell = [0u8; TILE_PIXELS];
                for (py, line) in cell.as_chunks_mut::<TILE_SIZE>().0.iter_mut().enumerate() {
                    let s = (ty * TILE_SIZE + py) * pw + tx * TILE_SIZE;
                    line.copy_from_slice(&px[s..s + TILE_SIZE]);
                }
                match bank.add_tile(cell) {
                    Some(id) => id,
                    None => return false,
                }
            } else {
                map.tiles[(usize::from(row) + ty) * w + tx]
            };
            tiles.push(id);
        }
    }
    bank.set_tilemap(
        usize::from(tbl),
        Tilemap {
            height: map.height + h,
            tiles,
            ..map
        },
    );
    true
}

/// Port, data from the Dreamcast release: blank title cells for the PC's items its sheet has
/// no label for, with the colours the port draws their text in. Built by
/// [`add_port_title_cells`] in rows under the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortTitleCells {
    /// The fourth label (ロード・セーブ) without its text: frame, colour bar and "4".
    pub quit: TextDesc,
    /// The fifth label (LOVE特急こまち) without its text: frame, colour bar and "5".
    pub fifth: TextDesc,
    /// The fifth label without its text and number, for a sixth row.
    pub sixth: TextDesc,
    /// Where the title text goes, `[x, y, w, h]` in label pixels; the subtitle's band.
    pub title: [i16; 4],
    pub subtitle: [i16; 4],
    /// The palette the cells are drawn with: the sheet's art palette, else the menu's.
    pub palette: u8,
    /// Palette indices of the big title, the subtitle and the number.
    pub ink: u8,
    pub sub_ink: u8,
    pub number_ink: u8,
}

/// The most common index in `px` (`w` wide) over `[x0, x1) × [y0, y1)`, other than `skip`.
fn commonest(px: &[u8], w: usize, [x0, y0, x1, y1]: [usize; 4], skip: Option<u8>) -> Option<u8> {
    let mut n = [0usize; 256];
    for y in y0..y1 {
        for &p in &px[y * w + x0..y * w + x1] {
            n[usize::from(p)] += 1;
        }
    }
    (0..=255u8)
        .filter(|&i| Some(i) != skip && n[usize::from(i)] > 0)
        .max_by_key(|&i| n[usize::from(i)])
}

/// Paints `[x0, x1) × [y0, y1)` of `px` (`w` wide) in `index`.
fn fill(px: &mut [u8], w: usize, [x0, y0, x1, y1]: [usize; 4], index: u8) {
    for y in y0..y1 {
        px[y * w + x0..y * w + x1].fill(index);
    }
}

/// Appends `px` (the sheet's full width, whole tiles) as new rows of tilemap `tbl`; the first
/// new row.
fn append_rows(bank: &mut SpriteBank, tbl: u16, px: &[u8]) -> Option<i8> {
    let map = bank.tilemaps().get(usize::from(tbl))?.clone();
    let w = usize::from(map.width);
    let pw = w * TILE_SIZE;
    let rows = px.len() / (pw * TILE_SIZE);
    let mut tiles = map.tiles.clone();
    for ty in 0..rows {
        for tx in 0..w {
            let mut cell = [0u8; TILE_PIXELS];
            for (py, line) in cell.as_chunks_mut::<TILE_SIZE>().0.iter_mut().enumerate() {
                let s = (ty * TILE_SIZE + py) * pw + tx * TILE_SIZE;
                line.copy_from_slice(&px[s..s + TILE_SIZE]);
            }
            tiles.push(bank.add_tile(cell)?);
        }
    }
    let first = i8::try_from(map.height).ok()?;
    let height = map.height.checked_add(u8::try_from(rows).ok()?)?;
    bank.set_tilemap(
        usize::from(tbl),
        Tilemap {
            height,
            tiles,
            ..map
        },
    );
    Some(first)
}

/// Composes the [`PortTitleCells`] of data from the Dreamcast release (docs/re/dreamcast.md
/// §11): its title sheet has ロード・セーブ where the PC has ゲーム終了 and no 専用コントローラー設定,
/// so those rows are its own labels with the text blanked to the background, which the menu
/// letters with the port's strings. `None` for the PC's data, or a sheet of another shape.
pub fn add_port_title_cells(bank: &mut SpriteBank, t: &FrontTables) -> Option<PortTitleCells> {
    if !t.dreamcast_title {
        return None;
    }
    let (four, five) = (t.title_items[3], t.title_items[4]);
    let tbl = u16::try_from(four.tbl).ok()?;
    let map = bank.tilemaps().get(usize::from(tbl))?.clone();
    let (w, h) = (map.width, u8::try_from(four.h).ok()?);
    let (pw, ph) = (usize::from(w) * TILE_SIZE, usize::from(h) * TILE_SIZE);
    if five.tbl != four.tbl || five.h != four.h || pw < 2 * NUMBER_BOX[2] || ph <= NUMBER_BOX[3] {
        return None;
    }
    let render = |row: i8| {
        u8::try_from(row)
            .ok()
            .map(|r| bank.render_rect(tbl, (0, r, w, h)))
    };
    let (mut quit, mut fifth) = (render(four.row)?, render(five.row)?);
    // The text area: right of the colour bar to the frame, measured along the middle line.
    let mid = ph / 2;
    let bg = commonest(
        &quit,
        pw,
        [NUMBER_BOX[2], NUMBER_BOX[1], pw, NUMBER_BOX[3]],
        None,
    )?;
    let line = &quit[mid * pw..(mid + 1) * pw];
    let x0 = (NUMBER_BOX[2]..pw).find(|&x| line[x] != bg)?;
    let x0 = (x0..pw).find(|&x| line[x] == bg)?;
    let x1 = (x0..pw).rev().find(|&x| line[x] == bg)? + 1;
    let (y0, y1) = (NUMBER_BOX[1], NUMBER_BOX[3]);
    // The PC's title and subtitle bands (locales/en.toml `[sheet.0x513]`).
    let band = (ph * 3) / 4;
    let ink = commonest(&quit, pw, [x0, y0, x1, band], Some(bg))?;
    let sub_ink = commonest(&quit, pw, [x0, band, x1, y1], Some(bg)).unwrap_or(ink);
    let number_bg = commonest(&quit, pw, NUMBER_BOX, None)?;
    let number_ink = commonest(&quit, pw, NUMBER_BOX, Some(number_bg))?;
    fill(&mut quit, pw, [x0, y0, x1, y1], bg);
    fill(&mut fifth, pw, [x0, y0, x1, y1], bg);
    let mut sixth = fifth.clone();
    fill(&mut sixth, pw, NUMBER_BOX, number_bg);
    let px: Vec<u8> = [quit, fifth, sixth].concat();
    let first = append_rows(bank, tbl, &px)?;
    let at = |k: i8| TextDesc {
        row: first + k * four.h,
        ..four
    };
    let i = |v: usize| i16::try_from(v).unwrap_or(i16::MAX);
    Some(PortTitleCells {
        quit: at(0),
        fifth: at(1),
        sixth: at(2),
        palette: bank.art_palette_slot(tbl).unwrap_or(PAL_MENU),
        title: [i(x0), i(y0), i(x1 - x0), i(band - y0)],
        subtitle: [i(x0), i(band), i(x1 - x0), i(y1 - band)],
        ink,
        sub_ink,
        number_ink,
    })
}

/// What a row shows: a label of the sheet, or a port cell lettered with the port's strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Art {
    Label(TextDesc),
    Port {
        cell: TextDesc,
        text: PortLabel,
        /// A number the port letters in the cell's blanked number box.
        number: Option<u8>,
    },
}

/// The port's strings of [`Art::Port`] cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortLabel {
    Quit,
    Calibrate,
}

/// The port's title strings: `(title, subtitle)` per [`PortLabel`] (`ui.title_quit`, …).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PortText {
    pub quit: (String, String),
    pub calibrate: (String, String),
}

impl PortText {
    fn get(&self, l: PortLabel) -> &(String, String) {
        match l {
            PortLabel::Quit => &self.quit,
            PortLabel::Calibrate => &self.calibrate,
        }
    }
}

/// The rows shown, in order.
///
/// PC data, by label index: 1–4, 5 with the Densha de GO! controller (mode 6), and 6 (the
/// movie) with setting `movie_in_menu`.
///
/// Data from the Dreamcast release (`0x1a0c4` / `0x1a29c`, docs/re/dreamcast.md §11): its
/// menu is アーケードモード, ゲーム設定, ランキングを見る, ロード・セーブ and, once every stage
/// has a clear mark (`0x19f78`), LOVE特急こまち. The port keeps its labels and order, with
/// ゲーム終了 (a port cell) for ロード・セーブ, the movie also with `movie_in_menu`, and the
/// calibration item (a port cell) last in mode 6.
fn rows(env: &Env, t: &FrontTables) -> Vec<(TitleChoice, Art)> {
    let label = |i: usize| Art::Label(t.title_items[i]);
    let mut v = vec![
        (TitleChoice::Arcade, label(0)),
        (TitleChoice::Options, label(1)),
        (TitleChoice::Ranking, label(2)),
    ];
    if !t.dreamcast_title {
        v.push((TitleChoice::Exit, label(3)));
        if env.control_mode == 6 {
            v.push((TitleChoice::Calibrate, label(4)));
        }
        if env.movie_in_menu {
            // The fifth row (no Densha de GO! controller) reads 5, not the label's 6.
            let d = if v.len() == 4 {
                movie_label_five(t)
            } else {
                t.movie_item()
            };
            v.push((TitleChoice::Movie, Art::Label(d)));
        }
        return v;
    }
    let port = |cell: TextDesc, text, number| Art::Port { cell, text, number };
    v.push((
        TitleChoice::Exit,
        t.port_title
            .map_or(label(3), |c| port(c.quit, PortLabel::Quit, None)),
    ));
    if env.komachi || env.movie_in_menu {
        v.push((TitleChoice::Movie, label(4)));
    }
    if env.control_mode == 6
        && let Some(c) = t.port_title
    {
        let art = if v.len() == 4 {
            port(c.fifth, PortLabel::Calibrate, None)
        } else {
            port(c.sixth, PortLabel::Calibrate, Some(v.len() as u8 + 1))
        };
        v.push((TitleChoice::Calibrate, art));
    }
    v
}

#[derive(Debug, Clone)]
pub struct TitleMenu {
    list: ScrollList,
    /// The decide blink countdown (+0x3c).
    blink: i32,
    /// The cursor frame's x.
    x: i16,
    /// The port's strings for data from the Dreamcast release.
    port_text: PortText,
}

impl TitleMenu {
    /// `0x42b210(cursor)`: the list settled on `cursor` at once.
    pub fn new(cursor: i32, cursor_x: i16) -> Self {
        Self {
            list: ScrollList::settled(cursor),
            blink: 0,
            x: cursor_x,
            port_text: PortText::default(),
        }
    }

    /// The strings the port letters its own title cells with.
    pub fn with_port_text(mut self, text: PortText) -> Self {
        self.port_text = text;
        self
    }

    /// The last cursor index: four items, five with the Densha de GO! controller (mode 6), one more with
    /// setting `movie_in_menu`.
    pub fn last(env: &Env, t: &FrontTables) -> i32 {
        rows(env, t).len() as i32 - 1
    }

    /// The cursor position of `choice` (the menu comes back on the movie item after the movie,
    /// on the calibration item after calibrating); 0 when it is not shown.
    pub fn cursor_of(env: &Env, t: &FrontTables, choice: TitleChoice) -> i32 {
        rows(env, t)
            .iter()
            .position(|(c, _)| *c == choice)
            .unwrap_or(0) as i32
    }

    #[cfg(test)]
    pub fn cursor(&self) -> i32 {
        self.list.cursor
    }

    /// One tick of 0x42b2f0. Returns the choice when the task ends.
    pub fn tick(
        &mut self,
        input: &MenuInput,
        env: &Env,
        t: &FrontTables,
        l: &mut SpriteLayer,
        sfx: &mut Vec<Sfx>,
    ) -> Option<TitleChoice> {
        let last = Self::last(env, t);
        if self.blink != 0 {
            self.blink -= 1;
            if self.blink == 0 {
                sfx.push(Sfx::Stop(snd::DECIDE));
                let rows = rows(env, t);
                let row = rows.get(self.list.cursor as usize).unwrap_or(&rows[0]);
                return Some(row.0);
            }
        } else if self.list.distance() != 0 {
            self.list.approach(env.analog);
        } else if input.confirm {
            sfx.push(Sfx::Play(snd::DECIDE));
            self.blink = BLINK_TICKS;
        } else if input.cancel {
            sfx.push(Sfx::Play(snd::CANCEL));
            return Some(TitleChoice::Back);
        } else if self.list.step(input, last) {
            sfx.push(Sfx::Play(snd::MOVE));
        }
        self.draw(env, t, l);
        None
    }

    /// 0x42b530.
    fn draw(&self, env: &Env, t: &FrontTables, l: &mut SpriteLayer) {
        super::draw_menu_header(l, t, env, HEADER_PAGE);
        let rows = rows(env, t);
        for (i, (_, art)) in rows.iter().enumerate() {
            let y = (ITEM_Y + ROW_I * i as i32 + self.list.scroll) as i16;
            let x = self.x + ITEM_DX;
            match *art {
                Art::Label(d) => super::text(l, SLOT_ITEMS + i, d, x, y, PAL_MENU, LAYER),
                Art::Port { cell, text, number } => {
                    super::text(l, SLOT_ITEMS + i, cell, x, y, PAL_MENU, LAYER);
                    if let Some(c) = t.port_title {
                        self.letter(l, &c, text, number, (x, y));
                    }
                }
            }
        }
        super::draw_cursor(
            l,
            self.x,
            &self.list,
            rows.len() as i32 - 1,
            self.blink,
            LAYER,
        );
    }

    /// The port's text on a blank title cell at `(x, y)`: the title, the subtitle (right
    /// aligned, as the labels') and a number.
    fn letter(
        &self,
        l: &mut SpriteLayer,
        c: &PortTitleCells,
        label: PortLabel,
        number: Option<u8>,
        (x, y): (i16, i16),
    ) {
        let (title, subtitle) = self.port_text.get(label);
        let rect = |[rx, ry, rw, rh]: [i16; 4]| {
            [
                f32::from(x + rx),
                f32::from(y + ry),
                f32::from(rw),
                f32::from(rh),
            ]
        };
        let paint = |index| Paint {
            palette: c.palette,
            index,
        };
        let style = |index, cap, align, font| TextStyle {
            align,
            font,
            ..TextStyle::plain(paint(index), Some(cap))
        };
        l.add_widget(
            LAYER,
            rect(c.title),
            WidgetKind::Text {
                text: title.clone(),
                style: style(c.ink, TITLE_CAP, Align::Center, FontRole::Display),
            },
        );
        l.add_widget(
            LAYER,
            rect(c.subtitle),
            WidgetKind::Text {
                text: subtitle.clone(),
                style: style(c.sub_ink, SUBTITLE_CAP, Align::Right, FontRole::Body),
            },
        );
        if let Some(n) = number {
            let [x0, y0, x1, y1] = NUMBER_BOX.map(|v| v as i16);
            l.add_widget(
                LAYER,
                rect([x0, y0, x1 - x0, y1 - y0]),
                WidgetKind::Text {
                    text: n.to_string(),
                    style: style(c.number_ink, NUMBER_CAP, Align::Center, FontRole::Display),
                },
            );
        }
    }
}

/// The string IDs of the catalogues' `[ui]` sections the port's title cells use ([`PortText`]).
pub const UI_IDS: &[&str] = &[
    "title_quit",
    "title_quit_sub",
    "title_calibrate",
    "title_calibrate_sub",
];

/// Port: capital heights of the lettered title cells, in label pixels, so that the glyphs come
/// near the art's (the katakana about 50 px high, the subtitles 12, the digits 66: sheet 0x513
/// dumped; the bundled font's kana stand about 0.83 cap high).
const TITLE_CAP: f32 = 58.0;
const SUBTITLE_CAP: f32 = 10.0;
const NUMBER_CAP: f32 = 60.0;

const ROW_I: i32 = super::ROW;

/// The Komachi movie (`FUN_00429110`, title case 5) is reached only from the attract item
/// 0x404e10, and only when every stage of the route select has a clear mark (0x404cf0 walks
/// the five group lists, menus.md §2). Decision D2 postpones the movie itself.
pub fn komachi_unlocked(t: &FrontTables, clear_mark: impl Fn(usize) -> u8) -> bool {
    t.group_stages.iter().flatten().all(|&s| {
        usize::try_from(t.stages[s].route)
            .map(|r| clear_mark(r) != 0)
            .unwrap_or(false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(f: impl FnOnce(&mut MenuInput)) -> MenuInput {
        let mut i = MenuInput::NONE;
        f(&mut i);
        i
    }

    fn run(m: &mut TitleMenu, env: &Env, input: MenuInput) -> (Option<TitleChoice>, Vec<Sfx>) {
        let t = super::super::tests_support::tables();
        let mut l = SpriteLayer::default();
        let mut sfx = Vec::new();
        let r = m.tick(&input, env, &t, &mut l, &mut sfx);
        (r, sfx)
    }

    #[test]
    fn cursor_is_clamped_by_control_mode() {
        let env = Env::default();
        let mut m = TitleMenu::new(0, 0);
        let down = press(|i| i.down = true);
        for _ in 0..40 {
            run(&mut m, &env, down);
        }
        assert_eq!(
            m.cursor(),
            3,
            "four items without the Densha de GO! controller"
        );
        let env6 = Env {
            control_mode: 6,
            ..env
        };
        for _ in 0..40 {
            run(&mut m, &env6, down);
        }
        assert_eq!(m.cursor(), 4, "five with it; never the Komachi item");
    }

    #[test]
    fn decide_blinks_thirty_ticks() {
        let env = Env::default();
        let mut m = TitleMenu::new(2, 0);
        let (r, sfx) = run(&mut m, &env, press(|i| i.confirm = true));
        assert_eq!((r, sfx), (None, vec![Sfx::Play(snd::DECIDE)]));
        for _ in 0..29 {
            // Input is ignored while blinking.
            assert_eq!(run(&mut m, &env, press(|i| i.cancel = true)).0, None);
        }
        let (r, sfx) = run(&mut m, &env, MenuInput::NONE);
        assert_eq!(r, Some(TitleChoice::Ranking));
        assert_eq!(sfx, vec![Sfx::Stop(snd::DECIDE)]);
    }

    #[test]
    fn cancel_and_scroll_gate() {
        let env = Env::default();
        let mut m = TitleMenu::new(0, 0);
        let (r, sfx) = run(&mut m, &env, press(|i| i.cancel = true));
        assert_eq!(r, Some(TitleChoice::Back));
        assert_eq!(sfx, vec![Sfx::Play(snd::CANCEL)]);
        // While the list is still scrolling, input waits.
        let mut m = TitleMenu::new(0, 0);
        run(&mut m, &env, press(|i| i.down = true));
        assert_eq!(m.cursor(), 1);
        let (r, _) = run(&mut m, &env, press(|i| i.confirm = true));
        assert_eq!(r, None);
        assert_eq!(m.blink, 0, "confirm ignored while scrolling");
    }

    /// Setting `movie_in_menu`: the movie is the last row (after the calibration item in
    /// mode 6), its label the sheet's sixth; off, the original's rows.
    #[test]
    fn the_movie_row_follows_the_setting() {
        let t = super::super::tests_support::tables();
        let base = Env::default();
        assert_eq!(TitleMenu::last(&base, &t), 3);
        let movie = Env {
            movie_in_menu: true,
            ..base
        };
        assert_eq!(TitleMenu::last(&movie, &t), 4);
        assert_eq!(TitleMenu::cursor_of(&movie, &t, TitleChoice::Movie), 4);
        let mode6 = Env {
            control_mode: 6,
            ..movie
        };
        assert_eq!(TitleMenu::last(&mode6, &t), 5);
        assert_eq!(TitleMenu::cursor_of(&mode6, &t, TitleChoice::Movie), 5);
        let mut m = TitleMenu::new(TitleMenu::cursor_of(&movie, &t, TitleChoice::Movie), 0);
        let mut l = SpriteLayer::default();
        let mut sfx = Vec::new();
        let mut choice = None;
        for i in 0..40 {
            let input = press(|k| k.confirm = i == 0);
            choice = choice.or(m.tick(&input, &movie, &t, &mut l, &mut sfx));
        }
        assert_eq!(choice, Some(TitleChoice::Movie));
        // The row shows the derived label.
        let slot = &l.slots[SLOT_ITEMS + 4];
        let d = movie_label_five(&t);
        assert_eq!((slot.tilemap, slot.row), (d.tbl, d.row));
        assert_eq!(d.row, t.movie_item().row + t.movie_item().h);
        // Mode 6 without the setting: the calibration item last, as the original.
        let orig6 = Env {
            control_mode: 6,
            ..base
        };
        let mut m = TitleMenu::new(4, 0);
        let mut choice = None;
        for i in 0..40 {
            let input = press(|k| k.confirm = i == 0);
            choice = choice.or(m.tick(&input, &orig6, &t, &mut l, &mut sfx));
        }
        assert_eq!(choice, Some(TitleChoice::Calibrate));
        // Mode 6 with the setting: the movie is the sixth row, with the label's own 6.
        let mut m = TitleMenu::new(5, 0);
        run(&mut m, &mode6, MenuInput::NONE);
        let mut l = SpriteLayer::default();
        m.draw(&mode6, &t, &mut l);
        assert_eq!(l.slots[SLOT_ITEMS + 5].row, t.movie_item().row);
    }

    /// The composed label on the real sheet: the movie label's frame, bar and title, the
    /// fifth label's number box. Needs `SHUPPATSU_DATA_DIR`.
    #[test]
    fn the_fifth_row_movie_label_reads_five() {
        let Ok(data) = crate::scene::GameData::from_env() else {
            eprintln!("skipped: SHUPPATSU_DATA_DIR not set");
            return;
        };
        let exe_bytes = data.exe().unwrap();
        let exe = shuppatsu_formats::exe::Exe::parse(&exe_bytes).unwrap();
        let t = FrontTables::read(&exe).unwrap();
        let mut bank = SpriteBank::new(
            &shuppatsu_formats::cg::CgFile::parse(&data.read("cg.rom").unwrap()).unwrap(),
            shuppatsu_formats::cg::parse_tbl(&data.read("tbl.rom").unwrap()).unwrap(),
        );
        assert!(add_movie_label_five(&mut bank, &t));
        assert!(!add_movie_label_five(&mut bank, &t), "only once");
        let (movie, five, new) = (t.movie_item(), t.title_items[4], movie_label_five(&t));
        assert_eq!(new.row, 36);
        let rect = |d: TextDesc| bank.render_rect(0x513, (0, d.row as u8, 32, 6));
        let (a, b, c) = (rect(movie), rect(five), rect(new));
        let [x0, y0, x1, y1] = NUMBER_BOX;
        let mut digit = 0;
        for y in 0..96 {
            for x in 0..512 {
                let i = y * 512 + x;
                if (x0..x1).contains(&x) && (y0..y1).contains(&y) {
                    assert_eq!(c[i], b[i], "({x}, {y}) of the fifth label");
                    digit += usize::from(b[i] != a[i]);
                } else {
                    assert_eq!(c[i], a[i], "({x}, {y}) of the movie label");
                }
            }
        }
        assert!(digit > 500, "the 5 and the 6 differ ({digit} pixels)");
        // Both digits lie inside the box: its edges are the same background in both labels.
        for (x, y) in (x0..x1).flat_map(|x| [(x, y0), (x, y1 - 1)]) {
            assert_eq!(a[y * 512 + x], b[y * 512 + x], "({x}, {y})");
        }
        for (x, y) in (y0..y1).flat_map(|y| [(x0, y), (x1 - 1, y)]) {
            assert_eq!(a[y * 512 + x], b[y * 512 + x], "({x}, {y})");
        }
    }
}

#[cfg(test)]
mod dreamcast_tests {
    use super::*;

    fn dreamcast_tables() -> FrontTables {
        let mut t = super::super::tests_support::tables();
        t.dreamcast_title = true;
        let cell = |row| TextDesc {
            row,
            ..t.title_items[3]
        };
        t.port_title = Some(PortTitleCells {
            quit: cell(30),
            fifth: cell(36),
            sixth: cell(42),
            title: [88, 2, 400, 70],
            subtitle: [88, 72, 400, 22],
            palette: PAL_MENU,
            ink: 2,
            sub_ink: 4,
            number_ink: 2,
        });
        t
    }

    fn choices(env: &Env, t: &FrontTables) -> Vec<TitleChoice> {
        rows(env, t).into_iter().map(|(c, _)| c).collect()
    }

    /// The Dreamcast release's menu: ロード・セーブ's place is the port's quit cell, the
    /// movie (its own fifth label) shows once unlocked or with `movie_in_menu`, and the
    /// calibration cell comes last in mode 6, numbered by the port when sixth.
    #[test]
    fn dreamcast_rows() {
        use TitleChoice::*;
        let t = dreamcast_tables();
        let c = t.port_title.unwrap();
        let base = Env::default();
        assert_eq!(choices(&base, &t), [Arcade, Options, Ranking, Exit]);
        let r = rows(&base, &t);
        assert_eq!(r[2].1, Art::Label(t.title_items[2]));
        assert_eq!(
            r[3].1,
            Art::Port {
                cell: c.quit,
                text: PortLabel::Quit,
                number: None
            }
        );
        let unlocked = Env {
            komachi: true,
            ..base
        };
        assert_eq!(
            rows(&unlocked, &t)[4],
            (Movie, Art::Label(t.title_items[4]))
        );
        let setting = Env {
            movie_in_menu: true,
            ..base
        };
        assert_eq!(choices(&setting, &t), choices(&unlocked, &t));
        let mode6 = Env {
            control_mode: 6,
            ..base
        };
        assert_eq!(
            rows(&mode6, &t)[4],
            (
                Calibrate,
                Art::Port {
                    cell: c.fifth,
                    text: PortLabel::Calibrate,
                    number: None
                }
            )
        );
        let both = Env {
            komachi: true,
            ..mode6
        };
        assert_eq!(
            choices(&both, &t),
            [Arcade, Options, Ranking, Exit, Movie, Calibrate]
        );
        assert_eq!(
            rows(&both, &t)[5].1,
            Art::Port {
                cell: c.sixth,
                text: PortLabel::Calibrate,
                number: Some(6)
            }
        );
        assert_eq!(TitleMenu::cursor_of(&both, &t, Calibrate), 5);
        // The PC's menu ignores the Dreamcast unlock.
        let pc = super::super::tests_support::tables();
        assert_eq!(choices(&unlocked, &pc), [Arcade, Options, Ranking, Exit]);
    }

    /// The quit cell is lettered with the port's strings, in the cell's palette.
    #[test]
    fn the_quit_cell_is_lettered() {
        let t = dreamcast_tables();
        let m = TitleMenu::new(0, 0).with_port_text(PortText {
            quit: ("ゲーム終了".into(), "Quit Game".into()),
            calibrate: Default::default(),
        });
        let mut l = SpriteLayer::default();
        m.draw(&Env::default(), &t, &mut l);
        let texts: Vec<&str> = l
            .widgets
            .iter()
            .filter_map(|w| match &w.kind {
                WidgetKind::Text { text, style } if style.paint.palette == PAL_MENU => {
                    Some(text.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(texts, ["ゲーム終了", "Quit Game"]);
        assert_eq!(l.slots[SLOT_ITEMS + 3].row, 30);
    }

    /// Data from the Dreamcast release (`SHUPPATSU_DATA_DIR` an import of its disc): the port
    /// cells are the fourth and fifth labels with their text blanked, under the sheet.
    #[test]
    fn port_title_cells_blank_the_text() {
        let Ok(data) = crate::scene::GameData::from_env() else {
            eprintln!("skipped: SHUPPATSU_DATA_DIR not set");
            return;
        };
        let exe_bytes = data.exe().unwrap();
        let exe = shuppatsu_formats::exe::Exe::parse(&exe_bytes).unwrap();
        let t = FrontTables::read(&exe).unwrap();
        let mut bank = SpriteBank::new(
            &shuppatsu_formats::cg::CgFile::parse(&data.read("cg.rom").unwrap()).unwrap(),
            shuppatsu_formats::cg::parse_tbl(&data.read("tbl.rom").unwrap()).unwrap(),
        );
        if !t.dreamcast_title {
            assert_eq!(add_port_title_cells(&mut bank, &t), None, "PC data");
            return;
        }
        let c = add_port_title_cells(&mut bank, &t).expect("the cells");
        eprintln!("{c:?}");
        let four = t.title_items[3];
        assert_eq!(
            (c.fifth.row - c.quit.row, c.sixth.row - c.fifth.row),
            (four.h, four.h)
        );
        let tbl = four.tbl as u16;
        let w = bank.tilemaps()[usize::from(tbl)].width;
        let rect = |d: TextDesc| bank.render_rect(tbl, (0, d.row as u8, w, d.h as u8));
        let (art, cell) = (rect(four), rect(c.quit));
        let pw = usize::from(w) * TILE_SIZE;
        let [x, y, cw, ch] = c.title.map(|v| v as usize);
        let differs = |a: &[u8], b: &[u8], [x0, y0, x1, y1]: [usize; 4]| {
            (y0..y1).any(|yy| (x0..x1).any(|xx| a[yy * pw + xx] != b[yy * pw + xx]))
        };
        assert!(differs(&art, &cell, [x, y, x + cw, y + ch]), "text blanked");
        assert!(!differs(&art, &cell, NUMBER_BOX), "the number kept");
        let bg = cell[(y + 2) * pw + x + 2];
        assert!((y..y + ch).all(|yy| cell[yy * pw + x..yy * pw + x + cw].iter().all(|&p| p == bg)));
    }
}
