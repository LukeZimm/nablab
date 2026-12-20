//! On-screen math keypad for touch screens (REQ: UI-11; D-94, D-97), used instead of the phone keyboard while a row is
//! edited. Laid out like the common math keypads (Desmos, GeoGebra): a calculator number block in the middle, the
//! most used variables and operators on its left, and the same control column on the right of the number and
//! function pages (page keys, cursor keys, backspace, Enter). Number keys are lighter, Enter is in the accent colour.
//! Holding a key with a small mark in its corner shows its less used variants (`<` → `≤`), picked by sliding the
//! finger; holding backspace or a cursor key repeats it. Keys type into the row being edited at its cursor (replacing
//! any selection); function keys wrap the selection, like the toolbar (IN-2).

use eframe::egui::{
    self, Color32, Event, FontId, Key as EKey, Pos2, Rect, Sense, Stroke, Ui, pos2,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
    vec2,
};

use crate::mobile::{InputMode, Touch};
use crate::state::Document;
use crate::ui::expr_list::{ListState, text_edit_id};
use crate::ui::toolbar::{self, TEMPLATES, Template};

/// Rows on every page.
pub const ROWS: usize = 4;
/// Space between keys, in points.
pub const GAP: f32 = 5.0;
/// Seconds a key is held before its variants show.
pub const HOLD: f64 = 0.35;
/// Seconds before a held backspace or cursor key starts repeating, and between repeats.
pub const REPEAT_DELAY: f64 = 0.45;
pub const REPEAT_EVERY: f64 = 0.07;

/// Height of a key: as large as the screen allows (D-97), from the window's height.
pub fn key_height(screen_height: f32, sideways: bool) -> f32 {
    if sideways {
        (screen_height * 0.095).clamp(32.0, 44.0)
    } else {
        (screen_height * 0.066).clamp(44.0, 60.0)
    }
}

/// Total height of the keypad with keys `key_height` tall.
pub fn height(key_height: f32) -> f32 {
    ROWS as f32 * key_height + (ROWS - 1) as f32 * GAP
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    /// Numbers, x y z, operators, relations.
    #[default]
    Main,
    /// Functions, more variables, calculus templates, integral words.
    Functions,
    /// The alphabet.
    Letters,
}

/// What a key does.
#[derive(Clone, Copy, Debug)]
pub enum Act {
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
    /// Ends the edit, which hides the keypad (D-101).
    Hide,
    /// An empty slot.
    None,
}

/// How a key looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Digits and the decimal point: lighter, so the number block stands out.
    Number,
    /// Variables, operators, functions.
    Normal,
    /// Page, cursor and backspace keys: darker.
    Control,
    /// Enter: the accent colour.
    Enter,
}

/// A drawn symbol instead of a text label (these glyphs aren't in the app's fonts, or read better drawn).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Icon {
    Backspace,
    Enter,
    Left,
    Right,
    Keyboard,
    Space,
    /// ⌄: hide the keypad.
    Hide,
}

type Alt = (&'static str, Act);

#[derive(Clone, Copy, Debug)]
pub struct Key {
    /// The label, also the key's accessible name (for icon keys only the name).
    label: &'static str,
    act: Act,
    /// Variants shown when the key is held (D-97).
    alts: &'static [Alt],
    kind: Kind,
    icon: Option<Icon>,
    /// Width in key units (the keypad is 10 units wide).
    w: f32,
}

const fn k(label: &'static str, act: Act) -> Key {
    Key {
        label,
        act,
        alts: &[],
        kind: Kind::Normal,
        icon: None,
        w: 1.0,
    }
}

/// A key that types its label.
const fn t(label: &'static str) -> Key {
    k(label, Act::Text(label))
}

/// A digit (or the point).
const fn n(label: &'static str) -> Key {
    Key {
        kind: Kind::Number,
        ..t(label)
    }
}

/// A function key, `name(…)`.
const fn f(label: &'static str, before: &'static str) -> Key {
    k(label, Act::Wrap(before, ")"))
}

const fn ctl(label: &'static str, act: Act, icon: Option<Icon>, w: f32) -> Key {
    Key {
        kind: Kind::Control,
        icon,
        w,
        ..k(label, act)
    }
}

const fn alts(key: Key, alts: &'static [Alt]) -> Key {
    Key { alts, ..key }
}

const fn wide(key: Key, w: f32) -> Key {
    Key { w, ..key }
}

const BACKSPACE: Key = ctl("Backspace", Act::Backspace, Some(Icon::Backspace), 2.0);
const ENTER: Key = Key {
    kind: Kind::Enter,
    ..ctl("Enter", Act::Enter, Some(Icon::Enter), 2.0)
};
const LEFT: Key = ctl("Cursor left", Act::Left, Some(Icon::Left), 1.0);
const RIGHT: Key = ctl("Cursor right", Act::Right, Some(Icon::Right), 1.0);
const NUMBERS: Key = ctl("123", Act::Page(Page::Main), None, 1.0);
const FUNCTIONS: Key = ctl("f(x)", Act::Page(Page::Functions), None, 1.0);
const LETTERS: Key = ctl("abc", Act::Page(Page::Letters), None, 1.0);
/// The small key in the bottom-left corner of every page that hides the keypad (D-101).
const HIDE: Key = ctl("Hide keypad", Act::Hide, Some(Icon::Hide), 0.7);
/// The left keys of the main page's bottom row share the hide key's row: together they keep the 4 units the rows
/// above have, so the number block stays lined up.
const BOTTOM_LEFT: f32 = (4.0 - HIDE.w) / 4.0;

/// The keys of a page: four rows of at most 10 units (narrower rows are centred).
fn layout(page: Page) -> [Vec<Key>; ROWS] {
    match page {
        // Left: what nearly every 3D graph needs. Middle: the calculator block, = beside 0. Right: controls.
        Page::Main => [
            vec![
                t("x"),
                t("y"),
                t("z"),
                alts(t("π"), &[("e", Act::Text("e"))]),
                n("7"),
                n("8"),
                n("9"),
                k("÷", Act::Text("/")),
                LETTERS,
                FUNCTIONS,
            ],
            vec![
                alts(t("("), &[("{", Act::Text("{")), ("[", Act::Text("["))]),
                alts(t(")"), &[("}", Act::Text("}")), ("]", Act::Text("]"))]),
                t("^"),
                alts(
                    f("√", "sqrt("),
                    &[
                        ("∛", Act::Wrap("root(3, ", ")")),
                        ("|x|", Act::Wrap("abs(", ")")),
                    ],
                ),
                n("4"),
                n("5"),
                n("6"),
                k("×", Act::Text("*")),
                LEFT,
                RIGHT,
            ],
            vec![
                alts(t("<"), &[("≤", Act::Text("<="))]),
                alts(t(">"), &[("≥", Act::Text(">="))]),
                alts(k(",", Act::Text(", ")), &[(":", Act::Text(": "))]),
                alts(k("x²", Act::Text("^2")), &[("x³", Act::Text("^3"))]),
                n("1"),
                n("2"),
                n("3"),
                k("−", Act::Text("-")),
                BACKSPACE,
            ],
            vec![
                HIDE,
                wide(
                    alts(t("t"), &[("u", Act::Text("u")), ("v", Act::Text("v"))]),
                    BOTTOM_LEFT,
                ),
                wide(
                    alts(
                        t("θ"),
                        &[
                            ("r", Act::Text("r")),
                            ("φ", Act::Text("φ")),
                            ("ρ", Act::Text("ρ")),
                        ],
                    ),
                    BOTTOM_LEFT,
                ),
                wide(
                    alts(
                        f("sin", "sin("),
                        &[
                            ("tan", Act::Wrap("tan(", ")")),
                            ("asin", Act::Wrap("asin(", ")")),
                        ],
                    ),
                    BOTTOM_LEFT,
                ),
                wide(
                    alts(f("cos", "cos("), &[("acos", Act::Wrap("acos(", ")"))]),
                    BOTTOM_LEFT,
                ),
                n("0"),
                n("."),
                t("="),
                t("+"),
                ENTER,
            ],
        ],
        Page::Functions => [
            vec![
                alts(f("sin", "sin("), &[("sinh", Act::Wrap("sinh(", ")"))]),
                alts(f("cos", "cos("), &[("cosh", Act::Wrap("cosh(", ")"))]),
                alts(f("tan", "tan("), &[("tanh", Act::Wrap("tanh(", ")"))]),
                f("ln", "ln("),
                f("log", "log("),
                f("exp", "exp("),
                f("|x|", "abs("),
                f("∛", "root(3, "),
                NUMBERS,
                LETTERS,
            ],
            vec![
                f("asin", "asin("),
                f("acos", "acos("),
                f("atan", "atan("),
                t("u"),
                t("v"),
                t("r"),
                t("φ"),
                t("ρ"),
                LEFT,
                RIGHT,
            ],
            vec![
                k("d/dx", Act::Template(&TEMPLATES[3])),
                k("∂/∂y", Act::Template(&TEMPLATES[4])),
                k("∇", Act::Template(&TEMPLATES[5])),
                k("∫", Act::Template(&TEMPLATES[6])),
                k("Σ", Act::Template(&TEMPLATES[7])),
                k("Π", Act::Template(&TEMPLATES[8])),
                k("{ : }", Act::Template(&TEMPLATES[9])),
                t("e"),
                BACKSPACE,
            ],
            vec![
                HIDE,
                wide(k("integrate", Act::Text("integrate ")), 1.6),
                wide(k("over", Act::Text(" over ")), 1.14),
                wide(k("along", Act::Text(" along ")), 1.14),
                wide(k("across", Act::Text(" across ")), 1.14),
                wide(k("from", Act::Text("from ")), 1.14),
                wide(k("to", Act::Text(" to ")), 1.14),
                ENTER,
            ],
        ],
        // A phone keyboard's QWERTY rows; hold a letter for its capital.
        Page::Letters => [
            letters(&["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"]),
            letters(&["a", "s", "d", "f", "g", "h", "j", "k", "l"]),
            {
                let mut r = vec![ctl(
                    "Phone keyboard",
                    Act::System,
                    Some(Icon::Keyboard),
                    1.5,
                )];
                r.extend(letters(&["z", "x", "c", "v", "b", "n", "m"]));
                r.push(Key {
                    w: 1.5,
                    ..BACKSPACE
                });
                r
            },
            vec![
                HIDE,
                wide(NUMBERS, 1.25),
                wide(FUNCTIONS, 1.25),
                k(",", Act::Text(", ")),
                Key {
                    icon: Some(Icon::Space),
                    w: 2.3,
                    ..k("Space", Act::Text(" "))
                },
                LEFT,
                RIGHT,
                Key { w: 1.5, ..ENTER },
            ],
        ],
    }
}

fn letters(keys: &[&'static str]) -> Vec<Key> {
    keys.iter()
        .map(|&l| Key {
            alts: capital(l),
            ..t(l)
        })
        .collect()
}

/// The capital of a lower-case letter, as a hold variant.
fn capital(l: &str) -> &'static [Alt] {
    macro_rules! caps {
        ($($l:literal => $u:literal),*) => {
            match l { $($l => &[($u, Act::Text($u))],)* _ => &[] }
        };
    }
    caps!("q" => "Q", "w" => "W", "e" => "E", "r" => "R", "t" => "T", "y" => "Y", "u" => "U", "i" => "I",
        "o" => "O", "p" => "P", "a" => "A", "s" => "S", "d" => "D", "f" => "F", "g" => "G", "h" => "H", "j" => "J",
        "k" => "K", "l" => "L", "z" => "Z", "x" => "X", "c" => "C", "v" => "V", "b" => "B", "n" => "N", "m" => "M")
}

/// A key being held: where it is, since when, and its variants' state.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    page: Page,
    row: usize,
    col: usize,
    since: f64,
    /// The variants are showing.
    popup: bool,
    /// The variant under the finger.
    choice: Option<usize>,
    next_repeat: f64,
    repeated: bool,
}

/// Places the keys of `page` in `area`, `key_height` tall: each key's rect with its (row, column).
fn place(page: Page, area: Rect, key_height: f32) -> Vec<(Rect, usize, usize)> {
    let unit = (area.width() - 9.0 * GAP) / 10.0;
    let mut out = Vec::new();
    for (r, row) in layout(page).iter().enumerate() {
        let total: f32 = row.iter().map(|k| k.w).sum();
        let row_w = total * unit + (total - 1.0) * GAP;
        let mut x = area.left() + (area.width() - row_w) / 2.0;
        let y = area.top() + r as f32 * (key_height + GAP);
        for (c, key) in row.iter().enumerate() {
            let w = key.w * unit + (key.w - 1.0) * GAP;
            out.push((Rect::from_min_size(pos2(x, y), vec2(w, key_height)), r, c));
            x += w + GAP;
        }
    }
    out
}

/// Where a held key's variants are drawn: a row of cells just above the key, kept inside `bounds`.
fn popup_cells(key: Rect, n: usize, bounds: Rect) -> Vec<Rect> {
    let w = key.width().clamp(40.0, 64.0);
    let total = n as f32 * w + (n as f32 - 1.0) * GAP;
    let left = (key.center().x - total / 2.0)
        .min(bounds.right() - total - 4.0)
        .max(bounds.left() + 4.0);
    let top = key.top() - key.height() - 2.0 * GAP;
    (0..n)
        .map(|i| {
            Rect::from_min_size(
                pos2(left + i as f32 * (w + GAP), top),
                vec2(w, key.height()),
            )
        })
        .collect()
}

/// The variant under a finger at `x`: the nearest cell (sliding past the ends keeps the end one, as on phone
/// keyboards).
fn choice_at(cells: &[Rect], x: f32) -> Option<usize> {
    cells
        .iter()
        .enumerate()
        .min_by(|a, b| {
            let d = |r: &Rect| (r.center().x - x).abs();
            d(a.1).total_cmp(&d(b.1))
        })
        .map(|(i, _)| i)
}

/// Draws the keypad with keys `key_height` tall and applies the key pressed.
pub fn show(
    ui: &mut Ui,
    doc: &mut Document,
    st: &mut ListState,
    touch: &mut Touch,
    key_height: f32,
) {
    let width = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(width, height(key_height)), Sense::hover());
    let page = touch.page;
    let rows = layout(page);
    let keys = place(page, area, key_height);
    let bounds = ui.ctx().content_rect();

    // Each key is a button for screen readers (and tests); presses are read from the pointer below, so that a key
    // can be held and slid along its variants.
    for &(rect, r, c) in &keys {
        let label = rows[r][c].label;
        let resp = ui.interact(rect, ui.scope_id().with(("key", r, c)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        crate::mobile::note(label, rect);
    }

    let (pos, pressed, down, now) = ui.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.time,
        )
    });
    let mut fire = Vec::new();
    // Only presses on a keypad that was already showing: not a touch that brought it up.
    if pressed
        && touch.showing
        && let Some(p) = pos
        && let Some(&(_, row, col)) = keys.iter().find(|(r, ..)| r.contains(p))
    {
        touch.held = Some(Held {
            page,
            row,
            col,
            since: now,
            popup: false,
            choice: None,
            next_repeat: now + REPEAT_DELAY,
            repeated: false,
        });
        touch.buzz();
    }
    let mut popup = None;
    match touch.held.filter(|h| h.page == page) {
        Some(mut h) => {
            let rect = keys
                .iter()
                .find(|(_, r, c)| (*r, *c) == (h.row, h.col))
                .map_or(Rect::NOTHING, |k| k.0);
            let key = rows[h.row][h.col];
            let cells = popup_cells(rect, key.alts.len(), bounds);
            if down {
                if !key.alts.is_empty() && !h.popup && now - h.since >= HOLD {
                    h.popup = true;
                    h.choice = Some(0);
                    touch.buzz();
                }
                if h.popup
                    && let Some(p) = pos
                {
                    h.choice = choice_at(&cells, p.x);
                }
                if matches!(key.act, Act::Backspace | Act::Left | Act::Right)
                    && now >= h.next_repeat
                {
                    fire.push(key.act);
                    h.repeated = true;
                    h.next_repeat = now + REPEAT_EVERY;
                }
                let wake = if key.alts.is_empty() || h.popup {
                    h.next_repeat - now
                } else {
                    h.since + HOLD - now
                };
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(wake.max(0.01)));
                if h.popup {
                    popup = Some((cells, key, h.choice));
                }
                touch.held = Some(h);
            } else {
                if h.popup {
                    if let Some(c) = h.choice {
                        fire.push(key.alts[c].1);
                    }
                } else if !h.repeated && pos.is_none_or(|p| rect.expand(GAP).contains(p)) {
                    fire.push(key.act);
                }
                touch.held = None;
            }
        }
        None => touch.held = None,
    }

    paint(ui, &rows, &keys, touch.held.filter(|h| h.page == page));
    if let Some((cells, key, choice)) = popup {
        paint_popup(ui, &cells, &key, choice);
    }
    for act in fire {
        press(ui.ctx(), doc, st, touch, act);
    }
}

/// Fill colour of a kind of key: numbers lightest, controls darkest, Enter in the accent colour.
fn fill(ui: &Ui, kind: Kind, held: bool) -> Color32 {
    let v = ui.visuals();
    let dark = v.dark_mode;
    let c = match kind {
        Kind::Number if dark => Color32::from_gray(96),
        Kind::Number => Color32::WHITE,
        Kind::Normal if dark => Color32::from_gray(60),
        Kind::Normal => Color32::from_gray(220),
        Kind::Control if dark => Color32::from_gray(38),
        Kind::Control => Color32::from_gray(186),
        Kind::Enter => accent(ui),
    };
    match (held, dark) {
        (false, _) => c,
        (true, true) => c.lerp_to_gamma(Color32::WHITE, 0.25),
        (true, false) => c.lerp_to_gamma(Color32::BLACK, 0.15),
    }
}

/// The accent colour (Enter, the chosen variant): the selection colour on a dark theme; on a light one, whose
/// selection colour is too pale for white text, a deeper blue.
fn accent(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        ui.visuals().selection.bg_fill
    } else {
        Color32::from_rgb(30, 110, 210)
    }
}

fn text_color(ui: &Ui, kind: Kind) -> Color32 {
    match kind {
        Kind::Enter => Color32::WHITE,
        _ => ui.visuals().strong_text_color(),
    }
}

fn paint(ui: &Ui, rows: &[Vec<Key>; ROWS], keys: &[(Rect, usize, usize)], held: Option<Held>) {
    let painter = ui.painter();
    for &(rect, r, c) in keys {
        let key = &rows[r][c];
        let is_held = held.is_some_and(|h| (h.row, h.col) == (r, c));
        painter.rect_filled(rect, 6.0, fill(ui, key.kind, is_held));
        let color = text_color(ui, key.kind);
        match key.icon {
            Some(icon) => paint_icon(painter, rect, icon, color),
            None => {
                // Digits a little larger; the operator signs are small in the font, so larger still.
                let share = match key.label {
                    "×" | "÷" | "−" | "+" | "=" => 0.56,
                    _ if key.kind == Kind::Number => 0.46,
                    _ => 0.4,
                };
                let size = (rect.height() * share).clamp(14.0, 30.0);
                paint_label(painter, rect, key.label, size, color);
            }
        }
        // A key with variants shows the first one small in its corner, as phone keyboards do.
        if let Some((hint, _)) = key.alts.first() {
            painter.text(
                rect.right_top() + vec2(-4.0, 2.0),
                egui::Align2::RIGHT_TOP,
                hint,
                FontId::proportional((rect.height() * 0.24).clamp(9.0, 13.0)),
                ui.visuals().weak_text_color(),
            );
        }
    }
}

/// A text label centred in `rect`, shrunk to fit its width.
fn paint_label(painter: &egui::Painter, rect: Rect, label: &str, size: f32, color: Color32) {
    let mut galley = painter.layout_no_wrap(label.to_owned(), FontId::proportional(size), color);
    let room = rect.width() - 8.0;
    if galley.size().x > room && room > 0.0 {
        let smaller = (size * room / galley.size().x).max(8.0);
        galley = painter.layout_no_wrap(label.to_owned(), FontId::proportional(smaller), color);
    }
    let at = rect.center() - galley.size() / 2.0;
    painter.galley(at, galley, color);
}

fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = (rect.height() * 0.2).clamp(7.0, 12.0);
    let stroke = Stroke::new(2.0, color);
    let line = |a: Pos2, b: Pos2| {
        painter.line_segment([a, b], stroke);
    };
    match icon {
        Icon::Backspace => {
            // A key shape pointing left, with a cross in it.
            let (l, r, t, b) = (c.x - 1.6 * s, c.x + 1.4 * s, c.y - s, c.y + s);
            let shape = vec![
                pos2(l, c.y),
                pos2(l + s, t),
                pos2(r, t),
                pos2(r, b),
                pos2(l + s, b),
            ];
            painter.add(egui::Shape::closed_line(shape, stroke));
            let (x, d) = (c.x + 0.25 * s, 0.45 * s);
            line(pos2(x - d, c.y - d), pos2(x + d, c.y + d));
            line(pos2(x - d, c.y + d), pos2(x + d, c.y - d));
        }
        Icon::Enter => {
            // ↵: down from the top right, then left to an arrowhead.
            let (r, t, l, y) = (c.x + 1.2 * s, c.y - 0.9 * s, c.x - 1.2 * s, c.y + 0.5 * s);
            painter.add(egui::Shape::line(
                vec![pos2(r, t), pos2(r, y), pos2(l, y)],
                stroke,
            ));
            line(pos2(l, y), pos2(l + 0.6 * s, y - 0.6 * s));
            line(pos2(l, y), pos2(l + 0.6 * s, y + 0.6 * s));
        }
        Icon::Left | Icon::Right => {
            let dir = if icon == Icon::Left { -1.0 } else { 1.0 };
            painter.add(egui::Shape::line(
                vec![
                    pos2(c.x - dir * 0.4 * s, c.y - s),
                    pos2(c.x + dir * 0.6 * s, c.y),
                    pos2(c.x - dir * 0.4 * s, c.y + s),
                ],
                Stroke::new(2.5, color),
            ));
        }
        Icon::Keyboard => {
            // A small keyboard: an outline, two rows of keys and a space bar.
            let body = Rect::from_center_size(c, vec2(3.2 * s, 2.0 * s));
            painter.rect_stroke(body, 3.0, Stroke::new(1.6, color), egui::StrokeKind::Middle);
            for row in 0..2 {
                for i in 0..5 {
                    let p = pos2(
                        body.left() + (0.5 + i as f32) * body.width() / 5.0,
                        body.top() + (0.28 + 0.24 * row as f32) * body.height(),
                    );
                    painter.circle_filled(p, 1.3, color);
                }
            }
            let y = body.bottom() - 0.22 * body.height();
            line(
                pos2(body.left() + 0.3 * body.width(), y),
                pos2(body.right() - 0.3 * body.width(), y),
            );
        }
        Icon::Hide => {
            // ⌄, like an upside-down ^.
            painter.add(egui::Shape::line(
                vec![
                    pos2(c.x - 0.9 * s, c.y - 0.45 * s),
                    pos2(c.x, c.y + 0.45 * s),
                    pos2(c.x + 0.9 * s, c.y - 0.45 * s),
                ],
                Stroke::new(2.5, color),
            ));
        }
        Icon::Space => {
            let y = c.y + 0.4 * s;
            painter.add(egui::Shape::line(
                vec![
                    pos2(c.x - 1.6 * s, y - 0.5 * s),
                    pos2(c.x - 1.6 * s, y),
                    pos2(c.x + 1.6 * s, y),
                    pos2(c.x + 1.6 * s, y - 0.5 * s),
                ],
                stroke,
            ));
        }
    }
}

/// A held key's variants above it, the one under the finger highlighted.
fn paint_popup(ui: &Ui, cells: &[Rect], key: &Key, choice: Option<usize>) {
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        ui.scope_id().with("keypad_popup"),
    ));
    let Some(all) = cells.iter().copied().reduce(|a, b| a.union(b)) else {
        return;
    };
    let frame = all.expand(4.0);
    painter.rect_filled(
        frame.translate(vec2(0.0, 2.0)).expand(2.0),
        10.0,
        Color32::from_black_alpha(70),
    );
    painter.rect_filled(frame, 8.0, fill(ui, Kind::Normal, false));
    for (i, (cell, (label, _))) in cells.iter().zip(key.alts).enumerate() {
        let color = if choice == Some(i) {
            painter.rect_filled(*cell, 6.0, accent(ui));
            Color32::WHITE
        } else {
            ui.visuals().strong_text_color()
        };
        let size = (cell.height() * 0.42).clamp(14.0, 24.0);
        paint_label(&painter, *cell, label, size, color);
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
                    key: EKey::Enter,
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
            // Keep the row in edit mode so the system keyboard comes up for it.
            let id = toolbar::target(ctx, doc, st);
            st.edit(id);
        }
        Act::Hide => hide(ctx, st),
        Act::None => {}
    }
}

/// A button drawn like the keypad's hide key (⌄), for the bar over the phone keyboard (D-101).
pub fn hide_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(44.0, 36.0), egui::Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Hide keyboard")
    });
    let visuals = ui.style().interact(&resp);
    ui.painter()
        .rect_filled(rect, visuals.corner_radius, visuals.weak_bg_fill);
    paint_icon(ui.painter(), rect, Icon::Hide, visuals.text_color());
    resp
}

/// Ends the row's edit, which hides the keypad (or the phone keyboard) (D-101). The row's field gives up the focus, so
/// the edit ends as if somewhere else had been tapped (stray spaces are trimmed, D-77).
pub fn hide(ctx: &egui::Context, st: &mut ListState) {
    let Some(id) = st.editing else {
        return;
    };
    let field = crate::ui::expr_list::text_edit_id(id);
    if ctx.memory(|m| m.has_focus(field)) {
        ctx.memory_mut(|m| m.surrender_focus(field));
    } else {
        st.editing = None;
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

    const PAGES: [Page; 3] = [Page::Main, Page::Functions, Page::Letters];

    /// What a key types, as a statement that should parse on its own.
    fn sample(act: Act) -> Option<String> {
        Some(match act {
            Act::Text(t) if t.trim().is_empty() => return None,
            Act::Text(t) if matches!(t, "^2" | "^3" | "/" | "*" | "+" | "-" | "^") => {
                format!("2{t}2")
            }
            Act::Text(t) if matches!(t, "<" | ">" | "<=" | ">=" | "=") => format!("z {t} 1"),
            Act::Text(t) if t.trim() == "," => "(1, 2)".to_owned(),
            Act::Text(".") => "1.5".to_owned(),
            Act::Text("(" | ")") => "(1)".to_owned(),
            // Restriction braces and `:` (piecewise), as the `{ : }` template writes them.
            Act::Text("{" | "}") => "{x > 0: x, -x}".to_owned(),
            Act::Text(t) if t.trim() == ":" => "{x > 0: x, -x}".to_owned(),
            // Square brackets, and the integral words, only make sense with more around them.
            Act::Text("[" | "]") => return None,
            Act::Text(t)
                if matches!(
                    t.trim(),
                    "integrate" | "over" | "along" | "across" | "from" | "to"
                ) =>
            {
                return None;
            }
            Act::Text(t) => t.to_owned(),
            Act::Wrap(a, b) => format!("{a}x{b}"),
            Act::Template(t) => t.text(),
            _ => return None,
        })
    }

    #[test]
    fn every_key_and_variant_types_text_that_parses() {
        // REQ: UI-11, D-94, D-97 — each key's text (and each held variant's) is valid input on its own or between
        // numbers (so `x²` → `2^22`).
        for page in PAGES {
            for row in layout(page) {
                for key in row {
                    let acts =
                        std::iter::once((key.label, key.act)).chain(key.alts.iter().copied());
                    for (label, act) in acts {
                        if let Some(text) = sample(act) {
                            assert!(
                                nablab_math::parse_statement(&text).is_ok(),
                                "{label}: {text}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn keys_fill_the_keypad_with_the_controls_in_one_place() {
        // REQ: UI-11, D-97 — rows are at most 10 units wide, keys don't overlap and stay inside the keypad; on the
        // number and function pages the right-hand column (cursor keys, backspace, Enter) stays put, so it can be
        // found without looking.
        let area = Rect::from_min_size(Pos2::ZERO, vec2(390.0, height(50.0)));
        for page in PAGES {
            for row in layout(page) {
                let w: f32 = row.iter().map(|k| k.w).sum();
                assert!(w <= 10.0 + 1e-4, "{page:?}: {w}");
            }
            let keys = place(page, area, 50.0);
            for (i, a) in keys.iter().enumerate() {
                assert!(area.expand(0.01).contains_rect(a.0), "{page:?} {a:?}");
                for b in &keys[i + 1..] {
                    assert!(!a.0.shrink(0.01).intersects(b.0), "{page:?} {a:?} {b:?}");
                }
            }
        }
        let find = |page, label: &str| {
            let rows = layout(page);
            place(page, area, 50.0)
                .into_iter()
                .find(|&(_, r, c)| rows[r][c].label == label)
                .map(|k| k.0)
                .unwrap()
        };
        for label in ["Cursor left", "Cursor right", "Backspace", "Enter"] {
            assert_eq!(
                find(Page::Main, label),
                find(Page::Functions, label),
                "{label}"
            );
        }
        // REQ: D-101 — the small hide key sits in the bottom-left corner of every page, and the main page's number
        // block stays lined up beside it.
        let hide = find(Page::Main, "Hide keypad");
        assert!(
            (hide.left() - area.left()).abs() < GAP + 0.01
                && (hide.bottom() - area.bottom()).abs() < GAP + 0.01
        );
        assert!(hide.width() < find(Page::Main, "t").width());
        for page in PAGES {
            assert_eq!(find(page, "Hide keypad"), hide, "{page:?}");
        }
        assert!((find(Page::Main, "0").left() - find(Page::Main, "1").left()).abs() < 0.01);
    }

    #[test]
    fn sliding_picks_the_nearest_variant() {
        // REQ: D-97 — the variant under the finger; past either end, the end one.
        let key = Rect::from_min_size(pos2(100.0, 200.0), vec2(40.0, 50.0));
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(390.0, 800.0));
        let cells = popup_cells(key, 3, bounds);
        assert!(
            cells.iter().all(|c| c.bottom() < key.top()),
            "above the key"
        );
        assert_eq!(choice_at(&cells, cells[1].center().x), Some(1));
        assert_eq!(choice_at(&cells, -50.0), Some(0));
        assert_eq!(choice_at(&cells, 900.0), Some(2));
        // Near the screen's edge the row moves inside it.
        let edge = Rect::from_min_size(pos2(360.0, 200.0), vec2(30.0, 50.0));
        let cells = popup_cells(edge, 3, bounds);
        assert!(cells.last().unwrap().right() <= bounds.right());
    }
}
