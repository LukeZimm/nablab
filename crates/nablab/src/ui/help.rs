//! Help (D-52, D-53): the user guide (`docs/guide.md`, built into the app) and the examples gallery.

use std::collections::HashMap;

use eframe::egui::{self, Color32, Context, RichText, Sense, TextureHandle, Vec2};

use crate::examples::{self, Example};
use crate::ui::markdown::{self, Block};

/// The guide's Markdown, as of this build.
pub const GUIDE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/guide.md"));

/// Thumbnail size in the gallery (points).
const THUMB: Vec2 = Vec2::new(176.0, 132.0);

/// What the reader asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum HelpAction {
    /// Add expressions to the graph (a guide example's "Add to graph").
    Add(Vec<String>),
    /// Replace the graph with this example.
    Open(Example),
    /// Open a web page.
    Url(String),
}

#[derive(Default)]
pub struct HelpState {
    pub guide_open: bool,
    pub examples_open: bool,
    guide: Option<Vec<Block>>,
    scroll_to: Option<String>,
    examples: Option<Vec<Example>>,
    thumbs: HashMap<String, Option<TextureHandle>>,
    /// An example waiting for "Replace the current graph?".
    confirm: Option<Example>,
}

impl HelpState {
    /// Opens the guide at a heading (by anchor), or at the top.
    pub fn open_guide(&mut self, at: Option<&str>) {
        self.guide_open = true;
        self.scroll_to = at.map(str::to_owned);
    }
}

/// The guide window.
pub fn guide_window(ctx: &Context, st: &mut HelpState) -> Option<HelpAction> {
    if !st.guide_open {
        return None;
    }
    let blocks = st.guide.get_or_insert_with(|| markdown::parse(GUIDE));
    let mut action = None;
    let mut open = true;
    egui::Window::new("Guide")
        .open(&mut open)
        .default_size([680.0, 620.0])
        .min_size([360.0, 240.0])
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .vscroll(false)
        .show(ctx, |ui| {
            egui::Panel::left("guide_contents")
                .resizable(false)
                .exact_size(170.0)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("guide_toc")
                        .show(ui, |ui| {
                            ui.label(RichText::new("Contents").strong());
                            for (level, text, anchor) in markdown::headings(blocks) {
                                if level == 2 && ui.link(text).clicked() {
                                    st.scroll_to = Some(anchor.to_owned());
                                }
                            }
                            ui.add_space(8.0);
                            if ui.button("Examples…").clicked() {
                                st.examples_open = true;
                            }
                        });
                });
            egui::ScrollArea::vertical()
                .id_salt("guide_text")
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.set_max_width(640.0);
                    match markdown::show(ui, blocks, &mut st.scroll_to) {
                        Some(markdown::Action::Add(lines)) => action = Some(HelpAction::Add(lines)),
                        Some(markdown::Action::Link(url)) => {
                            if url.ends_with("examples.html") {
                                st.examples_open = true;
                            } else if url.starts_with("http") {
                                action = Some(HelpAction::Url(url));
                            } else {
                                action = Some(HelpAction::Url(format!(
                                    "{}{url}",
                                    crate::ui::about::WEBSITE
                                )));
                            }
                        }
                        None => {}
                    }
                });
        });
    st.guide_open = open;
    action
}

/// The examples gallery. `graph_is_empty`: no need to ask before replacing the graph.
pub fn examples_window(
    ctx: &Context,
    st: &mut HelpState,
    graph_is_empty: bool,
) -> Option<HelpAction> {
    if !st.examples_open {
        return None;
    }
    let list = st.examples.get_or_insert_with(examples::list).clone();
    let mut action = None;
    let mut open = true;
    egui::Window::new("Examples")
        .open(&mut open)
        .default_size([620.0, 620.0])
        .min_size([240.0, 200.0])
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .vscroll(false)
        .show(ctx, |ui| {
            ui.weak("Click an example to open it. It replaces the current graph (save first to keep it).");
            ui.separator();
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    for category in examples::categories(&list) {
                        ui.add_space(6.0);
                        ui.label(RichText::new(category).size(17.0).strong());
                        let rows = egui::Layout::left_to_right(egui::Align::TOP).with_main_wrap(true);
                        ui.with_layout(rows, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(10.0);
                            for e in list.iter().filter(|e| e.category == category) {
                                if card(ui, st, e) {
                                    if graph_is_empty {
                                        action = Some(HelpAction::Open(e.clone()));
                                    } else {
                                        st.confirm = Some(e.clone());
                                    }
                                }
                            }
                        });
                    }
                });
        });
    if let Some(e) = st.confirm.clone() {
        match confirm_replace(ctx, &e) {
            Some(true) => {
                action = Some(HelpAction::Open(e));
                st.confirm = None;
            }
            Some(false) => st.confirm = None,
            None => {}
        }
    }
    st.examples_open = open;
    if matches!(action, Some(HelpAction::Open(_))) {
        st.examples_open = false;
    }
    action
}

/// Asks before an example replaces a graph that isn't empty (owner review, D-67): a dialog over the app.
/// `Some(true)` = replace, `Some(false)` = cancel (button or Esc), `None` = still asking. A click beside the dialog
/// doesn't cancel it, so a double-click on a card still leaves the question open.
fn confirm_replace(ctx: &Context, e: &Example) -> Option<bool> {
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("nablab_replace_with_example")).show(ctx, |ui| {
        ui.set_max_width(340.0);
        ui.heading("Replace the current graph?");
        ui.add_space(4.0);
        ui.label(format!(
            "Opening “{}” replaces the graph you have now. Save it first if you want to keep it.",
            e.title
        ));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let replace = ui.button("Replace");
            if ui.button("Cancel").clicked() {
                answer = Some(false);
            }
            if replace.clicked() {
                answer = Some(true);
            }
            // Focus the default button so Enter replaces.
            if !ui.memory(|m| m.focused().is_some()) {
                replace.request_focus();
            }
        });
    });
    if answer.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        answer = Some(false);
    }
    answer
}

/// One example: thumbnail, title, description. Returns whether it was clicked.
fn card(ui: &mut egui::Ui, st: &mut HelpState, e: &Example) -> bool {
    let thumb = st
        .thumbs
        .entry(e.id.clone())
        .or_insert_with(|| {
            let img = examples::thumbnail(&e.id).and_then(examples::decode_png)?;
            Some(ui.ctx().load_texture(
                format!("example-{}", e.id),
                img,
                egui::TextureOptions::LINEAR,
            ))
        })
        .clone();
    let size = Vec2::new(THUMB.x + 14.0, THUMB.y + 86.0);
    let inner = ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
        egui::Frame::new()
            .inner_margin(6.0)
            .corner_radius(6.0)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .show(ui, |ui| {
                ui.set_width(THUMB.x);
                ui.set_min_height(size.y - 14.0);
                match &thumb {
                    Some(t) => {
                        ui.add(
                            egui::Image::new(t)
                                .fit_to_exact_size(THUMB)
                                .corner_radius(4.0),
                        );
                    }
                    None => {
                        let (rect, _) = ui.allocate_exact_size(THUMB, Sense::hover());
                        ui.painter()
                            .rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
                    }
                }
                ui.label(RichText::new(&e.title).strong());
                ui.add(egui::Label::new(RichText::new(&e.about).size(12.5).color(weak(ui))).wrap());
            })
            .response
    });
    let rect = inner.inner.rect;
    let resp = ui
        .interact(rect, ui.scope_id().with(("example", &e.id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &e.title));
    if resp.hovered() {
        ui.painter().rect_stroke(
            rect,
            6.0,
            ui.visuals().selection.stroke,
            egui::StrokeKind::Inside,
        );
    }
    resp.clicked()
}

fn weak(ui: &egui::Ui) -> Color32 {
    ui.visuals().weak_text_color()
}

#[cfg(test)]
mod tests {
    // REQ: D-52, D-53 — the guide is the document in docs/, and every example in it works.
    use super::*;

    #[test]
    fn the_guide_has_contents_and_its_examples_all_work() {
        let blocks = markdown::parse(GUIDE);
        let h2: Vec<_> = markdown::headings(&blocks)
            .into_iter()
            .filter(|(l, _, _)| *l == 2)
            .collect();
        assert!(h2.len() >= 8, "{h2:?}");
        let lines = markdown::try_lines(&blocks);
        assert!(lines.len() >= 20, "{} examples", lines.len());
        // Each box is added to the graph as a whole, so its rows are checked together (sliders, functions).
        for b in &blocks {
            let Block::Try(lines) = b else { continue };
            let mut doc = crate::state::Document::default();
            doc.rows[0].text.clone_from(&lines[0].text);
            for l in &lines[1..] {
                doc.push_row(&l.text);
            }
            doc.sync_env();
            for (row, l) in doc.rows.iter_mut().zip(lines) {
                let a = row.analysis();
                assert!(
                    a.error().is_none(),
                    "guide example {:?}: {:?}",
                    l.text,
                    a.error()
                );
                assert!(l.node.is_some());
            }
        }
    }

    #[test]
    fn guide_tables_keep_their_cells() {
        // A `|` inside a table cell must be escaped (`\|`), or the row splits.
        let blocks = markdown::parse(GUIDE);
        let row = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Table { rows, .. } => Some(rows),
                _ => None,
            })
            .flatten()
            .find(|r| r.iter().any(|c| markdown::plain(c) == "absolute value"))
            .expect("typing table");
        assert_eq!(markdown::plain(&row[0]), "abs(x) or |x|");
    }

    #[test]
    fn links_inside_the_guide_point_at_its_headings() {
        let blocks = markdown::parse(GUIDE);
        let anchors: Vec<&str> = markdown::headings(&blocks)
            .into_iter()
            .map(|(_, _, a)| a)
            .collect();
        let mut links = Vec::new();
        collect_links(&blocks, &mut links);
        for l in links {
            if let Some(a) = l.strip_prefix('#') {
                assert!(anchors.contains(&a), "broken link #{a}");
            }
        }
    }

    fn collect_links(blocks: &[Block], out: &mut Vec<String>) {
        for b in blocks {
            match b {
                Block::Paragraph(spans) => out.extend(spans.iter().filter_map(|s| s.link.clone())),
                Block::List { items, .. } => items.iter().for_each(|i| collect_links(i, out)),
                Block::Quote(inner) => collect_links(inner, out),
                Block::Table { rows, .. } => {
                    for cell in rows.iter().flatten() {
                        out.extend(cell.iter().filter_map(|s| s.link.clone()));
                    }
                }
                _ => {}
            }
        }
    }
}
