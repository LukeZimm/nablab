//! Inspector UI (REQ: UI-2): a card in the 3D view's top-left corner for the pinned surface point, and a small
//! readout next to the cursor while hovering a surface.

use eframe::egui::{self, Color32, Pos2, Rect, Ui, Vec2};

use crate::fields::Readout;
use crate::inspect::{Detail, Probe, short, short3};
use crate::learn::{PointTools, PointView};
use crate::scene::display_param;
use crate::state::Document;

/// What was clicked on the pinned-point card.
#[derive(Default)]
pub struct CardOutput {
    /// The close button.
    pub closed: bool,
    /// "Flow line from here" for the field of this row (D-84).
    pub flow: Option<u64>,
}

/// Draws the pinned-probe card with the point tools' toggles and results (D-41), and the vector fields' F, div F
/// and curl F at the point (D-84).
pub fn card(
    ui: &mut Ui,
    view: Rect,
    probe: &Probe,
    doc: &Document,
    tools: &mut PointTools,
    results: Option<&PointView>,
    fields: &[Readout],
) -> CardOutput {
    let (number, color) = doc
        .rows
        .iter()
        .position(|r| r.id == probe.row)
        .map_or((0, Color32::GRAY), |i| (i + 1, doc.rows[i].color));
    let mut out = CardOutput::default();
    egui::Area::new(ui.scope_id().with("inspector_card"))
        .fixed_pos(view.left_top() + Vec2::new(12.0, 12.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(300.0);
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 5.0, color);
                    // A point on an intersection names both rows (D-71).
                    let other = probe.meets.and_then(|m| {
                        let i = doc.rows.iter().position(|r| r.id == m)?;
                        Some((i + 1, doc.rows[i].color))
                    });
                    if let Some((m, mcolor)) = other {
                        ui.strong(format!("Expressions {number} and {m}"));
                        let (dot, _) =
                            ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 5.0, mcolor);
                    } else {
                        ui.strong(format!("Expression {number}"));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Unpin (Esc)").clicked() {
                            out.closed = true;
                        }
                    });
                });
                let [x, y, z] = probe.world;
                ui.label(format!(
                    "x = {}   y = {}   z = {}",
                    short(x),
                    short(y),
                    short(z)
                ));
                match &probe.detail {
                    Detail::Explicit { dep, partials } => {
                        let [a, b] = dep.others();
                        let d = dep.name();
                        ui.label(format!(
                            "∂{d}/∂{} = {}   ∂{d}/∂{} = {}",
                            a.name(),
                            short(partials[0]),
                            b.name(),
                            short(partials[1])
                        ));
                    }
                    Detail::Implicit { f, grad } => {
                        // Rounding noise of an exact pick shows as 0.
                        let g = grad.iter().map(|v| v * v).sum::<f64>().sqrt();
                        let f = if f.abs() <= 1e-9 * (1.0 + g) { 0.0 } else { *f };
                        ui.label(format!("F = {}", short(f)));
                        ui.label(format!("∇F = {}", short3(*grad)));
                    }
                    Detail::Parametric { params, uv } => {
                        ui.label(format!(
                            "{} = {}   {} = {}",
                            display_param(&params[0]),
                            short(uv[0]),
                            display_param(&params[1]),
                            short(uv[1])
                        ));
                    }
                }
                if let Some(n) = probe.normal {
                    ui.label(format!("normal {}", short3(n)));
                }
                ui.separator();
                let explicit = results.is_some_and(|r| r.explicit);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut tools.tangent_plane, "Tangent plane");
                    if explicit {
                        ui.checkbox(&mut tools.traces, "Traces");
                        ui.checkbox(&mut tools.gradient, "Gradient");
                        ui.checkbox(&mut tools.directional, "Directional derivative");
                    }
                });
                if explicit && tools.directional {
                    let mut deg = tools.angle.to_degrees().rem_euclid(360.0);
                    let slider = egui::Slider::new(&mut deg, 0.0..=360.0)
                        .text("direction (°)")
                        .step_by(1.0);
                    if ui
                        .add(slider)
                        .on_hover_text("Or drag the orange arrow's tip")
                        .changed()
                    {
                        tools.angle = deg.to_radians();
                    }
                }
                if let Some(r) = results {
                    for line in &r.lines {
                        ui.label(egui::RichText::new(line).small());
                    }
                }
                for f in fields {
                    ui.separator();
                    ui.horizontal(|ui| {
                        let (dot, _) =
                            ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 5.0, f.color);
                        ui.strong(format!("{} (expression {})", f.name, f.number));
                    });
                    let n = &f.name;
                    ui.label(format!("{n} = {}", short3(f.f)));
                    ui.label(format!("div {n} = {}", short(f.div)));
                    ui.label(format!("curl {n} = {}", short3(f.curl)));
                    if ui
                        .button("Flow line from here")
                        .on_hover_text("Draw the path a particle would follow through this point")
                        .clicked()
                    {
                        out.flow = Some(f.row);
                    }
                }
                if !fields.is_empty() {
                    ui.checkbox(&mut tools.field_arrows, "Show the arrows at this point")
                        .on_hover_text("F in its colour for |F|, curl F in purple");
                }
            });
        });
    out
}

/// The pinned point's marker: an amber dot with a dark outline, drawn over the scene (and over intersection
/// curves) so it is always easy to find.
pub fn pinned_marker(painter: &egui::Painter, at: Pos2) {
    painter.circle_filled(at, 6.0, Color32::from_rgb(0xff, 0xb0, 0x00));
    painter.circle_stroke(at, 6.0, egui::Stroke::new(2.0, Color32::from_gray(20)));
}

/// The readout next to the cursor while hovering a surface.
pub fn hover_tip(ui: &Ui, view: Rect, at: Pos2, probe: &Probe) {
    hover_text(ui, view, at, &short3(probe.world));
}

/// A small readout next to the cursor.
pub fn hover_text(ui: &Ui, view: Rect, at: Pos2, text: &str) {
    let text = text.to_owned();
    let painter = ui.painter_at(view);
    let font = egui::FontId::proportional(12.0);
    let galley = painter.layout_no_wrap(text, font, ui.visuals().text_color());
    // Under a finger (D-94) the readout goes above it, where it can be seen.
    let offset = if ui.input(|i| i.any_touches()) {
        Vec2::new(-0.5 * galley.size().x, -48.0)
    } else {
        Vec2::new(14.0, 14.0)
    };
    let pos = view.min + (at - Pos2::ZERO) + offset;
    let r = Rect::from_min_size(pos, galley.size()).expand(4.0);
    painter.rect_filled(r, 4.0, ui.visuals().window_fill().gamma_multiply(0.95));
    painter.rect_stroke(
        r,
        4.0,
        ui.visuals().window_stroke(),
        egui::StrokeKind::Inside,
    );
    painter.galley(pos, galley, ui.visuals().text_color());
}
