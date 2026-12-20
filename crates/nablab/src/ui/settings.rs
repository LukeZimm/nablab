//! Graph settings window: axis ranges (REQ: IN-6), aspect lock (D-29), projection (D-32), display toggles (D-30)
//! and appearance: theme (D-16), text size, high contrast and colour-blind-safe colours (D-56).

use eframe::egui::{self, Align2, Color32, RichText, Stroke, ThemePreference, Ui, Visuals};

use crate::camera::Projection;
use crate::ranges::ViewBox;
use crate::state::{ColorScheme, Document};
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

/// The viewer's own preferences (D-56), remembered between sessions (eframe storage: a file in the system's
/// config folder, or the browser's local storage). The theme choice is remembered by egui itself.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Size of all text and controls (egui's zoom factor; Ctrl + / − change it too).
    pub text_scale: f32,
    pub high_contrast: bool,
    pub scheme: ColorScheme,
    /// Vibrate when a key of the math keypad is pressed (phones, D-97).
    pub vibrate: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            text_scale: 1.0,
            high_contrast: false,
            scheme: ColorScheme::Standard,
            vibrate: true,
        }
    }
}

/// Key of [`Prefs`] in eframe's storage.
pub const PREFS_KEY: &str = "nablab_prefs";

/// Text sizes offered in the settings.
pub const TEXT_SCALES: [f32; 8] = [0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

impl Prefs {
    /// Applies the preferences to egui: the high-contrast styles when they change, and keeps `text_scale` in step
    /// with the zoom (which Ctrl + / − may also change).
    pub fn apply(&mut self, ctx: &egui::Context, applied_contrast: &mut Option<bool>) {
        if *applied_contrast != Some(self.high_contrast) {
            ctx.set_visuals_of(egui::Theme::Dark, visuals(true, self.high_contrast));
            ctx.set_visuals_of(egui::Theme::Light, visuals(false, self.high_contrast));
            *applied_contrast = Some(self.high_contrast);
        }
        self.text_scale = ctx.zoom_factor();
    }
}

/// egui's visuals, optionally with high contrast: pure black/white text, stronger outlines and focus marks.
pub fn visuals(dark: bool, high_contrast: bool) -> Visuals {
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    if !high_contrast {
        return v;
    }
    let (fg, bg) = if dark {
        (Color32::WHITE, Color32::BLACK)
    } else {
        (Color32::BLACK, Color32::WHITE)
    };
    v.override_text_color = Some(fg);
    v.weak_text_color = Some(if dark {
        Color32::from_gray(215)
    } else {
        Color32::from_gray(45)
    });
    v.extreme_bg_color = bg;
    v.panel_fill = bg;
    v.window_fill = bg;
    v.window_stroke = Stroke::new(1.5, fg);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.fg_stroke.color = fg;
        w.bg_stroke = Stroke::new(w.bg_stroke.width.max(1.0), fg.gamma_multiply(0.8));
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, fg.gamma_multiply(0.6));
    v.widgets.hovered.bg_stroke = Stroke::new(2.0, fg);
    v.selection.stroke = Stroke::new(2.0, v.selection.stroke.color);
    v.hyperlink_color = if dark {
        Color32::from_rgb(0x8c, 0xc8, 0xff)
    } else {
        Color32::from_rgb(0x00, 0x3c, 0xb4)
    };
    v
}

pub fn range_field_id(axis: usize, end: usize) -> egui::Id {
    egui::Id::unique(("range_field", axis, end))
}

pub fn window(
    ctx: &egui::Context,
    st: &mut SettingsState,
    doc: &mut Document,
    view: &mut View3d,
    prefs: &mut Prefs,
) {
    let mut open = st.open;
    egui::Window::new("Graph settings")
        .open(&mut open)
        .anchor(Align2::RIGHT_TOP, [-10.0, 44.0])
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| contents(ui, st, doc, view, prefs));
    st.open = open;
}

fn contents(
    ui: &mut Ui,
    st: &mut SettingsState,
    doc: &mut Document,
    view: &mut View3d,
    prefs: &mut Prefs,
) {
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
        &mut doc.display.show_intersections,
        "Intersections (where plots meet)",
    );
    ui.checkbox(
        &mut doc.display.lit,
        "Lit shading (surfaces set to Default)",
    );
    ui.separator();
    appearance(ui, prefs);
    ui.separator();
    if ui.button("Reset view").clicked() {
        reset_view(&mut doc.view_box, view);
        st.error = None;
    }
}

/// Theme, text size, contrast and colours (D-16, D-56): preferences of the viewer, not saved in the graph.
fn appearance(ui: &mut Ui, prefs: &mut Prefs) {
    ui.strong("Appearance");
    theme_choice(ui);
    ui.horizontal(|ui| {
        ui.label("Text size");
        let z = ui.ctx().zoom_factor();
        let i = TEXT_SCALES
            .iter()
            .position(|s| (s - z).abs() < 0.01)
            .unwrap_or(2);
        let smaller = ui
            .add_enabled(i > 0, egui::Button::new("A−"))
            .on_hover_text("Smaller text (Ctrl −)");
        smaller
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, i > 0, "Smaller text"));
        ui.label(format!("{:.0}%", z * 100.0));
        let n = TEXT_SCALES.len();
        let larger = ui
            .add_enabled(i + 1 < n, egui::Button::new("A+"))
            .on_hover_text("Larger text (Ctrl +)");
        larger.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, i + 1 < n, "Larger text")
        });
        let next = if smaller.clicked() {
            Some(TEXT_SCALES[i.saturating_sub(1)])
        } else if larger.clicked() {
            Some(TEXT_SCALES[(i + 1).min(n - 1)])
        } else {
            None
        };
        if let Some(s) = next {
            ui.ctx().set_zoom_factor(s);
            prefs.text_scale = s;
        }
    });
    ui.checkbox(&mut prefs.high_contrast, "High contrast")
        .on_hover_text("Black-and-white text and stronger lines");
    ui.horizontal(|ui| {
        ui.label("Colours");
        ui.selectable_value(&mut prefs.scheme, ColorScheme::Standard, "Standard");
        ui.selectable_value(
            &mut prefs.scheme,
            ColorScheme::ColorBlindSafe,
            "Colour-blind safe",
        )
        .on_hover_text(
            "Okabe–Ito colours for rows and axes, told apart with colour-vision deficiencies",
        );
    });
    ui.checkbox(&mut prefs.vibrate, "Vibrate on key presses")
        .on_hover_text("A short vibration for each key of the math keypad on phones and tablets");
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

#[cfg(test)]
mod tests {
    // REQ: D-56
    use super::*;

    #[test]
    fn high_contrast_uses_pure_text_colours() {
        for dark in [false, true] {
            assert_eq!(
                visuals(dark, false),
                if dark {
                    Visuals::dark()
                } else {
                    Visuals::light()
                }
            );
            let v = visuals(dark, true);
            let fg = if dark { Color32::WHITE } else { Color32::BLACK };
            assert_eq!(v.override_text_color, Some(fg));
            assert_eq!(v.widgets.inactive.fg_stroke.color, fg);
            assert!(v.selection.stroke.width >= 2.0);
        }
    }

    #[test]
    fn preferences_load_with_defaults_for_missing_fields() {
        let p: Prefs = serde_json::from_str(r#"{"high_contrast": true}"#).unwrap();
        assert!(p.high_contrast);
        assert_eq!(p.text_scale, 1.0);
        assert_eq!(p.scheme, ColorScheme::Standard);
        let back: Prefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
    }
}
