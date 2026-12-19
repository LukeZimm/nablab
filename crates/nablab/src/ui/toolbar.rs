//! Math toolbar (REQ: IN-2): buttons for hard-to-type operations. Each inserts a template that parses into the row
//! being edited at the cursor (or a new/empty row when none is). The template's sample part is selected so typing replaces
//! it; if text was selected, it becomes the template's body instead (select `x^2+y^2`, click √ → `sqrt(x^2+y^2)`).

use eframe::egui::{
    self, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
};

use crate::state::Document;
use crate::ui::expr_list::{ListState, text_edit_id};

/// A toolbar entry: inserted text is `before + body + after`; `body` is the sample, replaced by any selection.
#[derive(Clone, Copy, Debug)]
pub struct Template {
    pub label: &'static str,
    pub hover: &'static str,
    pub before: &'static str,
    pub body: &'static str,
    pub after: &'static str,
}

impl Template {
    pub fn text(&self) -> String {
        format!("{}{}{}", self.before, self.body, self.after)
    }
}

pub const TEMPLATES: [Template; 10] = [
    Template {
        label: "√",
        hover: "Square root: sqrt(x)",
        before: "sqrt(",
        body: "x",
        after: ")",
    },
    Template {
        label: "∛",
        hover: "n-th root: root(n, x)",
        before: "root(3, ",
        body: "x",
        after: ")",
    },
    Template {
        label: "|x|",
        hover: "Absolute value: abs(x) or |x|",
        before: "abs(",
        body: "x",
        after: ")",
    },
    Template {
        label: "d/dx",
        hover: "Derivative: d/dx (…)",
        before: "d/dx (",
        body: "x^2",
        after: ")",
    },
    Template {
        label: "∂/∂y",
        hover: "Partial derivative: d/dy (…) (shown as ∂ when there are several variables)",
        before: "d/dy (",
        body: "x y^2",
        after: ")",
    },
    Template {
        label: "∇",
        hover: "Gradient: grad(…) or ∇(…)",
        before: "∇(",
        body: "x^2 + y^2",
        after: ")",
    },
    Template {
        label: "∫",
        hover: "Definite integral (numeric): int_a^b … dt",
        before: "int_0^1 ",
        body: "t^2",
        after: " dt",
    },
    Template {
        label: "Σ",
        hover: "Sum: sum_{n=1}^{10} …",
        before: "sum_{n=1}^{10} ",
        body: "1/n^2",
        after: "",
    },
    Template {
        label: "Π",
        hover: "Product: prod_{n=1}^{5} …",
        before: "prod_{n=1}^{5} ",
        body: "n",
        after: "",
    },
    Template {
        label: "{ : }",
        hover: "Piecewise: {condition: value, otherwise}",
        before: "{",
        body: "x > 0",
        after: ": x, -x}",
    },
];

/// Starts an integral row (D-80): `integrate 1 over <region>` after row `after` (or in a new/empty row at the
/// end), with the `1` selected so typing replaces it with the function.
pub fn new_integral(
    ctx: &egui::Context,
    doc: &mut Document,
    st: &mut ListState,
    after: Option<usize>,
    word: &str,
    region: &str,
) {
    let text = format!("integrate 1 {word} {region}");
    let id = match after {
        Some(i) => doc.insert_row(i + 1, &text),
        None => match doc.rows.last_mut() {
            Some(last) if last.text.trim().is_empty() => {
                last.text = text;
                last.id
            }
            _ => doc.push_row(&text),
        },
    };
    let start = "integrate ".chars().count();
    let range = CCursorRange::two(CCursor::new(start), CCursor::new(start + 1));
    let edit_id = text_edit_id(id);
    let mut state = TextEditState::load(ctx, edit_id).unwrap_or_default();
    state.cursor.set_char_range(Some(range));
    state.store(ctx, edit_id);
    st.edit(id);
    st.pending_selection = Some((id, range, 2));
}

/// The toolbar row.
pub fn show(ui: &mut Ui, doc: &mut Document, st: &mut ListState) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for t in &TEMPLATES {
            if ui.small_button(t.label).on_hover_text(t.hover).clicked() {
                insert(ui.ctx(), doc, st, t);
            }
        }
    });
}

/// The row a toolbar or keypad key acts on: the one being (or just) edited, else an empty last row or a new one.
pub fn target(ctx: &egui::Context, doc: &mut Document, st: &ListState) -> u64 {
    let frame = ctx.cumulative_frame_nr();
    let just_left = st
        .last_edited
        .filter(|(_, f)| frame.saturating_sub(*f) <= 2)
        .map(|(id, _)| id);
    let target = st
        .editing
        .or(just_left)
        .filter(|id| doc.index_of(*id).is_some());
    match target {
        Some(id) => id,
        None => match doc.rows.last() {
            Some(last) if last.text.trim().is_empty() => last.id,
            _ => doc.push_row(""),
        },
    }
}

/// The selection in a row's text field as character positions `(start, end)` (both at the end when unknown).
pub fn selection(state: &TextEditState, text: &str) -> (usize, usize) {
    let len = text.chars().count();
    state
        .cursor
        .char_range()
        .map(|r| {
            let (p, s) = (r.primary.index.0.min(len), r.secondary.index.0.min(len));
            (p.min(s), p.max(s))
        })
        .unwrap_or((len, len))
}

/// Inserts `t` into the row being (or last) edited at its cursor, or into a new/empty row; selects the sample.
pub fn insert(ctx: &egui::Context, doc: &mut Document, st: &mut ListState, t: &Template) {
    let id = target(ctx, doc, st);
    let Some(row) = doc.row_mut(id) else {
        return;
    };
    let edit_id = text_edit_id(id);
    let mut state = TextEditState::load(ctx, edit_id).unwrap_or_default();
    let (a, b) = selection(&state, &row.text);
    let byte = |c: usize| {
        row.text
            .char_indices()
            .nth(c)
            .map_or(row.text.len(), |(i, _)| i)
    };
    let (ba, bb) = (byte(a), byte(b));
    let selected = row.text[ba..bb].to_owned();
    let body = if selected.trim().is_empty() {
        t.body.to_owned()
    } else {
        selected.clone()
    };
    let inserted = format!("{}{}{}", t.before, body, t.after);
    row.text.replace_range(ba..bb, &inserted);
    let start = a + t.before.chars().count();
    let range = if selected.trim().is_empty() {
        CCursorRange::two(
            CCursor::new(start),
            CCursor::new(start + body.chars().count()),
        )
    } else {
        CCursorRange::one(CCursor::new(a + inserted.chars().count()))
    };
    state.cursor.set_char_range(Some(range));
    state.store(ctx, edit_id);
    st.edit(id);
    st.pending_selection = Some((id, range, 2));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_parses() {
        // REQ: IN-2 — "each button inserts a template that parses"
        for t in &TEMPLATES {
            let text = t.text();
            assert!(
                nablab_math::parse_statement(&text).is_ok(),
                "{}: {text}",
                t.label
            );
        }
    }

    #[test]
    fn templates_match_their_typed_shortcuts() {
        // REQ: IN-2 — "typed shortcut parses to the same AST as the button"
        use nablab_math::parse_statement as p;
        let same = |a: &str, b: &str| assert_eq!(p(a).unwrap(), p(b).unwrap(), "{a} vs {b}");
        same(&TEMPLATES[0].text(), "√(x)");
        same(&TEMPLATES[2].text(), "|x|");
        same(&TEMPLATES[3].text(), "diff(x^2, x)");
        same(&TEMPLATES[5].text(), "grad(x^2 + y^2)");
        same(&TEMPLATES[6].text(), "int(t^2, t, 0, 1)");
        same(&TEMPLATES[7].text(), "\\sum_{n=1}^{10} \\frac{1}{n^2}");
    }
}
