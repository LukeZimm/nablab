//! Top-level application state and layout.
//!
//! M0 shell: expression panel on the left, placeholder 3D view in the centre.
//! The real expression list (M2), viewports (M2) and docking (M7) replace these placeholders.

use eframe::egui;

/// Root application state.
#[derive(Default)]
pub struct NablabApp {
    /// Raw text of the single placeholder expression row (replaced by the expression list in M2).
    pub draft_expression: String,
}

impl NablabApp {
    /// Called once by eframe when the window/canvas is created.
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self::default()
    }

    /// Draws the whole UI. Separate from [`eframe::App::ui`] so tests can drive it without a `Frame`.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("expressions")
            .resizable(true)
            .default_size(280.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(crate::APP_NAME);
                    ui.weak(format!("v{}", nablab_mesh::math_version()));
                });
                ui.separator();
                ui.label("Expressions");
                ui.add(
                    egui::TextEdit::singleline(&mut self.draft_expression)
                        .hint_text("x^2 + y^2 + z^2 = 1")
                        .desired_width(f32::INFINITY),
                );
            });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.centered_and_justified(|ui| {
                ui.label("3D view (coming in M2)");
            });
        });
    }
}

impl eframe::App for NablabApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}
