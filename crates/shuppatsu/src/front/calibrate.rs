//! 専用コントローラー設定: the controller calibration screen (`ControllerAdjust_Run` 0x434a00,
//! input.md §5, menus.md §3), title item 4 with the Densha de GO! controller (control mode 6).
//!
//! Six mascon prompts (tbl 0x4b1..0x4b6, slot 0x90) sample the Y axis, then ten brake prompts
//! (tbl 0x4a7..0x4b0, slot 0x91) sample X, each on a confirm edge; cancel aborts without saving.
//! After each sample slot 0x92 shows the next instruction (tbl 0x52d.. ). The sampling itself
//! is [`crate::gamepad::Calibrator`].

use super::tables::FrontTables;
use super::{PAL_MENU, snd};
use crate::gamepad::{CalStep, Calibration, Calibrator, JoyState};
use crate::input::ButtonState;
use crate::screens::{MenuInput, Sfx};
use shuppatsu_render::sprites::{Paint, SpriteLayer, TextStyle, WidgetKind};
use shuppatsu_render::text::FontRole;

const SLOT_MASCON: usize = 0x90;
const SLOT_BRAKE: usize = 0x91;
const SLOT_TEXT: usize = 0x92;
/// First prompts and their positions (0x434a00 immediates, x0/y0-relative).
const TBL_MASCON: i16 = 0x4b1;
const TBL_BRAKE: i16 = 0x4a7;
const TBL_FIRST_TEXT: i16 = 0x52c;
const MASCON_POS: (i16, i16) = (0xb0, 0xb0);
const BRAKE_POS: (i16, i16) = (0x138, 0xb0);
const TEXT_POS: (i16, i16) = (0x50, 0x160);
/// The instruction after sample n is tbl 0x52d + n (15 entries; after the last brake sample
/// the original reads past its table, but clears the screen in the same tick).
const TBL_AFTER_SAMPLE: i16 = 0x52d;
const AFTER_SAMPLE_COUNT: usize = 15;
const LAYER: u8 = 3;

/// Port, data from the Dreamcast release (docs/re/dreamcast.md §16): it has no calibration
/// screen, so none of its art. The page titles and the instructions are port text, and the
/// picture is the Dreamcast's photo of the Densha de GO! controller (its sprite 0x494, import
/// id 0x55a, 160×80, from its controls page), centred where the PC's lever pictures are.
const DC_PICTURE: (i16, i16, i16) = (0x55a, 0xf0, 0xc0);
/// The instruction box, and its text's capital height.
const DC_BOX: [f32; 4] = [96.0, 352.0, 448.0, 72.0];
const DC_TEXT_CAP: f32 = 15.0;

/// The string IDs of the catalogues' `[ui]` sections the port-drawn page uses ([`PortText`]).
pub const UI_IDS: &[&str] = &[
    "calibrate_power_title",
    "calibrate_brake_title",
    "calibrate_power",
    "calibrate_brake",
    "calibrate_off",
    "calibrate_release",
    "calibrate_emergency",
];

/// The port's strings of the calibration screen on Dreamcast data (`ui.calibrate_*`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PortText {
    /// Page titles: the power lever, the brake lever.
    pub titles: [String; 2],
    /// `{position}` templates: the power lever, the brake lever.
    pub prompts: [String; 2],
    /// Positions: 切, 解除, 非常.
    pub off: String,
    pub release: String,
    pub emergency: String,
}

impl PortText {
    /// The instruction for the step: mascon positions 切, 1–5; brake positions 解除, 1–8, 非常.
    fn prompt(&self, step: CalStep) -> Option<String> {
        let (k, pos) = match step {
            CalStep::Mascon(0) => (0, self.off.clone()),
            CalStep::Mascon(n) => (0, n.to_string()),
            CalStep::Brake(0) => (1, self.release.clone()),
            CalStep::Brake(n) if n >= 9 => (1, self.emergency.clone()),
            CalStep::Brake(n) => (1, n.to_string()),
            _ => return None,
        };
        Some(self.prompts[k].replace("{position}", &pos))
    }
}

/// The palette index of `pal` nearest `rgb` (port-drawn parts in the art's palette).
fn nearest(l: &SpriteLayer, pal: u8, [r, g, b]: [i32; 3]) -> u8 {
    l.palettes
        .get(usize::from(pal))
        .and_then(Option::as_ref)
        .map_or(1, |p| {
            (1..=255u8)
                .min_by_key(|&i| {
                    let [pr, pg, pb, _] = p.rgba(i);
                    (i32::from(pr) - r).pow(2)
                        + (i32::from(pg) - g).pow(2)
                        + (i32::from(pb) - b).pow(2)
                })
                .unwrap_or(1)
        })
}

/// `0x434d20(page)`: the bar, the page title and the background.
fn header(l: &mut SpriteLayer, t: &FrontTables, page: usize) {
    let x0 = t.origin.0;
    super::put(l, 0x8f, super::tbl::ROUTE_BAR, x0, 0, PAL_MENU, 1);
    if t.dreamcast {
        // The title is port text ([`CalibrationScreen::draw_port`]).
        super::hide(l, 0x87);
        super::draw_backdrop(l, t, LAYER);
        return;
    }
    super::text(
        l,
        0x87,
        t.calibration_titles[page],
        x0 + 0x60,
        0x20,
        PAL_MENU,
        1,
    );
    super::put(l, 0xb7, super::tbl::BACKGROUND, 0, 0, PAL_MENU, LAYER);
}

#[derive(Debug, Clone, Default)]
pub struct CalibrationScreen {
    cal: Calibrator,
    samples: usize,
    /// Data from the Dreamcast release: the port-drawn page.
    port: Option<Box<PortText>>,
    step: Option<CalStep>,
}

impl CalibrationScreen {
    pub fn new(t: &FrontTables, l: &mut SpriteLayer) -> Self {
        super::clear_all(l);
        let (x0, y0) = t.origin;
        let at = |l: &mut SpriteLayer, slot, tbl, (x, y): (i16, i16)| {
            super::put(l, slot, tbl, x0 + x, y0 + y, PAL_MENU, LAYER);
        };
        if t.dreamcast {
            let (tbl, x, y) = DC_PICTURE;
            at(l, SLOT_MASCON, tbl, (x, y));
        } else {
            at(l, SLOT_BRAKE, TBL_BRAKE, BRAKE_POS);
            at(l, SLOT_MASCON, TBL_MASCON, MASCON_POS);
            at(l, SLOT_TEXT, TBL_FIRST_TEXT, TEXT_POS);
        }
        header(l, t, 0);
        Self::default()
    }

    /// The port's strings, for data from the Dreamcast release.
    pub fn with_port_text(mut self, text: PortText) -> Self {
        self.port = Some(Box::new(text));
        self
    }

    /// The port-drawn title and instruction box (every tick: widgets are per frame).
    fn draw_port(&self, t: &FrontTables, l: &mut SpriteLayer) {
        let (Some(text), Some(step)) = (&self.port, self.step) else {
            return;
        };
        let Some(prompt) = text.prompt(step) else {
            return;
        };
        let page = usize::from(matches!(step, CalStep::Brake(_)));
        let x0 = f32::from(t.origin.0);
        let ink = |rgb| Paint {
            palette: PAL_MENU,
            index: nearest(l, PAL_MENU, rgb),
        };
        let (white, dark, light, green) = (
            ink([0xf0, 0xf0, 0xf0]),
            ink([0x30, 0x30, 0x30]),
            ink([0xe0, 0xe0, 0xe0]),
            ink([0x18, 0xc0, 0x18]),
        );
        // On the header bar's layer (1), which draws over the page's (3).
        l.add_widget(
            1,
            [x0 + 96.0, 32.0, 288.0, 48.0],
            WidgetKind::Text {
                text: text.titles[page].clone(),
                style: TextStyle {
                    align: shuppatsu_render::text::Align::Left,
                    font: FontRole::Display,
                    ..TextStyle::plain(white, Some(26.0))
                },
            },
        );
        let [bx, by, bw, bh] = DC_BOX;
        l.add_widget(
            LAYER,
            [x0 + bx - 2.0, by - 2.0, bw + 4.0, bh + 4.0],
            WidgetKind::Fill(green),
        );
        l.add_widget(LAYER, [x0 + bx, by, bw, bh], WidgetKind::Fill(light));
        l.add_widget(
            LAYER,
            [x0 + bx + 8.0, by, bw - 16.0, bh],
            WidgetKind::Text {
                text: prompt,
                style: TextStyle::plain(dark, Some(DC_TEXT_CAP)),
            },
        );
    }

    /// One tick with the raw axes. Returns the new calibration (to be written to
    /// `joystick.dat`) or `None` for an abort, when the screen ends (cleared).
    pub fn tick(
        &mut self,
        input: &MenuInput,
        joy: JoyState,
        t: &FrontTables,
        l: &mut SpriteLayer,
        sfx: &mut Vec<Sfx>,
    ) -> Option<Option<Calibration>> {
        let buttons = ButtonState {
            menu_confirm_pressed: input.confirm,
            cancel_pressed: input.cancel,
            ..ButtonState::default()
        };
        let (step, sampled) = self.cal.tick(&joy, &buttons);
        self.step = Some(step);
        if sampled {
            sfx.push(Sfx::Play(snd::DECIDE_SOFT));
            if self.samples < AFTER_SAMPLE_COUNT && !t.dreamcast {
                let (x0, y0) = t.origin;
                super::put(
                    l,
                    SLOT_TEXT,
                    TBL_AFTER_SAMPLE + self.samples as i16,
                    x0 + TEXT_POS.0,
                    y0 + TEXT_POS.1,
                    PAL_MENU,
                    LAYER,
                );
            }
            self.samples += 1;
        }
        match step {
            CalStep::Mascon(n) if !t.dreamcast => {
                super::image(l, SLOT_MASCON, TBL_MASCON + n as i16)
            }
            CalStep::Mascon(_) => {}
            CalStep::Brake(n) => {
                if n == 0 && sampled {
                    header(l, t, 1);
                }
                if !t.dreamcast {
                    super::image(l, SLOT_BRAKE, TBL_BRAKE + n as i16);
                }
            }
            CalStep::Done(cal) => {
                super::clear_all(l);
                return Some(Some(cal));
            }
            CalStep::Aborted => {
                sfx.push(Sfx::Play(snd::CANCEL));
                super::clear_all(l);
                return Some(None);
            }
        }
        self.draw_port(t, l);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::front::tests_support::tables;

    /// The port's instructions name the position each step samples.
    #[test]
    fn port_prompts_follow_the_steps() {
        let p = PortText {
            prompts: ["P {position}".into(), "B {position}".into()],
            off: "off".into(),
            release: "rel".into(),
            emergency: "EB".into(),
            ..PortText::default()
        };
        let at = |s| p.prompt(s).unwrap();
        assert_eq!(at(CalStep::Mascon(0)), "P off");
        assert_eq!(at(CalStep::Mascon(5)), "P 5");
        assert_eq!(at(CalStep::Brake(0)), "B rel");
        assert_eq!(at(CalStep::Brake(8)), "B 8");
        assert_eq!(at(CalStep::Brake(9)), "B EB");
        assert_eq!(p.prompt(CalStep::Aborted), None);
    }

    #[test]
    fn sixteen_samples_then_done() {
        let t = tables();
        let mut l = SpriteLayer::default();
        let mut s = CalibrationScreen::new(&t, &mut l);
        let ok = MenuInput {
            confirm: true,
            ..MenuInput::NONE
        };
        let mut sfx = vec![];
        let mut out = None;
        for i in 0..16 {
            let joy = JoyState {
                x: i * 10,
                y: -i,
                ..JoyState::default()
            };
            out = s.tick(&ok, joy, &t, &mut l, &mut sfx);
            if i < 15 {
                assert!(out.is_none());
            }
        }
        let cal = out.flatten().expect("calibrated");
        assert_eq!(cal.mascon, [0, -1, -2, -3, -4, -5]);
        assert_eq!(cal.brake[9], 150);
        assert_eq!(cal.brake[10], 150);
        assert_eq!(sfx.len(), 16);
        let mut s = CalibrationScreen::new(&t, &mut l);
        let no = MenuInput {
            cancel: true,
            ..MenuInput::NONE
        };
        assert_eq!(
            s.tick(&no, JoyState::default(), &t, &mut l, &mut sfx),
            Some(None)
        );
    }
}
