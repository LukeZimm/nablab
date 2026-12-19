//! On-screen math keypad for touch screens (REQ: UI-11; D-94), used instead of the phone keyboard while a row is
//! edited. Three pages: numbers and operators, functions and calculus, letters. Keys type into the row being edited
//! at its cursor (replacing any selection); function keys wrap the selection, like the toolbar (IN-2).

use eframe::egui::{
    self, Event, Key, RichText, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
};

use crate::mobile::{InputMode, Touch};
use crate::state::Document;
use crate::ui::expr_list::{ListState, text_edit_id};
use crate::ui::toolbar::{self, TEMPLATES, Template};

/// Height of a key, in points (a comfortable finger target).
pub const KEY_HEIGHT: f32 = 40.0;
/// Height of a key on a phone turned sideways, where the keypad shares the expressions' column.
pub const KEY_HEIGHT_SIDEWAYS: f32 = 32.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    /// Numbers, x y z, operators, relations.
    #[default]
    Main,
    /// Functions, polar names, calculus templates, integral words.
    Functions,
    /// The alphabet.
    Letters,
}

/// What a key does.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// Types this text.
    Text(&'static str),
    /// Wraps the selection (or nothing, with the cursor inside): `before … after`.
    Wrap(&'static str, &'static str),
    /// A toolbar template (its sample selected).
    Template(&'static Template),
    Backspace,
    Left,
    Right,
    Enter,
    Page(Page),
    /// Use the system (phone) keyboard instead.
    System,
}

type K = (&'static str, Act);

const MAIN: [&[K]; 4] = [
    &[
        ("x", Act::Text("x")),
        ("y", Act::Text("y")),
        ("z", Act::Text("z")),
        ("π", Act::Text("π")),
        ("7", Act::Text("7")),
        ("8", Act::Text("8")),
        ("9", Act::Text("9")),
        ("÷", Act::Text("/")),
    ],
    &[
        ("(", Act::Text("(")),
        (")", Act::Text(")")),
        ("^", Act::Text("^")),
        ("√", Act::Wrap("sqrt(", ")")),
        ("4", Act::Text("4")),
        ("5", Act::Text("5")),
        ("6", Act::Text("6")),
        ("×", Act::Text("*")),
    ],
    &[
        ("<", Act::Text("<")),
        (">", Act::Text(">")),
        ("≤", Act::Text("<=")),
        ("≥", Act::Text(">=")),
        ("1", Act::Text("1")),
        ("2", Act::Text("2")),
        ("3", Act::Text("3")),
        ("−", Act::Text("-")),
    ],
    &[
        (",", Act::Text(", ")),
        ("=", Act::Text("=")),
        ("t", Act::Text("t")),
        ("θ", Act::Text("θ")),
        ("0", Act::Text("0")),
        (".", Act::Text(".")),
        ("x²", Act::Text("^2")),
        ("+", Act::Text("+")),
    ],
];

const FUNCTIONS: [&[K]; 4] = [
    &[
        ("sin", Act::Wrap("sin(", ")")),
        ("cos", Act::Wrap("cos(", ")")),
        ("tan", Act::Wrap("tan(", ")")),
        ("ln", Act::Wrap("ln(", ")")),
        ("log", Act::Wrap("log(", ")")),
        ("exp", Act::Wrap("exp(", ")")),
    ],
    &[
        ("asin", Act::Wrap("asin(", ")")),
        ("acos", Act::Wrap("acos(", ")")),
        ("atan", Act::Wrap("atan(", ")")),
        ("|x|", Act::Wrap("abs(", ")")),
        ("∛", Act::Wrap("root(3, ", ")")),
        ("e", Act::Text("e")),
    ],
    &[
        ("r", Act::Text("r")),
        ("φ", Act::Text("φ")),
        ("ρ", Act::Text("ρ")),
        ("u", Act::Text("u")),
        ("v", Act::Text("v")),
        ("{ : }", Act::Template(&TEMPLATES[9])),
    ],
    &[
        ("d/dx", Act::Template(&TEMPLATES[3])),
        ("∂/∂y", Act::Template(&TEMPLATES[4])),
        ("∇", Act::Template(&TEMPLATES[5])),
        ("∫", Act::Template(&TEMPLATES[6])),
        ("Σ", Act::Template(&TEMPLATES[7])),
        ("integrate", Act::Text("integrate ")),
    ],
];

const FUNCTION_WORDS: &[K] = &[
    ("over", Act::Text(" over ")),
    ("along", Act::Text(" along ")),
    ("across", Act::Text(" across ")),
    ("from", Act::Text("from ")),
    ("to", Act::Text(" to ")),
];

const LETTERS: [&[K]; 3] = [
    &[
        ("q", Act::Text("q")),
        ("w", Act::Text("w")),
        ("e", Act::Text("e")),
        ("r", Act::Text("r")),
        ("t", Act::Text("t")),
        ("y", Act::Text("y")),
        ("u", Act::Text("u")),
        ("i", Act::Text("i")),
        ("o", Act::Text("o")),
        ("p", Act::Text("p")),
    ],
    &[
        ("a", Act::Text("a")),
        ("s", Act::Text("s")),
        ("d", Act::Text("d")),
        ("f", Act::Text("f")),
        ("g", Act::Text("g")),
        ("h", Act::Text("h")),
        ("j", Act::Text("j")),
        ("k", Act::Text("k")),
        ("l", Act::Text("l")),
    ],
    &[
        ("z", Act::Text("z")),
        ("x", Act::Text("x")),
        ("c", Act::Text("c")),
        ("v", Act::Text("v")),
        ("b", Act::Text("b")),
        ("n", Act::Text("n")),
        ("m", Act::Text("m")),
        ("space", Act::Text(" ")),
    ],
];

fn rows(page: Page) -> Vec<&'static [K]> {
    match page {
        Page::Main => MAIN.to_vec(),
        Page::Functions => {
            let mut r = FUNCTIONS.to_vec();
            r.push(FUNCTION_WORDS);
            r
        }
        Page::Letters => LETTERS.to_vec(),
    }
}

/// The bottom row, on every page: the two other pages, cursor keys, backspace (⇦), Enter, the system keyboard (kbd).
fn controls(page: Page) -> [K; 7] {
    let (a, b) = match page {
        Page::Main => (
            ("abc", Act::Page(Page::Letters)),
            ("f(x)", Act::Page(Page::Functions)),
        ),
        Page::Functions => (
            ("123", Act::Page(Page::Main)),
            ("abc", Act::Page(Page::Letters)),
        ),
        Page::Letters => (
            ("123", Act::Page(Page::Main)),
            ("f(x)", Act::Page(Page::Functions)),
        ),
    };
    [
        a,
        b,
        ("◀", Act::Left),
        ("▶", Act::Right),
        ("⇦", Act::Backspace),
        ("↵", Act::Enter),
        ("kbd", Act::System),
    ]
}

/// Accessible names of keys whose label is a symbol.
fn spoken(label: &str) -> Option<&'static str> {
    Some(match label {
        "◀" => "Cursor left",
        "▶" => "Cursor right",
        "⇦" => "Backspace",
        "↵" => "Enter",
        "kbd" => "Use the system keyboard",
        "abc" => "Letters",
        "f(x)" => "Functions",
        "123" => "Numbers",
        _ => return None,
    })
}

/// Draws the keypad with keys `key_height` tall and applies the key pressed.
pub fn show(
    ui: &mut Ui,
    doc: &mut Document,
    st: &mut ListState,
    touch: &mut Touch,
    key_height: f32,
) {
    let mut pressed = None;
    let gap = 4.0;
    ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
    // Little padding, so a label never makes its key wider than its share of the row.
    ui.spacing_mut().button_padding = egui::vec2(1.0, 1.0);
    let mut key_row = |ui: &mut Ui, keys: &[K], weak: bool| {
        let n = keys.len() as f32;
        let w = ((ui.available_width() - gap * (n - 1.0)) / n).max(20.0);
        ui.horizontal(|ui| {
            for (label, act) in keys {
                let size: f32 = match label.chars().count() {
                    0..=2 => 17.0,
                    3..=4 => 15.0,
                    _ => 13.0,
                };
                let mut text = RichText::new(*label).size(size.min(0.4 * w));
                // Arrows are only in the monospace font.
                if matches!(*label, "◀" | "▶" | "⇦" | "↵") {
                    text = text.monospace();
                }
                let mut button = egui::Button::new(text);
                if weak {
                    button = button.fill(
                        ui.visuals()
                            .widgets
                            .inactive
                            .weak_bg_fill
                            .gamma_multiply(0.55),
                    );
                }
                let resp = ui.add_sized([w, key_height], button);
                let resp = match spoken(label) {
                    Some(name) => resp.on_hover_text(name),
                    None => resp,
                };
                if resp.clicked() {
                    pressed = Some(*act);
                }
            }
        });
    };
    for keys in rows(touch.page) {
        key_row(ui, keys, false);
    }
    key_row(ui, &controls(touch.page), true);
    if let Some(act) = pressed {
        press(ui.ctx(), doc, st, touch, act);
    }
}

fn press(ctx: &egui::Context, doc: &mut Document, st: &mut ListState, touch: &mut Touch, act: Act) {
    match act {
        Act::Text(t) => edit(ctx, doc, st, |text, a, b| {
            replace(text, a, b, t);
            let c = a + t.chars().count();
            (c, c)
        }),
        Act::Wrap(before, after) => {
            let t = Template {
                label: "",
                hover: "",
                before,
                body: "",
                after,
            };
            toolbar::insert(ctx, doc, st, &t);
        }
        Act::Template(t) => toolbar::insert(ctx, doc, st, t),
        Act::Backspace => edit(ctx, doc, st, |text, a, b| {
            if a < b {
                replace(text, a, b, "");
                (a, a)
            } else if a > 0 {
                replace(text, a - 1, a, "");
                (a - 1, a - 1)
            } else {
                (0, 0)
            }
        }),
        Act::Left => edit(ctx, doc, st, |_, a, b| {
            let c = if a < b { a } else { a.saturating_sub(1) };
            (c, c)
        }),
        Act::Right => edit(ctx, doc, st, |text, a, b| {
            let c = if a < b {
                b
            } else {
                (a + 1).min(text.chars().count())
            };
            (c, c)
        }),
        Act::Enter => {
            let id = toolbar::target(ctx, doc, st);
            st.edit(id);
            for pressed in [true, false] {
                touch.pending.push(Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }
        Act::Page(p) => touch.page = p,
        Act::System => {
            touch.input = InputMode::System;
            // Give the field focus again so the system keyboard comes up.
            let id = toolbar::target(ctx, doc, st);
            st.edit(id);
        }
    }
}

/// Replaces characters `a..b` of `text` with `with`.
fn replace(text: &mut String, a: usize, b: usize, with: &str) {
    let byte = |c: usize| text.char_indices().nth(c).map_or(text.len(), |(i, _)| i);
    let (ba, bb) = (byte(a), byte(b));
    text.replace_range(ba..bb, with);
}

/// Applies `f(text, start, end) -> new selection` to the row being edited, keeping it in edit mode.
fn edit(
    ctx: &egui::Context,
    doc: &mut Document,
    st: &mut ListState,
    f: impl FnOnce(&mut String, usize, usize) -> (usize, usize),
) {
    let id = toolbar::target(ctx, doc, st);
    let Some(row) = doc.row_mut(id) else {
        return;
    };
    let edit_id = text_edit_id(id);
    let mut state = TextEditState::load(ctx, edit_id).unwrap_or_default();
    let (a, b) = toolbar::selection(&state, &row.text);
    let (p, q) = f(&mut row.text, a, b);
    let range = CCursorRange::two(CCursor::new(p), CCursor::new(q));
    state.cursor.set_char_range(Some(range));
    state.store(ctx, edit_id);
    st.edit(id);
    st.pending_selection = Some((id, range, 2));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_types_text_that_parses() {
        // REQ: UI-11, D-94 — each key's text is valid input on its own or after a number (so `x²` → `2^2`).
        for page in [Page::Main, Page::Functions, Page::Letters] {
            for keys in rows(page) {
                for (label, act) in keys {
                    let text = match act {
                        Act::Text(t) if t.trim().is_empty() => continue,
                        Act::Text(t) if matches!(*t, "^2" | "/" | "*" | "+" | "-" | "^") => {
                            format!("2{t}2")
                        }
                        Act::Text(t) if matches!(*t, "<" | ">" | "<=" | ">=" | "=") => {
                            format!("z {t} 1")
                        }
                        Act::Text(t) if t.trim() == "," => "(1, 2)".to_owned(),
                        Act::Text(".") => "1.5".to_owned(),
                        Act::Text(t) if matches!(*t, "(" | ")") => "(1)".to_owned(),
                        Act::Text(t)
                            if matches!(
                                t.trim(),
                                "integrate" | "over" | "along" | "across" | "from" | "to"
                            ) =>
                        {
                            continue;
                        }
                        Act::Text(t) => (*t).to_owned(),
                        Act::Wrap(a, b) => format!("{a}x{b}"),
                        Act::Template(t) => t.text(),
                        _ => continue,
                    };
                    assert!(
                        nablab_math::parse_statement(&text).is_ok(),
                        "{label}: {text}"
                    );
                }
            }
        }
    }
}
