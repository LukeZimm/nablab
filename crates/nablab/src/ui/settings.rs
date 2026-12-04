//! Graph settings window: axis ranges (REQ: IN-6), aspect lock (D-29), projection (D-32), display toggles (D-30)
//! and theme (D-16).

use eframe::egui::{self, Align2, RichText, ThemePreference, Ui};

use crate::camera::Projection;
use crate::ranges::ViewBox;
use crate::state::Document;
use crate::views::View3d;
use crate::views::viewport3d::{format_limit, parse_range};

/// Text being typed into the range fields, kept until the field loses focus.
#[derive(Clone, Debug, Default)]
pub struct SettingsState {
    pub open: bool,
    drafts: [[String; 2]; 3],
    /// Field (axis, end) that has keyboard focus.
    typing: Option<(usize, usize)>,
    pub error: Option<String>,
}

pub fn range_field_id(axis: usize, end: usize) -> egui::Id {
    egui::Id::unique(("range_field", axis, end))
}

pub fn window(ctx: &egui::Context, st: &mut SettingsState, doc: &mut Document, view: &mut View3d) {
    let mut open = st.open;
    egui::Window::new("Graph settings")
        .open(&mut open)
        .anchor(Align2::RIGHT_TOP, [-10.0, 44.0])
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| contents(ui, st, doc, view));
    st.open = open;
}

fn contents(ui: &mut Ui, st: &mut SettingsState, doc: &mut Document, view: &mut View3d) {
    ui.strong("Axis ranges");
    egui::Grid::new("ranges")
        .num_columns(4)
        .spacing([6.0, 4.0])
        .show(ui, |ui| {
            for axis in 0..3 {
                let mut commit = false;
                for end in 0..2 {
                    if end == 1 {
                        ui.label(format!("< {} <", ["x", "y", "z"][axis]));
                    }
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut st.drafts[axis][end])
                            .id(range_field_id(axis, end))
                            .hint_text(format!("{} {}", ["x", "y", "z"][axis], ["min", "max"][end]))
                            .desired_width(70.0),
                    );
                    if r.has_focus() {
                        st.typing = Some((axis, end));
                    } else if st.typing == Some((axis, end)) {
                        // Focus left the field (Enter, Tab or a click elsewhere): apply what was typed.
                        st.typing = None;
                        commit = true;
                    }
                }
                if commit {
                    match parse_range(&st.drafts[axis][0], &st.drafts[axis][1]) {
                        Ok(r) => {
                            doc.view_box.ranges[axis] = r;
                            st.error = None;
                        }
                        Err(e) => st.error = Some(format!("{}: {e}", ["x", "y", "z"][axis])),
                    }
                }
                // Fields not being typed in follow the live ranges (zoom/pan update them, D-28).
                for end in 0..2 {
                    if st.typing != Some((axis, end)) {
                        let r = doc.view_box.ranges[axis];
                        st.drafts[axis][end] =
                            format_limit(if end == 0 { r.min() } else { r.max() });
                    }
                }
                ui.end_row();
            }
        });
    if let Some(e) = &st.error {
        ui.label(RichText::new(format!("⚠ {e}")).color(ui.visuals().error_fg_color));
    }
    ui.checkbox(
        &mut doc.view_box.lock_aspect,
        "Lock aspect ratio (true proportions)",
    );
    ui.separator();

    ui.strong("View");
    ui.horizontal(|ui| {
        ui.radio_value(
            &mut view.camera.projection,
            Projection::Perspective,
            "Perspective",
        );
        ui.radio_value(
            &mut view.camera.projection,
            Projection::Orthographic,
            "Orthographic",
        );
    });
    ui.checkbox(&mut doc.display.show_box, "Bounding box");
    ui.checkbox(&mut doc.display.show_labels, "Tick labels");
    ui.checkbox(&mut doc.display.show_axes, "Axes through the origin");
    ui.checkbox(&mut doc.display.show_grid, "Grid on the xy-plane");
    ui.checkbox(
        &mut doc.display.lit,
        "Lit shading (surfaces set to Default)",
    );
    theme_choice(ui);
    ui.separator();
    if ui.button("Reset view").clicked() {
        reset_view(&mut doc.view_box, view);
        st.error = None;
    }
}

/// Theme (D-16): follow the system (default) or force light/dark.
fn theme_choice(ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label("Theme");
        let before = ui.ctx().options(|o| o.theme_preference);
        let mut pref = before;
        ui.selectable_value(&mut pref, ThemePreference::System, "System");
        ui.selectable_value(&mut pref, ThemePreference::Light, "Light");
        ui.selectable_value(&mut pref, ThemePreference::Dark, "Dark");
        if pref != before {
            ui.ctx().set_theme(pref);
        }
    });
}

/// Default ranges and camera (keeps the aspect-lock and projection choices).
pub fn reset_view(view_box: &mut ViewBox, view: &mut View3d) {
    *view_box = ViewBox {
        lock_aspect: view_box.lock_aspect,
        ..ViewBox::default()
    };
    view.camera.reset();
}
