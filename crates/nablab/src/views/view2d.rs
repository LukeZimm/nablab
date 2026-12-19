//! 2D slice view (REQ: UI-6; D-10): the curves where surfaces meet a slice plane, in plane coordinates (the real
//! axis names when the plane is axis-aligned), plus shadows or a contour stack. Drawn with egui's painter.
//!
//! Controls: drag pans, scroll zooms about the cursor, double-click fits the plane's footprint in the box.
//! Keyboard (D-56): arrows pan, + / − zoom, Home fits again.

use eframe::egui::{
    self, Align2, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, epaint::Mesh,
};

use crate::ranges::{format_tick, nice_step};
use crate::slicing::{SliceView, darker};
use crate::state::ProjectionMode;

/// Pan/zoom state of one 2D view.
#[derive(Clone, Debug, Default)]
pub struct View2d {
    pub center: [f64; 2],
    /// Half the visible height, in plane units.
    pub half_height: f64,
    /// Whether the view has been fitted to the plane's footprint (refit after a double-click).
    pub fitted: bool,
}

impl View2d {
    fn fit(&mut self, rect: Rect, r: [[f64; 2]; 2]) {
        self.center = [0.5 * (r[0][0] + r[0][1]), 0.5 * (r[1][0] + r[1][1])];
        let aspect = f64::from(rect.height() / rect.width().max(1.0));
        let half_w = 0.5 * (r[0][1] - r[0][0]);
        let half_h = 0.5 * (r[1][1] - r[1][0]);
        self.half_height = (half_h.max(half_w * aspect) * 1.08).max(1e-9);
        self.fitted = true;
    }
}

/// Draws the view into the remaining space of `ui` and handles its input.
pub fn show(ui: &mut Ui, view: &mut View2d, slice: &SliceView) -> egui::Response {
    let size = ui.available_size().max(Vec2::new(160.0, 160.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    if resp.double_clicked() {
        view.fitted = false;
    }
    if !view.fitted {
        view.fit(rect, slice.rect.unwrap_or([[-10.0, 10.0], [-10.0, 10.0]]));
    }
    let upp = 2.0 * view.half_height / f64::from(rect.height().max(1.0));
    // Input: pan and zoom; two fingers (D-94) pan together and pinch to zoom about their centre.
    let multi = ui
        .input(|i| i.multi_touch())
        .filter(|m| rect.contains(m.start_pos));
    let (d, pinch_at) = match multi {
        Some(m) => (m.translation_delta, Some((m.center_pos, m.zoom_delta))),
        None if resp.dragged() => (resp.drag_delta(), None),
        None => (Vec2::ZERO, None),
    };
    view.center[0] -= f64::from(d.x) * upp;
    view.center[1] += f64::from(d.y) * upp;
    if resp.hovered() || pinch_at.is_some() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        let (factor, at) = match pinch_at {
            Some((c, z)) => (1.0 / f64::from(z), Some(c)),
            None => ((-f64::from(scroll) / 600.0).exp(), resp.hover_pos()),
        };
        if factor.is_finite()
            && (factor - 1.0).abs() > 1e-9
            && let Some(p) = at
        {
            let before = to_plane(view, rect, upp, p);
            view.half_height = (view.half_height * factor).clamp(1e-9, 1e12);
            let upp2 = 2.0 * view.half_height / f64::from(rect.height().max(1.0));
            let after = to_plane(view, rect, upp2, p);
            view.center[0] += before[0] - after[0];
            view.center[1] += before[1] - after[1];
        }
    }
    keyboard(ui, &resp, view);
    let upp = 2.0 * view.half_height / f64::from(rect.height().max(1.0));
    let s = |p: [f64; 2]| to_screen(view, rect, upp, p);

    let painter = ui.painter_at(rect);
    let vis = ui.visuals();
    painter.rect_filled(rect, 0.0, vis.extreme_bg_color);

    // Grid, axes and tick labels.
    let lo = to_plane(view, rect, upp, rect.left_bottom());
    let hi = to_plane(view, rect, upp, rect.right_top());
    let step = nice_step((hi[0] - lo[0]).max(hi[1] - lo[1]), 8);
    let grid = vis.weak_text_color().gamma_multiply(0.25);
    let axis = vis.text_color().gamma_multiply(0.7);
    let label = vis.weak_text_color();
    let font = FontId::proportional(11.0);
    let mut k = (lo[0] / step).ceil() as i64;
    while (k as f64) * step <= hi[0] && k - ((lo[0] / step).ceil() as i64) < 200 {
        let x = k as f64 * step;
        let a = s([x, lo[1]]);
        let color = if k == 0 { axis } else { grid };
        painter.line_segment(
            [Pos2::new(a.x, rect.top()), Pos2::new(a.x, rect.bottom())],
            Stroke::new(1.0, color),
        );
        if k != 0 {
            let y = s([0.0, 0.0])
                .y
                .clamp(rect.top() + 2.0, rect.bottom() - 14.0);
            painter.text(
                Pos2::new(a.x + 2.0, y + 2.0),
                Align2::LEFT_TOP,
                format_tick(x, step),
                font.clone(),
                label,
            );
        }
        k += 1;
    }
    let mut k = (lo[1] / step).ceil() as i64;
    while (k as f64) * step <= hi[1] && k - ((lo[1] / step).ceil() as i64) < 200 {
        let y = k as f64 * step;
        let a = s([lo[0], y]);
        let color = if k == 0 { axis } else { grid };
        painter.line_segment(
            [Pos2::new(rect.left(), a.y), Pos2::new(rect.right(), a.y)],
            Stroke::new(1.0, color),
        );
        if k != 0 {
            let x = s([0.0, 0.0])
                .x
                .clamp(rect.left() + 2.0, rect.right() - 30.0);
            painter.text(
                Pos2::new(x + 3.0, a.y - 2.0),
                Align2::LEFT_BOTTOM,
                format_tick(y, step),
                font.clone(),
                label,
            );
        }
        k += 1;
    }
    let [ns, nt] = slice.axis_names();
    let name_font = FontId::proportional(14.0);
    painter.text(
        rect.right_bottom() + Vec2::new(-8.0, -6.0),
        Align2::RIGHT_BOTTOM,
        ns,
        name_font.clone(),
        axis,
    );
    painter.text(
        rect.left_top() + Vec2::new(8.0, 6.0),
        Align2::LEFT_TOP,
        nt,
        name_font,
        axis,
    );

    // The plane's footprint in the box.
    if let Some(r) = slice.rect {
        let a = s([r[0][0], r[1][0]]);
        let b = s([r[0][1], r[1][1]]);
        painter.rect_stroke(
            Rect::from_two_pos(a, b),
            0.0,
            Stroke::new(1.0, vis.weak_text_color().gamma_multiply(0.5)),
            egui::StrokeKind::Middle,
        );
    }

    let mut shapes: Vec<Shape> = Vec::new();
    for layer in &slice.layers {
        match slice.mode {
            ProjectionMode::Shadow => {
                if !layer.shadow.is_empty() {
                    let mut mesh = Mesh::default();
                    let c = layer.color.gamma_multiply(0.12);
                    for t in &layer.shadow {
                        let base = mesh.vertices.len() as u32;
                        for p in t {
                            mesh.colored_vertex(s(*p), c);
                        }
                        mesh.add_triangle(base, base + 1, base + 2);
                    }
                    shapes.push(Shape::mesh(mesh));
                }
                for seg in &layer.outline {
                    shapes.push(Shape::line_segment(
                        seg.map(s),
                        Stroke::new(1.5, layer.color),
                    ));
                }
            }
            ProjectionMode::Contours => {
                let max = layer
                    .contours
                    .iter()
                    .fold(0.0f64, |m, (l, _)| m.max(l.abs()))
                    .max(1e-12);
                for (level, segs) in &layer.contours {
                    // Fainter the farther the level is from the plane.
                    let a = 0.85 - 0.6 * (level.abs() / max) as f32;
                    let stroke = Stroke::new(1.2, layer.color.gamma_multiply(a));
                    for seg in segs {
                        shapes.push(Shape::line_segment(seg.map(s), stroke));
                    }
                }
            }
            ProjectionMode::None => {}
        }
        // A region's cross-section (D-75).
        if !layer.fill.is_empty() {
            let mut mesh = Mesh::default();
            let c = layer.color.gamma_multiply(0.35);
            for t in &layer.fill {
                let base = mesh.vertices.len() as u32;
                for p in t {
                    mesh.colored_vertex(s(*p), c);
                }
                mesh.add_triangle(base, base + 1, base + 2);
            }
            shapes.push(Shape::mesh(mesh));
        }
        let stroke = Stroke::new(2.0, darker(layer.color));
        for seg in &layer.segments {
            shapes.push(Shape::line_segment(seg.map(s), stroke));
        }
        for p in &layer.points {
            shapes.push(Shape::circle_filled(s(*p), 4.0, darker(layer.color)));
        }
    }
    painter.extend(shapes);
    if slice.rect.is_none() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "the plane is outside the box",
            FontId::proportional(13.0),
            vis.weak_text_color(),
        );
    }
    if resp.has_focus() {
        let stroke = Stroke::new(2.0, vis.selection.stroke.color);
        painter.rect_stroke(rect.shrink(1.0), 0.0, stroke, egui::StrokeKind::Inside);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "2D slice view"));
    resp
}

/// Keyboard control of a focused 2D view (D-56): arrows pan, + / − zoom, Home fits the plane again.
fn keyboard(ui: &Ui, resp: &egui::Response, view: &mut View2d) {
    use egui::Key;
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    if !resp.has_focus() {
        return;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            resp.id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        );
    });
    let keys: Vec<Key> = ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key {
                    key, pressed: true, ..
                } => Some(*key),
                _ => None,
            })
            .collect()
    });
    // A press moves a tenth of the view.
    let step = 0.2 * view.half_height;
    for key in keys {
        match key {
            Key::ArrowLeft => view.center[0] -= step,
            Key::ArrowRight => view.center[0] += step,
            Key::ArrowUp => view.center[1] += step,
            Key::ArrowDown => view.center[1] -= step,
            Key::Plus | Key::Equals => view.half_height = (view.half_height * 0.8).max(1e-9),
            Key::Minus => view.half_height = (view.half_height / 0.8).min(1e12),
            Key::Home => view.fitted = false,
            _ => {}
        }
    }
}

/// Plane units per screen point of a view drawn in `rect`.
pub fn units_per_point(view: &View2d, rect: Rect) -> f64 {
    2.0 * view.half_height / f64::from(rect.height().max(1.0))
}

/// The plane point under a screen position.
pub fn plane_at(view: &View2d, rect: Rect, p: Pos2) -> [f64; 2] {
    to_plane(view, rect, units_per_point(view, rect), p)
}

/// The screen position of a plane point.
pub fn screen_at(view: &View2d, rect: Rect, p: [f64; 2]) -> Pos2 {
    to_screen(view, rect, units_per_point(view, rect), p)
}

fn to_screen(view: &View2d, rect: Rect, upp: f64, p: [f64; 2]) -> Pos2 {
    let c = rect.center();
    Pos2::new(
        c.x + ((p[0] - view.center[0]) / upp) as f32,
        c.y - ((p[1] - view.center[1]) / upp) as f32,
    )
}

fn to_plane(view: &View2d, rect: Rect, upp: f64, p: Pos2) -> [f64; 2] {
    let c = rect.center();
    [
        view.center[0] + f64::from(p.x - c.x) * upp,
        view.center[1] - f64::from(p.y - c.y) * upp,
    ]
}
