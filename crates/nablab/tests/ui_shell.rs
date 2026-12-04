//! End-to-end UI tests for the M0 app shell (REQ: UI-5 scaffolding).

#![allow(clippy::unwrap_used)]

use eframe::egui;
use egui_kittest::{Harness, kittest::Queryable as _};
use nablab::NablabApp;

fn harness() -> Harness<'static, NablabApp> {
    Harness::new_ui_state(|ui, app: &mut NablabApp| app.show(ui), NablabApp::default())
}

#[test]
fn shell_shows_title_and_expression_panel() {
    let harness = harness();
    harness.get_by_label("Nablab");
    harness.get_by_label("Expressions");
    harness.get_by_label("3D view (coming in M2)");
}

#[test]
fn typing_into_expression_field_updates_state() {
    let mut harness = harness();
    harness
        .get_by_role(egui::accesskit::Role::TextInput)
        .click();
    harness.run();
    harness
        .get_by_role(egui::accesskit::Role::TextInput)
        .type_text("x^2+y^2");
    harness.run();
    assert_eq!(harness.state().draft_expression, "x^2+y^2");
}
