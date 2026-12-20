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
    /// A parameter slider is being dragged this frame (D-60).
    pub sliding: bool,
    /// The math keypad is up (D-94): its f(x) page has the toolbar's buttons, so the toolbar row is left out.
    pub keypad: bool,
    /// Where the edited row's text field was drawn last (row id, rect): whether a press landed on it, found without
    /// `Context::read_response`, which runs egui's click-elsewhere check early and ends the edit (D-101).
    pub field_rect: Option<(u64, egui::Rect)>,
    /// The focused text field, to scroll into sight once the rows are laid out (D-101).
    reveal: Option<egui::Rect>,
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
    /// A new integral row over this region text, after row `usize` (D-80).
    Integrate(usize, String),
    /// A new line integral row along this curve text, after row `usize` (D-86).
    IntegrateAlong(usize, String),
    /// A new surface integral row across this surface text, after row `usize` (D-89).
    IntegrateAcross(usize, String),
    Remove(u64, usize),
    Move(usize, isize),
    /// Add sliders for these names below the row (D-57); `then_new_row`: Enter was pressed.
    AddSliders(u64, Vec<String>, bool),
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
            if ui
                .button("∬ Integrate")
                .on_hover_text(
                    "Add an integral over a region: integrate f over x^2 + y^2 <= 4 (or right-click a \
                     region's dot: Integrate over this region)",
                )
                .clicked()
            {
                crate::ui::toolbar::new_integral(ui.ctx(), doc, st, None, "over", "");
            }
        });
    });
    if !st.keypad {
        crate::ui::toolbar::show(ui, doc, st);
    }
    ui.separator();
    st.sliding = false;

    let mut action = None;
    let n = doc.rows.len();
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        // Never taller than its panel: on a phone with its keyboard up the list can be short, and egui's default
        // minimum (64 points) ran past the panel's bottom edge, out of sight.
        .min_scrolled_height(0.0)
        .show(ui, |ui| {
            for i in 0..n {
                // A click anywhere in the row that no control takes opens its editor (D-77, D-91): a click area
                // behind the row, sized from the last frame (added first, so the row's own controls win).
                let id = doc.rows[i].id;
                let key = Id::unique(("row_rect", id));
                let behind = ui
                    .data(|d| d.get_temp::<egui::Rect>(key))
                    .map(|r| ui.interact(r, Id::unique(("row_behind", id)), Sense::click()));
                let drawn = ui.scope(|ui| {
                    // Plain text in the row doesn't take clicks (no text selection), so they reach the click area.
                    ui.style_mut().interaction.selectable_labels = false;
                    row_ui(ui, doc, st, jobs, notes, i)
                });
                let r = drawn.response.rect;
                let full = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), r.y_range());
                ui.data_mut(|d| d.insert_temp(key, full));
                crate::mobile::note(format!("row {}", i + 1), full);
                if let Some(b) = behind
                    && b.on_hover_cursor(egui::CursorIcon::Text).clicked()
                    && st.editing != Some(id)
                {
                    st.edit(id);
                }
                if let Some(a) = drawn.inner {
                    action = Some(a);
                }
                ui.separator();
            }
            // Scrolled from here, not from the row (a request from inside the row's own sideways scroll area made the
            // list bounce), and to the middle once its middle is out of sight: in a list too short for the field and
            // egui's spacing around it, scrolling just far enough uncovered one edge by covering the other, for ever.
            if let Some(r) = st.reveal.take()
                && !ui.clip_rect().contains(r.center())
            {
                ui.scroll_to_rect(r, Some(egui::Align::Center));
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
        Some(Action::Integrate(i, region)) => {
            crate::ui::toolbar::new_integral(ui.ctx(), doc, st, Some(i), "over", &region);
        }
        Some(Action::IntegrateAlong(i, curve)) => {
            crate::ui::toolbar::new_integral(ui.ctx(), doc, st, Some(i), "along", &curve);
        }
        Some(Action::IntegrateAcross(i, surface)) => {
            crate::ui::toolbar::new_integral(ui.ctx(), doc, st, Some(i), "across", &surface);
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
        Some(Action::AddSliders(id, names, then_new_row)) => {
            let added = doc.add_sliders(id, &names);
            if then_new_row {
                let last = added.last().copied().unwrap_or(id);
                if let Some(i) = doc.index_of(last) {
                    let new = doc.insert_row(i + 1, "");
                    st.edit(new);
                }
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
    resp.on_hover_text("Click to show/hide · right-click (or Shift+F10) for colour and tools")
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

/// A vector field's settings (D-83, D-84): arrow density, arrows only on slices, and its flow lines. (The colour
/// above is the flow lines'.)
fn field_menu(ui: &mut Ui, field: &mut crate::fields::FieldOptions) {
    ui.add(
        egui::Slider::new(&mut field.density, crate::fields::DENSITY_RANGE).text("Arrows per side"),
    )
    .on_hover_text("How many arrows across the box");
    ui.checkbox(&mut field.only_on_slices, "Only on slices")
        .on_hover_text("Arrows only on the slice planes (add a row like: slice z = 0)");
    ui.add_enabled_ui(!field.flows.is_empty(), |ui| {
        if ui
            .button(format!("Clear flow lines ({})", field.flows.len()))
            .on_hover_text("Start flow lines from a pinned point's card")
            .clicked()
        {
            field.flows.clear();
        }
    });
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
    let explicit = matches!(
        doc.rows[i].analysis().plot(),
        Some(nablab_math::Plot::Explicit { .. })
    );
    let candidates = if explicit {
        crate::learn::constraint_candidates(doc, doc.rows[i].id)
    } else {
        Vec::new()
    };
    let view_box = doc.view_box;
    let row = &mut doc.rows[i];
    let id = row.id;
    let editing = st.editing == Some(id);

    ui.horizontal(|ui| {
        ui.weak(format!("{}", i + 1));
        let sw = swatch(ui, row.color, row.visible, i);
        if sw.clicked() {
            row.visible = !row.visible;
        }
        // Right-click, or Shift+F10 / the Menu key on the focused dot (D-56).
        let keyboard = sw.has_focus()
            && ui.input(|i| {
                i.events.iter().any(|e| {
                    matches!(e, egui::Event::Key { key: Key::Menu, pressed: true, .. })
                        || matches!(e, egui::Event::Key { key: Key::F10, pressed: true, modifiers, .. } if modifiers.shift)
                })
            });
        let open = if sw.secondary_clicked() || keyboard {
            Some(egui::SetOpenCommand::Bool(true))
        } else if sw.clicked() {
            Some(egui::SetOpenCommand::Bool(false))
        } else {
            None
        };
        egui::Popup::menu(&sw)
            .open_memory(open)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.label("Colour");
                egui::color_picker::color_picker_color32(
                    ui,
                    &mut row.color,
                    egui::color_picker::Alpha::Opaque,
                );
                ui.separator();
                if matches!(row.analysis().plot(), Some(nablab_math::Plot::VectorField { .. })) {
                    field_menu(ui, &mut row.field);
                } else {
                    ui.add(egui::Slider::new(&mut row.opacity, 0.1..=1.0).text("Opacity"));
                    ui.checkbox(&mut row.show_lines, "Mesh lines");
                    ui.horizontal(|ui| {
                        ui.label("Shading:");
                        ui.radio_value(&mut row.shading, Shading::Auto, "Default");
                        ui.radio_value(&mut row.shading, Shading::Flat, "Flat");
                        ui.radio_value(&mut row.shading, Shading::Lit, "Lit");
                    });
                }
                if explicit {
                    tools_menu(ui, &mut row.tools, &candidates);
                }
                // Curves typed as a tuple (polar forms have no tuple to copy).
                let tuple = matches!(
                    row.analysis().statement(),
                    Some(nablab_math::Statement::Relations(cs))
                        if cs.len() == 1 && !cs[0].is_relation() && matches!(cs[0].first, nablab_math::Expr::Tuple(_))
                );
                if let Some(nablab_math::Plot::ParametricCurve { param, .. }) = row.analysis().plot()
                    && tuple
                {
                    let param = param.clone();
                    ui.separator();
                    if ui
                        .button("∫ Integrate along this curve")
                        .on_hover_text(
                            "Adds a row: integrate 1 along this curve (type a function or a field in place of 1)",
                        )
                        .clicked()
                    {
                        let bound = |k: usize, default: &str| {
                            let b = row.bounds[0][k].trim();
                            if b.is_empty() { default.to_owned() } else { b.to_owned() }
                        };
                        let curve = format!(
                            "{}, {} <= {param} <= {}",
                            row.text.trim(),
                            bound(0, "0"),
                            bound(1, "1")
                        );
                        action = Some(Action::IntegrateAlong(i, curve));
                        ui.close();
                    }
                }
                // Surfaces typed as a tuple, and graphs without restrictions (D-89).
                let plot = row.analysis().plot().cloned();
                let surface = match &plot {
                    Some(nablab_math::Plot::ParametricSurface { params, .. }) if tuple => {
                        let bound = |r: usize, k: usize, default: &str| {
                            let b = row.bounds[r][k].trim();
                            if b.is_empty() { default.to_owned() } else { b.to_owned() }
                        };
                        Some(format!(
                            "{}, {} <= {} <= {}, {} <= {} <= {}",
                            row.text.trim(),
                            bound(0, 0, "0"),
                            params[0],
                            bound(0, 1, "1"),
                            bound(1, 0, "0"),
                            params[1],
                            bound(1, 1, "1")
                        ))
                    }
                    Some(nablab_math::Plot::Explicit { dep, expr }) if !row.text.contains('{') => {
                        let r = view_box.as_array();
                        let [a, b] = dep.others();
                        let n = |v: f64| crate::state::format_value(v);
                        // A definition `f(x, y) = …` is copied as the graph `z = …` it draws.
                        let graph = match row.analysis().statement() {
                            Some(s) if nablab_math::defs::definition(s).is_some() => {
                                format!("{} = {}", dep.name(), nablab_math::print::to_text(expr))
                            }
                            _ => row.text.trim().to_owned(),
                        };
                        Some(format!(
                            "{} over {} <= {} <= {}, {} <= {} <= {}",
                            graph,
                            n(r[a as usize][0]),
                            a.name(),
                            n(r[a as usize][1]),
                            n(r[b as usize][0]),
                            b.name(),
                            n(r[b as usize][1])
                        ))
                    }
                    _ => None,
                };
                if let Some(surface) = surface {
                    ui.separator();
                    if ui
                        .button("∬ Integrate across this surface")
                        .on_hover_text(
                            "Adds a row: integrate 1 across this surface (type a function, or a field for its flux, in place of 1)",
                        )
                        .clicked()
                    {
                        action = Some(Action::IntegrateAcross(i, surface));
                        ui.close();
                    }
                }
                if matches!(row.analysis().plot(), Some(nablab_math::Plot::Region { .. })) {
                    ui.separator();
                    if ui
                        .button("∬ Integrate over this region")
                        .on_hover_text("Adds a row: integrate 1 over this region (type the function in place of 1)")
                        .clicked()
                    {
                        action = Some(Action::Integrate(i, row.text.trim().to_owned()));
                        ui.close();
                    }
                    if ui
                        .button("∯ Integrate across its boundary")
                        .on_hover_text(
                            "Adds a row: integrate 1 across the region's whole surface, outward (type a field in place of 1 for the flux out of it)",
                        )
                        .clicked()
                    {
                        action = Some(Action::IntegrateAcross(i, format!("boundary of {}", row.text.trim())));
                        ui.close();
                    }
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
                    st.field_rect = Some((id, resp.rect));
                    // egui only reports the text cursor of a field in sight. Without it the browser drops its hidden
                    // text field, closing the phone keyboard; the page grows, the field comes into sight, the keyboard
                    // opens, the page shrinks and the field is out of sight again: a loop (D-101). So the field is
                    // scrolled into sight, and reported meanwhile. (egui's own test is on a rect a little inside the
                    // field's, so the check is on what egui reported, not on sight.)
                    if resp.has_focus() {
                        st.reveal = Some(resp.rect);
                        let seen = ui.clip_rect();
                        let window_focused = ui.input(|i| i.focused);
                        ui.output_mut(|o| {
                            if !window_focused {
                                return;
                            }
                            o.ime.get_or_insert(egui::output::IMEOutput {
                                purpose: egui::IMEPurpose::Normal,
                                rect: seen,
                                cursor_rect: egui::Rect::from_center_size(seen.center(), egui::vec2(1.0, 16.0)),
                                should_interrupt_composition: false,
                            });
                        });
                    }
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
                        // Stray spaces at either end are dropped when editing ends (D-77).
                        let trimmed = row.text.trim();
                        if trimmed.len() != row.text.len() {
                            row.text = trimmed.to_owned();
                        }
                        if ui.input(|inp| inp.key_pressed(Key::Enter)) {
                            // Enter also makes sliders for every undefined name (D-57).
                            let undefined = row.analysis().undefined();
                            action = Some(if undefined.is_empty() {
                                Action::InsertAfter(i)
                            } else {
                                Action::AddSliders(id, undefined, true)
                            });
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
                            let value = integral_value(jobs, id, statement);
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
                                    // An integral's value follows it (D-80).
                                    if let Some((v, fresh)) = value {
                                        let t = RichText::new(format!("= {v}")).size(17.0);
                                        ui.add(egui::Label::new(if fresh { t } else { t.weak() }));
                                    }
                                    // A line integral's curve follows its value (D-87).
                                    if let nablab_math::Statement::LineIntegral { path, .. } = &**statement {
                                        ui.add_space(6.0);
                                        ui.add(MathLabel::new(&crate::mathview::curve_node(path)).size(15.0));
                                    }
                                    // A surface integral's surface follows its value (D-89).
                                    if let nablab_math::Statement::SurfaceIntegral { surface, .. } = &**statement {
                                        ui.add_space(6.0);
                                        ui.add(MathLabel::new(&crate::mathview::surface_node(surface)).size(15.0));
                                    }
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
                    // The empty rest of the line (up to the × button) also opens the editor (D-77).
                    let rest = ui.allocate_response(
                        egui::vec2(ui.available_width().max(0.0), ui.min_rect().height()),
                        Sense::click(),
                    );
                    rest.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, "Edit expression")
                    });
                    let rest = rest.on_hover_cursor(egui::CursorIcon::Text);
                    if clicked || rest.clicked() {
                        st.edit(id);
                    }
                }
            });
        });
    });

    // Status lines: error, or what the row draws; parameter bounds; live preview while editing.
    let view_box = doc.view_box;
    let high_contrast = doc.display.high_contrast;
    let row = &mut doc.rows[i];
    // Status text in the row's colour, or plain text colour in high contrast (D-56).
    let color = if high_contrast {
        ui.visuals().text_color()
    } else {
        row.color.gamma_multiply(0.9)
    };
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
    let undefined = row.analysis().undefined();
    let def = row.analysis().def().cloned();
    let slider = row.slider_value();
    ui.horizontal(|ui| {
        ui.add_space(44.0);
        ui.vertical(|ui| {
            if let Some((name, value)) = slider {
                slider_controls(ui, st, id, &name, value, row);
            }
            if let Some(err) = error {
                ui.label(
                    RichText::new(format!("⚠ {err}"))
                        .small()
                        .color(ui.visuals().error_fg_color),
                );
                if !undefined.is_empty()
                    && let Some(names) = add_slider_buttons(ui, id, &undefined)
                {
                    action = Some(Action::AddSliders(id, names, false));
                }
            } else if let Some(d) = def.as_ref().filter(|_| plot.is_none()) {
                // A definition that draws nothing: say what it is (a slider row shows its slider instead).
                let note = match &d.status {
                    Some(nablab_math::defs::DefStatus::Value(v)) if !d.slider => {
                        Some(format!("= {}", crate::state::format_value(*v)))
                    }
                    Some(nablab_math::defs::DefStatus::Function { .. }) => {
                        Some(format!("function {}", scene::display_name(&d.name)))
                    }
                    _ => None,
                };
                if let Some(note) = note {
                    ui.label(RichText::new(note).small().color(color));
                }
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
                    color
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

/// "add slider: a b all" under a row that uses undefined names (D-57). Returns the names to add.
fn add_slider_buttons(ui: &mut Ui, id: u64, names: &[String]) -> Option<Vec<String>> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.push_id(("add_slider", id), |ui| {
            ui.label(RichText::new("add slider:").small());
            for n in names {
                if ui
                    .small_button(scene::display_name(n))
                    .on_hover_text(format!(
                        "Add a row {} = 1 with a slider",
                        scene::display_name(n)
                    ))
                    .clicked()
                {
                    out = Some(vec![n.clone()]);
                }
            }
            if names.len() > 1
                && ui
                    .small_button("all")
                    .on_hover_text("Add a slider for each (or press Enter in the row)")
                    .clicked()
            {
                out = Some(names.to_vec());
            }
        });
    });
    out
}

/// Under a parameter row `a = 2`: play/pause, the slider between its editable ends, and a menu with the step
/// and animation speed (D-58).
fn slider_controls(
    ui: &mut Ui,
    st: &mut ListState,
    id: u64,
    name: &str,
    value: f64,
    row: &mut crate::state::ExprRow,
) {
    let shown = scene::display_name(name);
    ui.horizontal(|ui| {
        ui.push_id(("slider", id), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (icon, label) = if row.slider.playing {
                (Icon::Pause, format!("Pause {shown}"))
            } else {
                (Icon::Play, format!("Play {shown}"))
            };
            let resp = icon_button(ui, icon, &label).on_hover_text(if row.slider.playing {
                format!("Pause {shown}")
            } else {
                format!("Animate {shown} back and forth")
            });
            if resp.clicked() {
                row.slider.playing = !row.slider.playing;
                row.slider.exact = None;
            }
            let (lo, hi, step) = row.slider.range(value);
            let end = |ui: &mut Ui, text: &mut String, hint: f64, which: &str| {
                let bad = !text.trim().is_empty()
                    && crate::views::viewport3d::parse_limit(text).is_none();
                let mut edit = egui::TextEdit::singleline(text)
                    .id(Id::unique(("slider_end", id, which)))
                    .desired_width(34.0)
                    .font(egui::TextStyle::Small)
                    .hint_text(crate::views::viewport3d::format_limit(hint));
                if bad {
                    edit = edit.text_color(ui.visuals().error_fg_color);
                }
                ui.add(edit)
                    .on_hover_text(format!("{which} of the slider"))
                    .widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::TextInput,
                            true,
                            format!("{which} of {shown}"),
                        )
                    });
            };
            end(
                ui,
                &mut row.slider.min,
                crate::state::Slider::DEFAULT_MIN,
                "Lowest",
            );
            let menu_width = 22.0;
            let max_width = 34.0 + 8.0;
            ui.spacing_mut().slider_width =
                (ui.available_width() - max_width - menu_width - 8.0).max(40.0);
            let mut v = value;
            let mut slider = egui::Slider::new(&mut v, lo..=hi)
                .show_value(false)
                .clamping(egui::SliderClamping::Always);
            if let Some(s) = step {
                slider = slider.step_by(s);
            }
            let resp = ui.add(slider);
            resp.widget_info(|| egui::WidgetInfo::slider(true, v, format!("Value of {shown}")));
            if resp.dragged() || resp.changed() {
                st.sliding = true;
                row.slider.playing = false;
                row.slider.exact = None;
            }
            if resp.changed() {
                row.set_slider_value(name, v);
            }
            end(
                ui,
                &mut row.slider.max,
                crate::state::Slider::DEFAULT_MAX,
                "Highest",
            );
            let menu = icon_button(ui, Icon::More, &format!("Slider settings for {shown}"))
                .on_hover_text("Step and animation speed");
            egui::Popup::menu(&menu)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.horizontal(|ui| {
                        ui.label("Step");
                        let bad = !row.slider.step.trim().is_empty()
                            && crate::views::viewport3d::parse_limit(&row.slider.step)
                                .is_none_or(|s| s <= 0.0);
                        let mut edit = egui::TextEdit::singleline(&mut row.slider.step)
                            .id(Id::unique(("slider_step", id)))
                            .desired_width(60.0)
                            .hint_text("any");
                        if bad {
                            edit = edit.text_color(ui.visuals().error_fg_color);
                        }
                        ui.add(edit).widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::TextInput,
                                true,
                                format!("Step of {shown}"),
                            )
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Speed");
                        for (s, label) in [
                            (0.25, "0.25×"),
                            (0.5, "0.5×"),
                            (1.0, "1×"),
                            (2.0, "2×"),
                            (4.0, "4×"),
                        ] {
                            ui.selectable_value(&mut row.slider.speed, s, label);
                        }
                    });
                });
        });
    });
}

#[derive(Clone, Copy)]
enum Icon {
    Play,
    Pause,
    More,
}

/// A small button with a drawn icon (the bundled fonts have no ▶ or ⋯), named `label` for screen readers.
fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
    let visuals = ui.style().interact(&resp);
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, 3.0, visuals.weak_bg_fill);
    }
    let c = rect.center();
    let color = visuals.fg_stroke.color;
    let p = ui.painter();
    match icon {
        Icon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    c + Vec2::new(-3.5, -5.0),
                    c + Vec2::new(5.0, 0.0),
                    c + Vec2::new(-3.5, 5.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            for dx in [-2.5, 2.5] {
                p.rect_filled(
                    egui::Rect::from_center_size(c + Vec2::new(dx, 0.0), Vec2::new(2.5, 10.0)),
                    0.5,
                    color,
                );
            }
        }
        Icon::More => {
            for dx in [-4.5, 0.0, 4.5] {
                p.circle_filled(c + Vec2::new(dx, 0.0), 1.4, color);
            }
        }
    }
    let label = label.to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    resp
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
    if let Some([lo, hi]) = crate::slicing::slider_range(plane.normal, view_box) {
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

/// The value of an integral row as shown after it, to 7 significant digits ("…" until the first one is ready), and
/// whether it is up to date.
fn integral_value(
    jobs: &MeshJobs,
    id: u64,
    statement: &nablab_math::Statement,
) -> Option<(String, bool)> {
    use crate::integrals::Value;
    if matches!(statement, nablab_math::Statement::LineIntegral { .. }) {
        let r = jobs.lines.result(id)?;
        return Some(if r.value.is_finite() {
            (crate::state::format_value(round_sig(r.value, 7)), true)
        } else {
            ("undefined".into(), true)
        });
    }
    if matches!(statement, nablab_math::Statement::SurfaceIntegral { .. }) {
        let r = jobs.surfaces.result(id)?;
        if r.error.is_some() {
            return None;
        }
        let mut total = 0.0;
        let mut busy = false;
        for k in 0..r.pieces.len() {
            match jobs
                .integrals
                .value(crate::surface_integrals::piece_id(id, k))
            {
                (Some(Value::Done(e)), b) => {
                    total += e.value;
                    busy |= b;
                }
                _ => return Some(("…".into(), false)),
            }
        }
        return Some(if total.is_finite() {
            (crate::state::format_value(round_sig(total, 7)), !busy)
        } else {
            ("undefined".into(), !busy)
        });
    }
    if !matches!(statement, nablab_math::Statement::Integrate { .. }) {
        return None;
    }
    let (value, busy) = jobs.integrals.value(id);
    Some(match value {
        Some(Value::Done(e)) if e.value.is_finite() => {
            (crate::state::format_value(round_sig(e.value, 7)), !busy)
        }
        Some(Value::Done(_)) => ("undefined".into(), !busy),
        _ => ("…".into(), false),
    })
}

/// `v` rounded to `digits` significant digits.
pub fn round_sig(v: f64, digits: i32) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return v;
    }
    let scale = 10f64.powi(digits - 1 - v.abs().log10().floor() as i32);
    (v * scale).round() / scale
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
        | Plot::ParametricSurface { .. }
        | Plot::Region { .. } => match jobs.ready(id) {
            Some(r) if !jobs.busy(id) => match r.mesh.empty {
                Some(EmptyReason::NoRealValues) => Some("no real values in view"),
                Some(EmptyReason::OutsideView) if matches!(p, Plot::Implicit { .. }) => {
                    Some("no solutions in view")
                }
                Some(EmptyReason::OutsideView) if matches!(p, Plot::Region { .. }) => {
                    Some("empty in view")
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
        Plot::Integral { .. } => {
            use crate::integrals::Value;
            match jobs.integrals.value(id) {
                (_, true) => Some("computing…"),
                (Some(Value::Done(e)), false) if e.value.is_nan() => {
                    return (
                        format!("⚠ {kind}: the function is undefined somewhere in the region"),
                        true,
                    );
                }
                (Some(Value::Done(e)), false) if e.reaches_box => {
                    Some("the region reaches the edge of the box: this is the part inside")
                }
                (Some(Value::Failed(e)), false) => {
                    return (format!("⚠ {e}"), true);
                }
                _ => None,
            }
        }
        Plot::Point(_) => None,
        Plot::Line { .. } => None,
        Plot::Slice { .. } => None,
        Plot::Value(_) => None,
        Plot::VectorField { .. } => None,
        Plot::LineIntegral { .. } => {
            use crate::line_integrals::Check;
            let fmt = |v: f64| crate::state::format_value(round_sig(v, 7));
            match jobs.lines.result(id) {
                Some(r) if r.value.is_nan() => {
                    return (
                        format!("⚠ {kind}: the function is undefined somewhere on the curve"),
                        true,
                    );
                }
                Some(r) => match r.check {
                    Check::Green(v) => {
                        return (
                            format!(
                                "{kind} · closed · Green's theorem: ∬ (∂Q/∂x − ∂P/∂y) dA = {}",
                                fmt(v)
                            ),
                            false,
                        );
                    }
                    Check::Stokes(v) => {
                        return (
                            format!(
                                "{kind} · closed · Stokes' theorem: ∬ curl F · n dS over the flat region inside = {}",
                                fmt(v)
                            ),
                            false,
                        );
                    }
                    Check::NotFlat => Some("closed, not flat (Stokes' check needs a surface)"),
                    Check::None if r.closed => Some("closed"),
                    Check::None => None,
                },
                None => None,
            }
        }
        Plot::SurfaceIntegral { .. } => {
            use crate::integrals::Value;
            match jobs.surfaces.result(id) {
                Some(r) if r.error.is_some() => {
                    return (format!("⚠ {}", r.error.clone().unwrap_or_default()), true);
                }
                Some(r) => {
                    let values: Vec<_> = (0..r.pieces.len())
                        .map(|k| {
                            jobs.integrals
                                .value(crate::surface_integrals::piece_id(id, k))
                        })
                        .collect();
                    if let Some(e) = values.iter().find_map(|v| match v.0 {
                        Some(Value::Failed(e)) => Some(e.clone()),
                        _ => None,
                    }) {
                        return (format!("⚠ {e}"), true);
                    }
                    let undefined = values
                        .iter()
                        .any(|v| matches!(v.0, Some(Value::Done(e)) if e.value.is_nan()));
                    if undefined {
                        return (
                            format!("⚠ {kind}: the function is undefined somewhere on the surface"),
                            true,
                        );
                    }
                    let busy = values.iter().any(|v| v.1);
                    let closed = if r.closed { "closed, outward" } else { "" };
                    let note = match (busy, r.clipped) {
                        (true, _) => "computing…".to_owned(),
                        (false, true) => {
                            "the surface reaches the edge of the box: this is the part inside"
                                .to_owned()
                        }
                        (false, false) => String::new(),
                    };
                    let parts: Vec<&str> = [closed, note.as_str()]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect();
                    return (
                        if parts.is_empty() {
                            kind
                        } else {
                            format!("{kind} · {}", parts.join(" · "))
                        },
                        false,
                    );
                }
                None => None,
            }
        }
    };
    let text = match note {
        Some(n) => format!("{kind} · {n}"),
        None => kind,
    };
    (text, false)
}
