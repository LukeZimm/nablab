//! End-to-end UI tests (REQ: UI-1, UI-5, IN-6; D-28, D-30, D-31).

#![allow(clippy::unwrap_used)]

use eframe::egui::{self, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Vec2};
use egui_kittest::{Harness, kittest::Queryable as _};
use nablab::NablabApp;
use nablab::camera::Projection;
use nablab::state::Analysis;

fn harness() -> Harness<'static, NablabApp> {
    harness_with(true)
}

/// For tests with several docked views: egui_dock's splitters have no accessible name, which kittest's
/// accessibility check rejects, so it is turned off there.
fn docked_harness() -> Harness<'static, NablabApp> {
    harness_with(false)
}

fn harness_with(accessibility_check: bool) -> Harness<'static, NablabApp> {
    // Background meshing threads request repaints whenever they finish, so allow a few extra frames to settle.
    let mut h = Harness::builder()
        .with_size(Vec2::new(1200.0, 800.0))
        .with_max_steps(16)
        .with_accessibility_check(accessibility_check)
        .build_ui_state(|ui, app: &mut NablabApp| app.show(ui), NablabApp::default());
    h.run();
    h
}

fn text_inputs(h: &Harness<'_, NablabApp>) -> usize {
    h.query_all_by_role(egui::accesskit::Role::TextInput)
        .count()
}

/// Types into the row currently being edited.
fn type_expr(h: &mut Harness<'_, NablabApp>, text: &str) {
    h.query_all_by_role(egui::accesskit::Role::TextInput)
        .find(|n| n.is_focused())
        .expect("a focused text field")
        .type_text(text);
    h.run();
}

fn view_centre(h: &Harness<'_, NablabApp>) -> Pos2 {
    h.get_by_label("3D view").rect().center()
}

#[test]
fn starts_with_one_empty_row_ready_for_typing() {
    let h = harness();
    h.get_by_label("Nablab");
    h.get_by_label("Expressions");
    h.get_by_label("3D view");
    assert_eq!(h.state().doc.rows.len(), 1);
    assert_eq!(text_inputs(&h), 1);
    assert!(h.get_by_role(egui::accesskit::Role::TextInput).is_focused());
}

#[test]
fn typing_parses_live_and_shows_kind() {
    let mut h = harness();
    type_expr(&mut h, "x^2 + y^2 + z^2 = 1");
    assert_eq!(h.state().doc.rows[0].text, "x^2 + y^2 + z^2 = 1");
    h.get_by_label_contains("implicit surface");
    assert!(h.query_by_label_contains("⚠").is_none());
}

#[test]
fn bad_input_shows_error_and_unsupported_input_explains_why() {
    // REQ: T-1 negative cases
    let mut h = harness();
    type_expr(&mut h, "x + ");
    h.get_by_label_contains("⚠");
    let mut h = harness();
    type_expr(&mut h, "slice z < 1");
    h.get_by_label_contains("Only an equation");
}

#[test]
fn enter_adds_a_row_and_leaving_shows_typeset_math() {
    let mut h = harness();
    type_expr(&mut h, "z = x y");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().doc.rows.len(), 2);
    assert_eq!(h.state().list.editing, Some(h.state().doc.rows[1].id));
    // Row 1 is now typeset; its accessible label is the canonical text.
    h.get_by_label("z = x * y");
    type_expr(&mut h, "(1, 2, 3)");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().list.editing, None);
    h.get_by_label("(1, 2, 3)");
    h.get_by_label_contains("point");
    // Clicking typeset math edits it again.
    h.get_by_label("z = x * y").click();
    h.run();
    assert_eq!(h.state().list.editing, Some(h.state().doc.rows[0].id));
    assert_eq!(text_inputs(&h), 1);
}

#[test]
fn clicking_beside_the_math_edits_and_leaving_trims_the_text() {
    // REQ: IN-1, D-77 — spaces at either end are dropped when editing ends; the empty rest of a row's line
    // (right of the math) opens the editor too.
    let mut h = harness();
    type_expr(&mut h, "  z = x y   ");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().list.editing, None);
    assert_eq!(h.state().doc.rows[0].text, "z = x y");
    let math = h.get_by_label("z = x * y").rect();
    let rest = h.get_by_label("Edit expression").rect();
    assert!(
        rest.left() >= math.right() - 1.0 && rest.width() > 50.0,
        "{math:?} {rest:?}"
    );
    h.get_by_label("Edit expression").click();
    h.run();
    assert_eq!(h.state().list.editing, Some(h.state().doc.rows[0].id));
}

#[test]
fn arrows_move_between_rows_and_backspace_deletes_empty_row() {
    let mut h = harness();
    type_expr(&mut h, "z = x");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().doc.rows.len(), 2);
    h.key_press(Key::ArrowUp);
    h.run();
    assert_eq!(h.state().list.editing, Some(h.state().doc.rows[0].id));
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(h.state().list.editing, Some(h.state().doc.rows[1].id));
    h.key_press(Key::Backspace);
    h.run();
    h.key_press(Key::Backspace);
    h.run();
    assert_eq!(h.state().doc.rows.len(), 1);
    assert_eq!(h.state().list.editing, Some(h.state().doc.rows[0].id));
}

#[test]
fn add_and_delete_buttons() {
    let mut h = harness();
    h.get_by_label("+").click();
    h.run();
    assert_eq!(h.state().doc.rows.len(), 2);
    h.get_all_by_label("×").next().unwrap().click();
    h.run();
    assert_eq!(h.state().doc.rows.len(), 1);
    // Deleting the last row leaves an empty one.
    h.get_by_label("×").click();
    h.run();
    assert_eq!(h.state().doc.rows.len(), 1);
}

#[test]
fn swatch_toggles_visibility() {
    let mut h = harness();
    assert!(h.state().doc.rows[0].visible);
    h.get_by_label("Show expression 1").click();
    h.run();
    assert!(!h.state().doc.rows[0].visible);
    h.get_by_label("Show expression 1").click();
    h.run();
    assert!(h.state().doc.rows[0].visible);
}

#[test]
fn analysis_is_cached_per_row() {
    let mut h = harness();
    type_expr(&mut h, "sum_{n=1}^{4} n");
    let row = &mut h.state_mut().doc.rows[0];
    assert!(matches!(row.analysis(), Analysis::Parsed { .. }));
    h.get_by_label("= 10");
}

// ------------------------------------------------------------------ 3D view (REQ: UI-1)

#[test]
fn left_drag_orbits_camera() {
    let mut h = harness();
    let yaw = h.state().view.camera.yaw;
    let c = view_centre(&h);
    h.drag_at(c);
    h.run();
    h.hover_at(c + Vec2::new(60.0, 20.0));
    h.run();
    h.drop_at(c + Vec2::new(60.0, 20.0));
    h.run();
    let cam = h.state().view.camera;
    assert!((cam.yaw - yaw).abs() > 0.1, "yaw unchanged");
    assert_eq!(
        h.state().doc.view_box.ranges[0].width(),
        20.0,
        "ranges unchanged by rotation"
    );
}

#[test]
fn right_drag_pans_ranges() {
    let mut h = harness();
    let c = view_centre(&h);
    h.hover_at(c);
    h.run();
    h.event(Event::PointerButton {
        pos: c,
        button: PointerButton::Secondary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.run();
    h.hover_at(c + Vec2::new(80.0, 0.0));
    h.run();
    h.event(Event::PointerButton {
        pos: c + Vec2::new(80.0, 0.0),
        button: PointerButton::Secondary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
    let r = h.state().doc.view_box.ranges;
    assert!(
        r[0].center().abs() > 0.1 || r[1].center().abs() > 0.1,
        "{r:?}"
    );
    assert!((r[0].width() - 20.0).abs() < 1e-9, "pan keeps the size");
}

fn wheel(h: &mut Harness<'_, NablabApp>, at: Pos2, dy: f32, modifiers: Modifiers) {
    h.hover_at(at);
    h.run();
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: Vec2::new(0.0, dy),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers,
    });
    h.run();
}

#[test]
fn scroll_zooms_the_view_not_the_ranges() {
    // REQ: D-69 — scrolling makes the box bigger or smaller on screen; the axis ranges stay put.
    let mut h = harness();
    let c = view_centre(&h);
    let ranges = h.state().doc.view_box.ranges;
    wheel(&mut h, c, 200.0, Modifiers::NONE);
    assert!(
        h.state().view.camera.distance < 1.0,
        "scrolling up zooms in"
    );
    assert_eq!(h.state().doc.view_box.ranges, ranges);
    wheel(&mut h, c, -400.0, Modifiers::NONE);
    assert!(h.state().view.camera.distance > 1.0);
    // Far past the box filling the view, into the box.
    wheel(&mut h, c, 6000.0, Modifiers::NONE);
    assert!(
        h.state().view.camera.distance < 0.05,
        "zooms well into the box"
    );
    assert_eq!(h.state().doc.view_box.ranges, ranges);
}

#[test]
fn alt_scroll_zooms_ranges_and_ctrl_scroll_and_pinch_zoom_the_view() {
    // REQ: D-69 — Alt+scroll = axis ranges; Ctrl/Cmd+scroll (how browsers report a trackpad pinch) and pinch = view.
    let mut h = harness();
    let c = view_centre(&h);
    let cam = h.state().view.camera;
    wheel(&mut h, c, 200.0, Modifiers::ALT);
    assert!(
        h.state().doc.view_box.ranges[0].width() < 20.0,
        "Alt+scroll zooms the ranges in"
    );
    assert_eq!(h.state().view.camera, cam);
    let ranges = h.state().doc.view_box.ranges;
    wheel(&mut h, c, 200.0, Modifiers::CTRL);
    let d = h.state().view.camera.distance;
    assert!(d < 1.0);
    wheel(&mut h, c, 200.0, Modifiers::COMMAND);
    assert!(h.state().view.camera.distance < d);
    h.event(Event::Zoom(0.25));
    h.run();
    assert!(h.state().view.camera.distance > 1.0, "pinch out zooms out");
    assert_eq!(h.state().doc.view_box.ranges, ranges);
}

#[test]
fn double_click_resets_camera() {
    // Short frames so the two clicks fall inside egui's double-click window.
    let mut h = Harness::builder()
        .with_size(Vec2::new(1200.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut NablabApp| app.show(ui), NablabApp::default());
    h.run();
    h.state_mut().view.camera.yaw = 2.0;
    h.state_mut().view.camera.distance = 2.0;
    let c = view_centre(&h);
    h.hover_at(c);
    h.run();
    for pressed in [true, false, true, false] {
        h.event(Event::PointerButton {
            pos: c,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.run();
    assert_eq!(h.state().view.camera.distance, 1.0);
    assert_ne!(h.state().view.camera.yaw, 2.0);
}

#[test]
fn home_button_resets_ranges_and_camera() {
    let mut h = harness();
    h.state_mut().doc.view_box.translate([5.0, 5.0, 5.0]);
    h.state_mut().view.camera.pitch = -1.0;
    h.get_by_label("⌂").click();
    h.run();
    assert_eq!(h.state().doc.view_box.ranges[0].min(), -10.0);
    assert_ne!(h.state().view.camera.pitch, -1.0);
}

// ------------------------------------------------------------------ settings (REQ: IN-6, D-29, D-30, D-32)

fn open_settings(h: &mut Harness<'_, NablabApp>) {
    h.get_by_label("⚙").click();
    h.run();
    h.get_by_label("Graph settings");
}

#[test]
fn typed_axis_limits_apply_and_invalid_ones_are_rejected() {
    let mut h = harness();
    // Stop editing the expression row so the only text inputs are the range fields.
    h.key_press(Key::Escape);
    h.run();
    open_settings(&mut h);
    assert_eq!(text_inputs(&h), 6);
    // x min field: select all, type 0.
    let field = h
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .next()
        .unwrap();
    field.focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_all_by_role(egui::accesskit::Role::TextInput)
        .next()
        .unwrap()
        .type_text("0");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let x = h.state().doc.view_box.ranges[0];
    assert_eq!((x.min(), x.max()), (0.0, 10.0));

    // Invalid: min above max is rejected with a message, range unchanged.
    let field = h
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .next()
        .unwrap();
    field.click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_all_by_role(egui::accesskit::Role::TextInput)
        .next()
        .unwrap()
        .type_text("50");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().doc.view_box.ranges[0].min(), 0.0);
    h.get_by_label_contains("less than");
}

#[test]
fn settings_toggles() {
    let mut h = harness();
    open_settings(&mut h);
    h.get_by_label("Orthographic").click();
    h.run();
    assert_eq!(h.state().view.camera.projection, Projection::Orthographic);
    h.get_by_label("Lock aspect ratio (true proportions)")
        .click();
    h.run();
    assert!(h.state().doc.view_box.lock_aspect);
    for (label, get) in [
        (
            "Bounding box",
            (|a: &NablabApp| a.doc.display.show_box) as fn(&NablabApp) -> bool,
        ),
        ("Tick labels", |a| a.doc.display.show_labels),
        ("Axes through the origin", |a| a.doc.display.show_axes),
        ("Grid on the xy-plane", |a| a.doc.display.show_grid),
    ] {
        assert!(get(h.state()));
        h.get_by_label(label).click();
        h.run();
        assert!(!get(h.state()), "{label}");
    }
}

#[test]
fn range_fields_follow_zoom() {
    // D-28, D-69: axis-limit fields update live while zooming the ranges (Alt+scroll).
    let mut h = harness();
    h.key_press(Key::Escape);
    h.run();
    open_settings(&mut h);
    let c = view_centre(&h) + Vec2::new(-200.0, 100.0);
    wheel(&mut h, c, 300.0, Modifiers::ALT);
    let min = h.state().doc.view_box.ranges[0].min();
    let shown = nablab::views::viewport3d::format_limit(min);
    assert!(
        h.query_all_by_value(&shown).count() >= 1,
        "fields show {shown}"
    );
}

#[test]
fn typing_an_explicit_surface_meshes_it_and_zooming_remeshes() {
    // REQ: IN-1, UI-8, D-07, D-28 — an explicit surface is meshed in the background and redrawn for new ranges.
    let mut h = harness();
    type_expr(&mut h, "z = x y / 10");
    let id = h.state().doc.rows[0].id;
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    let first = h.state().jobs.ready(id).expect("mesh ready").generation;
    assert!(!h.state().jobs.ready(id).unwrap().mesh.is_empty());
    assert!(h.query_by_label_contains("meshing").is_none());
    // Zoom the ranges with Alt+wheel (D-69): a new mesh is computed for the new domain; the old one stays meanwhile.
    let c = view_centre(&h);
    wheel(&mut h, c, 120.0, Modifiers::ALT);
    assert!(h.state().jobs.ready(id).is_some(), "old mesh still drawn");
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    let r = h.state().jobs.ready(id).unwrap();
    assert!(r.generation > first);
    assert_eq!(r.key.domain.ranges, h.state().doc.view_box.as_array());
    // Hiding the row drops its job.
    h.state_mut().doc.rows[0].visible = false;
    h.run();
    assert!(h.state().jobs.ready(id).is_none());
}

#[test]
fn implicit_surfaces_mesh_and_impossible_ones_say_why() {
    // REQ: IN-4, IN-5, T-1 — a sphere is drawn; `x²+y²+z² = −1` draws nothing and explains it.
    let mut h = harness();
    type_expr(&mut h, "x^2 + y^2 + z^2 = 25");
    let id = h.state().doc.rows[0].id;
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    assert!(!h.state().jobs.ready(id).unwrap().mesh.is_empty());
    assert!(h.query_by_label_contains("⚠").is_none());

    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "x^2 + y^2 + z^2 = -1");
    let id = h.state().doc.rows[1].id;
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    assert!(h.state().jobs.ready(id).unwrap().mesh.is_empty());
    h.get_by_label_contains("never true");
}

#[test]
fn curve_bounds_are_editable_under_the_row() {
    // REQ: IN-3, UI-5 — `(cos t, sin t, t)` draws for 0 ≤ t ≤ 1 until the bounds are edited.
    let mut h = harness();
    type_expr(&mut h, "(cos(t), sin(t), t)");
    h.key_press(Key::Escape);
    h.run();
    let id = h.state().doc.rows[0].id;
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    assert!(!h.state().jobs.ready(id).unwrap().mesh.lines.is_empty());
    h.get_by_label_contains("parametric curve");

    // Two bound fields (lower, upper) are the only text inputs once editing stopped.
    let fields: Vec<_> = h
        .query_all_by_role(egui::accesskit::Role::TextInput)
        .collect();
    assert_eq!(fields.len(), 2);
    fields[1].click();
    h.run();
    h.query_all_by_role(egui::accesskit::Role::TextInput)
        .nth(1)
        .unwrap()
        .type_text("2pi");
    h.run();
    assert_eq!(h.state().doc.rows[0].bounds[0][1], "2pi");
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    let key = h.state().jobs.ready(id).unwrap().key.clone();
    let nablab_math::Plot::ParametricCurve { range, .. } = key.plot else {
        panic!("curve expected")
    };
    assert_eq!(range, (Some(0.0), Some(std::f64::consts::TAU)));

    // A bad bound is reported and the row is not redrawn with it.
    h.state_mut().doc.rows[0].bounds[0][0] = "7".into();
    h.run();
    h.get_by_label_contains("lower bound must be below");
}

#[test]
fn clicking_a_surface_pins_an_inspector_card() {
    // REQ: UI-2 — click a surface → coordinates (and more) in a card; Esc unpins; hovering shows a readout.
    let mut h = harness();
    type_expr(&mut h, "x^2 + y^2 + z^2 = 25");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    let c = view_centre(&h);
    h.hover_at(c);
    h.run();
    assert!(
        h.state().inspector.hover.is_some(),
        "hovering the sphere gives a readout"
    );
    h.event(Event::PointerButton {
        pos: c,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.event(Event::PointerButton {
        pos: c,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
    let probe = h.state().inspector.pinned.clone().expect("pinned");
    let r = probe.world.iter().map(|v| v * v).sum::<f64>().sqrt();
    assert!((r - 5.0).abs() < 1e-9, "on the sphere: {r}");
    h.get_by_label("Expression 1");
    h.get_by_label_contains("∇F = ");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().inspector.pinned.is_none());
    assert!(h.query_by_label("Expression 1").is_none());
}

#[test]
fn slice_rows_open_a_2d_view_with_projection_modes() {
    // REQ: UI-6, UI-7, D-10, D-19, D-37
    let mut h = docked_harness();
    type_expr(&mut h, "z = x^2 + y^2");
    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "slice z = 4");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    h.get_by_label_contains("Slice 2: z = 4");
    h.get_by_label("2D slice view");
    let id = h.state().doc.rows[1].id;
    let view = h.state().slicer.view(id).expect("slice computed");
    assert!(!view.layers[0].segments.is_empty());
    for p in view.layers[0].segments.iter().flatten() {
        assert!((p[0].hypot(p[1]) - 2.0).abs() < 1e-8);
    }
    h.get_by_label("contours").click();
    h.run();
    assert_eq!(
        h.state().doc.rows[1].projection,
        nablab::state::ProjectionMode::Contours
    );
    assert!(
        !h.state().slicer.view(id).unwrap().layers[0]
            .contours
            .is_empty()
    );
    // Hiding the slice row closes its view.
    h.state_mut().doc.rows[1].visible = false;
    h.run();
    assert!(h.query_by_label("2D slice view").is_none());
}

#[test]
fn file_menu_offers_open_and_save() {
    // REQ: UI-9
    let mut h = harness();
    h.get_by_label("File").click();
    h.run();
    h.get_by_label_contains("Open…");
    h.get_by_label_contains("Save as…");
}

#[test]
fn opening_a_saved_graph_replaces_the_document() {
    // REQ: UI-9, D-15
    let mut h = harness();
    type_expr(&mut h, "z = x y");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().view.camera.projection = Projection::Orthographic;
    let saved = h.state().to_json();

    // Start over, then "pick" the saved file.
    let mut h = harness();
    type_expr(&mut h, "x^2 + y^2 + z^2 = 1");
    h.key_press(Key::Escape);
    h.run();
    h.state().files.inject("mine.json", &saved);
    h.run();
    assert_eq!(h.state().doc.rows.len(), 1);
    assert_eq!(h.state().doc.rows[0].text, "z = x y");
    assert_eq!(h.state().view.camera.projection, Projection::Orthographic);
    h.get_by_label("Opened mine.json");
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    assert!(h.state().jobs.ready(h.state().doc.rows[0].id).is_some());
    assert_eq!(h.state().to_json(), saved);

    // A broken file leaves the graph alone and says why.
    h.state().files.inject("bad.json", "{ nope");
    h.run();
    assert_eq!(h.state().doc.rows[0].text, "z = x y");
    h.get_by_label_contains("could not open bad.json");
}

#[test]
fn theme_follows_the_system_and_can_be_forced() {
    // REQ: D-16
    // (The test harness itself forces a theme, so start from an explicit choice.)
    let mut h = harness();
    h.get_by_label("⚙").click();
    h.run();
    h.get_by_label("Dark").click();
    h.run();
    assert_eq!(h.ctx.theme(), egui::Theme::Dark);
    h.get_by_label("Light").click();
    h.run();
    assert_eq!(h.ctx.theme(), egui::Theme::Light);
    assert!(!h.ctx.global_style().visuals.dark_mode);
    h.get_by_label("System").click();
    h.run();
    assert_eq!(
        h.ctx.options(|o| o.theme_preference),
        egui::ThemePreference::System
    );
}

#[test]
fn dropping_a_graph_file_opens_it() {
    // REQ: UI-9
    let mut h = harness();
    let json = r#"{"format":"nablab","version":1,"expressions":[{"text":"z = 1"}]}"#;
    #[derive(Debug)]
    struct MemFile(std::path::PathBuf, Vec<u8>);
    impl egui::DroppedFile for MemFile {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            Ok(self.1.clone())
        }
    }
    h.input_mut()
        .dropped_files
        .push(std::sync::Arc::new(MemFile(
            "dropped.json".into(),
            json.into(),
        )));
    h.run();
    assert_eq!(h.state().doc.rows[0].text, "z = 1");
    h.get_by_label("Opened dropped.json");
}

#[test]
fn derivative_rows_show_their_result_and_plot_it() {
    // REQ: IN-2, D-08
    let mut h = harness();
    type_expr(&mut h, "z = d/dx (x^2 y)");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label_contains("surface, z as a function");
    h.get_by_label_contains("result");
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    let id = h.state().doc.rows[0].id;
    assert!(h.state().jobs.ready(id).is_some(), "meshed");
    // ∇ rows: the vector is shown, with a note that vector fields aren't plotted yet.
    let mut h = harness();
    type_expr(&mut h, "∇(x^2 + y^2)");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label_contains("vector field");
    h.get_by_label_contains("result");
}

#[test]
fn toolbar_inserts_templates_at_the_cursor_with_the_sample_selected() {
    // REQ: IN-2
    let mut h = harness();
    type_expr(&mut h, "z = ");
    h.get_by_label("√").click();
    h.run();
    assert_eq!(h.state().doc.rows[0].text, "z = sqrt(x)");
    let id = h.state().doc.rows[0].id;
    assert_eq!(h.state().list.editing, Some(id), "still editing");
    // The sample "x" is selected: typing replaces it.
    h.event(Event::Text("x^2 + y^2".into()));
    h.run();
    assert_eq!(h.state().doc.rows[0].text, "z = sqrt(x^2 + y^2)");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label_contains("surface, z as a function");
    // With no row being edited, a button fills the empty row (or a new one).
    h.get_by_label("∫").click();
    h.run();
    assert_eq!(h.state().doc.rows.len(), 2);
    assert_eq!(h.state().doc.rows[1].text, "int_0^1 t^2 dt");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label_contains("= 0.3333333333");
}

#[test]
fn views_dock_side_by_side_and_presets_rearrange_them() {
    // REQ: UI-7, D-04, D-37
    use nablab::views::Tab;
    let mut h = docked_harness();
    type_expr(&mut h, "x^2 + y^2 + z^2 = 25");
    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "slice z = 3");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    let slice = h.state().doc.rows[1].id;
    // The slice view opens to the right of the 3D view.
    assert_eq!(
        h.state().layout.tabs(),
        vec![Tab::View3d(0), Tab::Slice(slice)]
    );
    let view3d = h.get_by_label("3D view").rect();
    let view2d = h.get_by_label("2D slice view").rect();
    assert!(
        view2d.left() >= view3d.right() - 1.0,
        "{view3d:?} {view2d:?}"
    );
    // Another 3D view from the View menu.
    h.get_by_label("View").click();
    h.run();
    h.get_by_label("New 3D view").click();
    h.run();
    assert_eq!(h.state().layout.tabs().len(), 3);
    assert_eq!(h.query_all_by_label("3D view").count(), 2);
    // Presets keep every view.
    h.get_by_label("View").click();
    h.run();
    h.get_by_label("Stacked").click();
    h.run();
    let a = h.get_by_label("2D slice view").rect();
    assert!(
        h.query_all_by_label("3D view")
            .all(|v| v.rect().bottom() <= a.top() + 1.0)
    );
    h.get_by_label("View").click();
    h.run();
    h.get_by_label("All in tabs").click();
    h.run();
    assert_eq!(h.state().layout.tabs().len(), 3);
    assert_eq!(h.state().layout.dock.iter_leaves().count(), 1);
    // Hiding the slice row closes its view; showing it brings the view back.
    h.state_mut().doc.rows[1].visible = false;
    h.run();
    assert!(!h.state().layout.has(Tab::Slice(slice)));
    h.state_mut().doc.rows[1].visible = true;
    h.run();
    assert!(h.state().layout.has(Tab::Slice(slice)));
}

#[test]
fn the_layout_is_saved_with_the_graph() {
    // REQ: UI-7 ("layout state serialises/restores"), UI-9
    use nablab::views::{Preset, Tab};
    let mut h = docked_harness();
    type_expr(&mut h, "z = x y / 10");
    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "slice x = 1");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    let cam = nablab::camera::Camera {
        yaw: 1.25,
        ..Default::default()
    };
    h.state_mut().layout.add_view3d(cam);
    h.state_mut().layout.apply(Preset::Stacked);
    h.run();
    let saved = h.state().to_json();
    assert!(saved.contains("\"layout\""), "{saved}");

    let mut h = docked_harness();
    h.state().files.inject("layout.json", &saved);
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    let slice = h.state().doc.rows[1].id;
    let mut tabs = h.state().layout.tabs();
    tabs.sort_by_key(|t| format!("{t:?}"));
    assert_eq!(
        tabs,
        vec![Tab::Slice(slice), Tab::View3d(0), Tab::View3d(1)]
    );
    assert_eq!(h.state().layout.views3d[&1].camera.yaw, 1.25);
    assert_eq!(h.state().to_json(), saved);
    // A graph with just the main view saves no layout.
    let h = harness();
    assert!(!h.state().to_json().contains("layout"));
}

#[test]
fn export_png_asks_for_a_size_then_draws_the_view_offscreen() {
    // REQ: UI-9, D-48 (sizes and read-back are unit-tested in export.rs; the GPU path in export_png_on_the_gpu)
    let mut h = harness();
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().exporter.dialog.is_none());
    h.event(Event::Key {
        key: Key::E,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND | Modifiers::SHIFT,
    });
    h.run();
    let d = h.state().exporter.dialog.clone().expect("size dialog");
    // Starts at twice the view's size.
    assert_eq!(
        d.size,
        [
            (d.view.x * 2.0).round() as u32,
            (d.view.y * 2.0).round() as u32
        ]
    );
    h.get_by_label("1920 × 1080").click();
    h.run();
    assert_eq!(
        h.state().exporter.dialog.as_ref().unwrap().size,
        [1920, 1080]
    );
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().exporter.dialog.is_none() && !h.state().exporter.busy());

    // Without a GPU (this harness) the export says why it failed.
    h.event(Event::Key {
        key: Key::E,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND | Modifiers::SHIFT,
    });
    h.run();
    h.get_by_label("Export").click();
    h.run();
    let msg = h.state().files.message.clone();
    assert!(
        msg.as_ref()
            .is_some_and(|(m, err)| *err && m.contains("no GPU")),
        "{msg:?}"
    );
}

/// Whether wgpu finds any adapter here (CI machines without a GPU or software renderer skip GPU tests).
fn have_gpu() -> bool {
    use eframe::egui_wgpu::wgpu;
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let found = !pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all())).is_empty();
    if !found {
        eprintln!("no GPU adapter: skipping");
    }
    found
}

#[test]
fn export_png_on_the_gpu() {
    // REQ: UI-9 ("PNG of given size produced"), D-48: the view drawn offscreen at the chosen size, with its labels.
    if !have_gpu() {
        return;
    }
    let out = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, Vec<u8>)>::new()));
    let sink = out.clone();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1000.0, 700.0))
        .with_max_steps(16)
        // egui_dock's splitter (two docked views) has no accessible name.
        .with_accessibility_check(false)
        .wgpu()
        .build_eframe(move |cc| {
            let mut app = NablabApp::new(cc);
            let sink = sink.clone();
            app.png_sink = Some(Box::new(move |name: &str, png: &[u8]| {
                sink.lock().unwrap().push((name.to_owned(), png.to_vec()));
            }));
            app
        });
    h.run();
    type_expr(&mut h, "z = x^2/10 - y^2/10");
    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "slice z = 1");
    h.key_press(Key::Escape);
    let row = h.state().doc.rows[0].id;
    for _ in 0..100 {
        h.run();
        if !h.state().jobs.busy(row) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let slice = nablab::views::Tab::Slice(h.state().doc.rows[1].id);
    let main = nablab::views::Tab::View3d(0);
    for (tab, size, file) in [
        (main, [640u32, 360u32], "nablab-3d.png"),
        (main, [300, 500], "nablab-3d.png"),
        (slice, [400, 400], "nablab-slice-2.png"),
    ] {
        let ctx = h.ctx.clone();
        h.state_mut().export(&ctx, tab);
        h.run();
        h.state_mut().exporter.dialog.as_mut().unwrap().size = size;
        h.get_by_label("Export").click();
        h.run();
        h.run();
        let (name, png) = out.lock().unwrap().pop().expect("exported");
        if let Ok(dir) = std::env::var("NABLAB_TEST_OUT") {
            // To look at the images: NABLAB_TEST_OUT=<dir> cargo test --test ui export_png_on_the_gpu
            std::fs::write(format!("{dir}/{}x{}-{name}", size[0], size[1]), &png).unwrap();
        }
        assert_eq!(name, file);
        let decoder = png::Decoder::new(std::io::Cursor::new(&png));
        let mut reader = decoder.read_info().unwrap();
        let (w, ht) = (reader.info().width, reader.info().height);
        assert_eq!([w, ht], size);
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut buf).unwrap();
        let px: Vec<&[u8]> = buf.chunks(4).collect();
        assert!(px.iter().all(|p| p[3] == 255), "opaque");
        // Background, the surface's colour, lines and anti-aliased text: many distinct colours.
        let distinct: std::collections::HashSet<&[u8]> = px.iter().copied().collect();
        assert!(distinct.len() > 100, "{} colours", distinct.len());
        let bg = px[0];
        let drawn = px.iter().filter(|p| **p != bg).count();
        assert!(drawn > px.len() / 20, "{drawn} drawn pixels");
    }
}

fn click_at(h: &mut Harness<'_, NablabApp>, pos: Pos2) {
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run();
}

#[test]
fn row_menu_turns_on_learning_tools() {
    // REQ: D-41 (row menu: level curves, gradient field, critical points, constrained extrema)
    let mut h = harness();
    type_expr(&mut h, "z = x^2 + y^2 - 2x");
    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "x^2 + y^2 = 4");
    h.key_press(Key::Escape);
    h.run();
    let (f, g) = (h.state().doc.rows[0].id, h.state().doc.rows[1].id);
    h.get_by_label("Show expression 1").click_secondary();
    h.run();
    h.get_by_label("Learning tools");
    h.get_by_label("Critical points").click();
    h.run();
    h.get_by_label("Level curves below").click();
    h.run();
    let r = h.state().learn.result(f).expect("computed");
    assert!(!r.contours.is_empty());
    let c = r.criticals.as_ref().unwrap();
    assert_eq!(c.points.len(), 1);
    assert!((c.points[0].at[0] - 1.0).abs() < 1e-6 && c.points[0].at[1].abs() < 1e-6);
    assert!(r.critical_points.iter().any(|(_, k)| k.contains("min")));
    // The constraint list offers the circle; picking it finds the extrema on it (x = ±2).
    assert_eq!(
        nablab::learn::constraint_candidates(&mut h.state_mut().doc, f),
        vec![(g, 1)]
    );
    h.state_mut().doc.rows[0].tools.constraint = Some(g);
    h.run();
    let r = h.state().learn.result(f).unwrap();
    let pts = &r.constrained.as_ref().expect("constrained").points;
    assert!(pts.iter().any(|p| (p.at[0] + 2.0).abs() < 1e-6));
    assert!(pts.iter().any(|p| (p.at[0] - 2.0).abs() < 1e-6));
    // The menu isn't offered for rows that aren't explicit surfaces.
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("Show expression 2").click_secondary();
    h.run();
    assert!(h.query_by_label("Learning tools").is_none());
}

#[test]
fn pinned_point_card_shows_tangent_plane_and_directional_derivative() {
    // REQ: D-41 (point card: tangent plane, traces, gradient, directional derivative with a draggable direction)
    let mut h = harness();
    type_expr(&mut h, "z = x^2 + y^2");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    let c = view_centre(&h);
    click_at(&mut h, c);
    let probe = h.state().inspector.pinned.clone().expect("pinned");
    h.get_by_label("Tangent plane").click();
    h.run();
    h.get_by_label("Directional derivative").click();
    h.run();
    assert!(h.state().point_tools.tangent_plane && h.state().point_tools.directional);
    // The card shows the tangent plane's equation and D_u f in the chosen direction.
    h.get_by_label_contains("tangent plane: z = ");
    h.get_by_label_contains("D_u f = ∇f·u = ");
    assert!(h.query_all_by_label_contains("direction (°)").count() > 0);
    // Dragging the arrow's tip turns the direction.
    let handle = h.get_by_label("direction handle").rect().center();
    let before = h.state().point_tools.angle;
    h.drag_at(handle);
    h.run();
    for step in 1..=5 {
        h.hover_at(handle + Vec2::new(0.0, -12.0 * step as f32));
        h.run();
    }
    h.event(Event::PointerButton {
        pos: handle + Vec2::new(0.0, -60.0),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
    assert_ne!(
        h.state().point_tools.angle,
        before,
        "dragging turns the arrow"
    );
    assert!(probe.world.iter().all(|v| v.is_finite()));
}

#[test]
fn row_menu_copies_the_expression_as_latex_or_text() {
    // REQ: IN-7 ("Copy as LaTeX" output), D-17
    let mut h = harness();
    type_expr(&mut h, "z = sqrt(x)/2");
    h.key_press(Key::Escape);
    h.run();
    let copied = |h: &mut Harness<'_, NablabApp>, button: &str| {
        h.get_by_label("Show expression 1").click_secondary();
        h.run();
        h.get_by_label(button).click();
        h.step();
        let text = h
            .output()
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t.clone()),
                _ => None,
            });
        h.run();
        assert!(h.query_by_label(button).is_none(), "menu closes");
        text.expect("copied")
    };
    assert_eq!(copied(&mut h, "Copy as LaTeX"), "z = \\frac{\\sqrt{x}}{2}");
    assert_eq!(copied(&mut h, "Copy as text"), "z = sqrt(x) / 2");
}

#[test]
fn about_window_shows_version_licence_and_notices() {
    // REQ: §10.4 (third-party notices reachable in every build)
    let mut h = harness();
    h.get_by_label("Help").click();
    h.run();
    h.get_by_label("About Nablab…").click();
    h.run();
    h.get_by_label(&format!("Nablab {}", env!("CARGO_PKG_VERSION")));
    h.get_by_label_contains("PolyForm Strict");
    h.get_by_label("Third-party notices and licences");
}

#[test]
fn guide_opens_from_help_and_adds_its_examples_to_the_graph() {
    // REQ: D-52, D-53 (guide in the app; its examples can be added)
    let mut h = harness();
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::F1);
    h.run();
    assert!(h.state().help.guide_open, "F1 opens the guide");
    h.get_by_label("Nablab guide");
    // "Add to graph" on the first example fills the empty row.
    h.query_all_by_role_and_label(egui::accesskit::Role::Button, "Add to graph")
        .next()
        .unwrap()
        .click();
    h.run();
    assert_eq!(h.state().doc.rows[0].text, "z = x^2/10 - y^2/10");
    let rows = h.state().doc.rows.len();
    h.query_all_by_role_and_label(egui::accesskit::Role::Button, "Add to graph")
        .nth(1)
        .unwrap()
        .click();
    h.run();
    assert_eq!(h.state().doc.rows.len(), rows + 2, "two more rows");
    // The contents jump to a section (scrolling the first example out of view).
    let first = h
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "Add to graph")
        .next()
        .unwrap()
        .rect();
    h.get_by_role_and_label(egui::accesskit::Role::Link, "Several views")
        .click();
    h.run();
    let moved = h
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "Add to graph")
        .next()
        .map(|n| n.rect());
    assert_ne!(moved, Some(first), "scrolled");
}

#[test]
fn examples_open_from_help_and_ask_before_replacing_a_graph() {
    // REQ: D-52, D-53 (examples gallery)
    let mut h = harness();
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("Help").click();
    h.run();
    h.get_by_label("Examples").click();
    h.run();
    assert!(h.state().help.examples_open);
    // An empty graph is replaced right away.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Saddle")
        .click();
    h.run();
    assert!(!h.state().help.examples_open);
    assert_eq!(h.state().doc.rows[0].text, "z = x^2/10 - y^2/10");
    assert!(
        h.state()
            .files
            .message
            .as_ref()
            .unwrap()
            .0
            .contains("Saddle")
    );
    // A graph with something in it: asked first.
    h.state_mut().help.examples_open = true;
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Egg crate")
        .click();
    h.run();
    // Owner review (D-67): a dialog over the app, not a line in the gallery.
    h.get_by_label("Replace the current graph?");
    h.get_by_label_contains("Opening “Egg crate” replaces the graph");
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().doc.rows[0].text, "z = x^2/10 - y^2/10");
    assert!(h.query_by_label("Replace the current graph?").is_none());
    // A double-click on a card: the second click lands beside the dialog and leaves it open.
    let card = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Egg crate")
        .rect()
        .center();
    click_at(&mut h, card);
    click_at(&mut h, card);
    h.get_by_label("Replace the current graph?");
    // Esc cancels.
    h.key_press(Key::Escape);
    h.run();
    assert!(h.query_by_label("Replace the current graph?").is_none());
    assert!(h.state().help.examples_open);
    // Enter replaces (the Replace button has focus).
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Egg crate")
        .click();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().doc.rows[0].text, "z = 2 sin(x) cos(y)");
}

/// Regenerates the gallery thumbnails in `docs/examples/thumbs/` (D-53), drawing each example with the PNG export:
/// `cargo test -p nablab --test ui make_example_thumbnails -- --ignored` (set `NABLAB_THUMBS=id,…` for only some)
#[test]
#[ignore = "writes files; run by hand after changing the examples"]
fn make_example_thumbnails() {
    assert!(have_gpu(), "needs a GPU");
    let out = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Vec<u8>>::new()));
    let sink = out.clone();
    let mut h = Harness::builder()
        .with_size(Vec2::new(1200.0, 800.0))
        .with_max_steps(16)
        .with_theme(egui::Theme::Light)
        .with_accessibility_check(false)
        .wgpu()
        .build_eframe(move |cc| {
            let mut app = NablabApp::new(cc);
            let sink = sink.clone();
            app.png_sink = Some(Box::new(move |_: &str, png: &[u8]| {
                sink.lock().unwrap().push(png.to_vec());
            }));
            app
        });
    h.run();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/thumbs");
    // NABLAB_THUMBS=id,id… redraws only those.
    let only: Option<Vec<String>> = std::env::var("NABLAB_THUMBS")
        .ok()
        .map(|v| v.split(',').map(str::to_owned).collect());
    for e in nablab::examples::list() {
        if only.as_ref().is_some_and(|o| !o.contains(&e.id)) {
            continue;
        }
        h.state_mut().open_example(&e.id);
        for _ in 0..3 {
            h.run();
        }
        for _ in 0..200 {
            h.run();
            let st = h.state_mut();
            let ids: Vec<u64> = st.doc.rows.iter().map(|r| r.id).collect();
            if ids.iter().all(|id| !st.jobs.busy(*id)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        for _ in 0..5 {
            h.run();
        }
        let size = [352, 264];
        h.state_mut().exporter.queue(
            nablab::views::Tab::View3d(0),
            // Drawn as a 480 × 360 view, so the gizmo and labels take less room.
            Vec2::new(480.0, 360.0),
            size,
            &e.id,
        );
        h.run();
        h.run();
        let png = out.lock().unwrap().pop().expect("exported");
        std::fs::write(dir.join(format!("{}.png", e.id)), png).unwrap();
    }
}

#[test]
fn undefined_letters_offer_sliders_and_enter_makes_them_all() {
    // REQ: IN-9, D-57
    let mut h = harness();
    type_expr(&mut h, "z = a x^2");
    h.get_by_label_contains("'a' is not defined");
    h.get_by_label("add slider:");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "a")
        .click();
    h.run();
    let texts = |h: &Harness<'_, NablabApp>| -> Vec<String> {
        h.state().doc.rows.iter().map(|r| r.text.clone()).collect()
    };
    assert_eq!(texts(&h), ["z = a x^2", "a = 1"]);
    assert!(h.query_by_label_contains("⚠").is_none());
    h.get_by_label("Value of a");
    h.get_by_label_contains("surface, z as a function");

    // Enter in a row with several undefined letters adds a slider for each, then a new row.
    let mut h = harness();
    type_expr(&mut h, "z = k x + m y");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(texts(&h), ["z = k x + m y", "k = 1", "m = 1", ""]);
    assert_eq!(h.state().list.editing, Some(h.state().doc.rows[3].id));
    h.get_by_label("Value of k");
    h.get_by_label("Value of m");
}

#[test]
fn a_slider_drives_the_rows_that_use_it() {
    // REQ: IN-9, D-58
    let mut h = harness();
    type_expr(&mut h, "a = 2");
    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "f(x, y) = a x y");
    h.key_press(Key::Escape);
    h.run();
    // The function of x and y is drawn (D-59).
    h.get_by_label_contains("surface, z as a function");
    let plot =
        |h: &mut Harness<'_, NablabApp>| h.state_mut().doc.rows[1].analysis().plot().cloned();
    let before = plot(&mut h);
    // Keyboard on the slider moves the value; the row's text follows.
    h.get_by_label("Value of a").focus();
    h.run();
    h.key_press(Key::ArrowRight);
    h.run();
    let text = h.state().doc.rows[0].text.clone();
    assert_ne!(text, "a = 2", "slider didn't move");
    assert!(text.starts_with("a = 2."), "{text}");
    assert_ne!(plot(&mut h), before);

    // Play animates the value; Pause stops it.
    h.get_by_label("Play a").click();
    for _ in 0..5 {
        h.step();
    }
    assert!(h.state().doc.rows[0].slider.playing);
    let moved = h.state().doc.rows[0].text.clone();
    assert_ne!(moved, text);
    h.get_by_label("Pause a").click();
    h.run();
    assert!(!h.state().doc.rows[0].slider.playing);
}

#[test]
fn slider_ends_and_step_are_editable() {
    // REQ: D-58
    let mut h = harness();
    type_expr(&mut h, "b = 3");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("Highest of b").click();
    h.run();
    h.get_by_label("Highest of b").type_text("5");
    h.run();
    assert_eq!(h.state().doc.rows[0].slider.max, "5");
    h.get_by_label("Slider settings for b").click();
    h.run();
    h.get_by_label("Step of b").click();
    h.run();
    h.get_by_label("Step of b").type_text("0.5");
    h.run();
    assert_eq!(h.state().doc.rows[0].slider.step, "0.5");
    h.get_by_label("2×").click();
    h.run();
    assert_eq!(h.state().doc.rows[0].slider.speed, 2.0);
}

fn key_with(h: &mut Harness<'_, NablabApp>, key: Key, modifiers: Modifiers) {
    h.event(Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    });
    h.event(Event::Key {
        key,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers,
    });
    h.run();
}

#[test]
fn the_3d_view_works_from_the_keyboard() {
    // REQ: D-56 (keyboard: arrows rotate, Shift+arrows pan, + / − zoom, X/Y/Z look along an axis, Home resets)
    let mut h = harness();
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("3D view").focus();
    h.run();
    assert!(h.get_by_label("3D view").is_focused());
    let yaw = h.state().view.camera.yaw;
    h.key_press(Key::ArrowRight);
    h.run();
    assert_ne!(h.state().view.camera.yaw, yaw, "rotated");
    assert!(
        h.get_by_label("3D view").is_focused(),
        "arrows keep the focus"
    );
    let x = h.state().doc.view_box.ranges[0];
    key_with(&mut h, Key::ArrowUp, Modifiers::SHIFT);
    assert_ne!(
        h.state().doc.view_box.ranges,
        [
            x,
            h.state().doc.view_box.ranges[1],
            h.state().doc.view_box.ranges[2]
        ]
    );
    let width = |h: &Harness<'_, NablabApp>| {
        let r = h.state().doc.view_box.ranges[0];
        r.max() - r.min()
    };
    // D-69: + / − zoom the view, Alt+ + / − the ranges.
    let before = width(&h);
    h.key_press(Key::Plus);
    h.run();
    assert!(h.state().view.camera.distance < 1.0, "zoomed in");
    assert_eq!(width(&h), before);
    h.key_press(Key::Minus);
    h.run();
    assert!(
        (h.state().view.camera.distance - 1.0).abs() < 1e-9,
        "and out again"
    );
    key_with(&mut h, Key::Plus, Modifiers::ALT);
    assert!(width(&h) < before, "Alt+ zooms the ranges in");
    key_with(&mut h, Key::Minus, Modifiers::ALT);
    assert!((width(&h) - before).abs() < 1e-9, "and out again");
    h.key_press(Key::Z);
    h.run();
    assert!(
        (h.state().view.camera.pitch - std::f64::consts::FRAC_PI_2).abs() < 1e-9,
        "looking down z"
    );
    h.key_press(Key::Home);
    h.run();
    assert_eq!(
        h.state().view.camera.yaw,
        nablab::camera::Camera::default().yaw
    );
}

#[test]
fn the_2d_view_pans_and_zooms_from_the_keyboard() {
    // REQ: D-56
    let mut h = docked_harness();
    type_expr(&mut h, "slice z = 0");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("2D slice view").focus();
    h.run();
    let view =
        |h: &Harness<'_, NablabApp>| h.state().layout.views2d.values().next().cloned().unwrap();
    let before = view(&h);
    h.key_press(Key::ArrowRight);
    h.run();
    assert!(view(&h).center[0] > before.center[0]);
    h.key_press(Key::Plus);
    h.run();
    assert!(view(&h).half_height < before.half_height);
}

#[test]
fn the_row_menu_opens_from_the_keyboard() {
    // REQ: D-56 (Shift+F10 on a focused colour dot)
    let mut h = harness();
    type_expr(&mut h, "z = x y");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.query_by_label("Copy as LaTeX").is_none());
    h.get_by_label("Show expression 1").focus();
    h.run();
    key_with(&mut h, Key::F10, Modifiers::SHIFT);
    h.get_by_label("Copy as LaTeX");
}

#[test]
fn appearance_settings_change_contrast_colours_and_text_size() {
    // REQ: D-56
    let mut h = harness();
    type_expr(&mut h, "z = x y");
    h.key_press(Key::Escape);
    h.run();
    let colour = h.state().doc.rows[0].color;
    assert_eq!(colour, nablab::state::PALETTE[0]);
    h.get_by_label("⚙").click();
    h.run();
    h.get_by_label("High contrast").click();
    h.run();
    assert!(h.state().prefs.high_contrast);
    assert!(h.ctx.global_style().visuals.override_text_color.is_some());
    assert!(h.state().doc.display.high_contrast);
    h.get_by_label("Colour-blind safe").click();
    h.run();
    assert_eq!(
        h.state().doc.rows[0].color,
        nablab::state::PALETTE_COLOR_BLIND[0]
    );
    h.get_by_label("Standard").click();
    h.run();
    assert_eq!(h.state().doc.rows[0].color, colour);
    h.get_by_label("Larger text").click();
    h.run();
    assert!((h.ctx.zoom_factor() - 1.1).abs() < 1e-6);
    assert!((h.state().prefs.text_scale - 1.1).abs() < 1e-6);
}

#[test]
fn tab_reaches_the_3d_view() {
    // REQ: D-56 (every control reachable by keyboard)
    let mut h = harness();
    h.key_press(Key::Escape);
    h.run();
    for _ in 0..80 {
        if h.get_by_label("3D view").is_focused() {
            return;
        }
        h.key_press(Key::Tab);
        h.run();
    }
    panic!("Tab never reached the 3D view");
}

#[test]
fn points_can_be_picked_in_a_2d_view() {
    // REQ: UI-2, UI-6 — owner review (D-67): hover and click on a slice curve in the 2D view.
    let mut h = docked_harness();
    type_expr(&mut h, "z = x^2 + y^2");
    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "slice z = 4");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    h.run();
    let slice = h.state().doc.rows[1].id;
    let rect = h.get_by_label("2D slice view").rect();
    let view = h.state().layout.views2d[&slice].clone();
    let sv = h.state().slicer.view(slice).unwrap();
    // A little off the circle x² + y² = 4 at (2, 0, 4).
    let q = sv.basis.to_plane([2.0, 0.0, 4.0]);
    let on = nablab::views::view2d::screen_at(&view, rect, q);
    let near = on + Vec2::new(4.0, 3.0);
    h.hover_at(near);
    h.run();
    click_at(&mut h, near);
    h.run();
    let p = h
        .state()
        .inspector
        .pinned
        .clone()
        .expect("pinned from the 2D view");
    assert_eq!(p.row, h.state().doc.rows[0].id);
    assert!((p.world[2] - 4.0).abs() < 1e-9, "{:?}", p.world);
    assert!(
        (p.world[0].hypot(p.world[1]) - 2.0).abs() < 1e-9,
        "{:?}",
        p.world
    );
    assert_eq!(h.state().pinned_view, nablab::views::Tab::Slice(slice));
    // The card shows in the 2D view.
    h.get_by_label("Expression 1");
    // Clicking away from the curves unpins.
    click_at(&mut h, rect.center() + Vec2::new(1.0, 1.0));
    h.run();
    assert!(h.state().inspector.pinned.is_none());
}

#[test]
fn points_on_an_intersection_can_be_picked() {
    // REQ: D-71, D-72 — the curve where two surfaces meet is found automatically; a click near it pins a point on
    // it, and the card names both rows.
    let mut h = harness();
    type_expr(&mut h, "z = x^2 + y^2");
    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "z = 4");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    h.run();
    let ids: Vec<u64> = h.state().doc.rows.iter().map(|r| r.id).collect();
    assert!(
        h.state()
            .intersections
            .between(ids[0], ids[1])
            .is_some_and(|m| m.is_curve()),
        "the circle is found"
    );
    let rect = h.get_by_label("3D view").rect();
    let vb = h.state().doc.view_box;
    let frame = h
        .state()
        .view
        .camera
        .frame(vb.box_radius(), [rect.width(), rect.height()]);
    // Near the front of the circle x² + y² = 4 at height 4.
    let w: [f64; 3] = [2.0, 0.3, 4.0];
    let w = [
        2.0 * w[0] / w[0].hypot(w[1]),
        2.0 * w[1] / w[0].hypot(w[1]),
        4.0,
    ];
    let (s, _) = frame
        .project(glam::DVec3::from_array(vb.to_box(w)))
        .unwrap();
    let at = rect.min + Vec2::new(s.x as f32 + 3.0, s.y as f32 - 2.0);
    click_at(&mut h, at);
    h.run();
    let p = h
        .state()
        .inspector
        .pinned
        .clone()
        .expect("pinned on the circle");
    assert_eq!((p.row, p.meets), (ids[0], Some(ids[1])));
    assert!((p.world[2] - 4.0).abs() < 1e-3, "{:?}", p.world);
    assert!(
        (p.world[0].hypot(p.world[1]) - 2.0).abs() < 1e-3,
        "{:?}",
        p.world
    );
    h.get_by_label("Expressions 1 and 2");
    // Turning intersections off in the settings removes them.
    h.state_mut().doc.display.show_intersections = false;
    h.run();
    assert!(h.state().intersections.between(ids[0], ids[1]).is_none());
}

#[test]
fn typing_an_inequality_draws_a_region() {
    // REQ: IN-10, D-75 — an inequality is a region: described as such and meshed (shell + caps).
    let mut h = harness();
    type_expr(&mut h, "0 <= z <= 4 - x^2 - y^2");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label_contains("region");
    let id = h.state().doc.rows[0].id;
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    assert!(!h.state().jobs.ready(id).unwrap().mesh.is_empty());
    // `=` mixed in explains itself.
    let mut h = harness();
    type_expr(&mut h, "0 <= z = 1");
    h.get_by_label_contains("not =");
}

#[test]
fn integrals_show_their_value_and_start_from_buttons() {
    // REQ: D-80 — a typed integral shows ∬ … = value; the ∬ Integrate button starts a row with the function
    // selected; a region's menu starts one over that region.
    let mut h = harness();
    type_expr(&mut h, "integrate x^2 + y^2 over x^2 + y^2 <= 4");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label_contains("double integral");
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    h.get_by_label("= 25.13274");

    // The button: a new row "integrate 1 over " with the 1 selected, so typing replaces it.
    h.get_by_label("∬ Integrate").click();
    h.run();
    h.run();
    let st = h.state();
    let row = st.doc.rows.last().unwrap();
    assert_eq!(st.list.editing, Some(row.id));
    assert!(row.text.starts_with("integrate 1 over"), "{}", row.text);
    type_expr(&mut h, "x");
    assert!(
        h.state()
            .doc
            .rows
            .last()
            .unwrap()
            .text
            .starts_with("integrate x over"),
        "{}",
        h.state().doc.rows.last().unwrap().text
    );

    // A region's menu.
    let mut h = harness();
    type_expr(&mut h, "x^2 + y^2 + z^2 <= 9");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("Show expression 1").click_secondary();
    h.run();
    h.get_by_label("∬ Integrate over this region").click();
    h.run();
    h.run();
    let texts: Vec<String> = h.state().doc.rows.iter().map(|r| r.text.clone()).collect();
    assert_eq!(
        texts,
        [
            "x^2 + y^2 + z^2 <= 9",
            "integrate 1 over x^2 + y^2 + z^2 <= 9"
        ]
    );
}

#[test]
fn vector_fields_draw_arrows_and_flow_lines_from_the_pinned_point() {
    // REQ: D-83, D-84 (field rows draw arrows with a legend; the card shows F, div F and curl F and starts flow
    // lines; the row menu sets the density, arrows only on slices, and clears flow lines)
    let mut h = harness();
    type_expr(&mut h, "F(x, y, z) = (1 - y, x, 0)");
    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "z = 0");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    let field = h.state().doc.rows[0].id;
    h.get_by_label_contains("vector field");
    let built = h.state().fields.built(field).expect("arrows");
    assert_eq!(built.arrows, 8 * 8 * 8);
    assert!(built.legend.is_some());
    // Pin the point at the centre of the plane z = 0 (the origin): F = (1, 0, 0), div F = 0, curl F = (0, 0, 2).
    let c = view_centre(&h);
    click_at(&mut h, c);
    let probe = h.state().inspector.pinned.clone().expect("pinned");
    h.get_by_label_contains("F (expression 1)");
    h.get_by_label_contains("div F = 0");
    h.get_by_label_contains("curl F = (0, 0, 2)");
    h.get_by_label("Flow line from here").click();
    h.run();
    assert_eq!(h.state().doc.rows[0].field.flows, vec![probe.world]);
    let built = h.state().fields.built(field).unwrap();
    assert_eq!(built.flows.len(), 1);
    assert!(built.flows[0].len() > 10);
    h.get_by_label("Show the arrows at this point").click();
    h.run();
    assert!(h.state().point_tools.field_arrows);
    // The row menu.
    h.get_by_label("Show expression 1").click_secondary();
    h.run();
    h.get_by_label("Only on slices").click();
    h.run();
    assert!(h.state().doc.rows[0].field.only_on_slices);
    h.get_by_label_contains("add a slice row");
    h.get_by_label("Clear flow lines (1)").click();
    h.run();
    assert!(h.state().doc.rows[0].field.flows.is_empty());
}

#[test]
fn line_integrals_show_their_value_and_the_theorem_check() {
    // REQ: D-86, D-87 — `integrate F along <curve>` shows ∮ … = value and, for a closed plane curve, Green's
    // theorem's double integral; a field defined in another row works by name; a curve's menu starts one along it.
    let mut h = harness();
    type_expr(&mut h, "F(x, y, z) = (-y, x, 0)");
    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "integrate F along (cos t, sin t, 0), 0 <= t <= 2pi");
    h.key_press(Key::Escape);
    h.run();
    h.run();
    h.get_by_label("= 6.283185");
    h.get_by_label_contains("Green's theorem: ∬ (∂Q/∂x − ∂P/∂y) dA = 6.283185");
    let row = h.state().doc.rows[1].id;
    let r = h.state().jobs.lines.result(row).expect("computed");
    assert!(r.closed && r.work && !r.objects.is_empty());

    // A curve's menu.
    let mut h = harness();
    type_expr(&mut h, "(cos t, sin t, t/5)");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().doc.rows[0].bounds[0] = ["0".into(), "4pi".into()];
    h.run();
    h.get_by_label("Show expression 1").click_secondary();
    h.run();
    h.get_by_label("∫ Integrate along this curve").click();
    h.run();
    h.run();
    let texts: Vec<String> = h.state().doc.rows.iter().map(|r| r.text.clone()).collect();
    assert_eq!(
        texts[1],
        "integrate 1 along (cos t, sin t, t/5), 0 <= t <= 4pi"
    );
    // Its value: the length of two turns, 4π √(1 + 1/25).
    h.key_press(Key::Escape);
    h.run();
    h.run();
    let id = h.state().doc.rows[1].id;
    let v = h.state().jobs.lines.result(id).expect("computed").value;
    assert!((v - 4.0 * std::f64::consts::PI * (1.0f64 + 1.0 / 25.0).sqrt()).abs() < 1e-9);
}

#[test]
fn surface_integrals_show_their_value_and_start_from_menus() {
    // REQ: D-89, D-90 — `integrate F across <surface>` shows ∯ … = value (here the flux of (x, y, z) out of a ball of
    // radius 2: 32π); a region's menu starts one across its boundary, a surface's across itself.
    let mut h = harness();
    type_expr(&mut h, "F(x, y, z) = (x, y, z)");
    h.key_press(Key::Enter);
    h.run();
    type_expr(
        &mut h,
        "integrate F across boundary of x^2 + y^2 + z^2 <= 4",
    );
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label_contains("flux integral · closed, outward");
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    h.get_by_label("= 100.531");
    let row = h.state().doc.rows[1].id;
    let r = h.state().jobs.surfaces.result(row).expect("built");
    assert!(r.closed && r.flux && !r.objects.is_empty());

    // A region's menu: across its boundary.
    let mut h = harness();
    type_expr(&mut h, "0 <= z <= 4 - x^2 - y^2");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("Show expression 1").click_secondary();
    h.run();
    h.get_by_label("∯ Integrate across its boundary").click();
    h.run();
    h.run();
    assert_eq!(
        h.state().doc.rows[1].text,
        "integrate 1 across boundary of 0 <= z <= 4 - x^2 - y^2"
    );

    // A parametric surface's menu: across it, with its parameter ranges.
    let mut h = harness();
    type_expr(&mut h, "(u cos v, u sin v, u)");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().doc.rows[0].bounds = [["0".into(), "2".into()], ["0".into(), "2pi".into()]];
    h.run();
    h.get_by_label("Show expression 1").click_secondary();
    h.run();
    h.get_by_label("∬ Integrate across this surface").click();
    h.run();
    h.run();
    assert_eq!(
        h.state().doc.rows[1].text,
        "integrate 1 across (u cos v, u sin v, u), 0 <= u <= 2, 0 <= v <= 2pi"
    );
    // Its value: the cone's area, π r ℓ = π · 2 · 2√2.
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    h.get_by_label("= 17.77153");

    // A function definition's menu: across the graph it draws (its text isn't a surface, D-93 review).
    let mut h = harness();
    type_expr(&mut h, "f(x, y) = x y / 20");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("Show expression 1").click_secondary();
    h.run();
    h.get_by_label("∬ Integrate across this surface").click();
    h.run();
    h.run();
    let text = h.state().doc.rows[1].text.clone();
    assert!(
        text.starts_with("integrate 1 across z = ")
            && text.ends_with(" over −10 <= x <= 10, −10 <= y <= 10"),
        "{text}"
    );
    assert!(
        h.state_mut().doc.rows[1].analysis().error().is_none(),
        "{text}"
    );
}

#[test]
fn clicking_anywhere_in_a_row_edits_it() {
    // REQ: IN-1, D-77, D-91 — a click anywhere in a row that no control takes opens its editor: right of the math
    // and value, on the status line, right of the status line.
    fn click(h: &mut Harness<'_, NablabApp>, pos: Pos2) {
        h.hover_at(pos);
        h.run();
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        h.run();
        h.run();
    }
    let mut h = harness();
    type_expr(&mut h, "integrate x^2 + y^2 over x^2 + y^2 <= 4");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    h.run();
    let id = h.state().doc.rows[0].id;
    let value = h.get_by_label("= 25.13274").rect();
    let status = h.get_by_label_contains("double integral").rect();
    let remove = h.get_by_label("×").rect();
    let spots = [
        // Right of the value, on the math line.
        Pos2::new((value.right() + remove.left()) / 2.0, value.center().y),
        // On the status text, and right of it.
        status.center(),
        Pos2::new(remove.left() - 4.0, status.center().y),
        // The value itself.
        value.center(),
    ];
    for p in spots {
        assert_eq!(h.state().list.editing, None, "{p:?}");
        click(&mut h, p);
        assert_eq!(
            h.state().list.editing,
            Some(id),
            "click at {p:?} didn't edit"
        );
        h.key_press(Key::Escape);
        h.run();
        h.run();
    }
}

#[test]
fn a_share_link_opens_the_same_graph() {
    // REQ: UI-10, D-102 — File > Share link copies a link holding the whole graph; opening it gives the graph back.
    let mut h = harness();
    type_expr(&mut h, "z = sin(x) cos(y)");
    h.key_press(Key::Enter);
    h.run();
    type_expr(&mut h, "x^2 + y^2 + z^2 = 9");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Share link").click();
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        });
    let url = copied.expect("the link was copied");
    assert!(url.starts_with(nablab::share::SITE), "{url}");
    h.run();
    let (message, error) = h.state().files.message.clone().unwrap();
    assert!(!error && message.contains("Link copied"), "{message}");

    let mut other = harness();
    let graph = nablab::share::graph_in(&url[url.find('#').unwrap()..]).unwrap();
    other.state_mut().open_link(graph);
    other.run();
    let texts = |h: &Harness<'_, NablabApp>| {
        h.state()
            .doc
            .rows
            .iter()
            .map(|r| r.text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(texts(&other), texts(&h));
    assert_eq!(other.state().view.camera, h.state().view.camera);
    assert_eq!(other.state().doc.view_box, h.state().doc.view_box);
}

#[test]
fn a_damaged_share_link_says_so_and_keeps_the_graph() {
    // REQ: UI-10, D-102
    let mut h = harness();
    type_expr(&mut h, "z = x y");
    h.key_press(Key::Escape);
    h.run();
    let graph = nablab::share::graph_in("#g=AAAA").unwrap();
    h.state_mut().open_link(graph);
    h.run();
    let (message, error) = h.state().files.message.clone().unwrap();
    assert!(error, "{message}");
    assert_eq!(h.state().doc.rows[0].text, "z = x y");
}

#[test]
fn export_a_3d_model_from_the_file_menu() {
    // REQ: UI-10, D-102, D-103 — the dialog meshes the visible surfaces and gives the chosen format's files.
    let out = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, Vec<u8>)>::new()));
    let mut h = harness();
    let sink = out.clone();
    h.state_mut().model_export.sink = Some(Box::new(move |name: &str, bytes: &[u8]| {
        sink.lock().unwrap().push((name.to_owned(), bytes.to_vec()));
    }));
    type_expr(&mut h, "z = x^2/10 - y^2/10");
    h.key_press(Key::Escape);
    h.run();
    for (format, files) in [
        ("STL: for 3D printing", vec!["nablab-model.stl"]),
        (
            "OBJ: Blender etc., with colours (+ .mtl)",
            vec!["nablab-model.obj", "nablab-model.mtl"],
        ),
        (
            "glTF (.glb): one file with colours",
            vec!["nablab-model.glb"],
        ),
    ] {
        h.get_by_label("File").click();
        h.run();
        h.get_by_label("Export 3D model…").click();
        h.run();
        h.get_by_label(format).click();
        h.get_by_label("As shown").click();
        h.run();
        h.get_by_label("Export").click();
        // Frame by frame: while meshing, the dialog asks for the next frame (a spinner), so it never settles.
        for _ in 0..2000 {
            h.step();
            if !h.state().model_export.busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!h.state().model_export.busy(), "meshing finished");
        h.run();
        let got: Vec<String> = out
            .lock()
            .unwrap()
            .drain(..)
            .map(|(n, b)| {
                assert!(!b.is_empty());
                n
            })
            .collect();
        assert_eq!(got, files);
        assert!(!h.state().model_export.open, "the dialog closes when done");
    }
}
