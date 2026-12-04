//! Expression list (REQ: UI-5, D-31): one row per expression with a colour swatch (click = show/hide,
//! right-click = colour), typeset math unless being edited, live errors and a short "what is this" note.
//!
//! Keyboard: Enter adds a row below; ↑/↓ move between rows; Backspace in an empty row deletes it; Esc stops editing.

use std::collections::HashMap;

use eframe::egui::{self, Color32, Id, Key, RichText, Sense, Stroke, Ui, Vec2};
use nablab_math::{statement_to_latex, statement_to_text};

use crate::jobs::MeshJobs;
use crate::mathview::MathLabel;
use crate::scene;
use crate::state::{Analysis, Document, Shading, plot_kind};

/// Transient UI state of the list (not saved).
#[derive(Clone, Debug, Default)]
pub struct ListState {
    /// Row being edited as plain text.
    pub editing: Option<u64>,
    /// Row whose text field should grab keyboard focus this frame.
    pub focus: Option<u64>,
    /// A row whose field just lost focus to a click elsewhere, with the frame number: a toolbar click (which takes
    /// focus first) still inserts into it.
    pub last_edited: Option<(u64, u64)>,
    /// A selection to put into a row's text field once it has focus (egui collapses selections in fields that are
    /// still gaining focus), with the number of focused frames left to apply it.
    pub pending_selection: Option<(u64, egui::text::CCursorRange, u8)>,
}

impl ListState {
    pub fn edit(&mut self, id: u64) {
        self.editing = Some(id);
        self.focus = Some(id);
    }
}

pub fn text_edit_id(row: u64) -> Id {
    Id::unique(("expr_text", row))
}

enum Action {
    InsertAfter(usize),
    Remove(u64, usize),
    Move(usize, isize),
}

/// `notes`: extra text per row from the inspector (point membership, line intersections).
pub fn show(
    ui: &mut Ui,
    doc: &mut Document,
    st: &mut ListState,
    jobs: &MeshJobs,
    notes: &HashMap<u64, String>,
) {
    ui.horizontal(|ui| {
        ui.strong("Expressions");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button("+")
                .on_hover_text("Add an expression (or press Enter in a row)")
                .clicked()
            {
                let id = doc.push_row("");
                st.edit(id);
            }
        });
    });
    crate::ui::toolbar::show(ui, doc, st);
    ui.separator();

    let mut action = None;
    let n = doc.rows.len();
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for i in 0..n {
                if let Some(a) = row_ui(ui, doc, st, jobs, notes, i) {
                    action = Some(a);
                }
                ui.separator();
            }
            // Clicking the empty space below the list starts a new row (Desmos-like).
            let rest = ui.available_size().max(Vec2::new(0.0, 40.0));
            let (_, resp) = ui.allocate_exact_size(rest, Sense::click());
            if resp.clicked() {
                match doc.rows.last() {
                    Some(last) if last.text.trim().is_empty() => st.edit(last.id),
                    _ => {
                        let id = doc.push_row("");
                        st.edit(id);
                    }
                }
            }
        });

    match action {
        Some(Action::InsertAfter(i)) => {
            let id = doc.insert_row(i + 1, "");
            st.edit(id);
        }
        Some(Action::Remove(id, i)) => {
            doc.remove_row(id);
            let prev = doc.rows[i.saturating_sub(1).min(doc.rows.len() - 1)].id;
            st.edit(prev);
        }
        Some(Action::Move(i, d)) => {
            let j = i as isize + d;
            if j >= 0 && (j as usize) < doc.rows.len() {
                st.edit(doc.rows[j as usize].id);
            }
        }
        None => {}
    }
}

fn swatch(ui: &mut Ui, color: Color32, visible: bool, index: usize) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let c = rect.center();
    if visible {
        ui.painter().circle_filled(c, 8.0, color);
    } else {
        ui.painter().circle_stroke(c, 7.0, Stroke::new(2.0, color));
    }
    if resp.hovered() {
        ui.painter()
            .circle_stroke(c, 10.0, Stroke::new(1.0, ui.visuals().weak_text_color()));
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::CheckBox,
            true,
            visible,
            format!("Show expression {}", index + 1),
        )
    });
    resp.on_hover_text("Click to show/hide · right-click to change colour")
}

/// The row's learning tools (REQ: D-41, row menu).
fn tools_menu(ui: &mut Ui, tools: &mut crate::learn::RowTools, candidates: &[(u64, usize)]) {
    ui.separator();
    ui.label("Learning tools");
    ui.checkbox(&mut tools.contours, "Level curves below")
        .on_hover_text("Contour lines of the surface drawn on the box floor");
    ui.checkbox(&mut tools.gradient_field, "Gradient field")
        .on_hover_text("Arrows of ∇f on the box floor, pointing uphill");
    ui.checkbox(&mut tools.critical_points, "Critical points")
        .on_hover_text("Where ∇f = 0, classified by the second-derivative test");
    let label = |c: Option<u64>| match c.and_then(|c| candidates.iter().find(|(id, _)| *id == c)) {
        Some((_, i)) => format!("on expression {}", i + 1),
        None => "none".to_owned(),
    };
    egui::ComboBox::new("constraint", "Constrained extrema")
        .selected_text(label(tools.constraint))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut tools.constraint, None, "none");
            for (id, _) in candidates {
                ui.selectable_value(&mut tools.constraint, Some(*id), label(Some(*id)));
            }
        })
        .response
        .on_hover_text("Lagrange multipliers: extrema of this surface along another row's curve");
}

fn row_ui(
    ui: &mut Ui,
    doc: &mut Document,
    st: &mut ListState,
    jobs: &MeshJobs,
    notes: &HashMap<u64, String>,
    i: usize,
) -> Option<Action> {
    let mut action = None;
    // Learning tools apply to explicit surfaces (D-41); the constraint list needs the whole document.
    let explicit = doc.rows[i]
        .analysis()
        .plot()
        .and_then(crate::learn::Graph::of)
        .is_some();
    let candidates = if explicit {
        crate::learn::constraint_candidates(doc, doc.rows[i].id)
    } else {
        Vec::new()
    };
    let row = &mut doc.rows[i];
    let id = row.id;
    let editing = st.editing == Some(id);

    ui.horizontal(|ui| {
        ui.weak(format!("{}", i + 1));
        let sw = swatch(ui, row.color, row.visible, i);
        if sw.clicked() {
            row.visible = !row.visible;
        }
        egui::Popup::context_menu(&sw)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.label("Colour");
                egui::color_picker::color_picker_color32(
                    ui,
                    &mut row.color,
                    egui::color_picker::Alpha::Opaque,
                );
                ui.separator();
                ui.add(egui::Slider::new(&mut row.opacity, 0.1..=1.0).text("Opacity"));
                ui.checkbox(&mut row.show_lines, "Mesh lines");
                ui.horizontal(|ui| {
                    ui.label("Shading:");
                    ui.radio_value(&mut row.shading, Shading::Auto, "Default");
                    ui.radio_value(&mut row.shading, Shading::Flat, "Flat");
                    ui.radio_value(&mut row.shading, Shading::Lit, "Lit");
                });
                if explicit {
                    tools_menu(ui, &mut row.tools, &candidates);
                }
                // Copy the expression (REQ: IN-7, D-17).
                if let Analysis::Parsed { statement, .. } = row.analysis() {
                    let latex = statement_to_latex(statement);
                    let text = statement_to_text(statement);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Copy as LaTeX").on_hover_text(&latex).clicked() {
                            ui.ctx().copy_text(latex);
                            ui.close();
                        }
                        if ui.button("Copy as text").on_hover_text(&text).clicked() {
                            ui.ctx().copy_text(text);
                            ui.close();
                        }
                    });
                }
            });

        // Delete button pinned right; the expression takes the remaining width (never more, so the panel
        // doesn't grow).
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button("×")
                .on_hover_text("Delete expression")
                .clicked()
            {
                action = Some(Action::Remove(id, i));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if editing {
                    if let Some((pid, range, _)) = st.pending_selection
                        && pid == id
                    {
                        let mut state =
                            egui::text_edit::TextEditState::load(ui.ctx(), text_edit_id(id))
                                .unwrap_or_default();
                        state.cursor.set_char_range(Some(range));
                        state.store(ui.ctx(), text_edit_id(id));
                    }
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut row.text)
                            .id(text_edit_id(id))
                            .font(egui::TextStyle::Monospace)
                            .hint_text("e.g. x^2 + y^2 + z^2 = 1")
                            .desired_width(f32::INFINITY),
                    );
                    if st.focus == Some(id) {
                        resp.request_focus();
                        st.focus = None;
                    }
                    if let Some((pid, range, left)) = st.pending_selection
                        && pid == id
                        && resp.has_focus()
                    {
                        st.pending_selection = (left > 1).then_some((pid, range, left - 1));
                    }
                    if resp.has_focus() {
                        let (up, down, backspace, escape) = ui.input(|inp| {
                            (
                                inp.key_pressed(Key::ArrowUp),
                                inp.key_pressed(Key::ArrowDown),
                                inp.key_pressed(Key::Backspace),
                                inp.key_pressed(Key::Escape),
                            )
                        });
                        if up {
                            action = Some(Action::Move(i, -1));
                        } else if down {
                            action = Some(Action::Move(i, 1));
                        } else if backspace && row.text.is_empty() && resp_was_empty(ui, id) {
                            action = Some(Action::Remove(id, i));
                        } else if escape {
                            resp.surrender_focus();
                        }
                    }
                    remember_empty(ui, id, row.text.is_empty());
                    if resp.lost_focus() {
                        if ui.input(|inp| inp.key_pressed(Key::Enter)) {
                            action = Some(Action::InsertAfter(i));
                        } else if st.editing == Some(id) && action.is_none() {
                            st.editing = None;
                            if !ui.input(|inp| inp.key_pressed(Key::Escape)) {
                                st.last_edited = Some((id, ui.ctx().cumulative_frame_nr()));
                            }
                        }
                    }
                } else {
                    let clicked = match row.analysis() {
                        Analysis::Parsed {
                            display, statement, ..
                        } => {
                            let text = statement_to_text(statement);
                            // Long expressions scroll sideways instead of widening the panel.
                            egui::ScrollArea::horizontal()
                                .id_salt(("row_math", id))
                                .show(ui, |ui| {
                                    let resp = ui.add(
                                        MathLabel::new(display).size(19.0).sense(Sense::click()),
                                    );
                                    resp.widget_info(|| {
                                        egui::WidgetInfo::labeled(egui::Role::Label, true, &text)
                                    });
                                    resp.on_hover_cursor(egui::CursorIcon::Text).clicked()
                                })
                                .inner
                        }
                        Analysis::Empty => ui
                            .add(
                                egui::Label::new(RichText::new("Type an expression").weak())
                                    .sense(Sense::click()),
                            )
                            .clicked(),
                        Analysis::ParseError(_) => ui
                            .add(
                                egui::Label::new(RichText::new(&row.text).monospace())
                                    .sense(Sense::click()),
                            )
                            .clicked(),
                    };
                    if clicked {
                        st.edit(id);
                    }
                }
            });
        });
    });

    // Status lines: error, or what the row draws; parameter bounds; live preview while editing.
    let view_box = doc.view_box;
    let row = &mut doc.rows[i];
    let color = row.color;
    let error = row.analysis().error();
    let plot = row.analysis().plot().cloned();
    let display = match row.analysis() {
        Analysis::Parsed { display, .. } if editing => Some(display.clone()),
        _ => None,
    };
    let expanded = match row.analysis() {
        Analysis::Parsed { expanded, .. } => expanded.clone(),
        _ => None,
    };
    ui.horizontal(|ui| {
        ui.add_space(44.0);
        ui.vertical(|ui| {
            if let Some(err) = error {
                ui.label(
                    RichText::new(format!("⚠ {err}"))
                        .small()
                        .color(ui.visuals().error_fg_color),
                );
            } else if let Some(p) = &plot {
                let (text, warn) = match scene::resolve_ranges(p, &row.bounds, &view_box) {
                    Err(e) => (format!("⚠ {e}"), true),
                    Ok(_) => {
                        let (text, warn) = status_text(p, jobs, id);
                        match notes.get(&id) {
                            Some(n) => (format!("{text} · {n}"), warn),
                            None => (text, warn),
                        }
                    }
                };
                let c = if warn {
                    ui.visuals().error_fg_color
                } else {
                    color.gamma_multiply(0.9)
                };
                ui.label(RichText::new(text).small().color(c));
                if scene::has_editable_bounds(p) {
                    bounds_editor(ui, id, p, &mut row.bounds);
                }
                if let nablab_math::Plot::Slice { normal, offset } = p {
                    slice_controls(ui, id, *normal, *offset, &view_box, row);
                }
            }
            if let Some(display) = &display {
                ui.add(MathLabel::new(display).size(14.0));
            }
            if let Some(result) = &expanded {
                // The derivative worked out (D-08).
                let text = result.to_string();
                ui.add(MathLabel::new(result).size(15.0)).widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Label, true, format!("result {text}"))
                });
            }
        });
    });
    action
}

/// Under a slice row: the plane's offset slider and the projection mode (D-10).
fn slice_controls(
    ui: &mut Ui,
    id: u64,
    normal: [f64; 3],
    offset: f64,
    view_box: &crate::ranges::ViewBox,
    row: &mut crate::state::ExprRow,
) {
    use crate::state::ProjectionMode;
    let Some(plane) = nablab_mesh::Plane::new(normal, offset) else {
        return;
    };
    if let Some([lo, hi]) = crate::slicing::offset_range(plane.normal, view_box) {
        ui.horizontal(|ui| {
            let mut value = plane.offset + row.slice_shift;
            let range = lo.min(value)..=hi.max(value);
            let slider = egui::Slider::new(&mut value, range)
                .clamping(egui::SliderClamping::Never)
                .smallest_positive(1e-6)
                .text("offset");
            if ui.add(slider).changed() {
                row.slice_shift = value - plane.offset;
            }
            if row.slice_shift != 0.0
                && ui
                    .small_button("↺")
                    .on_hover_text("Back to the typed plane")
                    .clicked()
            {
                row.slice_shift = 0.0;
            }
        });
    }
    ui.horizontal(|ui| {
        ui.push_id(("projection", id), |ui| {
            for (mode, name) in [
                (ProjectionMode::None, "slice"),
                (ProjectionMode::Shadow, "shadow"),
                (ProjectionMode::Contours, "contours"),
            ] {
                ui.selectable_value(&mut row.projection, mode, RichText::new(name).small());
            }
        });
    });
}

/// `[0] ≤ t ≤ [1]` fields under a parametric row (Desmos-style). Empty fields mean the default bound, shown as
/// the hint; any constant expression is accepted (`2pi`, `-sqrt(2)`).
fn bounds_editor(ui: &mut Ui, id: u64, plot: &nablab_math::Plot, bounds: &mut [[String; 2]; 2]) {
    use nablab_math::Plot;
    let params: Vec<(&str, nablab_math::classify::Range)> = match plot {
        Plot::ParametricCurve { param, range, .. } => vec![(param.as_str(), *range)],
        Plot::ParametricSurface { params, ranges, .. } => vec![
            (params[0].as_str(), ranges[0]),
            (params[1].as_str(), ranges[1]),
        ],
        _ => return,
    };
    for (i, (name, (lo, hi))) in params.into_iter().enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let hint =
                |v: Option<f64>| v.map_or_else(String::new, crate::views::viewport3d::format_limit);
            for (end, default) in [(0, lo), (1, hi)] {
                if end == 1 {
                    ui.label(RichText::new(format!("≤ {} ≤", scene::display_param(name))).small());
                }
                let text = &mut bounds[i][end];
                let bad = !text.trim().is_empty()
                    && crate::views::viewport3d::parse_limit(text).is_none();
                let mut edit = egui::TextEdit::singleline(text)
                    .id(Id::unique(("bound", id, i, end)))
                    .desired_width(48.0)
                    .font(egui::TextStyle::Small)
                    .hint_text(hint(default));
                if bad {
                    edit = edit.text_color(ui.visuals().error_fg_color);
                }
                ui.add(edit);
            }
        });
    }
}

/// Backspace deletes a row only if it was already empty before the key press (so deleting the last character
/// doesn't also delete the row).
fn resp_was_empty(ui: &Ui, id: u64) -> bool {
    ui.data(|d| {
        d.get_temp::<bool>(Id::unique(("expr_was_empty", id)))
            .unwrap_or(false)
    })
}

fn remember_empty(ui: &Ui, id: u64, empty: bool) {
    ui.data_mut(|d| d.insert_temp(Id::unique(("expr_was_empty", id)), empty));
}

/// The line under a row: what it draws plus mesh notes. The flag marks a warning (shown like an error).
pub fn status_text(p: &nablab_math::Plot, jobs: &MeshJobs, id: u64) -> (String, bool) {
    use nablab_math::Plot;
    use nablab_mesh::EmptyReason;
    let kind = plot_kind(p);
    let note = match p {
        Plot::Explicit { .. }
        | Plot::Implicit { .. }
        | Plot::ParametricCurve { .. }
        | Plot::ParametricSurface { .. } => match jobs.ready(id) {
            Some(r) if !jobs.busy(id) => match r.mesh.empty {
                Some(EmptyReason::NoRealValues) => Some("no real values in view"),
                Some(EmptyReason::OutsideView) if matches!(p, Plot::Implicit { .. }) => {
                    Some("no solutions in view")
                }
                Some(EmptyReason::OutsideView) => Some("outside the visible range"),
                Some(EmptyReason::NoSolutions) => {
                    return (
                        "⚠ never true for real x, y, z: nothing to plot".to_owned(),
                        true,
                    );
                }
                Some(EmptyReason::NoSurface) => {
                    Some("no surface to draw (solutions are only points or curves)")
                }
                None if r.mesh.stats.budget_hit => Some("very detailed: shown simplified"),
                None => None,
            },
            None if jobs.busy(id) => Some("meshing…"),
            _ => None,
        },
        Plot::Point(_) => None,
        Plot::Line { .. } => None,
        Plot::Slice { .. } => None,
        Plot::Value(_) => None,
    };
    let text = match note {
        Some(n) => format!("{kind} · {n}"),
        None => kind,
    };
    (text, false)
}
