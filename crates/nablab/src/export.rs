//! PNG export of a view at a chosen size (REQ: UI-9; D-39, D-48).
//!
//! The view is drawn again, offscreen, into a separate egui context whose screen is the requested image: same
//! drawing code as on screen (3D scene by its paint callback, tick labels, gizmo, point labels, the pinned point's
//! card; no buttons or hover tips), laid out for that shape. The text scale keeps the view's look: one side of the
//! image shows exactly what the on-screen view shows, the other gets more or less room (D-51).
//!
//! The export context's shapes are rendered by a temporary `egui_wgpu::Renderer` into a texture that is copied to a
//! buffer and read back. The scene renderer (meshes on the GPU) is lent to the temporary renderer for the export.
//! Reading back is synchronous on native and finishes a frame or so later on the web.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, ColorImage, Context, Pos2, Rect, Ui, Vec2};
use eframe::egui_wgpu::{self, wgpu};

use crate::render::{EXPORT_VIEW_ID, SceneRenderer};
use crate::views::Tab;

/// Largest image side (pixels).
pub const MAX_SIDE: u32 = 8192;
/// Largest image area (pixels): a 4K UHD image fits; bigger ones need too much GPU memory with 4× MSAA (D-51).
pub const MAX_PIXELS: u64 = 4096 * 4096;
/// How long to wait for the GPU before giving up (seconds).
const TIMEOUT: f64 = 15.0;

/// The size dialog (shown while choosing).
#[derive(Clone, Debug, PartialEq)]
pub struct Dialog {
    pub tab: Tab,
    /// The view's size on screen (points) and the screen's pixels per point.
    pub view: Vec2,
    pub screen_ppp: f32,
    /// Chosen image size (pixels).
    pub size: [u32; 2],
}

/// Where finished PNGs go instead of a save dialog or download (tests): `(file name, bytes)`.
pub type PngSink = Box<dyn FnMut(&str, &[u8])>;

/// An export waiting to be drawn (next frame).
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub tab: Tab,
    pub size: [u32; 2],
    pub view: Vec2,
}

/// A rendered image being copied back from the GPU.
struct Readback {
    device: wgpu::Device,
    buffer: wgpu::Buffer,
    size: [u32; 2],
    padded_row: u32,
    bgra: bool,
    done: Arc<Mutex<Option<Result<(), String>>>>,
    name: String,
    started: f64,
}

/// Export state: the dialog, a queued job and a readback in flight.
#[derive(Default)]
pub struct Exporter {
    pub dialog: Option<Dialog>,
    pub job: Option<Job>,
    /// The file name of the queued job.
    name: String,
    readback: Option<Readback>,
    /// A failure to report (file name, message).
    failed: Option<(String, String)>,
}

impl Exporter {
    /// Opens the size dialog for `tab`, drawn at `view` points on a `ppp` screen; the size starts at twice the view.
    pub fn open(&mut self, tab: Tab, view: Vec2, ppp: f32) {
        self.dialog = Some(Dialog {
            tab,
            view,
            screen_ppp: ppp,
            size: fit_limits([
                (view.x * 2.0).round().max(1.0) as u32,
                (view.y * 2.0).round().max(1.0) as u32,
            ]),
        });
    }

    /// Queues the export of `tab` at `size` pixels, saved as `name`.
    pub fn queue(&mut self, tab: Tab, view: Vec2, size: [u32; 2], name: &str) {
        self.job = Some(Job { tab, size, view });
        name.clone_into(&mut self.name);
    }

    /// Whether an export is queued or being read back.
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.readback.is_some()
    }

    /// Takes the queued job (to draw it) and its file name.
    pub fn take_job(&mut self) -> Option<(Job, String)> {
        let job = self.job.take()?;
        Some((job, std::mem::take(&mut self.name)))
    }

    /// Records the outcome of drawing a job: the readback started, or why it couldn't be.
    fn started(&mut self, name: String, result: Result<Readback, String>) {
        match result {
            Ok(mut r) => {
                r.name = name;
                self.readback = Some(r);
            }
            Err(e) => self.failed = Some((name, e)),
        }
    }

    /// Records that a queued job couldn't be drawn.
    pub fn fail(&mut self, name: String, why: &str) {
        self.failed = Some((name, why.to_owned()));
    }

    /// The finished export: file name and PNG bytes (or why it failed). `now` is the `ctx` time.
    pub fn take(&mut self, now: f64) -> Option<(String, Result<Vec<u8>, String>)> {
        if let Some((name, e)) = self.failed.take() {
            return Some((name, Err(e)));
        }
        let r = self.readback.as_mut()?;
        if r.started < 0.0 {
            r.started = now;
        }
        // Drives the copy on backends that finish it lazily (WebGL); a no-op once it is done.
        let _ = r.device.poll(wgpu::PollType::Poll);
        let state = r.done.lock().ok().and_then(|mut d| d.take());
        match state {
            None if now - r.started > TIMEOUT => {
                let r = self.readback.take()?;
                Some((r.name, Err("the GPU didn't return the image".into())))
            }
            None => None,
            Some(result) => {
                let r = self.readback.take()?;
                let png = result.and_then(|()| r.png());
                Some((r.name, png))
            }
        }
    }
}

impl Readback {
    fn png(&self) -> Result<Vec<u8>, String> {
        let image = {
            let data = self
                .buffer
                .slice(..)
                .get_mapped_range()
                .map_err(|e| e.to_string())?;
            unpad(&data, self.size, self.padded_row, self.bgra)
        };
        self.buffer.unmap();
        encode_png(&image)
    }
}

/// Clamps an image size to [`MAX_SIDE`] and [`MAX_PIXELS`], keeping its shape when it has to shrink.
pub fn fit_limits(size: [u32; 2]) -> [u32; 2] {
    let [w, h] = size.map(|v| v.max(1));
    let side = (f64::from(MAX_SIDE) / f64::from(w.max(h))).min(1.0);
    let area = (MAX_PIXELS as f64 / (f64::from(w) * f64::from(h)))
        .sqrt()
        .min(1.0);
    let s = side.min(area);
    if s >= 1.0 {
        return [w, h];
    }
    [w, h].map(|v| ((f64::from(v) * s).floor() as u32).max(1))
}

/// Whether a size is allowed as it is.
pub fn within_limits(size: [u32; 2]) -> bool {
    fit_limits(size) == size && size.iter().all(|&v| v > 0)
}

/// Pixels per point and the size in points for drawing a view of `view` points into a `size`-pixel image: the
/// image shows at least what the view shows, scaled so that the tighter side matches (D-51).
pub fn scale_for(size: [u32; 2], view: Vec2) -> (f32, Vec2) {
    let (w, h) = (size[0] as f32, size[1] as f32);
    let ppp = (w / view.x.max(1.0))
        .min(h / view.y.max(1.0))
        .clamp(0.25, 16.0);
    (ppp, Vec2::new(w / ppp, h / ppp))
}

/// Draws `draw` (a view) offscreen into a `size`-pixel image with the GPU of `rs` and starts reading it back.
/// `main` is the app's context (for theme and style).
pub fn render(
    exporter: &mut Exporter,
    main: &Context,
    rs: &egui_wgpu::RenderState,
    job: &Job,
    name: String,
    draw: impl FnMut(&mut Ui),
) {
    let result = render_job(main, rs, job, draw);
    exporter.started(name, result);
    main.request_repaint();
}

fn render_job(
    main: &Context,
    rs: &egui_wgpu::RenderState,
    job: &Job,
    mut draw: impl FnMut(&mut Ui),
) -> Result<Readback, String> {
    let [w, h] = job.size;
    if !within_limits(job.size) {
        return Err(format!("{w} × {h} is too large"));
    }
    let bgra = match rs.target_format {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => false,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => true,
        f => return Err(format!("unsupported framebuffer format {f:?}")),
    };
    let max = rs.device.limits().max_texture_dimension_2d;
    if w > max || h > max {
        return Err(format!("this GPU draws at most {max} × {max} pixels"));
    }

    // ---- lay the view out in its own context
    let (ppp, points) = scale_for(job.size, job.view);
    let ctx = Context::default();
    crate::mathview::install_fonts(&ctx);
    ctx.set_theme(main.theme());
    ctx.set_global_style(main.global_style());
    // No fade-ins: the picture is taken after a few frames.
    ctx.global_style_mut(|s| s.animation_time = 0.0);
    let mut input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, points)),
        max_texture_side: Some(max as usize),
        ..Default::default()
    };
    input
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(ppp);
    let bg = main.global_style().visuals.extreme_bg_color;
    let mut deltas = Vec::new();
    let mut output = None;
    // Areas (the point card) are measured invisibly on their first frame, so draw a few.
    for _ in 0..3 {
        let mut out = ctx.run_ui(input.clone(), |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(bg))
                .show(ui, |ui| draw(ui));
        });
        deltas.push(std::mem::take(&mut out.textures_delta));
        output = Some(out);
    }
    let output = output.ok_or("nothing drawn")?;
    let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);

    // ---- draw it on the GPU, lending the scene renderer to a temporary egui renderer
    let device = &rs.device;
    let queue = &rs.queue;
    let mut renderer = egui_wgpu::Renderer::new(
        device,
        rs.target_format,
        egui_wgpu::RendererOptions {
            msaa_samples: 1,
            dithering: false,
            ..Default::default()
        },
    );
    let scene = rs
        .renderer
        .write()
        .callback_resources
        .remove::<SceneRenderer>();
    if let Some(scene) = scene {
        renderer.callback_resources.insert(scene);
    }
    for d in &mut deltas {
        for (id, images) in &d.set {
            for image in images {
                renderer.update_texture(device, queue, *id, image);
            }
        }
        // The temporary renderer (and its textures) is dropped after this export.
        d.clear();
    }
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("nablab_export"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: rs.target_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [w, h],
        pixels_per_point: output.pixels_per_point,
    };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("nablab_export"),
    });
    let mut commands = renderer.update_buffers(device, queue, &mut encoder, &primitives, &screen);
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nablab_export"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        renderer.render(&mut pass, &primitives, &screen);
    }
    let padded_row =
        (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("nablab_export_readback"),
        size: u64::from(padded_row) * u64::from(h),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    commands.push(encoder.finish());
    queue.submit(commands);

    // Give the scene renderer back (its export target is no longer needed).
    if let Some(mut scene) = renderer.callback_resources.remove::<SceneRenderer>() {
        scene.drop_target(EXPORT_VIEW_ID);
        rs.renderer.write().callback_resources.insert(scene);
    }

    let done = Arc::new(Mutex::new(None));
    let slot = done.clone();
    let repaint = main.clone();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            if let Ok(mut d) = slot.lock() {
                *d = Some(result.map_err(|e| e.to_string()));
            }
            repaint.request_repaint();
        });
    #[cfg(not(target_arch = "wasm32"))]
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| e.to_string())?;
    Ok(Readback {
        device: device.clone(),
        buffer,
        size: job.size,
        padded_row,
        bgra,
        done,
        name: String::new(),
        started: -1.0,
    })
}

/// Rows of premultiplied RGBA (or BGRA) pixels with `padded_row` bytes per row → an image.
pub fn unpad(data: &[u8], size: [u32; 2], padded_row: u32, bgra: bool) -> ColorImage {
    let [w, h] = size.map(|v| v as usize);
    let mut pixels = Vec::with_capacity(w * h);
    for row in data.chunks(padded_row as usize).take(h) {
        for p in row[..w * 4].as_chunks::<4>().0 {
            let (r, b) = if bgra { (p[2], p[0]) } else { (p[0], p[2]) };
            pixels.push(Color32::from_rgba_premultiplied(r, p[1], b, p[3]));
        }
    }
    ColorImage::new([w, h], pixels)
}

/// Encodes an image as an 8-bit RGBA PNG.
pub fn encode_png(image: &ColorImage) -> Result<Vec<u8>, String> {
    let [w, h] = image.resolution();
    let mut rgba = Vec::with_capacity(w * h * 4);
    for c in image.pixels() {
        rgba.extend_from_slice(&c.to_srgba_unmultiplied());
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// The size dialog. Returns the size to export when the user confirms.
pub fn dialog(ctx: &Context, dialog: &mut Option<Dialog>) -> Option<(Tab, Vec2, [u32; 2])> {
    let d = dialog.as_mut()?;
    let mut open = true;
    let mut result = None;
    let mut close = false;
    egui::Window::new("Export PNG")
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(ctx, |ui| {
            egui::Grid::new("export_size")
                .num_columns(3)
                .show(ui, |ui| {
                    for (k, name) in ["Width", "Height"].into_iter().enumerate() {
                        let label = ui.label(name);
                        ui.add(
                            egui::DragValue::new(&mut d.size[k])
                                .range(1..=MAX_SIDE)
                                .speed(4.0),
                        )
                        .labelled_by(label.id);
                        ui.label("px");
                        ui.end_row();
                    }
                });
            let view_px = [d.view.x, d.view.y].map(|v| (v * d.screen_ppp).round().max(1.0) as u32);
            let twice = [d.view.x, d.view.y].map(|v| (v * 2.0).round().max(1.0) as u32);
            ui.horizontal_wrapped(|ui| {
                for (text, size) in [
                    ("As on screen", view_px),
                    ("2× view", twice),
                    ("1920 × 1080", [1920, 1080]),
                    ("3840 × 2160", [3840, 2160]),
                ] {
                    if ui.small_button(text).clicked() {
                        d.size = fit_limits(size);
                    }
                }
            });
            let (ppp, _) = scale_for(d.size, d.view);
            let ok = within_limits(d.size);
            if ok {
                ui.weak(format!(
                    "Text and lines at {:.0}% of the view's pixel size.",
                    100.0 * ppp / d.screen_ppp.max(0.01)
                ));
            } else {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!(
                        "At most {MAX_SIDE} px a side and {} megapixels.",
                        MAX_PIXELS / 1_000_000
                    ),
                );
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(ok, egui::Button::new("Export")).clicked() {
                    result = Some((d.tab, d.view, d.size));
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
    if !open || close || result.is_some() {
        *dialog = None;
    }
    result
}

#[cfg(test)]
mod tests {
    // REQ: UI-9 ("PNG of given size produced"), D-48, D-51
    use super::*;

    #[test]
    fn sizes_are_kept_within_limits_with_their_shape() {
        assert_eq!(fit_limits([1920, 1080]), [1920, 1080]);
        assert_eq!(fit_limits([3840, 2160]), [3840, 2160]);
        assert_eq!(fit_limits([0, 5]), [1, 5]);
        let [w, h] = fit_limits([16000, 9000]);
        assert!(w <= MAX_SIDE && u64::from(w) * u64::from(h) <= MAX_PIXELS);
        assert!((f64::from(w) / f64::from(h) - 16.0 / 9.0).abs() < 0.01);
        assert!(within_limits([4096, 4096]));
        assert!(!within_limits([4097, 4096]));
        assert!(!within_limits([9000, 10]));
    }

    #[test]
    fn the_image_shows_the_view_scaled_to_its_tighter_side() {
        let view = Vec2::new(800.0, 600.0);
        // Twice the view: same layout at 2 pixels per point.
        assert_eq!(scale_for([1600, 1200], view), (2.0, view));
        // Wider than the view: the height matches, the width gets more room.
        let (ppp, pts) = scale_for([1920, 1080], view);
        assert_eq!(ppp, 1.8);
        assert!((pts.y - 600.0).abs() < 1e-3 && pts.x > 800.0);
        // Taller: the width matches.
        let (ppp, pts) = scale_for([400, 1000], view);
        assert_eq!(ppp, 0.5);
        assert!((pts.x - 800.0).abs() < 1e-3 && pts.y > 600.0);
    }

    #[test]
    fn read_back_rows_are_unpadded_and_unswizzled() {
        // 2×2 image, 12 bytes per row (8 used): BGRA blue, red / white, transparent.
        let data = [
            255, 0, 0, 255, 0, 0, 255, 255, 9, 9, 9, 9, //
            255, 255, 255, 255, 0, 0, 0, 0, 9, 9, 9, 9,
        ];
        let image = unpad(&data, [2, 2], 12, true);
        assert_eq!(
            image.pixels(),
            [
                Color32::BLUE,
                Color32::RED,
                Color32::WHITE,
                Color32::TRANSPARENT
            ]
        );
        let rgba = unpad(&data, [2, 2], 12, false);
        assert_eq!(rgba.pixels()[0], Color32::RED);
    }

    #[test]
    fn encodes_a_png_of_the_image_size() {
        let image = ColorImage::filled([30, 20], Color32::RED);
        let png = encode_png(&image).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let decoder = png::Decoder::new(std::io::Cursor::new(&png));
        let mut reader = decoder.read_info().unwrap();
        assert_eq!((reader.info().width, reader.info().height), (30, 20));
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut buf).unwrap();
        assert!(buf.chunks(4).all(|p| p == [255, 0, 0, 255]));
    }
}
