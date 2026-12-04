//! Writes the website's guide and examples pages (D-52, D-53) from the same files the app shows:
//! `cargo run -p nablab --example site -- <dir>` → `<dir>/guide.html`, `<dir>/examples.html`, `<dir>/examples/*.png`.
//! The Pages workflow runs it after the web build.

use std::fmt::Write as _;
use std::path::PathBuf;

use nablab::examples;
use nablab::ui::help::GUIDE;
use nablab::ui::markdown::anchor;
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, html};

const STYLE: &str = r#"
:root { --bg: #fafafa; --fg: #222; --weak: #666; --card: #fff; --line: #ddd; --accent: #c0392b; --code: #f0f0f0; }
@media (prefers-color-scheme: dark) {
  :root { --bg: #1b1b1b; --fg: #e6e6e6; --weak: #9a9a9a; --card: #242424; --line: #3a3a3a; --accent: #e57368; --code: #2c2c2c; }
}
* { box-sizing: border-box; }
body { margin: 0; background: var(--bg); color: var(--fg); font: 16px/1.6 system-ui, -apple-system, "Segoe UI", sans-serif; }
header { display: flex; gap: 18px; align-items: center; padding: 12px 20px; border-bottom: 1px solid var(--line); flex-wrap: wrap; }
header a { color: var(--fg); text-decoration: none; }
header .name { font-weight: 600; font-size: 19px; margin-right: auto; }
header a.open { background: var(--accent); color: #fff; padding: 6px 14px; border-radius: 6px; }
main { max-width: 860px; margin: 0 auto; padding: 8px 20px 60px; }
a { color: var(--accent); }
h1 { font-size: 30px; } h2 { margin-top: 2em; border-bottom: 1px solid var(--line); padding-bottom: 4px; }
code { background: var(--code); padding: 1px 5px; border-radius: 4px; font-size: 0.92em; }
pre { background: var(--code); padding: 10px 14px; border-radius: 6px; overflow-x: auto; }
pre code { background: none; padding: 0; }
pre.try { border-left: 4px solid var(--accent); }
blockquote { margin: 1em 0; padding: 6px 14px; background: var(--code); border-radius: 6px; }
table { border-collapse: collapse; margin: 1em 0; display: block; overflow-x: auto; }
th, td { border: 1px solid var(--line); padding: 5px 10px; text-align: left; vertical-align: top; }
.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 16px; }
.card { background: var(--card); border: 1px solid var(--line); border-radius: 8px; padding: 8px; color: var(--fg); text-decoration: none; }
.card:hover { border-color: var(--accent); }
.card img { width: 100%; border-radius: 4px; display: block; background: #fff; }
.card b { display: block; margin-top: 6px; }
.card span { color: var(--weak); font-size: 14px; line-height: 1.4; display: block; }
"#;

fn page(title: &str, body: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} · Nablab</title>
<style>{STYLE}</style>
</head>
<body>
<header>
  <a class="name" href="./">∇ Nablab</a>
  <a href="guide.html">Guide</a>
  <a href="examples.html">Examples</a>
  <a href="https://github.com/LukeZimm/nablab">Source</a>
  <a class="open" href="./">Open the app</a>
</header>
<main>
{body}
</main>
</body>
</html>
"#
    )
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The guide as HTML: headings get the same anchors as in the app; ` ```nablab ` blocks are marked as examples.
fn guide_html() -> String {
    let events: Vec<Event> = Parser::new_ext(
        GUIDE,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH,
    )
    .collect();
    let mut out = Vec::with_capacity(events.len());
    let mut i = 0;
    while i < events.len() {
        match &events[i] {
            Event::Start(Tag::Heading {
                level,
                classes,
                attrs,
                ..
            }) => {
                let mut text = String::new();
                for e in &events[i + 1..] {
                    match e {
                        Event::End(TagEnd::Heading(_)) => break,
                        Event::Text(t) | Event::Code(t) => text.push_str(t),
                        _ => {}
                    }
                }
                out.push(Event::Start(Tag::Heading {
                    level: *level,
                    id: Some(CowStr::from(anchor(&text))),
                    classes: classes.clone(),
                    attrs: attrs.clone(),
                }));
            }
            Event::Start(Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Fenced(info)))
                if info.trim() == "nablab" =>
            {
                let mut code = String::new();
                i += 1;
                while i < events.len() && !matches!(events[i], Event::End(TagEnd::CodeBlock)) {
                    if let Event::Text(t) = &events[i] {
                        code.push_str(t);
                    }
                    i += 1;
                }
                out.push(Event::Html(CowStr::from(format!(
                    "<pre class=\"try\" title=\"Type these into Nablab, or use Add to graph in the app's guide\"><code>{}</code></pre>\n",
                    escape(code.trim_end())
                ))));
            }
            e => out.push(e.clone()),
        }
        i += 1;
    }
    let mut body = String::new();
    html::push_html(&mut body, out.into_iter());
    page("Guide", &body)
}

fn examples_html() -> String {
    let list = examples::list();
    let mut body = String::from(
        "<h1>Examples</h1>\n<p>Click an example to open it in Nablab. In the app they're under <b>Help &gt; Examples</b>; \
         the <a href=\"guide.html\">guide</a> explains how each kind of graph works.</p>\n",
    );
    for category in examples::categories(&list) {
        let _ = writeln!(body, "<h2>{}</h2>\n<div class=\"grid\">", escape(category));
        for e in list.iter().filter(|e| e.category == category) {
            let img = if examples::thumbnail(&e.id).is_some() {
                format!(
                    "<img src=\"examples/{}.png\" alt=\"\" width=\"352\" height=\"264\" loading=\"lazy\">",
                    e.id
                )
            } else {
                String::new()
            };
            let _ = writeln!(
                body,
                "<a class=\"card\" href=\"./?example={}\">{img}<b>{}</b><span>{}</span></a>",
                e.id,
                escape(&e.title),
                escape(&e.about)
            );
        }
        body.push_str("</div>\n");
    }
    page("Examples", &body)
}

fn main() -> std::io::Result<()> {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "dist".into()));
    std::fs::create_dir_all(dir.join("examples"))?;
    std::fs::write(dir.join("guide.html"), guide_html())?;
    std::fs::write(dir.join("examples.html"), examples_html())?;
    for e in examples::list() {
        if let Some(png) = examples::thumbnail(&e.id) {
            std::fs::write(dir.join("examples").join(format!("{}.png", e.id)), png)?;
        }
    }
    println!(
        "wrote guide.html, examples.html and thumbnails to {}",
        dir.display()
    );
    Ok(())
}
