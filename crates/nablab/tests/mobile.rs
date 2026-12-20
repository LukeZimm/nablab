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

/// A finger held on `pos` for `frames` frames (1/60 s each), optionally sliding to `slide` first, then lifted.
fn hold(h: &mut Harness<'_, NablabApp>, pos: Pos2, frames: usize, slide: Option<Pos2>) {
    touch(h, 0, TouchPhase::Start, pos);
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    for _ in 0..frames {
        h.step();
    }
    let end = slide.unwrap_or(pos);
    if let Some(to) = slide {
        touch(h, 0, TouchPhase::Move, to);
        h.event(Event::PointerMoved(to));
        h.step();
        h.step();
    }
    touch(h, 0, TouchPhase::End, end);
    h.event(Event::PointerButton {
        pos: end,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.event(Event::PointerGone);
    h.run();
}

/// Taps the keypad keys with these labels, in order.
fn type_keys(h: &mut Harness<'_, NablabApp>, labels: &[&str]) {
    for k in labels {
        let at = key(h, k);
        tap(h, at);
    }
}

/// A phone with the first row being edited from the keypad.
fn editing_phone() -> Harness<'static, NablabApp> {
    let mut h = phone(Vec2::new(390.0, 844.0));
    let at = field(&h);
    tap(&mut h, at);
    assert!(h.state().list.editing.is_some());
    h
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
    // keyboard is kept down (its text field is marked `inputmode="none"`, D-97); a physical key press switches to the
    // system keyboard.
    let mut h = phone(Vec2::new(390.0, 844.0));
    assert!(
        h.query_by_role_and_label(Role::Button, "Backspace")
            .is_none(),
        "no keypad before a touch"
    );
    assert!(
        h.state().touch.native_keyboard(),
        "a mouse: the phone keyboard is allowed"
    );
    let at = field(&h);
    tap(&mut h, at);
    assert!(h.state().list.editing.is_some());
    assert!(
        h.query_by_role_and_label(Role::Button, "Backspace")
            .is_some(),
        "keypad up"
    );
    assert!(
        !h.state().touch.native_keyboard(),
        "phone keyboard kept down"
    );
    for k in ["z", "=", "x", "x²", "+", "y", "x²"] {
        let at = key(&h, k);
        tap(&mut h, at);
    }
    assert_eq!(h.state().doc.rows[0].text, "z=x^2+y^2");
    assert!(h.state().list.editing.is_some(), "still editing");
    let at = key(&h, "Backspace");
    tap(&mut h, at);
    let at = key(&h, "Cursor left");
    tap(&mut h, at);
    let at = key(&h, "f(x)");
    tap(&mut h, at);
    let at = key(&h, "sin");
    tap(&mut h, at);
    assert_eq!(h.state().doc.rows[0].text, "z=x^2+ysin()^");
    // Back to where it was (past the bracket, delete `sin()`, past the `^`, delete it), then Enter: a new row,
    // being edited.
    let at = key(&h, "Cursor right");
    tap(&mut h, at);
    for _ in 0..5 {
        let at = key(&h, "Backspace");
        tap(&mut h, at);
    }
    let at = key(&h, "Cursor right");
    tap(&mut h, at);
    let at = key(&h, "Backspace");
    tap(&mut h, at);
    assert_eq!(h.state().doc.rows[0].text, "z=x^2+y");
    let at = key(&h, "Enter");
    tap(&mut h, at);
    h.run();
    assert_eq!(h.state().doc.rows.len(), 2);
    assert_eq!(h.state().list.editing, Some(h.state().doc.rows[1].id));
    assert!(
        h.query_by_role_and_label(Role::Button, "Backspace")
            .is_some(),
        "keypad still up"
    );
    // A physical keyboard: the keypad gives way.
    h.key_press(egui::Key::A);
    h.run();
    assert!(
        h.query_by_role_and_label(Role::Button, "Backspace")
            .is_none()
    );
    // A mouse: no keypad either, and the touch toggle goes away.
    let mut h = phone(Vec2::new(390.0, 844.0));
    h.get_by_role(Role::TextInput).click();
    h.run();
    assert!(
        h.query_by_role_and_label(Role::Button, "Backspace")
            .is_none()
    );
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

#[test]
fn holding_a_key_offers_its_variants() {
    // REQ: UI-11, D-97 — holding < gives ≤ (typed `<=`); sliding along the variants picks another (θ → ρ); a quick
    // tap types the key itself; holding backspace repeats it.
    let mut h = editing_phone();
    type_keys(&mut h, &["z"]);
    let at = key(&h, "<");
    hold(&mut h, at, 30, None);
    assert_eq!(h.state().doc.rows[0].text, "z<=");
    type_keys(&mut h, &["<", "θ"]);
    assert_eq!(h.state().doc.rows[0].text, "z<=<θ");
    // θ's variants are r, φ, ρ; far to the right is the last one.
    let at = key(&h, "θ");
    hold(&mut h, at, 30, Some(at + Vec2::new(150.0, -60.0)));
    assert_eq!(h.state().doc.rows[0].text, "z<=<θρ");
    // A short hold of a key without variants types it once; a long hold of backspace deletes several characters.
    let at = key(&h, "Backspace");
    hold(&mut h, at, 60, None);
    let left = h.state().doc.rows[0].text.chars().count();
    assert!(left <= 2, "{left} left: {}", h.state().doc.rows[0].text);
    assert!(h.state().list.editing.is_some(), "still editing");
}

#[test]
fn key_presses_vibrate_unless_turned_off() {
    // REQ: UI-11, D-97 — each key press asks for a short vibration; the settings can turn it off.
    let mut h = editing_phone();
    let before = h.state().touch.buzzes;
    type_keys(&mut h, &["1", "2"]);
    assert_eq!(h.state().touch.buzzes, before + 2);
    h.state_mut().prefs.vibrate = false;
    type_keys(&mut h, &["3"]);
    assert_eq!(h.state().touch.buzzes, before + 2);
    assert_eq!(h.state().doc.rows[0].text, "123");
}

#[test]
fn the_phone_keyboard_and_back() {
    // REQ: UI-11, D-97 — the phone-keyboard key (letters page) lets the phone keyboard up and shows a bar with a
    // Math keypad button over it; that button brings the keypad back, and the row stays in edit mode throughout.
    let mut h = editing_phone();
    type_keys(&mut h, &["abc", "Phone keyboard"]);
    assert!(h.state().touch.native_keyboard(), "phone keyboard allowed");
    assert!(
        h.query_by_role_and_label(Role::Button, "Backspace")
            .is_none()
    );
    assert!(h.state().list.editing.is_some(), "still editing");
    let at = h
        .get_by_role_and_label(Role::Button, "Math keypad")
        .rect()
        .center();
    tap(&mut h, at);
    h.run();
    assert!(
        !h.state().touch.native_keyboard(),
        "phone keyboard down again"
    );
    assert!(
        h.query_by_role_and_label(Role::Button, "Backspace")
            .is_some(),
        "keypad back"
    );
    assert!(h.state().list.editing.is_some(), "still editing");
    type_keys(&mut h, &["x"]);
    assert_eq!(h.state().doc.rows[0].text, "x");
}

#[test]
fn the_keypad_waits_for_a_tap_on_the_row() {
    // REQ: UI-11, D-97 — the app starts with its first row in edit mode; touching the graph then mustn't bring up
    // the keypad, and the tap that does bring it up (on the row) mustn't type a key.
    let mut h = phone(Vec2::new(390.0, 844.0));
    let id = h.state().doc.rows[0].id;
    h.state_mut().list.edit(id);
    h.run();
    let row = field(&h);
    let graph = h.get_by_label("3D view").rect().center();
    hold(&mut h, graph, 5, Some(graph + Vec2::new(40.0, 10.0)));
    assert!(
        h.query_by_role_and_label(Role::Button, "Backspace")
            .is_none(),
        "no keypad for a drag on the graph"
    );
    // Tapping the row (in edit mode or not) brings the keypad up.
    tap(&mut h, row);
    assert!(
        h.query_by_role_and_label(Role::Button, "Backspace")
            .is_some(),
        "keypad up"
    );
    assert_eq!(h.state().doc.rows[0].text, "", "nothing typed by the tap");
}

#[test]
fn the_hide_key_ends_the_edit_and_hides_the_keypad() {
    // REQ: UI-11, D-101 — the small ⌄ key in the keypad's bottom-left corner ends the edit (trimming stray spaces, like
    // tapping elsewhere), so the keypad goes; tapping the row brings it back. The bar over the phone keyboard has the
    // same ⌄.
    // Where the row is without the keypad (the keypad's room moves it up).
    let mut h = phone(Vec2::new(390.0, 844.0));
    let row = field(&h);
    tap(&mut h, row);
    type_keys(&mut h, &["x", "+", "y", "abc", "Space", "123"]);
    type_keys(&mut h, &["Hide keypad"]);
    h.run();
    assert!(h.state().list.editing.is_none(), "edit ended");
    assert_eq!(h.state().doc.rows[0].text, "x+y");
    assert!(
        h.query_by_role_and_label(Role::Button, "Hide keypad")
            .is_none(),
        "keypad gone"
    );
    tap(&mut h, row);
    h.run();
    assert!(h.state().list.editing.is_some(), "editing again");
    assert!(
        h.query_by_role_and_label(Role::Button, "Hide keypad")
            .is_some(),
        "keypad back"
    );

    type_keys(&mut h, &["abc", "Phone keyboard"]);
    let at = h
        .get_by_role_and_label(Role::Button, "Hide keyboard")
        .rect()
        .center();
    tap(&mut h, at);
    h.run();
    assert!(h.state().list.editing.is_none(), "edit ended from the bar");
}

#[test]
fn a_row_edited_with_the_phone_keyboard_keeps_it_when_the_keyboard_hides_the_row() {
    // REQ: UI-11, D-101 — the phone keyboard shortens the page and can leave the row being edited out of sight in the
    // list. egui reports no text cursor for a field out of sight, and without one the browser drops its hidden text
    // field and the keyboard closes; the page grows, the row shows, the keyboard opens again: it flashed on and off.
    // The row is scrolled into sight and its field reported meanwhile.
    let mut h = editing_phone();
    for _ in 0..5 {
        type_keys(&mut h, &["7", "Enter"]);
    }
    type_keys(&mut h, &["abc", "Phone keyboard"]);
    assert!(h.state().touch.native_keyboard());
    h.set_size(Vec2::new(390.0, 380.0)); // the phone keyboard is up
    h.run(); // and the list settles: it doesn't bounce up and down
    let editing = h.state().list.editing.expect("still editing");
    assert!(
        h.ctx
            .memory(|m| m.has_focus(nablab::ui::expr_list::text_edit_id(editing)))
    );
    let (row, at) = h.state().list.field_rect.expect("the field was drawn");
    assert_eq!(row, editing);
    let bar = h
        .query_by_label("Hide keyboard")
        .expect("the bar over the phone keyboard")
        .rect();
    assert!(
        at.center().y > 0.0 && at.center().y < bar.top(),
        "the row being edited is scrolled into sight: {at:?}, bar at {bar:?}"
    );
    assert!(
        h.output().platform_output.ime.is_some(),
        "the browser keeps its text field"
    );
}
