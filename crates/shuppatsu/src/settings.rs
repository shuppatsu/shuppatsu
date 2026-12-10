//! The port's on/off settings: one named switch per enhancement or decided deviation from the
//! original (docs/settings.md). The 2D layout, scaling, language and fonts are in
//! [`crate::locale::LocaleConfig`]; everything that is only on or off is here.
//!
//! Each switch has a `config.toml` key (its name), a `SHUPPATSU_<NAME>` environment variable
//! (`1`/`0`, `true`/`false`, `on`/`off`) and a flag pair `--<name>` / `--no-<name>` (with `_`
//! as `-`), plus the older flag names kept as aliases (`--original-visibility`,
//! `--original-weather`, `--original-traffic`, `--uncapped`). Precedence: flag > environment >
//! file > default ([`crate::config::layered`]). The defaults are the user's decisions; turning
//! a switch off gives the original's behaviour for that one thing.

macro_rules! settings {
    (
        $( $(#[$doc:meta])* $name:ident = $default:expr; )*
        @levels {
            $( $(#[$ldoc:meta])* $lname:ident = [$($lvalue:expr),+]; )*
        }
    ) => {
        /// The port's switches for a run, passed down with the options (no globals).
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct Settings {
            $( $(#[$doc])* pub $name: bool, )*
            $( $(#[$ldoc])* pub $lname: u16, )*
        }

        impl Default for Settings {
            fn default() -> Self {
                Self {
                    $( $name: $default, )*
                    $( $lname: Self::level_values(stringify!($lname)).expect("a level")[0], )*
                }
            }
        }

        impl Settings {
            /// Every key, in the order of docs/settings.md.
            pub const KEYS: &[&str] = &[$( stringify!($name) ),*];

            /// Every level key ([`Settings::level`]): settings with a few numeric steps.
            pub const LEVEL_KEYS: &[&str] = &[$( stringify!($lname) ),*];

            /// The switch named `key`.
            pub fn get_mut(&mut self, key: &str) -> Option<&mut bool> {
                match key {
                    $( stringify!($name) => Some(&mut self.$name), )*
                    _ => None,
                }
            }

            /// The value of the switch named `key`.
            pub fn get(&self, key: &str) -> Option<bool> {
                match key {
                    $( stringify!($name) => Some(self.$name), )*
                    _ => None,
                }
            }

            /// The steps of the level named `key`; the first (1, off; 100 for `master_volume`) is the
            /// default.
            pub fn level_values(key: &str) -> Option<&'static [u16]> {
                match key {
                    $( stringify!($lname) => Some(&[$($lvalue),+]), )*
                    _ => None,
                }
            }

            /// The level named `key`.
            pub fn level_mut(&mut self, key: &str) -> Option<&mut u16> {
                match key {
                    $( stringify!($lname) => Some(&mut self.$lname), )*
                    _ => None,
                }
            }

            /// The value of the level named `key`.
            pub fn level(&self, key: &str) -> Option<u16> {
                match key {
                    $( stringify!($lname) => Some(self.$lname), )*
                    _ => None,
                }
            }
        }
    };
}

settings! {
    /// Scenery and side tracks kept for the window's wider Hor+ view (scene.md §5.2); off =
    /// the original's 4:3 visibility lists (`--original-visibility`).
    wide_visibility = true;
    /// Square pixels in the 3D view; off (default) = the original's 7.9 % horizontal stretch
    /// (renderer.md §5).
    square_pixels = false;
    /// Side-track models that do not switch every point (scene.md §2.6); off (default) = the
    /// original's flicker.
    stable_track_variants = false;
    /// Mipmaps and trilinear/anisotropic filtering; off (default) = the original's nearest
    /// sampling.
    texture_filtering = false;
    /// Soft world-space brightness and tint variation on ground surfaces (renderer.md §14);
    /// off (default) = the original's plain repeating textures.
    ground_variation = false;
    /// Ground textures repeated with per-region offsets and mirrors, so the tiles do not line
    /// up (renderer.md §14); off (default) = the original's regular tiling.
    ground_detiling = false;
    /// The snow fog, as with DengoSetting's FOGENABLE (`snow_fog`, renderer.md §13.9); off = a
    /// fresh install of the original.
    fog = true;
    /// Raindrops and snow over the whole visible width (renderer.md §13.9); off = the
    /// original's 4:3 area (`--original-weather`).
    wide_weather = true;
    /// The coupling minigame's black band under its panel across the whole width of a wide
    /// window (hud.md §3.16); off = the original's band, the 4:3 width of its screen.
    wide_coupling_band = true;
    /// The cab view stays at 45° after an obstacle scene (scene.md §10); off = the original,
    /// whose scene leaves it at 30° until the next segment start (0x41b534).
    cab_fov_fixed = true;
    /// AI trains drawn to the far plane (renderer.md §13.9, traffic.md); off = up to 150 m
    /// (`--original-traffic`).
    far_traffic = true;
    /// The most detailed model of every track piece and AI-train car at every distance
    /// (scene.md §5.3); off = the original's distance bands (LOD pop).
    max_lod = true;
    /// Rail and track-side pieces of even width, so the rails run straight through the joins
    /// (scene.md §2.3); off = the original's widths, which follow each piece's chord and step
    /// by up to 7 % between neighbours.
    even_track_width = true;
    /// Scenery and side tracks activated as soon as they come within the far plane (scene.md
    /// §5.3); off = the original's activation points, 40–200 m ahead.
    early_activation = true;
    /// The world dissolves into the background before the far edge (scene.md §5.3); off = the
    /// original's hard edge.
    distance_fade = true;
    /// Depth in steps of a constant 0.07 % of the distance (renderer.md §6.1); off = the
    /// original's 16-bit Z buffer, whose steps grow with distance (3 m at 320 m, 12 m at
    /// 640 m with `draw_distance`). Coplanar track and ground layers resolve alike either way.
    fine_depth = true;
    /// Camera, AI trains, wiper, snow and speedometer needle between the last two ticks at the
    /// display's rate (renderer.md §13.9); off = every frame shows the last tick.
    interpolate = true;
    /// Present with vsync; off = uncapped (`--uncapped`).
    vsync = true;
    /// Borderless full screen on the current monitor (Alt+Enter or F11 switch it, and the
    /// switch is remembered); off (default) = a window. The original ran full screen at
    /// 640×480 (renderer.md §3), windowed only with `-debug`.
    fullscreen = false;
    /// Menu backdrops continued to the edges of a wide window (menus.md §14); off = the 4:3
    /// menus centred over black.
    wide_menus = true;
    /// The 2D sprite art (HUD and menus) enlarged with index-preserving xBRZ at canvas
    /// multiples 2–4, palette effects intact (docs/texture-packs.md); off (default) = the
    /// original's blocks of whole pixels.
    hud_upscale = false;
    /// With a translation: captions and banners as one line of text (localisation.md); off =
    /// the sprites translated one by one.
    one_line_captions = true;
    /// With a translation and the staff roll as text (`one_line_captions`): each person's
    /// name in kanji after the English, smaller and dimmer (localisation.md, "Staff roll");
    /// off = the English alone.
    staff_kanji = true;
    /// With a translation: the landmark's name under its kanji plate (localisation.md); off =
    /// the plate alone.
    landmark_names = true;
    /// On Dreamcast data, which has no station plates, with a translation in the enhanced HUD
    /// layout: the horizontal plates (kanji and English name) for the stations the catalogue
    /// names, as on PC data (localisation.md, dreamcast.md §14); off = none, the Dreamcast's
    /// HUD. No effect on PC data.
    dreamcast_plates = true;
    /// With a translation: romaji under the route board's kanji (localisation.md); off = kanji
    /// only.
    board_names = true;
    /// With a translation: subtitles for the Japanese voice lines (station, signal and
    /// speed-limit calls, announcements, navigator, time-up advice; localisation.md); off = the
    /// voices alone, as the original. Never shown in Japanese.
    subtitles = true;
    /// `eeprom.dat` written right after a ranking entry, a clear mark, an options change or a
    /// calibration (menus.md §14.1); off = only at exit, as the original.
    save_on_change = true;
    /// A name entry that times out is saved like a completed one (menus.md §14.1); off = the
    /// original's: shown, never written.
    save_timed_out_names = true;
    /// Keyboard and controller both live in every control mode, like a modern PC game: buttons
    /// OR-ed, stepped levers sharing one repeat per direction, a physical handle and the steps
    /// last-used-wins, a pad usable in the keyboard modes in the Xbox layout, and hints that
    /// follow the last device used (input.md §10.6). Supersedes `keyboard_with_controller`
    /// while on. Off = the original's one device chosen in the options.
    hybrid_input = true;
    /// With `hybrid_input` off: in controller modes the keyboard's horn (Space) and A / ATS
    /// confirm (Enter) work too (input.md §10.3); off = only Esc, Enter as menu confirm and R,
    /// as the original.
    keyboard_with_controller = true;
    /// The exit dialog's いいえ returns to the title menu on ゲーム終了 (menus.md §14.1); off =
    /// attract from the title picture, as the original.
    exit_no_to_menu = true;
    /// The title menu's unreachable sixth item, LOVE特急こまち (the Komachi movie), reachable as
    /// its last row (menus.md §3); off = the original's four or five items, the movie only in
    /// attract once every stage is cleared.
    movie_in_menu = true;
    /// A route-select group lists each of its stages once (menus.md §6.1): group 4, whose
    /// table repeats stage 2 four times, shows one row; off = the original's four identical
    /// rows.
    unique_routes = true;
    /// On Dreamcast data: the easiest difficulty starts (and continues) with the PC's time,
    /// 50 s more than the Dreamcast's 30 / 40 s (dreamcast.md §17); off (default) = the
    /// Dreamcast's own. No effect on PC data.
    pc_start_times = false;
    /// On Dreamcast data: the station result's monitor (its view and frame) in the PC's place
    /// instead of the Dreamcast's, where the view sticks out 46 px left of the frame
    /// (dreamcast.md §16). No effect on PC data.
    pc_result_monitor = true;
    /// On Dreamcast data: the station caption in the PC's place (80, 112) instead of the
    /// Dreamcast's, centred at y 40 over the HUD's clocks (dreamcast.md §14). No effect on PC
    /// data.
    pc_station_caption = true;
    /// Volume changes (the engine and running noise every tick, fades) ramped over a few
    /// milliseconds in the mixer, so they do not step audibly (audio-text.md §10); off
    /// (default) = the original's steps, as DirectSound applied them.
    smooth_volume = false;
    /// 24 more sound-effect voices in the mixer, so a sound still plays when the original's
    /// eight are busy (`voice_alloc` 0x430820 drops it; audio-text.md open question 19); off
    /// (default) = the eight.
    extra_sound_voices = false;
    /// Everything but speech lowered by 5 dB while a voice line plays, so the announcements
    /// and calls carry over the motor (the original's code volumes put them a few dB under
    /// it; audio-text.md §4); off (default) = the original's balance.
    voice_ducking = false;

    @levels {
        /// Samples per pixel of the 3D view, with alpha to coverage for the colour-keyed
        /// cut-outs (renderer.md §14); 1 (default) = off, the original's aliased edges.
        msaa = [1, 2, 4, 8];
        /// Anisotropic filtering with mipmaps (renderer.md §14); 1 (default) = off, the
        /// original's nearest sampling without mipmaps.
        anisotropic = [1, 2, 4, 8, 16];
        /// The output level of the mixed sound, in per cent: 100 (default) = the original's
        /// level; quieter in steps of 10 down to 10. Not louder, which would clip.
        master_volume = [100, 10, 20, 30, 40, 50, 60, 70, 80, 90];
    }
}

/// A boolean as written in the environment or on a command line.
pub fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

/// The older flag names: `(flag, key, value)`.
const ALIASES: &[(&str, &str, bool)] = &[
    ("--original-visibility", "wide_visibility", false),
    ("--original-weather", "wide_weather", false),
    ("--original-traffic", "far_traffic", false),
    ("--uncapped", "vsync", false),
];

impl Settings {
    /// The environment variable of `key`: `SHUPPATSU_` and the key in capitals.
    pub fn env_var(key: &str) -> String {
        format!("SHUPPATSU_{}", key.to_ascii_uppercase())
    }

    /// The flag of `key`: `--` and the key with `-` for `_`.
    pub fn flag(key: &str) -> String {
        format!("--{}", key.replace('_', "-"))
    }

    /// Sets the switches from `SHUPPATSU_<KEY>` as looked up by `get`; a value that is not a boolean
    /// is reported and ignored.
    pub fn apply_vars(&mut self, get: impl Fn(&str) -> Option<std::ffi::OsString>) {
        for key in Self::KEYS {
            let var = Self::env_var(key);
            let Some(v) = get(&var).filter(|v| !v.is_empty()) else {
                continue;
            };
            match parse_bool(&v.to_string_lossy()) {
                Some(b) => *self.get_mut(key).expect("a key") = b,
                None => eprintln!("warning: {var}: expected 1 or 0 (true or false)"),
            }
        }
        for key in Self::LEVEL_KEYS {
            let var = Self::env_var(key);
            if let Some(v) = get(&var).filter(|v| !v.is_empty()) {
                self.set_level_reported(key, &v.to_string_lossy(), &var);
            }
        }
    }

    /// Takes the switches' flags out of `args` (`--x`, `--no-x` and the aliases) and leaves
    /// everything else.
    pub fn take_args(&mut self, args: &mut Vec<String>) {
        let mut rest = Vec::with_capacity(args.len());
        let mut it = std::mem::take(args).into_iter();
        while let Some(a) = it.next() {
            if let Some((key, value)) = Self::level_flag(&a) {
                // `--msaa 4`, `--msaa=4` or `--no-msaa`.
                let value = value.map(str::to_owned).or_else(|| it.next());
                self.set_level_reported(key, value.as_deref().unwrap_or(""), &a);
                continue;
            }
            match Self::flag_value(&a) {
                Some((key, v)) => *self.get_mut(key).expect("a key") = v,
                None => rest.push(a),
            }
        }
        *args = rest;
    }

    /// The renderer's shading enhancements from these settings.
    pub fn shading(&self) -> shuppatsu_render::Shading {
        shuppatsu_render::Shading {
            ground_variation: self.ground_variation,
            ground_detiling: self.ground_detiling,
            msaa: u32::from(self.msaa),
            anisotropic: self.anisotropic,
            fine_depth: self.fine_depth,
        }
    }

    /// The level a flag sets and the value it carries: `--msaa=4` → ("msaa", Some("4")),
    /// `--msaa` → ("msaa", None: the next argument), `--no-msaa` → ("msaa", Some("off")).
    pub(crate) fn level_flag(flag: &str) -> Option<(&'static str, Option<&str>)> {
        let (name, value) = match flag.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (flag, None),
        };
        if let Some(rest) = name.strip_prefix("--no-") {
            let key = Self::LEVEL_KEYS
                .iter()
                .find(|k| Self::flag(k) == format!("--{rest}"))?;
            return value.is_none().then_some((*key, Some("off")));
        }
        let key = Self::LEVEL_KEYS.iter().find(|k| Self::flag(k) == name)?;
        Some((*key, value))
    }

    /// The level `key` from its text: one of its steps, or `off` / `false` / `0` for 1.
    pub fn parse_level(key: &str, text: &str) -> Option<u16> {
        let values = Self::level_values(key)?;
        if parse_bool(text) == Some(false) {
            return Some(values[0]);
        }
        text.trim().parse().ok().filter(|v| values.contains(v))
    }

    /// Sets level `key` from `text`; a value that is not one of its steps is reported (as
    /// coming from `source`) and ignored.
    fn set_level_reported(&mut self, key: &str, text: &str, source: &str) {
        match Self::parse_level(key, text) {
            Some(v) => *self.level_mut(key).expect("a level") = v,
            None => {
                let steps: Vec<String> = Self::level_values(key)
                    .unwrap_or_default()
                    .iter()
                    .map(u16::to_string)
                    .collect();
                eprintln!(
                    "warning: {source}: {key} must be off or one of {}",
                    steps.join(", ")
                );
            }
        }
    }

    /// The switch and value a flag sets, if it is one of theirs.
    pub(crate) fn flag_value(flag: &str) -> Option<(&'static str, bool)> {
        if let Some(&(_, key, v)) = ALIASES.iter().find(|(f, _, _)| *f == flag) {
            return Some((key, v));
        }
        let (flag, v) = match flag.strip_prefix("--no-") {
            Some(name) => (format!("--{name}"), false),
            None => (flag.to_owned(), true),
        };
        Self::KEYS
            .iter()
            .find(|k| Self::flag(k) == flag)
            .map(|k| (*k, v))
    }

    /// Reads the switches from the file's table (`config.toml`); a value that is not a
    /// boolean is reported and loses only that setting.
    pub fn apply_table(&mut self, table: &toml::Table, file: &str) {
        for key in Self::KEYS {
            match table.get(*key) {
                None => {}
                Some(toml::Value::Boolean(b)) => *self.get_mut(key).expect("a key") = *b,
                Some(_) => eprintln!("warning: {file}: {key} must be true or false"),
            }
        }
        for key in Self::LEVEL_KEYS {
            let text = match table.get(*key) {
                None => continue,
                Some(toml::Value::Integer(n)) => n.to_string(),
                Some(toml::Value::Boolean(false)) => "off".to_owned(),
                Some(toml::Value::String(s)) => s.clone(),
                Some(_) => String::new(),
            };
            self.set_level_reported(key, &text, file);
        }
    }
}
