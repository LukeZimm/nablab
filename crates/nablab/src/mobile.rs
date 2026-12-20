//! Touch screens and phones (REQ: UI-11; D-94): which layout the screen gets, whether the last input was a touch,
//! and whether rows are typed with Nablab's own math keypad or the system keyboard.
//!
//! - Phones (short side under [`PHONE_SHORT_SIDE`] points) get a split screen: graph on top, expressions below with a
//!   draggable divider; turned sideways, the expressions sit on the left.
//! - Wider screens (tablets, desktops) keep the desktop layout.
//! - On any touch screen the math keypad replaces the phone keyboard while a row is edited, until a physical key is
//!   pressed or the keypad's phone-keyboard key asks for the system keyboard; a bar over the phone keyboard switches
//!   back (D-97).
//! - On the web the phone keyboard is kept down by marking the browser's hidden text field `inputmode="none"` while
//!   the keypad is in use (D-97): the field keeps the focus, so a physical keyboard still types.

use eframe::egui::{self, Event, Rect};

/// Screens whose shorter side is below this many points are phones.
pub const PHONE_SHORT_SIDE: f32 = 600.0;
/// Limits of the graph's share of a phone's height (the rest is the expression list).
pub const SPLIT_RANGE: std::ops::RangeInclusive<f32> = 0.15..=0.85;

/// How the window is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormFactor {
    /// Desktop layout: expressions in a side panel, docked views.
    Wide,
    /// Phone held upright: graph on top, expressions below.
    PhonePortrait,
    /// Phone on its side: expressions on the left, graph on the right.
    PhoneLandscape,
}

pub fn form_factor(screen: Rect) -> FormFactor {
    let (w, h) = (screen.width(), screen.height());
    if w.min(h) >= PHONE_SHORT_SIDE {
        FormFactor::Wide
    } else if h >= w {
        FormFactor::PhonePortrait
    } else {
        FormFactor::PhoneLandscape
    }
}

/// How rows are typed on a touch screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputMode {
    /// Nablab's math keypad (the phone keyboard stays hidden).
    #[default]
    Keypad,
    /// The system keyboard: the phone's own, or a physical one.
    System,
}

/// Touch state of the app (not saved).
#[derive(Clone, Debug)]
pub struct Touch {
    /// The last pointer input came from a touch screen.
    pub touch: bool,
    pub input: InputMode,
    /// Share of a phone's height (upright) given to the graph.
    pub split: f32,
    pub page: crate::ui::keypad::Page,
    /// Where the keypad was drawn last frame (clicks there don't take focus from the row being edited).
    pub keypad_rect: Option<Rect>,
    /// Whether the keypad was shown last frame.
    pub showing: bool,
    /// Key presses from the keypad (Enter), applied once the row's field has focus again.
    pub pending: Vec<Event>,
    /// Input time of the last touch event.
    last_touch: f64,
    /// The keypad key being held (D-97).
    pub held: Option<crate::ui::keypad::Held>,
    /// Vibrate on key presses (the viewer's preference, D-97).
    pub vibrate: bool,
    /// Vibrations asked for so far (for tests: there is no vibration motor off the web).
    pub buzzes: u32,
    /// Whether the phone keyboard is currently allowed (`None`: not set yet).
    native: Option<bool>,
    /// The row the keypad is for: one whose edit began, or whose field was tapped, on the touch screen (not the row
    /// a mouse or the app's start left in edit mode, D-97).
    pub armed: Option<u64>,
    /// The row in edit mode last frame (`None` before the first frame).
    seen_editing: Option<Option<u64>>,
    /// The width the screen had last frame and the tallest height seen at that width: the phone keyboard shortens the
    /// window, which mustn't turn an upright phone's layout sideways (D-97).
    tall: Option<(f32, f32)>,
}

impl Default for Touch {
    fn default() -> Self {
        Self {
            touch: false,
            input: InputMode::Keypad,
            split: 0.55,
            page: crate::ui::keypad::Page::default(),
            keypad_rect: None,
            showing: false,
            pending: Vec::new(),
            last_touch: f64::NEG_INFINITY,
            held: None,
            vibrate: true,
            buzzes: 0,
            native: None,
            armed: None,
            seen_editing: None,
            tall: None,
        }
    }
}

impl Touch {
    /// Notes what kind of input this frame brought: touches switch to touch mode, a mouse back out of it, and a
    /// physical key while the keypad is up switches to the system keyboard.
    pub fn observe(&mut self, ctx: &egui::Context) {
        self.observe_with(ctx, web::touch_pointer());
    }

    /// [`Self::observe`], given what the browser said the last pointer was (`Some(true)`: a finger or pen), where it
    /// says. That beats guessing from egui's events: a tap's `pointerdown` comes before its `touchstart`, and eframe
    /// runs a frame for it in between, which looked like a mouse press and let the phone keyboard up (D-101).
    pub fn observe_with(&mut self, ctx: &egui::Context, touch_pointer: Option<bool>) {
        let (touched, mouse, typed) = ctx.input(|i| {
            let touched = i.events.iter().any(|e| matches!(e, Event::Touch { .. }));
            if touched {
                self.last_touch = i.time;
            }
            // Pointer events that a touch brings with it (also when they arrive a frame apart) aren't a mouse.
            let mouse = !touched
                && !i.any_touches()
                && i.time - self.last_touch > 1.0
                && i.events
                    .iter()
                    .any(|e| matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. }));
            let typed = i.events.iter().any(|e| match e {
                Event::Text(t) => !t.is_empty(),
                Event::Key { pressed: true, .. } => true,
                _ => false,
            });
            (touched, mouse, typed)
        });
        if let Some(touch) = touch_pointer {
            self.touch = touch;
        } else if touched {
            self.touch = true;
        } else if mouse {
            self.touch = false;
        }
        if typed && self.showing {
            self.input = InputMode::System;
        }
    }

    /// Notes which row the keypad is for, given the row in edit mode and whether its field was just touched.
    /// The row the app starts with in edit mode doesn't count: the keypad waits for a tap.
    pub fn arm(&mut self, editing: Option<u64>, field_tapped: bool) {
        if editing.is_none() {
            self.armed = None;
        } else if self.touch
            && (self.seen_editing.is_some_and(|seen| seen != editing) || field_tapped)
        {
            self.armed = editing;
        }
        self.seen_editing = Some(editing);
    }

    /// The screen to lay out for: on a touch screen, as tall as it has been at this width, so the phone keyboard
    /// (which shortens the window) doesn't change the layout; turning the phone (a new width) starts afresh.
    pub fn layout_screen(&mut self, screen: Rect) -> Rect {
        let (w, h) = (screen.width(), screen.height());
        let tall = match self.tall {
            Some((tw, th)) if (tw - w).abs() < 1.0 => th.max(h),
            _ => h,
        };
        self.tall = Some((w, tall));
        if self.touch {
            Rect::from_min_size(screen.min, egui::vec2(w, tall))
        } else {
            screen
        }
    }

    /// Whether a row being edited (`editing`) gets the keypad or the keyboard bar.
    pub fn editing_by_touch(&self, editing: Option<u64>) -> bool {
        editing.is_some() && self.armed == editing
    }

    /// Whether the keypad is shown: on a touch screen while a row is edited, unless the system keyboard was chosen.
    /// It only comes up once the finger is lifted (`pointer_down` false), so the layout doesn't move under a touch
    /// that may be going somewhere else.
    pub fn keypad_visible(&self, editing: bool, pointer_down: bool) -> bool {
        self.touch && editing && self.input == InputMode::Keypad && (self.showing || !pointer_down)
    }

    /// Whether the bar that switches back from the system keyboard to the keypad is shown (D-97).
    pub fn bar_visible(&self, editing: bool) -> bool {
        self.touch && editing && self.input == InputMode::System
    }

    /// Whether the phone's own keyboard may come up: not on a touch screen while the keypad is in use.
    pub fn native_keyboard(&self) -> bool {
        !(self.touch && self.input == InputMode::Keypad)
    }

    /// Tells the browser whether the phone keyboard may come up, when that changes. Called before egui's output is
    /// applied, so the hidden text field is already marked when a tap gives it the focus.
    pub fn sync_native_keyboard(&mut self) {
        let want = self.native_keyboard();
        if self.native != Some(want) {
            self.native = Some(want);
            web::allow_native_keyboard(want);
        }
    }

    /// A short vibration for a key press, if the viewer wants them (D-97).
    pub fn buzz(&mut self) {
        if self.vibrate {
            self.buzzes += 1;
            web::vibrate(crate::mobile::BUZZ_MS);
        }
    }
}

/// Length of a key press's vibration, in milliseconds (about what phone keyboards use).
pub const BUZZ_MS: u32 = 10;

/// Whether the device's main pointer is a finger (phones, tablets): the app then starts in touch mode, so the phone
/// keyboard is kept down from the start.
pub fn touch_screen() -> bool {
    web::touch_pointer(); // starts listening for the pointer type
    web::coarse_pointer()
}

/// Notes where a control was drawn this frame, for the phone check (`tools/phone-check`, D-101). Only on the web, and
/// only with `?test` in the address.
pub fn note(label: impl Into<String>, rect: Rect) {
    web::note(label.into(), rect);
}

/// Publishes this frame's notes and touch state as JSON in `window.nablabTest` (with `?test` only), where the phone
/// check reads them: where to tap, and what the app thinks is going on.
pub fn publish(ctx: &egui::Context, touch: &Touch, editing: Option<u64>, rows: Vec<String>) {
    // This frame's pointer input, for the trace the phone check prints when a step fails.
    let events: Vec<String> = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                Event::PointerButton { pressed, .. } => {
                    Some(if *pressed { "press" } else { "release" }.to_owned())
                }
                Event::PointerGone => Some("gone".to_owned()),
                Event::Touch { phase, .. } => Some(format!("touch {phase:?}")),
                Event::PointerMoved(_) | Event::MouseMoved(_) => None,
                e => Some(format!("{e:?}").chars().take(60).collect()),
            })
            .collect()
    });
    web::publish(serde_json::json!({
        "frame": ctx.cumulative_frame_nr(),
        "events": events,
        "focused": ctx.input(|i| i.focused),
        "zoom": ctx.zoom_factor(),
        "touch": touch.touch,
        "editing": editing.is_some(),
        "fieldFocus": editing.is_some_and(|id| ctx.memory(|m| m.has_focus(crate::ui::expr_list::text_edit_id(id)))),
        "height": ctx.content_rect().height(),
        "ime": ctx.output(|o| o.ime.is_some()),
        "keypad": touch.showing,
        "nativeKeyboard": touch.native_keyboard(),
        "page": format!("{:?}", touch.page),
        "rows": rows,
    }));
}

/// The browser side: the hidden text field eframe types through, and vibration. Nothing to do off the web.
#[cfg(not(target_arch = "wasm32"))]
mod web {
    pub fn allow_native_keyboard(_on: bool) {}
    pub fn vibrate(_ms: u32) {}
    pub fn coarse_pointer() -> bool {
        false
    }
    pub fn touch_pointer() -> Option<bool> {
        None
    }
    pub fn note(_label: String, _rect: eframe::egui::Rect) {}
    pub fn publish(_state: serde_json::Value) {}
}

#[cfg(target_arch = "wasm32")]
mod web {
    use eframe::wasm_bindgen::{JsCast as _, JsValue};

    /// eframe's hidden `<input>` next to the canvas, which has the focus while a row is edited.
    fn text_field() -> Option<web_sys::HtmlElement> {
        let document = web_sys::window()?.document()?;
        document
            .query_selector("#nablab_canvas ~ input")
            .ok()??
            .dyn_into()
            .ok()
    }

    thread_local! {
        /// Whether the address has `?test` (`None`: not looked yet).
        static TESTING: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
        /// This frame's notes: label → centre x, centre y, width, height (points).
        static NOTES: std::cell::RefCell<serde_json::Map<String, serde_json::Value>> =
            std::cell::RefCell::new(serde_json::Map::new());
    }

    fn testing() -> bool {
        if TESTING.get().is_none() {
            let search = web_sys::window().and_then(|w| w.location().search().ok());
            TESTING.set(Some(search.is_some_and(|s| s.contains("test"))));
        }
        TESTING.get() == Some(true)
    }

    pub fn note(label: String, rect: eframe::egui::Rect) {
        if testing() {
            let c = rect.center();
            NOTES.with_borrow_mut(|n| {
                n.insert(
                    label,
                    serde_json::json!([c.x, c.y, rect.width(), rect.height()]),
                );
            });
        }
    }

    pub fn publish(mut state: serde_json::Value) {
        if !testing() {
            return;
        }
        let notes = NOTES.with_borrow_mut(std::mem::take);
        // The last frames, without the controls, in `window.nablabTrace` (newest last).
        if let Some(window) = web_sys::window() {
            let trace = js_sys::Reflect::get(&window, &JsValue::from_str("nablabTrace"))
                .ok()
                .and_then(|t| t.dyn_into::<js_sys::Array>().ok())
                .unwrap_or_else(|| {
                    let t = js_sys::Array::new();
                    let _ = js_sys::Reflect::set(&window, &JsValue::from_str("nablabTrace"), &t);
                    t
                });
            trace.push(&JsValue::from_str(&state.to_string()));
            if trace.length() > 60 {
                trace.shift();
            }
        }
        state["controls"] = serde_json::Value::Object(notes);
        if let Some(window) = web_sys::window() {
            let _ = js_sys::Reflect::set(
                &window,
                &JsValue::from_str("nablabTest"),
                &JsValue::from_str(&state.to_string()),
            );
        }
    }

    thread_local! {
        /// The browser's `pointerType` of the last pointer event: `Some(true)` for a finger or pen.
        static TOUCH_POINTER: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
        static LISTENING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Whether the last pointer was a finger or pen (`None` before the first one). The listeners are on the window in
    /// the capture phase, so they run before eframe's on the canvas, which already runs a frame for a `pointerdown`.
    pub fn touch_pointer() -> Option<bool> {
        if !LISTENING.get() {
            LISTENING.set(true);
            if let Some(window) = web_sys::window() {
                let listener = eframe::wasm_bindgen::closure::Closure::<
                    dyn FnMut(web_sys::PointerEvent),
                >::new(|event: web_sys::PointerEvent| {
                    TOUCH_POINTER.set(Some(event.pointer_type() != "mouse"))
                });
                let options = web_sys::AddEventListenerOptions::new();
                options.set_capture(true);
                options.set_passive(true);
                for name in ["pointerdown", "pointermove"] {
                    let _ = window.add_event_listener_with_callback_and_add_event_listener_options(
                        name,
                        listener.as_ref().unchecked_ref(),
                        &options,
                    );
                }
                listener.forget();
            }
        }
        TOUCH_POINTER.get()
    }

    pub fn coarse_pointer() -> bool {
        web_sys::window()
            .and_then(|w| w.match_media("(pointer: coarse)").ok().flatten())
            .is_some_and(|m| m.matches())
    }

    /// `inputmode="none"` keeps the phone keyboard down while the field has the focus; `"text"` lets it up. If the
    /// field has the focus, it is moved to the canvas so the change takes effect (an open keyboard closes); eframe
    /// gives the field the focus back on the next frame, in its new mode. (Blurring and focusing it again in one go
    /// leaves Chrome's keyboard as it was.)
    pub fn allow_native_keyboard(on: bool) {
        let Some(field) = text_field() else {
            return;
        };
        let _ = field.set_attribute("inputmode", if on { "text" } else { "none" });
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let focused = document
            .active_element()
            .is_some_and(|e| JsValue::from(e) == JsValue::from(field.clone()));
        if focused
            && let Some(canvas) = document
                .get_element_by_id("nablab_canvas")
                .and_then(|c| c.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let options = web_sys::FocusOptions::new();
            options.set_prevent_scroll(true);
            let _ = canvas.focus_with_options(&options);
        }
    }

    /// `navigator.vibrate` where there is one (Android); on iPhones, which have none, the haptic tick Safari gives a
    /// switch-style checkbox (the hidden `#nablab_haptic` label in index.html).
    pub fn vibrate(ms: u32) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let navigator = window.navigator();
        let has_vibrate =
            js_sys::Reflect::has(&navigator, &JsValue::from_str("vibrate")).unwrap_or(false);
        if has_vibrate {
            let _ = navigator.vibrate_with_duration(ms);
            return;
        }
        let Some(document) = window.document() else {
            return;
        };
        let Some(label) = document
            .get_element_by_id("nablab_haptic")
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
        else {
            return;
        };
        // The click mustn't take the focus from the field a row is typed through.
        let before = document.active_element();
        label.click();
        if let Some(before) = before
            && let Ok(before) = before.dyn_into::<web_sys::HtmlElement>()
        {
            let options = web_sys::FocusOptions::new();
            options.set_prevent_scroll(true);
            let _ = before.focus_with_options(&options);
        }
    }
}

/// The divider between a phone's graph and its expression list: a grab bar that moves the split.
pub fn divider(ui: &mut egui::Ui, split: &mut f32, height: f32) {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::drag());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Splitter, true, "Resize graph and expressions")
    });
    note("divider", rect);
    if resp.dragged() && height > 0.0 {
        *split =
            (*split + resp.drag_delta().y / height).clamp(*SPLIT_RANGE.start(), *SPLIT_RANGE.end());
    }
    let color = if resp.hovered() || resp.dragged() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let bar = Rect::from_center_size(rect.center(), egui::vec2(44.0, 5.0));
    ui.painter().rect_filled(bar, 2.5, color);
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_are_sorted_by_their_short_side() {
        // REQ: UI-11, D-94 — phones by their short side, upright or sideways; tablets and desktops keep the desktop
        // layout.
        let r = |w: f32, h: f32| Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        assert_eq!(form_factor(r(390.0, 844.0)), FormFactor::PhonePortrait);
        assert_eq!(form_factor(r(844.0, 390.0)), FormFactor::PhoneLandscape);
        assert_eq!(form_factor(r(820.0, 1180.0)), FormFactor::Wide);
        assert_eq!(form_factor(r(1200.0, 800.0)), FormFactor::Wide);
    }

    #[test]
    fn a_tap_isnt_taken_for_a_mouse_when_the_browser_says_finger() {
        // REQ: UI-11, D-101 — a tap after a pause: eframe runs a frame for its `pointerdown` before the touch event
        // arrives. Guessing, that frame looks like a mouse press; the browser's pointer type says finger.
        let press = |t: &mut Touch, pointer: Option<bool>| {
            let ctx = egui::Context::default();
            let mut input = egui::RawInput {
                time: Some(10.0),
                ..Default::default()
            };
            input.events.push(Event::PointerButton {
                pos: egui::pos2(100.0, 100.0),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            });
            let mut out = ctx.run_ui(input, |ui| t.observe_with(ui.ctx(), pointer));
            out.textures_delta.clear();
        };
        let mut t = Touch {
            touch: true,
            ..Touch::default()
        };
        press(&mut t, Some(true));
        assert!(t.touch, "the browser says finger");
        assert!(!t.native_keyboard());
        press(&mut t, None);
        assert!(!t.touch, "off the web, a lone press is a mouse");
        press(&mut t, Some(true));
        press(&mut t, Some(false));
        assert!(!t.touch, "the browser says mouse");
    }

    #[test]
    fn the_phone_keyboard_doesnt_turn_the_layout_sideways() {
        // REQ: UI-11, D-97 — the phone keyboard shortens the window (390 × 844 → 390 × 380, now wider than tall);
        // the layout stays upright. Turning the phone (a new width) does change it.
        let r = |w: f32, h: f32| Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let mut t = Touch {
            touch: true,
            ..Touch::default()
        };
        assert_eq!(
            form_factor(t.layout_screen(r(390.0, 844.0))),
            FormFactor::PhonePortrait
        );
        assert_eq!(
            form_factor(t.layout_screen(r(390.0, 380.0))),
            FormFactor::PhonePortrait
        );
        assert_eq!(
            form_factor(t.layout_screen(r(844.0, 390.0))),
            FormFactor::PhoneLandscape
        );
        // With a mouse the window is taken as it is.
        let mut m = Touch::default();
        m.layout_screen(r(390.0, 844.0));
        assert_eq!(
            form_factor(m.layout_screen(r(390.0, 380.0))),
            FormFactor::PhoneLandscape
        );
    }

    #[test]
    fn the_keypad_waits_for_a_row_tapped_after_the_start() {
        // REQ: UI-11, D-97 — on a touch screen from the start, the row the app opens in edit mode doesn't bring up
        // the keypad; tapping it, or moving to another row, does.
        let mut t = Touch {
            touch: true,
            ..Touch::default()
        };
        t.arm(Some(1), false);
        assert!(!t.editing_by_touch(Some(1)));
        t.arm(Some(1), false);
        assert!(!t.editing_by_touch(Some(1)));
        t.arm(Some(1), true);
        assert!(t.editing_by_touch(Some(1)));
        t.arm(None, false);
        t.arm(Some(2), false);
        assert!(t.editing_by_touch(Some(2)));
    }
}
