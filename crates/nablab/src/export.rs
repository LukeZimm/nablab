//! PNG export of a view (REQ: UI-9; D-39, interim form): a screenshot of the window, cropped to the view and encoded
//! as PNG. The size is the view's on-screen size in physical pixels; rendering at a chosen size comes later (M10).

use std::sync::{Arc, Mutex};

use eframe::egui::{self, ColorImage, Rect};

/// A requested export waiting for its screenshot.
struct Pending {
    rect: Rect,
    /// The window's size in points when the screenshot was asked for (to find the pixel scale).
    screen: Rect,
    name: String,
    /// `ctx` time of the request.
    asked: f64,
}

/// How long to wait for a screenshot before giving up (seconds).
const TIMEOUT: f64 = 3.0;

/// Screenshot requests and their results.
#[derive(Default)]
pub struct Exporter {
    pending: Option<Pending>,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
}

impl Exporter {
    /// Asks for a screenshot; [`take`](Self::take) gives the PNG once it arrives.
    pub fn request(&mut self, ctx: &egui::Context, rect: Rect, name: &str) {
        self.pending = Some(Pending {
            rect,
            screen: ctx.content_rect(),
            name: name.to_owned(),
            asked: ctx.input(|i| i.time),
        });
        let slot = self.image.clone();
        let repaint = ctx.clone();
        ctx.request_screenshot(move |image| {
            if let Ok(mut s) = slot.lock() {
                *s = Some(image);
            }
            repaint.request_repaint();
        });
    }

    /// Whether a screenshot is on its way (views hide their buttons meanwhile).
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// The finished export: file name and PNG bytes (or why it failed). `now` is the `ctx` time: a screenshot that
    /// hasn't arrived after a few seconds is given up.
    pub fn take(&mut self, now: f64) -> Option<(String, Result<Vec<u8>, String>)> {
        if let Some(p) = &self.pending
            && now - p.asked > TIMEOUT
        {
            let name = p.name.clone();
            self.pending = None;
            return Some((name, Err("no screenshot from the graphics backend".into())));
        }
        let image = self.image.lock().ok()?.take()?;
        let p = self.pending.take()?;
        let scale = image.width() as f32 / p.screen.width().max(1.0);
        Some((p.name, crop_png(&image, p.rect, scale)))
    }
}

/// The part of `image` under `rect` (in points; `scale` pixels per point) as PNG bytes.
pub fn crop_png(image: &ColorImage, rect: Rect, scale: f32) -> Result<Vec<u8>, String> {
    let [iw, ih] = image.resolution();
    let px = |v: f32, max: usize| ((v * scale).round().max(0.0) as usize).min(max);
    let (x0, x1) = (px(rect.min.x, iw), px(rect.max.x, iw));
    let (y0, y1) = (px(rect.min.y, ih), px(rect.max.y, ih));
    if x1 <= x0 || y1 <= y0 {
        return Err("the view is empty".into());
    }
    encode_png(&image.region_by_pixels([x0, y0], [x1 - x0, y1 - y0]))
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

#[cfg(test)]
mod tests {
    // REQ: UI-9 ("PNG of given size produced")
    use super::*;
    use eframe::egui::{Color32, pos2};

    #[test]
    fn crops_the_view_and_encodes_a_png_of_its_pixel_size() {
        // A 200×100-point window at 2 pixels per point, with the "view" at (50, 20)–(150, 70) painted red.
        let mut image = ColorImage::filled([400, 200], Color32::WHITE);
        for y in 40..140 {
            for x in 100..300 {
                image.pixels_mut()[y * 400 + x] = Color32::RED;
            }
        }
        let png = crop_png(
            &image,
            Rect::from_min_max(pos2(50.0, 20.0), pos2(150.0, 70.0)),
            2.0,
        )
        .unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let decoder = png::Decoder::new(std::io::Cursor::new(&png));
        let mut reader = decoder.read_info().unwrap();
        let info = reader.info();
        assert_eq!((info.width, info.height), (200, 100));
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut buf).unwrap();
        assert!(
            buf.chunks(4).all(|p| p == [255, 0, 0, 255]),
            "only the view"
        );
    }

    #[test]
    fn empty_views_are_refused() {
        let image = ColorImage::filled([10, 10], Color32::WHITE);
        assert!(
            crop_png(
                &image,
                Rect::from_min_max(pos2(20.0, 20.0), pos2(30.0, 30.0)),
                1.0
            )
            .is_err()
        );
    }
}
