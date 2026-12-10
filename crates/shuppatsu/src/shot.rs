//! Headless rendering of a single frame to a PPM file, for automated visual checks.

use anyhow::{Context, Result};

use shuppatsu_render::Renderer;
use shuppatsu_render::overlay::UiScaling;

/// The composed 2D layer (on the CPU or, as a list of draws, for the GPU).
pub type Canvas<'a> = &'a shuppatsu_render::sprites::Composer;

/// How shots present the canvas (`--ui-scaling`, set once at startup by the subcommand, so
/// every shot path honours it without threading it through each caller).
static UI_SCALING: std::sync::Mutex<UiScaling> = std::sync::Mutex::new(UiScaling::Smooth);

/// Sets the presentation of the canvas in later shots.
pub fn set_ui_scaling(scaling: UiScaling) {
    *UI_SCALING.lock().unwrap_or_else(|e| e.into_inner()) = scaling;
}

fn ui_scaling() -> UiScaling {
    *UI_SCALING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Renders the scene at `pos` (`width`×`height`; black without a scene) with the canvas over
/// it and writes a binary PPM (P6).
pub fn render_to_ppm(
    scene: Option<(
        &crate::scene::RouteScene,
        shuppatsu_formats::scene::TrackPos,
    )>,
    (width, height): (u32, u32),
    configure: impl FnOnce(&mut Renderer),
    hud: Option<Canvas<'_>>,
    path: &std::path::Path,
) -> Result<()> {
    render_to_ppm_with(
        (width, height),
        |device, queue, view, format| match scene {
            Some((scene, pos)) => {
                let mut renderer = Renderer::new(device, format);
                configure(&mut renderer);
                renderer.upload_pages(device, queue, &scene.library.pages);
                let mut frame = shuppatsu_render::FrameGeometry::default();
                let band = (height as f32 * (1.0 - renderer.band_top)).max(1.0);
                scene.compose(&mut frame, pos, false, width as f32 / band);
                eprintln!(
                    "frame at engine index {}: {} triangles, {} missing parts",
                    pos.engine_index,
                    frame.triangle_count(),
                    frame.missing_parts
                );
                renderer.set_geometry(device, queue, &frame);
                renderer.render(device, queue, view, (width, height), &scene.cab_camera(pos));
            }
            None => clear_black(device, queue, view),
        },
        hud,
        path,
    )
}

/// The device of headless shots, opened once ([`prepare`]): its instance and adapter are
/// kept with it.
type Headless = (wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue);
static HEADLESS: std::sync::OnceLock<Result<Headless, String>> = std::sync::OnceLock::new();

fn headless_device() -> Result<(wgpu::Device, wgpu::Queue)> {
    let opened = HEADLESS.get_or_init(|| {
        crate::gpu_backend::open(
            wgpu::InstanceDescriptor::new_without_display_handle_from_env,
            |_| Ok(None),
        )
        .map(|(instance, _, adapter, device, queue)| (instance, adapter, device, queue))
        .map_err(|e| format!("{e:#}"))
    });
    match opened {
        Ok((_, _, device, queue)) => Ok((device.clone(), queue.clone())),
        Err(e) => Err(anyhow::anyhow!("{e}")),
    }
}

/// Opens the headless device before a run that ends in a shot makes its canvases, so they are
/// composed the way the device can (on the CPU without the GPU compositor, as on GL).
pub fn prepare() -> Result<()> {
    headless_device().map(|_| ())
}

/// Renders one frame with `draw` (device, queue, target view, target format) and the canvas
/// over it, and writes a binary PPM (P6).
pub fn render_to_ppm_with(
    (width, height): (u32, u32),
    draw: impl FnOnce(&wgpu::Device, &wgpu::Queue, &wgpu::TextureView, wgpu::TextureFormat),
    hud: Option<Canvas<'_>>,
    path: &std::path::Path,
) -> Result<()> {
    let (device, queue) = headless_device()?;
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shot"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    draw(&device, &queue, &view, format);
    if let Some(canvas) = hud {
        let mut overlay = shuppatsu_render::overlay::Overlay::new(&device, format);
        overlay.resize(&device, canvas.size());
        overlay.show(&device, &queue, canvas);
        overlay.scaling = ui_scaling();
        overlay.render(&device, &queue, &view, overlay.rect(width, height));
    }

    let image = read_rgba(&device, &queue, &target)?;
    let mut ppm = format!("P6\n{width} {height}\n255\n").into_bytes();
    for px in image.rgba.as_chunks::<4>().0 {
        ppm.extend_from_slice(&px[..3]);
    }
    std::fs::write(path, ppm).with_context(|| format!("writing {}", path.display()))
}

/// Copies an 8-bit RGBA or BGRA `texture` (made with `COPY_SRC`) back from the GPU, waiting
/// for it, as RGBA rows.
pub fn read_rgba(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
) -> Result<shuppatsu_render::rgba::RgbaImage> {
    use wgpu::TextureFormat as F;
    let bgra = match texture.format() {
        F::Rgba8Unorm | F::Rgba8UnormSrgb => false,
        F::Bgra8Unorm | F::Bgra8UnormSrgb => true,
        other => anyhow::bail!("cannot read back a {other:?} frame"),
    };
    let (width, height) = (texture.width(), texture.height());
    // Rows must be 256-byte aligned for the copy.
    let row = (width * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("shot readback"),
        size: u64::from(row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map readback buffer"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .context("waiting for readback")?;
    let data = slice
        .get_mapped_range()
        .map_err(|e| anyhow::anyhow!("mapping readback buffer: {e:?}"))?;
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        let start = (y * row) as usize;
        for &[c0, g, c2, a] in data[start..start + width as usize * 4].as_chunks::<4>().0 {
            let (r, b) = if bgra { (c2, c0) } else { (c0, c2) };
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    Ok(shuppatsu_render::rgba::RgbaImage {
        width,
        height,
        rgba,
    })
}

/// Clears `view` to black (the front-end screens have no 3D layer; the 640×480 canvas is drawn
/// over it with black bars either side).
pub fn clear_black(device: &wgpu::Device, queue: &wgpu::Queue, view: &wgpu::TextureView) {
    let _perf = shuppatsu_render::perf::scope(shuppatsu_render::perf::Section::Render);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("clear"),
    });
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    queue.submit([encoder.finish()]);
}

/// Whether shots also write the frame without the 2D layer and a text dump of the layer
/// (debug aid, env `SHUPPATSU_SHOT_LAYER=1`; read by `shuppatsu-tools upscale-sprites --frame`).
pub fn layer_dump_requested() -> bool {
    std::env::var_os("SHUPPATSU_SHOT_LAYER").is_some_and(|v| v != "0")
}

/// The sprite layer as text, in draw order: the canvas, every visible slot (layer 3 → 0, slot
/// high → low, with its anchor shift in canvas pixels), the palettes those slots use (256 hex
/// words, as stored: B, R, G) and the rect-layer fans. Widgets (translated text) are only
/// counted.
pub fn layer_dump(layer: &shuppatsu_render::sprites::SpriteLayer) -> String {
    use std::fmt::Write;
    let (w, h) = layer.canvas_size();
    let mut s = format!(
        "canvas {w} {h} scale {} wide {} shake {} {}\nwidgets {}\n",
        layer.scale,
        layer.wide,
        layer.shake.0,
        layer.shake.1,
        layer.widgets.len()
    );
    let mut used = Vec::new();
    for l in (0..4u8).rev() {
        for (i, slot) in layer.slots.iter().enumerate().rev() {
            if slot.layer != l || slot.tilemap < 0 {
                continue;
            }
            let shift = layer.anchor_shift(layer.anchors[i]);
            let _ = writeln!(
                s,
                "slot {i} tbl {} x {} y {} rect {} {} {} {} pal {} layer {l} shift {shift}",
                slot.tilemap, slot.x, slot.y, slot.col, slot.row, slot.w, slot.h, slot.palette
            );
            if !used.contains(&slot.palette) {
                used.push(slot.palette);
            }
        }
    }
    used.sort_unstable();
    for p in used {
        if let Some(Some(pal)) = layer.palettes.get(usize::from(p)) {
            let _ = write!(s, "palette {p}");
            for c in pal.0 {
                let _ = write!(s, " {c:08x}");
            }
            s.push('\n');
        }
    }
    for fan in &layer.fans {
        let _ = write!(
            s,
            "fan {} argb {:08x}",
            layer.anchor_shift(fan.anchor),
            fan.argb
        );
        for p in &fan.points[..usize::from(fan.count).min(4)] {
            let _ = write!(s, " {} {}", p[0], p[1]);
        }
        s.push('\n');
    }
    s
}

/// Writes [`layer_dump`] to `path`.
pub fn write_layer_dump(
    layer: &shuppatsu_render::sprites::SpriteLayer,
    path: &std::path::Path,
) -> Result<()> {
    std::fs::write(path, layer_dump(layer)).with_context(|| format!("writing {}", path.display()))
}

/// Every sprite a headless run showed (debug aid, env `SHUPPATSU_SPRITES_SEEN=<file>`; for
/// finding original lettering a translation misses, docs/localisation.md "Finding untranslated
/// sprites"): tilemap and sub-rectangle → (first app tick, translated by the overlay).
type Seen = std::collections::BTreeMap<(i16, [i8; 4]), (u64, bool)>;

static SEEN: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);

/// The file `SHUPPATSU_SPRITES_SEEN` names, if set.
fn seen_path() -> Option<std::path::PathBuf> {
    std::env::var_os("SHUPPATSU_SPRITES_SEEN")
        .filter(|v| !v.is_empty())
        .map(Into::into)
}

/// Records the visible slots of `layer` at app tick `tick` (when `SHUPPATSU_SPRITES_SEEN` is set).
pub fn record_seen(
    layer: &shuppatsu_render::sprites::SpriteLayer,
    bank: &shuppatsu_render::sprites::SpriteBank,
    tick: u64,
) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| seen_path().is_some()) {
        return;
    }
    let Ok(mut seen) = SEEN.lock() else {
        return;
    };
    let seen = seen.get_or_insert_with(Seen::new);
    for slot in &layer.slots {
        if slot.tilemap < 0 {
            continue;
        }
        let rect = shuppatsu_render::text::SubRect {
            col: slot.col,
            row: slot.row,
            w: slot.w,
            h: slot.h,
        };
        let translated = (|| {
            let tbl = u16::try_from(slot.tilemap).ok()?;
            let map = bank.tilemaps().get(usize::from(tbl))?;
            let key = (tbl, rect.resolve(map.width, map.height)?);
            bank.text()?.get(&key).map(|_| ())
        })()
        .is_some();
        let e = seen
            .entry((slot.tilemap, [slot.col, slot.row, slot.w, slot.h]))
            .or_insert((tick, translated));
        e.1 |= translated;
    }
}

/// Writes what [`record_seen`] collected, one line per sprite: `tbl col row w h first_tick
/// translated|art`.
pub fn write_seen() -> Result<()> {
    let Some(path) = seen_path() else {
        return Ok(());
    };
    let seen = SEEN.lock().map(|s| s.clone()).unwrap_or_default();
    let mut s = String::new();
    for ((tbl, [c, r, w, h]), (tick, tr)) in seen.unwrap_or_default() {
        let what = if tr { "translated" } else { "art" };
        s.push_str(&format!("0x{tbl:03x} {c} {r} {w} {h} {tick} {what}\n"));
    }
    std::fs::write(&path, s).with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use shuppatsu_formats::cg::Palette;
    use shuppatsu_render::sprites::{Slot, SpriteLayer};

    #[test]
    fn layer_dump_lists_visible_slots_in_draw_order_with_their_palettes() {
        let mut layer = SpriteLayer::default();
        layer.slots[5] = Slot::new(0x54a, 16, 345, 4, 3, true);
        layer.slots[9] = Slot::new(0x60, 528, 113, 4, 2, true);
        layer.palettes[4] = Some(Palette([0x0012_3456; 256]));
        let d = layer_dump(&layer);
        let lines: Vec<&str> = d.lines().collect();
        assert_eq!(lines[0], "canvas 640 480 scale 1 wide 0 shake 0 0");
        // Layer 3 is drawn first.
        assert!(lines[2].starts_with("slot 5 tbl 1354 x 16 y 345 rect 0 0 0 0 pal 4 layer 3"));
        assert!(lines[3].starts_with("slot 9 tbl 96 "));
        assert!(lines[4].starts_with("palette 4 00123456 "));
        assert_eq!(lines.len(), 5);
    }
}

/// `--record <from>-<to>[/<n>]:<dir>`: every play tick of `from..=to` rendered like a shot to
/// `<dir>/<tick>.ppm`, with `<dir>/frames.csv` giving each tick's stage clock (0x8570b0, the
/// column a trace of the original is lined up on), global tick (0x84c494) and speed in km/h
/// (scripts/showcase/). With `n` > 1, each tick
/// after the first is `n` frames, `<tick>-<k>.ppm` for k = 1..=n, the k-th at k/n of the way
/// from the previous tick (`interpolate`; k = n is the tick itself): 60 fps for n = 2.
/// What `frames.csv` logs of a tick ([`Recording::frame`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameState {
    pub stage_clock: i32,
    pub global_tick: u32,
    pub speed_kmh: f32,
}

#[derive(Debug)]
pub struct Recording {
    from: u64,
    to: u64,
    per_tick: u32,
    dir: std::path::PathBuf,
    index: Option<std::io::BufWriter<std::fs::File>>,
}

impl Recording {
    pub fn parse(s: &str) -> Result<Self> {
        let (range, dir) = s.split_once(':').context("--record needs FROM-TO:DIR")?;
        let (range, per_tick) = match range.split_once('/') {
            Some((r, n)) => (r, n.parse()?),
            None => (range, 1),
        };
        let (from, to) = range
            .split_once('-')
            .context("--record needs FROM-TO:DIR")?;
        let (from, to) = (from.parse()?, to.parse()?);
        anyhow::ensure!(from <= to, "--record: {from} is after {to}");
        anyhow::ensure!(
            (1..=8).contains(&per_tick),
            "--record: 1 to 8 frames a tick"
        );
        Ok(Self {
            from,
            to,
            per_tick,
            dir: dir.into(),
            index: None,
        })
    }

    /// Whether play tick `tick` is recorded.
    pub fn wants(&self, tick: u64) -> bool {
        (self.from..=self.to).contains(&tick)
    }

    /// Where frame `k` of `tick` goes (k = n: the tick itself; k < n: the frames before it).
    pub fn frame_path(&self, tick: u64, k: u32) -> std::path::PathBuf {
        if self.per_tick == 1 {
            self.dir.join(format!("{tick:06}.ppm"))
        } else {
            self.dir.join(format!("{tick:06}-{k}.ppm"))
        }
    }

    /// The frames between the previous tick and `tick` (none for the first tick, or at one
    /// frame a tick): their paths and how far along they are.
    pub fn between(&mut self, tick: u64) -> Result<Vec<(std::path::PathBuf, f32)>> {
        if tick == self.from || self.per_tick == 1 {
            return Ok(Vec::new());
        }
        std::fs::create_dir_all(&self.dir)?;
        let n = self.per_tick;
        Ok((1..n)
            .map(|k| (self.frame_path(tick, k), k as f32 / n as f32))
            .collect())
    }

    /// Adds `tick` to the index (created with the folder on the first frame) and returns where
    /// its frame goes.
    pub fn frame(&mut self, tick: u64, state: FrameState) -> Result<std::path::PathBuf> {
        use std::io::Write as _;
        if self.index.is_none() {
            std::fs::create_dir_all(&self.dir)?;
            let mut w =
                std::io::BufWriter::new(std::fs::File::create(self.dir.join("frames.csv"))?);
            writeln!(w, "tick,stage_clock,global_tick,speed_kmh")?;
            self.index = Some(w);
        }
        let w = self.index.as_mut().expect("just opened");
        let FrameState {
            stage_clock,
            global_tick,
            speed_kmh,
        } = state;
        writeln!(w, "{tick},{stage_clock},{global_tick},{speed_kmh:.3}")?;
        w.flush()?;
        Ok(self.frame_path(tick, self.per_tick))
    }
}

#[cfg(test)]
mod recording_tests {
    use super::{FrameState, Recording};

    #[test]
    fn parses_a_range_and_names_frames() {
        let r = Recording::parse("10-12:out/rec").unwrap();
        assert!(!r.wants(9) && r.wants(10) && r.wants(12) && !r.wants(13));
        assert_eq!(
            r.frame_path(11, 1),
            std::path::Path::new("out/rec/000011.ppm")
        );
        assert!(Recording::parse("12-10:x").is_err());
        assert!(Recording::parse("10:x").is_err());
        assert!(Recording::parse("10-12/0:x").is_err());
    }

    #[test]
    fn two_frames_a_tick_after_the_first() {
        let dir = std::env::temp_dir().join(format!("shuppatsu-rec-{}", std::process::id()));
        let mut r = Recording::parse(&format!("10-12/2:{}", dir.display())).unwrap();
        assert!(r.between(10).unwrap().is_empty());
        assert_eq!(
            r.frame(10, FrameState::default()).unwrap(),
            dir.join("000010-2.ppm")
        );
        assert_eq!(
            r.between(11).unwrap(),
            vec![(dir.join("000011-1.ppm"), 0.5)]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
