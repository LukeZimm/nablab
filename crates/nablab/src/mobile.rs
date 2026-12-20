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
    /// The row in edit mode last frame.
    seen_editing: Option<u64>,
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
        }
    }
}

impl Touch {
    /// Notes what kind of input this frame brought: touches switch to touch mode, a mouse back out of it, and a
    /// physical key while the keypad is up switches to the system keyboard.
    pub fn observe(&mut self, ctx: &egui::Context) {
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
        if touched {
            self.touch = true;
        } else if mouse {
            self.touch = false;
        }
        if typed && self.showing {
            self.input = InputMode::System;
        }
    }

    /// Notes which row the keypad is for, given the row in edit mode and whether its field was just touched.
    pub fn arm(&mut self, editing: Option<u64>, field_tapped: bool) {
        if editing.is_none() {
            self.armed = None;
        } else if self.touch && (editing != self.seen_editing || field_tapped) {
            self.armed = editing;
        }
        self.seen_editing = editing;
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

/// The browser side: the hidden text field eframe types through, and vibration. Nothing to do off the web.
#[cfg(not(target_arch = "wasm32"))]
mod web {
    pub fn allow_native_keyboard(_on: bool) {}
    pub fn vibrate(_ms: u32) {}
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

    /// `inputmode="none"` keeps the phone keyboard down while the field has the focus; `"text"` lets it up. The
    /// field is blurred and focused again so the change takes effect at once (hiding, or showing, the keyboard).
    pub fn allow_native_keyboard(on: bool) {
        let Some(field) = text_field() else {
            return;
        };
        let _ = field.set_attribute("inputmode", if on { "text" } else { "none" });
        let document = web_sys::window().and_then(|w| w.document());
        let focused = document
            .and_then(|d| d.active_element())
            .is_some_and(|e| JsValue::from(e) == JsValue::from(field.clone()));
        if focused {
            let _ = field.blur();
            let options = web_sys::FocusOptions::new();
            options.set_prevent_scroll(true);
            let _ = field.focus_with_options(&options);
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
}
