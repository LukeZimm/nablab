//! Phones and touch screens (REQ: UI-11; D-94): the split-screen layout, the math keypad, and touch gestures, driven
//! through the real UI with simulated touches (as eframe reports them: touch events plus a primary pointer).

use eframe::egui::{
    self, Event, PointerButton, Pos2, TouchDeviceId, TouchId, TouchPhase, Vec2, accesskit::Role,
};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use nablab::NablabApp;

fn phone(size: Vec2) -> Harness<'static, NablabApp> {
    let mut h = Harness::builder()
        .with_size(size)
        .with_max_steps(16)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut NablabApp| app.show(ui), NablabApp::default());
    h.run();
    h
}

fn touch(h: &Harness<'_, NablabApp>, id: u64, phase: TouchPhase, pos: Pos2) {
    h.event(Event::Touch {
        device_id: TouchDeviceId(0),
        id: TouchId(id),
        phase,
        pos,
        force: None,
    });
}

/// A tap with one finger, as a browser reports it.
fn tap(h: &mut Harness<'_, NablabApp>, pos: Pos2) {
    touch(h, 0, TouchPhase::Start, pos);
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    h.step();
    touch(h, 0, TouchPhase::End, pos);
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.event(Event::PointerGone);
    h.run();
}

/// The keypad key with this label (the lowest node with it: the keypad is at the bottom of the screen).
fn key(h: &Harness<'_, NablabApp>, label: &str) -> Pos2 {
    h.query_all_by_role_and_label(Role::Button, label)
        .map(|n| n.rect().center())
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap_or_else(|| panic!("no key {label}"))
}

fn field(h: &Harness<'_, NablabApp>) -> Pos2 {
    h.query_all_by_role(Role::TextInput)
        .next()
        .expect("a text field")
        .rect()
        .center()
}

#[test]
fn phones_get_a_split_screen() {
    // REQ: UI-11, D-94 — upright: the graph on top, the expressions below, with a divider that moves the split;
    // sideways: the expressions on the left.
    let mut h = phone(Vec2::new(390.0, 844.0));
    let view = h.get_by_label("3D view").rect();
    let list = field(&h);
    assert!(view.bottom() < list.y, "graph above the list");
    assert!(view.width() > 340.0, "full width: {view:?}");
    let divider = h
        .get_by_label("Resize graph and expressions")
        .rect()
        .center();
    h.drag_at(divider);
    h.run();
    h.hover_at(divider - Vec2::new(0.0, 150.0));
    h.run();
    h.drop_at(divider - Vec2::new(0.0, 150.0));
    h.run();
    let smaller = h.get_by_label("3D view").rect();
    assert!(
        smaller.height() < view.height() - 100.0,
        "{smaller:?} vs {view:?}"
    );

    let h = phone(Vec2::new(844.0, 390.0));
    let view = h.get_by_label("3D view").rect();
    assert!(field(&h).x < view.left(), "list left of the graph");
}

#[test]
fn the_keypad_types_into_the_row_on_touch_screens() {
    // REQ: UI-11, D-94 — on a touch screen the keypad replaces the phone keyboard while a row is edited: keys type
    // at the cursor without ending the edit, ⇦ (backspace) and the cursor keys edit, ↵ starts the next row like Enter; the phone
    // keyboard is kept down; a physical key press switches to the system keyboard.
    let mut h = phone(Vec2::new(390.0, 844.0));
    assert!(
        h.query_by_role_and_label(Role::Button, "⇦").is_none(),
        "no keypad before a touch"
    );
    let at = field(&h);
    tap(&mut h, at);
    assert!(h.state().list.editing.is_some());
    assert!(
        h.query_by_role_and_label(Role::Button, "⇦").is_some(),
        "keypad up"
    );
    assert!(
        h.output().platform_output.ime.is_none(),
        "phone keyboard down"
    );
    for k in ["z", "=", "x", "x²", "+", "y", "x²"] {
        let at = key(&h, k);
        tap(&mut h, at);
    }
    assert_eq!(h.state().doc.rows[0].text, "z=x^2+y^2");
    assert!(h.state().list.editing.is_some(), "still editing");
    let at = key(&h, "⇦");
    tap(&mut h, at);
    let at = key(&h, "◀");
    tap(&mut h, at);
    let at = key(&h, "f(x)");
    tap(&mut h, at);
    let at = key(&h, "sin");
    tap(&mut h, at);
    assert_eq!(h.state().doc.rows[0].text, "z=x^2+ysin()^");
    // Back to where it was (past the bracket, delete `sin()`, past the `^`, delete it), then Enter: a new row,
    // being edited.
    let at = key(&h, "▶");
    tap(&mut h, at);
    for _ in 0..5 {
        let at = key(&h, "⇦");
        tap(&mut h, at);
    }
    let at = key(&h, "▶");
    tap(&mut h, at);
    let at = key(&h, "⇦");
    tap(&mut h, at);
    assert_eq!(h.state().doc.rows[0].text, "z=x^2+y");
    let at = key(&h, "↵");
    tap(&mut h, at);
    h.run();
    assert_eq!(h.state().doc.rows.len(), 2);
    assert_eq!(h.state().list.editing, Some(h.state().doc.rows[1].id));
    assert!(
        h.query_by_role_and_label(Role::Button, "⇦").is_some(),
        "keypad still up"
    );
    // A physical keyboard: the keypad gives way.
    h.key_press(egui::Key::A);
    h.run();
    assert!(h.query_by_role_and_label(Role::Button, "⇦").is_none());
    // A mouse: no keypad either, and the touch toggle goes away.
    let mut h = phone(Vec2::new(390.0, 844.0));
    h.get_by_role(Role::TextInput).click();
    h.run();
    assert!(h.query_by_role_and_label(Role::Button, "⇦").is_none());
}

#[test]
fn two_fingers_pinch_to_zoom_and_drag_to_pan() {
    // REQ: UI-11, D-94 — in the 3D view two fingers pinch to zoom the view (D-69) and drag together to pan, without
    // rotating; one finger rotates.
    let mut h = phone(Vec2::new(1000.0, 700.0));
    let c = h.get_by_label("3D view").rect().center();
    let before = h.state().view.camera;
    let (a0, b0) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    touch(&h, 0, TouchPhase::Start, a0);
    h.event(Event::PointerMoved(a0));
    h.event(Event::PointerButton {
        pos: a0,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    touch(&h, 1, TouchPhase::Start, b0);
    h.step();
    // Spread to twice the distance, in steps.
    for k in 1..=8 {
        let s = 40.0 + 5.0 * k as f32;
        let (a, b) = (c - Vec2::new(s, 0.0), c + Vec2::new(s, 0.0));
        touch(&h, 0, TouchPhase::Move, a);
        h.event(Event::PointerMoved(a));
        touch(&h, 1, TouchPhase::Move, b);
        h.step();
    }
    let after = h.state().view.camera;
    assert!(
        (after.distance / before.distance - 0.5).abs() < 0.05,
        "{} → {}",
        before.distance,
        after.distance
    );
    assert_eq!(
        (after.yaw, after.pitch),
        (before.yaw, before.pitch),
        "no rotation"
    );
    // Both fingers move up together: a pan (the ranges move), still no rotation.
    let ranges = h.state().doc.view_box.as_array();
    for k in 1..=5 {
        let up = Vec2::new(0.0, -10.0 * k as f32);
        let (a, b) = (c - Vec2::new(80.0, 0.0) + up, c + Vec2::new(80.0, 0.0) + up);
        touch(&h, 0, TouchPhase::Move, a);
        h.event(Event::PointerMoved(a));
        touch(&h, 1, TouchPhase::Move, b);
        h.step();
    }
    assert_ne!(h.state().doc.view_box.as_array(), ranges, "panned");
    let after = h.state().view.camera;
    assert_eq!(
        (after.yaw, after.pitch),
        (before.yaw, before.pitch),
        "no rotation"
    );
}

#[test]
fn tap_pins_a_point_and_touch_and_hold_only_shows_it() {
    // REQ: UI-11, D-94 — a tap on a surface pins a point (as a click does); touching and holding shows the
    // coordinates under the finger without pinning.
    let mut h = phone(Vec2::new(1000.0, 700.0));
    h.state_mut().doc.rows[0].text = "z = 0".into();
    h.state_mut().list.editing = None;
    h.run();
    h.state_mut().jobs.wait_all(&|| {});
    h.run();
    let c = h.get_by_label("3D view").rect().center();
    // Hold still for over a second.
    touch(&h, 0, TouchPhase::Start, c);
    h.event(Event::PointerMoved(c));
    h.event(Event::PointerButton {
        pos: c,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    let mut shown = false;
    for _ in 0..90 {
        h.step();
        shown |= h.state().inspector.hover.is_some();
    }
    assert!(shown, "coordinates shown while held");
    touch(&h, 0, TouchPhase::End, c);
    h.event(Event::PointerButton {
        pos: c,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.event(Event::PointerGone);
    h.run();
    assert!(h.state().inspector.pinned.is_none(), "not pinned");
    // A tap pins.
    tap(&mut h, c);
    assert!(h.state().inspector.pinned.is_some(), "pinned");
}
