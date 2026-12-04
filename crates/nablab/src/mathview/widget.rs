//! egui side of the typesetter: font registration, measuring with egui galleys and painting.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontFamily, FontId, Galley, Pos2, Response, Sense, Stroke, Ui, Vec2, Widget,
};

use super::Node;
use super::layout::{Item, Measurer, layout};

/// Bundled subset of STIX Two Math (OFL-1.1), renamed "Nablab Math" (D-33). See `tools/subset-math-font.sh`.
pub const MATH_FONT: &[u8] = include_bytes!("../../assets/fonts/NablabMath-Regular.ttf");
pub const MATH_FONT_NAME: &str = "nablab-math";
pub const MATH_FAMILY: &str = "math";

/// Registers the math font as its own family and as a fallback for the normal UI fonts (so ∫ ∑ ∂ ∇ θ … render
/// everywhere). Takes effect from the next frame.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        MATH_FONT_NAME.to_owned(),
        Arc::new(egui::FontData::from_static(MATH_FONT)),
    );
    let mut math_chain = vec![MATH_FONT_NAME.to_owned()];
    if let Some(prop) = fonts.families.get(&FontFamily::Proportional) {
        math_chain.extend(prop.iter().cloned());
    }
    fonts
        .families
        .insert(FontFamily::Name(MATH_FAMILY.into()), math_chain);
    for fam in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(fam)
            .or_default()
            .push(MATH_FONT_NAME.to_owned());
    }
    ctx.set_fonts(fonts);
    ctx.add_glyph_rasterizer(icon_rasterizer());
}

/// Draws the few icons egui's own widgets use that no bundled font has (the colour picker's 📋 copy button), so
/// they don't show as boxes.
pub fn icon_rasterizer() -> egui::epaint::text::GlyphRasterizer {
    use egui::epaint::text::{GlyphBitmap, GlyphRasterizer, RasterizedGlyph};
    GlyphRasterizer::new("nablab::icons", |req| {
        if req.cluster != "📋" {
            return None;
        }
        // A clipboard: a board outline with a clip at the top, standing on the baseline.
        let s = req.font_size_px;
        let (w, h) = (
            (0.62 * s).round().max(4.0) as usize,
            (0.8 * s).round().max(5.0) as usize,
        );
        let t = (s / 14.0).round().max(1.0) as usize;
        let clip_w = (w / 2).max(2);
        let clip_x = (w - clip_w) / 2;
        let clip_h = (2 * t + 1).min(h / 3);
        let mut image = egui::ColorImage::filled([w, h], Color32::TRANSPARENT);
        for y in 0..h {
            for x in 0..w {
                let clip = y < clip_h && (clip_x..clip_x + clip_w).contains(&x);
                let board_top = clip_h / 2;
                let board =
                    y >= board_top && (x < t || x >= w - t || y < board_top + t || y >= h - t);
                if clip || board {
                    image[(x, y)] = Color32::WHITE;
                }
            }
        }
        let bearing = (0.1 * s).round();
        Some(RasterizedGlyph {
            bitmap: GlyphBitmap {
                image,
                offset_px: egui::vec2(bearing, -(h as f32)),
                is_color: false,
            },
            advance_px: w as f32 + 2.0 * bearing,
        })
    })
}

/// The math font family if it has been installed, else the proportional font (first frame, tests).
pub fn math_family(ctx: &egui::Context) -> FontFamily {
    let fam = FontFamily::Name(MATH_FAMILY.into());
    if ctx.fonts(|f| f.families().contains(&fam)) {
        fam
    } else {
        FontFamily::Proportional
    }
}

#[derive(Clone)]
pub struct MeasuredText {
    galley: Arc<Galley>,
    /// Baseline offset from the galley's top.
    baseline: f32,
}

struct EguiMeasurer<'a> {
    painter: &'a egui::Painter,
    family: FontFamily,
    color: Color32,
}

impl Measurer for EguiMeasurer<'_> {
    type Text = MeasuredText;

    fn text(&mut self, s: &str, size: f32) -> (MeasuredText, f32, f32, f32) {
        let galley = self.painter.layout_no_wrap(
            s.to_owned(),
            FontId::new(size, self.family.clone()),
            self.color,
        );
        let (baseline, height) = galley
            .rows
            .first()
            .map(|r| {
                let b = r.glyphs.first().map_or(size * 0.8, |g| g.pos.y);
                (r.pos.y + b, r.pos.y + r.row.size.y)
            })
            .unwrap_or((size * 0.8, size));
        // Font ascent/descent include generous line gaps; trim to typical glyph extents for tighter math.
        let asc = baseline.min(size * 0.78);
        let desc = (height - baseline).clamp(0.0, size * 0.26);
        let w = galley.size().x;
        (MeasuredText { galley, baseline }, w, asc, desc)
    }
}

/// A non-interactive label showing typeset math.
pub struct MathLabel<'a> {
    node: &'a Node,
    size: f32,
    color: Option<Color32>,
    sense: Sense,
}

impl<'a> MathLabel<'a> {
    pub fn new(node: &'a Node) -> Self {
        Self {
            node,
            size: 18.0,
            color: None,
            sense: Sense::hover(),
        }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    pub fn sense(mut self, sense: Sense) -> Self {
        self.sense = sense;
        self
    }
}

impl Widget for MathLabel<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let color = self.color.unwrap_or_else(|| ui.visuals().text_color());
        let family = math_family(ui.ctx());
        let painter = ui.painter().clone();
        let b = layout(
            self.node,
            self.size,
            &mut EguiMeasurer {
                painter: &painter,
                family,
                color,
            },
        );
        let pad = 2.0;
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(b.w + 2.0 * pad, b.height() + 2.0 * pad),
            self.sense,
        );
        if ui.is_rect_visible(rect) {
            let origin = rect.left_top() + Vec2::new(pad, pad + b.asc);
            for it in &b.items {
                match it {
                    Item::Text { x, y, text } => {
                        let pos = origin + Vec2::new(*x, *y - text.baseline);
                        painter.galley(pos, text.galley.clone(), color);
                    }
                    Item::Path { pts, width } => {
                        let pts: Vec<Pos2> =
                            pts.iter().map(|p| origin + Vec2::new(p[0], p[1])).collect();
                        painter.add(egui::Shape::line(pts, Stroke::new(*width, color)));
                    }
                }
            }
        }
        response
    }
}
