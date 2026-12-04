//! Markdown for the user guide (D-52, D-53): parsed into blocks with pulldown-cmark and drawn with egui widgets.
//!
//! Fenced code blocks marked ` ```nablab ` hold expressions to try (one per line): the app shows them typeset with
//! an "Add to graph" button. Links: `#anchor` jumps to a heading, `examples.html` opens the Examples window, other
//! relative links go to the website and `http(s)` links open in the browser.

use eframe::egui::{self, Align, RichText, Ui};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::mathview::{MathLabel, Node, statement_node};

/// A run of inline text with one style.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: Option<String>,
}

/// One expression of a ` ```nablab ` block, typeset if it parses.
#[derive(Clone, Debug, PartialEq)]
pub struct TryLine {
    pub text: String,
    pub node: Option<Node>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
        anchor: String,
    },
    Paragraph(Vec<Span>),
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Code(String),
    Try(Vec<TryLine>),
    Quote(Vec<Block>),
    Table {
        head: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
    },
    Rule,
}

/// What the reader clicked.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Add these expressions to the graph.
    Add(Vec<String>),
    /// A link that isn't a jump within the guide.
    Link(String),
}

/// GitHub-style heading anchor: lower case, spaces to `-`, punctuation dropped.
pub fn anchor(text: &str) -> String {
    text.trim()
        .chars()
        .filter_map(|c| match c {
            ' ' | '-' => Some('-'),
            '_' => Some('_'),
            c if c.is_alphanumeric() => Some(c.to_lowercase().next().unwrap_or(c)),
            _ => None,
        })
        .collect()
}

/// The plain text of some spans.
pub fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

enum Frame {
    Blocks(Vec<Block>),
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Quote(Vec<Block>),
}

#[derive(Default)]
struct Table {
    head: Vec<Vec<Span>>,
    rows: Vec<Vec<Vec<Span>>>,
    row: Vec<Vec<Span>>,
}

struct Builder {
    stack: Vec<Frame>,
    spans: Vec<Span>,
    bold: u32,
    italic: u32,
    link: Option<String>,
    /// Inside a code block: (is a ` ```nablab ` block, text so far).
    code: Option<(bool, String)>,
    table: Option<Table>,
}

impl Builder {
    fn push(&mut self, b: Block) {
        match self.stack.last_mut() {
            Some(Frame::Blocks(v) | Frame::Quote(v)) => v.push(b),
            // Text directly in a list (not in an item) can't happen; keep it anyway.
            Some(Frame::List { items, .. }) => items.push(vec![b]),
            None => self.stack.push(Frame::Blocks(vec![b])),
        }
    }

    /// Text of a tight list item arrives without a paragraph: make it one.
    fn flush(&mut self) {
        if !self.spans.is_empty() {
            let spans = std::mem::take(&mut self.spans);
            self.push(Block::Paragraph(spans));
        }
    }

    fn text(&mut self, text: &str, code: bool) {
        self.spans.push(Span {
            text: text.to_owned(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            code,
            link: self.link.clone(),
        });
    }
}

/// Parses Markdown into blocks.
pub fn parse(md: &str) -> Vec<Block> {
    let mut b = Builder {
        stack: vec![Frame::Blocks(Vec::new())],
        spans: Vec::new(),
        bold: 0,
        italic: 0,
        link: None,
        code: None,
        table: None,
    };
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    for event in Parser::new_ext(md, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph | Tag::Heading { .. } => b.spans.clear(),
                Tag::List(start) => {
                    b.flush();
                    b.stack.push(Frame::List {
                        start,
                        items: Vec::new(),
                    });
                }
                Tag::Item => b.stack.push(Frame::Blocks(Vec::new())),
                Tag::BlockQuote(_) => {
                    b.flush();
                    b.stack.push(Frame::Quote(Vec::new()));
                }
                Tag::CodeBlock(kind) => {
                    b.flush();
                    let is_try =
                        matches!(&kind, CodeBlockKind::Fenced(info) if info.trim() == "nablab");
                    b.code = Some((is_try, String::new()));
                }
                Tag::Emphasis => b.italic += 1,
                Tag::Strong => b.bold += 1,
                Tag::Link { dest_url, .. } => b.link = Some(dest_url.to_string()),
                // Images can't be shown in the app: their alt text stands in, in italics.
                Tag::Image { .. } => b.italic += 1,
                Tag::Table(_) => b.table = Some(Table::default()),
                Tag::TableRow => {
                    if let Some(t) = &mut b.table {
                        t.row.clear();
                    }
                }
                Tag::TableCell => b.spans.clear(),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => b.flush(),
                TagEnd::Heading(level) => {
                    let spans = std::mem::take(&mut b.spans);
                    let text = plain(&spans);
                    b.push(Block::Heading {
                        level: heading_level(level),
                        anchor: anchor(&text),
                        text,
                    });
                }
                TagEnd::List(_) => {
                    if let Some(Frame::List { start, items }) = b.stack.pop() {
                        b.push(Block::List { start, items });
                    }
                }
                TagEnd::Item => {
                    b.flush();
                    if let Some(Frame::Blocks(blocks)) = b.stack.pop()
                        && let Some(Frame::List { items, .. }) = b.stack.last_mut()
                    {
                        items.push(blocks);
                    }
                }
                TagEnd::BlockQuote(_) => {
                    b.flush();
                    if let Some(Frame::Quote(blocks)) = b.stack.pop() {
                        b.push(Block::Quote(blocks));
                    }
                }
                TagEnd::CodeBlock => {
                    if let Some((is_try, text)) = b.code.take() {
                        b.push(if is_try {
                            Block::Try(
                                text.lines()
                                    .map(str::trim)
                                    .filter(|l| !l.is_empty())
                                    .map(|l| TryLine {
                                        text: l.to_owned(),
                                        node: nablab_math::parse_statement(l)
                                            .ok()
                                            .map(|s| statement_node(&s)),
                                    })
                                    .collect(),
                            )
                        } else {
                            Block::Code(text.trim_end().to_owned())
                        });
                    }
                }
                TagEnd::Emphasis | TagEnd::Image => b.italic = b.italic.saturating_sub(1),
                TagEnd::Strong => b.bold = b.bold.saturating_sub(1),
                TagEnd::Link => b.link = None,
                TagEnd::TableCell => {
                    let cell = std::mem::take(&mut b.spans);
                    if let Some(t) = &mut b.table {
                        t.row.push(cell);
                    }
                }
                TagEnd::TableHead => {
                    if let Some(t) = &mut b.table {
                        t.head = std::mem::take(&mut t.row);
                    }
                }
                TagEnd::TableRow => {
                    if let Some(t) = &mut b.table {
                        let row = std::mem::take(&mut t.row);
                        t.rows.push(row);
                    }
                }
                TagEnd::Table => {
                    if let Some(t) = b.table.take() {
                        b.push(Block::Table {
                            head: t.head,
                            rows: t.rows,
                        });
                    }
                }
                _ => {}
            },
            Event::Text(t) => match &mut b.code {
                Some((_, code)) => code.push_str(&t),
                None => b.text(&t, false),
            },
            Event::Code(t) => b.text(&t, true),
            Event::SoftBreak => b.text(" ", false),
            Event::HardBreak => b.text("\n", false),
            Event::Rule => b.push(Block::Rule),
            _ => {}
        }
    }
    b.flush();
    match b.stack.into_iter().next() {
        Some(Frame::Blocks(v)) => v,
        _ => Vec::new(),
    }
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// The headings of a document (level, text, anchor), for a table of contents.
pub fn headings(blocks: &[Block]) -> Vec<(u8, &str, &str)> {
    blocks
        .iter()
        .filter_map(|b| match b {
            Block::Heading {
                level,
                text,
                anchor,
            } => Some((*level, text.as_str(), anchor.as_str())),
            _ => None,
        })
        .collect()
}

/// Every ` ```nablab ` line of a document (to check that the guide's examples work).
pub fn try_lines(blocks: &[Block]) -> Vec<&TryLine> {
    let mut out = Vec::new();
    for b in blocks {
        match b {
            Block::Try(lines) => out.extend(lines),
            Block::List { items, .. } => {
                for item in items {
                    out.extend(try_lines(item));
                }
            }
            Block::Quote(inner) => out.extend(try_lines(inner)),
            _ => {}
        }
    }
    out
}

/// Draws a document. `scroll_to` names a heading anchor to bring into view (cleared once done).
pub fn show(ui: &mut Ui, blocks: &[Block], scroll_to: &mut Option<String>) -> Option<Action> {
    let mut action = None;
    for (i, b) in blocks.iter().enumerate() {
        ui.push_id(i, |ui| block(ui, b, scroll_to, &mut action));
    }
    action
}

fn block(ui: &mut Ui, b: &Block, scroll_to: &mut Option<String>, action: &mut Option<Action>) {
    match b {
        Block::Heading {
            level,
            text,
            anchor,
        } => {
            let (size, gap) = match level {
                1 => (24.0, 4.0),
                2 => (19.0, 14.0),
                3 => (16.0, 10.0),
                _ => (14.0, 6.0),
            };
            ui.add_space(gap);
            let r = ui.label(RichText::new(text).size(size).strong());
            if scroll_to.as_deref() == Some(anchor.as_str()) {
                r.scroll_to_me(Some(Align::TOP));
                *scroll_to = None;
            }
            ui.add_space(2.0);
        }
        Block::Paragraph(spans) => {
            paragraph(ui, spans, scroll_to, action);
            ui.add_space(6.0);
        }
        Block::List { start, items } => {
            for (k, item) in items.iter().enumerate() {
                ui.push_id(k, |ui| {
                    ui.horizontal(|ui| {
                        let mark = match start {
                            Some(n) => format!("{}.", n + k as u64),
                            None => "•".to_owned(),
                        };
                        ui.add_sized([18.0, 16.0], egui::Label::new(mark));
                        ui.vertical(|ui| {
                            for (j, b) in item.iter().enumerate() {
                                ui.push_id(j, |ui| block(ui, b, scroll_to, action));
                            }
                        });
                    });
                });
            }
            ui.add_space(4.0);
        }
        Block::Code(text) => {
            egui::Frame::new()
                .fill(ui.visuals().widgets.inactive.weak_bg_fill)
                .inner_margin(6.0)
                .corner_radius(4.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(text).monospace());
                });
            ui.add_space(6.0);
        }
        Block::Try(lines) => {
            egui::Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .inner_margin(8.0)
                .corner_radius(6.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            for line in lines {
                                match &line.node {
                                    Some(node) => {
                                        ui.add(MathLabel::new(node).size(17.0))
                                            .on_hover_text(&line.text);
                                    }
                                    None => {
                                        ui.label(RichText::new(&line.text).monospace());
                                    }
                                }
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            let tip = lines
                                .iter()
                                .map(|l| l.text.as_str())
                                .collect::<Vec<_>>()
                                .join("\n");
                            if ui.button("Add to graph").on_hover_text(tip).clicked() {
                                *action = Some(Action::Add(
                                    lines.iter().map(|l| l.text.clone()).collect(),
                                ));
                            }
                        });
                    });
                });
            ui.add_space(6.0);
        }
        Block::Quote(inner) => {
            egui::Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .inner_margin(egui::Margin {
                    left: 10,
                    right: 8,
                    top: 6,
                    bottom: 2,
                })
                .corner_radius(4.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (j, b) in inner.iter().enumerate() {
                        ui.push_id(j, |ui| block(ui, b, scroll_to, action));
                    }
                });
            ui.add_space(6.0);
        }
        Block::Table { head, rows } => {
            egui::Grid::new("table")
                .striped(true)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    for cell in head {
                        ui.label(RichText::new(plain(cell)).strong());
                    }
                    ui.end_row();
                    for row in rows {
                        for cell in row {
                            ui.horizontal_wrapped(|ui| {
                                ui.set_max_width(260.0);
                                inline(ui, cell, scroll_to, action);
                            });
                        }
                        ui.end_row();
                    }
                });
            ui.add_space(8.0);
        }
        Block::Rule => {
            ui.separator();
        }
    }
}

fn paragraph(
    ui: &mut Ui,
    spans: &[Span],
    scroll_to: &mut Option<String>,
    action: &mut Option<Action>,
) {
    ui.horizontal_wrapped(|ui| inline(ui, spans, scroll_to, action));
}

fn inline(
    ui: &mut Ui,
    spans: &[Span],
    scroll_to: &mut Option<String>,
    action: &mut Option<Action>,
) {
    ui.spacing_mut().item_spacing.x = 0.0;
    for s in spans {
        let mut t = RichText::new(&s.text);
        if s.code {
            // No background: its padding would cover the neighbouring characters.
            t = t.monospace().color(ui.visuals().strong_text_color());
        }
        if s.bold {
            t = t.strong();
        }
        if s.italic {
            t = t.italics();
        }
        match &s.link {
            Some(url) => {
                if ui.link(t).on_hover_text(url).clicked() {
                    if let Some(a) = url.strip_prefix('#') {
                        *scroll_to = Some(a.to_owned());
                    } else {
                        *action = Some(Action::Link(url.clone()));
                    }
                }
            }
            None if s.text == "\n" => ui.end_row(),
            None => {
                ui.label(t);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // REQ: D-52, D-53 (the guide's Markdown)
    use super::*;

    #[test]
    fn parses_headings_paragraphs_lists_code_tables_and_try_blocks() {
        let md = "# Guide\n\nSome *soft* and **bold** `code` with a [link](#moving-around).\n\n\
                  ## Moving around\n\n- one\n- two\n  1. nested\n\n```\nplain code\n```\n\n\
                  ```nablab\nz = x^2\n\nx^2+y^2+z^2=1\n```\n\n> **Tip:** quoted\n\n| a | b |\n|---|---|\n| 1 | `2` |\n\n---\n";
        let blocks = parse(md);
        assert_eq!(
            headings(&blocks),
            vec![(1, "Guide", "guide"), (2, "Moving around", "moving-around")]
        );
        let Block::Paragraph(spans) = &blocks[1] else {
            panic!("{:?}", blocks[1])
        };
        assert_eq!(plain(spans), "Some soft and bold code with a link.");
        assert!(spans.iter().any(|s| s.italic && s.text == "soft"));
        assert!(spans.iter().any(|s| s.bold && s.text == "bold"));
        assert!(spans.iter().any(|s| s.code && s.text == "code"));
        assert!(
            spans
                .iter()
                .any(|s| s.link.as_deref() == Some("#moving-around"))
        );
        let Block::List { start: None, items } = &blocks[3] else {
            panic!("{:?}", blocks[3])
        };
        assert_eq!(items.len(), 2);
        assert!(matches!(&items[1][1], Block::List { start: Some(1), .. }));
        assert_eq!(blocks[4], Block::Code("plain code".into()));
        let Block::Try(lines) = &blocks[5] else {
            panic!("{:?}", blocks[5])
        };
        assert_eq!(lines.len(), 2, "blank lines are skipped");
        assert!(lines.iter().all(|l| l.node.is_some()));
        assert!(matches!(&blocks[6], Block::Quote(q) if q.len() == 1));
        let Block::Table { head, rows } = &blocks[7] else {
            panic!("{:?}", blocks[7])
        };
        assert_eq!((head.len(), rows.len()), (2, 1));
        assert!(rows[0][1][0].code);
        assert_eq!(blocks[8], Block::Rule);
        assert_eq!(try_lines(&blocks).len(), 2);
    }

    #[test]
    fn anchors_follow_github() {
        assert_eq!(anchor("Moving around"), "moving-around");
        assert_eq!(anchor("Slices & 2D views"), "slices--2d-views");
        assert_eq!(anchor("What's z = f(x, y)?"), "whats-z--fx-y");
    }
}
