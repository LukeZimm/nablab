//! Touch screens and phones (REQ: UI-11; D-94): which layout the screen gets, whether the last input was a touch,
//! and whether rows are typed with Nablab's own math keypad or the system keyboard.
//!
//! - Phones (short side under [`PHONE_SHORT_SIDE`] points) get a split screen: graph on top, expressions below with a
//!   draggable divider; turned sideways, the expressions sit on the left.
//! - Wider screens (tablets, desktops) keep the desktop layout.
//! - On any touch screen the math keypad replaces the phone keyboard while a row is edited, until a physical key is
//!   pressed or the keypad's ⌨ key asks for the system keyboard.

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

    /// Whether the keypad is shown: on a touch screen while a row is edited, unless the system keyboard was chosen.
    /// It only comes up once the finger is lifted (`pointer_down` false), so the layout doesn't move under a touch
    /// that may be going somewhere else.
    pub fn keypad_visible(&self, editing: bool, pointer_down: bool) -> bool {
        self.touch && editing && self.input == InputMode::Keypad && (self.showing || !pointer_down)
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
