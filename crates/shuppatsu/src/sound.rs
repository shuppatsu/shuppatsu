//! Game sound: feeds the simulation into `shuppatsu_audio` once per tick and forwards the commands to
//! the device. Without an output device the game runs silently.
//!
//! Per tick, in the original's order (docs/re/audio-text.md §10): the driving-loop body (track
//! sounds 0x407c10, the rule functions' call-outs and announcements, the stopped-train handler,
//! [`stage::StageSound::loop_part`]), the train task 0x422c20 ([`shuppatsu_audio::TrainSound`]), the task lists
//! (departure task, HUD, navigator, time-up, [`stage::StageSound::task_part`]), then the phrase
//! sequencer.
//!
//! Use: `let before = Before::of(&drive)` before [`Drive::tick`], then [`Sound::events`] with
//! the tick's rule events and [`Sound::after_tick`] every tick.

use shuppatsu_audio::stage;

use anyhow::Result;
use shuppatsu_audio::{
    AudioOutput, Interpolation, MixerConfig, SoundBank, SoundSystem, SoundTables, VoiceEvent,
};
use shuppatsu_engine::drive::Drive;
use shuppatsu_engine::rules::RuleEvent;
use shuppatsu_engine::traffic::TrafficSound;
use shuppatsu_formats::exe::Exe;
use stage::{Snap, StageDriver, StageTables};
use std::path::Path;
use std::sync::Arc;

/// What the simulation looked like before a tick, for the next [`Sound::after_tick`].
pub type Before = Snap;

pub struct Sound {
    /// `None`: a silent sound system, run only for its voice log (subtitles without a device).
    out: Option<AudioOutput>,
    /// Record the voice lines for subtitles ([`Sound::take_voice_events`]).
    voice_log: bool,
    snd: SoundSystem,
    tables: Arc<SoundTables>,
    /// The sound option (`0x856356`): off makes the sound thread ignore play messages.
    enabled: bool,
    /// Data from the Dreamcast release: the option's values are ステレオ / モノラル, not
    /// オン / オフ ([`Sound::set_option`]).
    stereo_mono: bool,
    /// The per-stage half: train sounds and the stage's sound mapping.
    stage: Option<StageDriver>,
    /// Force-feedback jolts (0x434940) since the last [`Sound::take_jolts`].
    jolts: u32,
    /// Debug aid `SHUPPATSU_SOUND_LOG=<file>`: every mixer command, one line per tick
    /// ([`Sound::log_tick`]; compared with an oracle trace by `shuppatsu-tools trace-sound`).
    log: Option<CommandLog>,
    /// Every mixer command since the last [`Sound::take_recorded`], when
    /// [`Sound::record_commands`] asked for it (the oracle tests compare them with traces).
    recorded: Option<Vec<shuppatsu_audio::mixer::Command>>,
    /// [`Sound::flush`] is sending commands between two ticks: the sequencer's step
    /// ([`Sound::frame`]) or [`Sound::request_between_ticks`].
    sequencer_flush: bool,
    /// Debug aid `SHUPPATSU_SOUND_WAV` (silent sound systems only).
    wav: Option<WavCapture>,
}

/// The commands sent since the last [`Sound::log_tick`], and the file they go to.
struct CommandLog {
    out: std::io::BufWriter<std::fs::File>,
    /// The commands, each with whether the sequencer's step sent it.
    pending: Vec<(shuppatsu_audio::mixer::Command, bool)>,
}

impl CommandLog {
    fn from_env() -> Option<Self> {
        let path = std::env::var_os("SHUPPATSU_SOUND_LOG")?;
        match std::fs::File::create(&path) {
            Ok(f) => Some(Self {
                out: std::io::BufWriter::new(f),
                pending: Vec::new(),
            }),
            Err(e) => {
                eprintln!("SHUPPATSU_SOUND_LOG: {e}");
                None
            }
        }
    }
}

/// Whether `SHUPPATSU_SOUND_LOG` or `SHUPPATSU_SOUND_WAV` asks for a command log or a
/// recording (a silent sound system runs for them).
pub fn log_requested() -> bool {
    std::env::var_os("SHUPPATSU_SOUND_LOG").is_some()
        || std::env::var_os("SHUPPATSU_SOUND_WAV").is_some()
}

/// Debug aid `SHUPPATSU_SOUND_WAV=<file>`: the silent sound system's commands mixed as a device
/// mixes them (with the game's mix settings), 1/30 s of samples per tick so the sound keeps
/// time with frames recorded one a tick (`play --record`, scripts/showcase/), written as a
/// 48 kHz stereo WAV when the sound system goes.
///
/// With `SHUPPATSU_SOUND_WAV_SPEECH=<file>` as well, the speech (every 10 kHz effect: the
/// announcements and the driver's calls, docs/re/audio-text.md §3) goes to that file instead,
/// and the first holds the rest; the two add up to the whole mix. The showcase video lowers
/// the train under the voices with it.
struct WavCapture {
    path: std::path::PathBuf,
    mixer: shuppatsu_audio::Mixer,
    pcm: Vec<u8>,
    ticks: u64,
    rendered: u64,
    buf: Vec<f32>,
    speech: Option<Speech>,
}

/// The speech stem of a [`WavCapture`].
struct Speech {
    path: std::path::PathBuf,
    /// By code: whether it is speech.
    codes: Vec<bool>,
    pcm: Vec<u8>,
    buf: Vec<f32>,
}

/// The 10 kHz effects, by code (code n plays effect n − 1).
fn speech_codes(bank: &SoundBank) -> Vec<bool> {
    std::iter::once(false)
        .chain(bank.effects().iter().map(|e| e.sample_rate == 10_000))
        .collect()
}

fn push_pcm(pcm: &mut Vec<u8>, buf: &[f32]) {
    for s in buf {
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        pcm.extend_from_slice(&v.to_le_bytes());
    }
}

impl WavCapture {
    const RATE: u32 = 48_000;

    fn from_env(tables: &SoundTables) -> Option<Self> {
        let path = std::env::var_os("SHUPPATSU_SOUND_WAV")?;
        let bank =
            crate::scene::GameData::from_env().and_then(|d| Ok(SoundBank::load(d.data_dir())?));
        match bank {
            Ok(bank) => Some(Self {
                speech: std::env::var_os("SHUPPATSU_SOUND_WAV_SPEECH").map(|p| Speech {
                    path: p.into(),
                    codes: speech_codes(&bank),
                    pcm: Vec::new(),
                    buf: Vec::new(),
                }),
                path: path.into(),
                mixer: shuppatsu_audio::Mixer::new(
                    Arc::new(bank),
                    tables.code_volume.clone(),
                    Self::RATE,
                    MixerConfig::default(),
                ),
                pcm: Vec::new(),
                ticks: 0,
                rendered: 0,
                buf: Vec::new(),
            }),
            Err(e) => {
                eprintln!("SHUPPATSU_SOUND_WAV: {e}");
                None
            }
        }
    }

    /// The samples up to the end of one more tick.
    fn tick(&mut self) {
        self.ticks += 1;
        let target = self.ticks * u64::from(Self::RATE) / 30;
        let n = 2 * (target - self.rendered) as usize;
        self.buf.resize(n, 0.0);
        self.rendered = target;
        match self.speech.as_mut() {
            Some(sp) => {
                sp.buf.resize(n, 0.0);
                self.mixer
                    .render_split(&mut self.buf, &mut sp.buf, &sp.codes);
                push_pcm(&mut sp.pcm, &sp.buf);
            }
            None => self.mixer.render(&mut self.buf),
        }
        push_pcm(&mut self.pcm, &self.buf);
    }
}

impl Drop for WavCapture {
    fn drop(&mut self) {
        let wav = shuppatsu_formats::audio::wav(&self.pcm, Self::RATE, 2, 16);
        if let Err(e) = std::fs::write(&self.path, wav) {
            eprintln!("SHUPPATSU_SOUND_WAV: {e}");
        }
        if let Some(sp) = &self.speech {
            let wav = shuppatsu_formats::audio::wav(&sp.pcm, Self::RATE, 2, 16);
            if let Err(e) = std::fs::write(&sp.path, wav) {
                eprintln!("SHUPPATSU_SOUND_WAV_SPEECH: {e}");
            }
        }
    }
}

/// The port settings that shape the mix: `master_volume`, `audio_resampler`, `smooth_volume`
/// and `extra_sound_voices` (docs/settings.md). The Sound option's mono switch stays with the save.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixSettings {
    pub volume_percent: u16,
    pub resampler: Interpolation,
    pub smooth_volume: bool,
    pub extra_voices: bool,
}

impl MixSettings {
    pub fn new(locale: &crate::locale::LocaleConfig, s: &crate::settings::Settings) -> Self {
        Self {
            volume_percent: s.master_volume,
            resampler: locale.audio_resampler,
            smooth_volume: s.smooth_volume,
            extra_voices: s.extra_sound_voices,
        }
    }

    /// `config` with these settings, its other fields kept.
    fn apply(self, config: MixerConfig) -> MixerConfig {
        MixerConfig {
            master_volume: f32::from(self.volume_percent) / 100.0,
            interpolation: self.resampler,
            smooth_volume: self.smooth_volume,
            extra_effect_voices: self.extra_voices,
            ..config
        }
    }
}

impl Sound {
    /// Opens the default device with no stage (menus), mixing as `mix` says; `Ok(None)` when
    /// there is no device.
    pub fn open_device(data_dir: &Path, exe: &Exe<'_>, mix: MixSettings) -> Result<Option<Self>> {
        let bank = Arc::new(SoundBank::load(data_dir)?);
        let tables = Arc::new(SoundTables::from_exe(exe)?);
        let config = mix.apply(MixerConfig::default());
        let out = match AudioOutput::open(bank, tables.code_volume.clone(), config) {
            Ok(o) => o,
            Err(e) => {
                eprintln!("no sound: {e}");
                return Ok(None);
            }
        };
        Ok(Some(Self {
            out: Some(out),
            voice_log: false,
            snd: SoundSystem::new(tables.clone()),
            tables,
            enabled: true,
            stereo_mono: crate::input::is_dreamcast(exe),
            stage: None,
            jolts: 0,
            log: CommandLog::from_env(),
            recorded: None,
            sequencer_flush: false,
            wav: None,
        }))
    }

    /// The sound logic without a device: nothing is heard, but the voice lines are logged for
    /// subtitles ([`Sound::set_voice_log`]).
    pub fn silent(exe: &Exe<'_>) -> Result<Self> {
        let tables = Arc::new(SoundTables::from_exe(exe)?);
        let wav = WavCapture::from_env(&tables);
        Ok(Self {
            out: None,
            voice_log: false,
            snd: SoundSystem::new(tables.clone()),
            tables,
            enabled: true,
            stereo_mono: crate::input::is_dreamcast(exe),
            stage: None,
            jolts: 0,
            log: CommandLog::from_env(),
            recorded: None,
            sequencer_flush: false,
            wav,
        })
    }

    /// Changes the mixer settings from the next device buffer on.
    pub fn set_mix(&mut self, mix: MixSettings) {
        if let Some(out) = self.out.as_mut() {
            out.set_config(mix.apply(out.config()));
        }
        if let Some(w) = self.wav.as_mut() {
            w.mixer.set_config(mix.apply(w.mixer.config()));
        }
    }

    /// The options' Sound value: the PC's オン (0) / オフ (1) switch the sound on or off;
    /// the Dreamcast release's ステレオ (0) / モノラル (1) mix in stereo or mono (its value 1
    /// downmixes rather than mutes; docs/re/dreamcast.md §12). Returns whether the sound was
    /// switched back on (the caller restarts the menu BGM, as 0x42a460).
    pub fn set_option(&mut self, value: u8) -> bool {
        if self.stereo_mono {
            self.set_enabled(true);
            if let Some(out) = self.out.as_mut() {
                let config = MixerConfig {
                    mono: value != 0,
                    ..out.config()
                };
                out.set_config(config);
            }
            return false;
        }
        let on = value == 0;
        if !on {
            self.stop_all();
        }
        let restarted = on && !self.enabled;
        self.set_enabled(on);
        restarted
    }

    /// Whether this plays on a device (not [`Sound::silent`]).
    pub fn has_device(&self) -> bool {
        self.out.is_some()
    }

    /// Records the voice lines started from now on, for subtitles.
    pub fn set_voice_log(&mut self, on: bool) {
        self.voice_log = on;
        self.snd.set_voice_log(on);
    }

    /// The voice lines started and cut off since the last call.
    pub fn take_voice_events(&mut self) -> Vec<VoiceEvent> {
        self.snd.take_voice_events()
    }

    /// Sets up the train and stage sounds for `drive`'s stage, on a fresh sound system (the
    /// previous stage's voices are stopped).
    pub fn begin_stage(&mut self, exe: &Exe<'_>, drive: &Drive) -> Result<()> {
        let stage_tables = StageTables::read(exe, drive.rules().stage().0)?;
        self.snd.stop_all();
        self.flush();
        self.snd = SoundSystem::new(self.tables.clone());
        self.snd.set_enabled(self.enabled);
        self.snd.set_voice_log(self.voice_log);
        self.stage = Some(StageDriver::new(
            &self.tables,
            stage_tables,
            drive,
            &mut self.snd,
        ));
        Ok(())
    }

    /// An attract demo drive's creator (0x40e4b0 / 0x40e6e0) starts the running noise and the
    /// motor as a segment start does (0x4080d0); the demos have no segment start of their own.
    pub fn start_demo(&mut self) {
        if let Some(p) = self.stage.as_ref() {
            p.start_demo(&mut self.snd);
        }
        self.flush();
    }

    /// Back to the menus: every voice stopped, the stage half dropped.
    pub fn end_stage(&mut self) {
        self.stage = None;
        self.jolts = 0;
        self.snd.set_paused(false);
        self.snd.stop_all();
        self.flush();
    }

    /// The stage half dropped with the voices left playing: the stage intro (0x4091a0, 0x408f40)
    /// leaves its music to run out over the departure board.
    pub fn leave_stage(&mut self) {
        self.stage = None;
        self.jolts = 0;
        self.snd.set_paused(false);
        self.flush();
    }

    /// The sound option (`0x856356`): when off, the sound thread ignores play messages.
    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
        self.snd.set_enabled(on);
    }

    /// A menu tick: the sequencer runs (jingles), then flush.
    pub fn menu_frame(&mut self) {
        self.frame();
    }

    /// The sequencer's step at the end of a tick, flushed apart from the tick's other commands
    /// so the command log can mark it (the original runs it at the start of the next frame).
    fn frame(&mut self) {
        self.flush();
        self.snd.frame();
        self.sequencer_flush = true;
        self.flush();
        self.sequencer_flush = false;
    }

    /// The rule events of this tick ([`shuppatsu_engine::drive::DriveTick::events`]). Call before
    /// [`Sound::after_tick`] of the same tick; events given later are heard one tick late.
    pub fn events(&mut self, events: &[RuleEvent]) {
        if let Some(p) = self.stage.as_mut() {
            p.events(events);
        }
        stage::direct_event_sounds(events, &mut self.snd);
    }

    /// After one simulation tick: loop-body sounds, train sounds, task sounds, sequencer, then
    /// flush. Call every tick, including result, game-over and loading ticks.
    pub fn after_tick(
        &mut self,
        drive: &Drive,
        before: Before,
        horn_held: bool,
        segment_started: bool,
    ) {
        let Some(p) = self.stage.as_mut() else {
            self.menu_frame();
            return;
        };
        let clicks = p.after_tick(drive, before, horn_held, segment_started, &mut self.snd);
        // Each rail-joint click (0x422c20) and turnout click (0x4204d0) also starts the
        // force-feedback jolt, which 0x434940 lets through only while a stage runs and the
        // train is driving (`0x855ff8 & 2` and `& 0x200`): never in the attract demos
        // (input.md §11).
        if drive.demo_counter().is_none() && drive.train_driving() {
            self.jolts = self.jolts.saturating_add(clicks);
        }
        self.frame();
    }

    /// `Drive::finish_station` returned a game over (0x40d340 creates the time-up popup).
    pub fn station_game_over(&mut self, drive: &Drive) {
        if let Some(p) = self.stage.as_mut() {
            p.station_game_over(drive);
        }
    }

    /// The AI-train sounds of a tick ([`Drive::traffic_sounds`], docs/re/traffic.md §5): passing
    /// cars (0x33), row 0x43's sequence (0x1028) and the scripted stop's passing train (8, 1,
    /// 4). [`Sound::after_tick`] plays the drive's own; for other sources call it before
    /// that tick's `after_tick`.
    pub fn traffic(&mut self, sounds: &[TrafficSound]) {
        stage::traffic_sounds(sounds, &mut self.snd);
        self.flush();
    }

    /// `snd_request` (0x41fda0): starts a sound code (`| 0x1000` = a sequence).
    pub fn request(&mut self, code: u16) {
        self.snd.request(code);
        self.flush();
    }

    /// Plays a PCM stream beside the voices (the Komachi movie's soundtrack), or stops it.
    pub fn play_stream(&self, stream: Option<std::sync::Arc<shuppatsu_audio::PcmStream>>) {
        if let Some(out) = &self.out {
            out.set_stream(stream);
        }
    }

    /// [`Sound::request`] for a sound the original posts between two `Task_Tick`s (from the
    /// stage coroutine): the same instant, marked like the sequencer's step in the command log.
    pub fn request_between_ticks(&mut self, code: u16) {
        self.snd.request(code);
        self.sequencer_flush = true;
        self.flush();
        self.sequencer_flush = false;
    }

    /// Releases a looping sound code.
    pub fn release(&mut self, code: u16) {
        self.snd.release(code);
        self.flush();
    }

    /// Plays `code` even while paused: the pause dialog's clicks (0x26), which the original
    /// posts straight to the sound thread (menus.md §1.4).
    pub fn request_ungated(&mut self, code: u16) {
        self.snd.play_ungated(code);
        self.flush();
    }

    /// The sequencer switch `0x84faf8`: on after the stage loop (0x408b3e), off when attract
    /// returns to the title menu (0x41961e; running sequences drop at the next step).
    pub fn set_sequences(&mut self, on: bool) {
        self.snd.set_sequences_enabled(on);
    }

    /// `0x420660`: stops every voice (the end of a run). Running sequences keep stepping, as in
    /// the original.
    pub fn stop_all(&mut self) {
        self.snd.stop_all();
        self.flush();
    }

    /// The force-feedback jolts (0x434940 calls that pass its gates) since the last call.
    pub fn take_jolts(&mut self) -> u32 {
        std::mem::take(&mut self.jolts)
    }

    /// The rail-joint clicks of the stage's train so far (`0x84c3dc`).
    pub fn joint_clicks(&self) -> Option<u32> {
        self.stage.as_ref().map(StageDriver::joint_clicks)
    }

    pub fn set_paused(&mut self, on: bool) {
        self.snd.set_paused(on);
        self.flush();
    }

    /// Writes the commands of the tick that ended as one line of the command log: the global
    /// tick after it, the drive's tick count, then `P<code>` play, `R<code>` release, `S<code>=<p>`
    /// pitch, `V<code>=<v>` volume, `X` stop all, `H`/`U` pause and resume (codes in hex); a
    /// leading `q` marks a command posted between this tick and the next (the sequencer's step,
    /// [`Sound::request_between_ticks`]), which the oracle logs with the next row.
    pub fn log_tick(&mut self, global_tick: u32, drive_tick: u64) {
        use shuppatsu_audio::mixer::Command as C;
        use std::fmt::Write as _;
        use std::io::Write as _;
        if let Some(w) = self.wav.as_mut() {
            w.tick();
        }
        let Some(log) = self.log.as_mut() else {
            return;
        };
        let mut line = format!("{global_tick} {drive_tick}");
        for (c, seq) in log.pending.drain(..) {
            if seq {
                line.push_str(" q");
            } else {
                line.push(' ');
            }
            let _ = match c {
                C::Play(k) => write!(line, "P{k:x}"),
                C::Release(k) => write!(line, "R{k:x}"),
                C::StopAll => write!(line, "X"),
                C::SetPitch(k, p) => write!(line, "S{k:x}={p}"),
                C::SetVolume(k, v) => write!(line, "V{k:x}={v}"),
                C::Pause(on) => write!(line, "{}", if on { "H" } else { "U" }),
            };
        }
        let _ = writeln!(log.out, "{line}");
    }

    /// From now on, keep every mixer command for [`Sound::take_recorded`].
    #[cfg(test)]
    pub fn record_commands(&mut self) {
        self.recorded = Some(Vec::new());
    }

    /// The commands kept since the last call ([`Sound::record_commands`]).
    #[cfg(test)]
    pub fn take_recorded(&mut self) -> Vec<shuppatsu_audio::mixer::Command> {
        self.recorded
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    fn flush(&mut self) {
        let commands = self.snd.take_commands();
        if let Some(log) = self.log.as_mut() {
            let seq = self.sequencer_flush;
            log.pending.extend(commands.iter().map(|&c| (c, seq)));
        }
        if let Some(r) = self.recorded.as_mut() {
            r.extend(commands.iter().copied());
        }
        if let Some(w) = self.wav.as_mut() {
            for &c in &commands {
                w.mixer.apply(c);
            }
        }
        let Some(out) = self.out.as_mut() else {
            return;
        };
        out.send_all(commands);
        for e in out.take_errors() {
            eprintln!("audio: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shuppatsu_engine::demo::{DemoKind, DemoTables};
    use shuppatsu_engine::drive::{DriverInput, LoadError};
    use shuppatsu_engine::physics::TrainTables;
    use shuppatsu_engine::rules::{Phase, RuleTables};

    /// The navigator's coupling-ready animation (0x411240) as read from the user's exe.
    #[test]
    fn coupling_ready_from_the_exe() {
        use shuppatsu_engine::navigator::{Frame, ReadyTables};
        let Ok(data) = crate::scene::GameData::from_env() else {
            return;
        };
        let Ok(bytes) = data.exe() else { return };
        let exe = Exe::parse(&bytes).unwrap();
        let t = ReadyTables::read(&exe).unwrap();
        let f = |tbl, ticks| Frame { tbl, ticks };
        assert_eq!(
            t.frames,
            [f(0x163, 60), f(0x164, 3), f(0x165, 3), f(0x166, 100)]
        );
        assert_eq!((t.colours.len(), t.colours[2]), (16, 0xffffff));
    }

    fn drive(exe: &Exe<'_>, stage: usize) -> Drive {
        let data = crate::scene::GameData::from_env().unwrap();
        let loader = move |name: &str| -> Result<Vec<u8>, LoadError> {
            data.read(name)
                .map_err(|e| LoadError::from(format!("{e:#}")))
        };
        let train = TrainTables::read(exe).unwrap();
        let rules = RuleTables::read(exe).unwrap();
        let stages = shuppatsu_formats::stages::StageTables::read(exe).unwrap();
        Drive::new(&train, &rules, &stages, stage, 1, 0, loader).unwrap()
    }

    /// The vibration's jolts on the user's data (input.md §11): one per rail-joint click while
    /// driving (plus the turnouts'), none in an attract demo although its train clicks. Runs
    /// on a silent sound (no device, as with `--mute`). Skips without `SHUPPATSU_DATA_DIR`.
    #[test]
    fn jolts_follow_the_clicks_while_driving() {
        let Ok(data) = crate::scene::GameData::from_env() else {
            eprintln!("SHUPPATSU_DATA_DIR not set; skipped");
            return;
        };
        let Ok(exe_bytes) = data.exe() else {
            eprintln!("no exe under SHUPPATSU_DATA_DIR; skipped");
            return;
        };
        let exe = Exe::parse(&exe_bytes).unwrap();

        let mut d = drive(&exe, 0);
        let mut s = Sound::silent(&exe).unwrap();
        s.begin_stage(&exe, &d).unwrap();
        let (mut jolts, mut clicks_driving) = (0, 0);
        for _ in 0..3000 {
            let before = Before::of(&d);
            let r = d.rules();
            let v = d.speed_mps();
            let input = if r.phase == Phase::PreDeparture && !r.departure_done {
                DriverInput {
                    brake: 8,
                    ..DriverInput::default()
                }
            } else if r.dist_m < f32::max(v * v, 30.0) {
                DriverInput {
                    brake: 6,
                    ..DriverInput::default()
                }
            } else if v < 15.0 {
                DriverInput {
                    power: 4,
                    ..DriverInput::default()
                }
            } else {
                DriverInput::default()
            };
            let clicks = s.joint_clicks().unwrap();
            let out = d.tick(input);
            s.events(&out.events);
            s.after_tick(&d, before, false, out.segment_started);
            let tick_jolts = s.take_jolts();
            let tick_clicks = s.joint_clicks().unwrap() - clicks;
            if d.train_driving() {
                clicks_driving += tick_clicks;
                assert!(tick_jolts >= tick_clicks);
            } else {
                assert_eq!(tick_jolts, 0, "no jolt while not driving");
            }
            jolts += tick_jolts;
        }
        eprintln!("stage 0: {jolts} jolts, {clicks_driving} joint clicks while driving");
        assert!(clicks_driving > 10, "the train never clicked");
        assert!(jolts >= clicks_driving);

        let mut d = drive(&exe, 1);
        d.start_demo(DemoKind::Route, &DemoTables::read(&exe).unwrap());
        let mut s = Sound::silent(&exe).unwrap();
        s.begin_stage(&exe, &d).unwrap();
        s.start_demo();
        while !d.demo_finished() {
            let before = Before::of(&d);
            let out = d.tick(DriverInput::default());
            s.events(&out.events);
            s.after_tick(&d, before, false, out.segment_started);
            assert_eq!(s.take_jolts(), 0, "the demos never vibrate");
        }
        assert!(s.joint_clicks().unwrap() > 0, "the demo train clicks");
    }
}
