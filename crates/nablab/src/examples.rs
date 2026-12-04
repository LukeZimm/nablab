//! Example graphs (D-52, D-53): ordinary graph files in `docs/examples/`, listed with a title, category and a short
//! description in `docs/examples/examples.json`, with thumbnails in `docs/examples/thumbs/`. `build.rs` bundles
//! the files; nothing about the examples is written in code.

use eframe::egui::{Color32, ColorImage};
use serde::Deserialize;

include!(concat!(env!("OUT_DIR"), "/examples_gen.rs"));

const MANIFEST: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/examples/examples.json"
));

/// One entry of the manifest.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Example {
    /// File name without `.json` (also used in `?example=<id>` links).
    pub id: String,
    pub title: String,
    pub category: String,
    /// One or two sentences for beginners.
    pub about: String,
}

/// The examples in manifest order (entries without a graph file are left out).
pub fn list() -> Vec<Example> {
    match serde_json::from_str::<Vec<Example>>(MANIFEST) {
        Ok(v) => v.into_iter().filter(|e| graph(&e.id).is_some()).collect(),
        Err(e) => {
            log::error!("docs/examples/examples.json: {e}");
            Vec::new()
        }
    }
}

/// Categories in the order they first appear.
pub fn categories(list: &[Example]) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for e in list {
        if !out.contains(&e.category.as_str()) {
            out.push(&e.category);
        }
    }
    out
}

/// An example's graph file (JSON).
pub fn graph(id: &str) -> Option<&'static str> {
    EXAMPLE_FILES
        .iter()
        .find(|(i, _, _)| *i == id)
        .map(|(_, json, _)| *json)
}

/// An example's thumbnail (PNG), if it has one.
pub fn thumbnail(id: &str) -> Option<&'static [u8]> {
    EXAMPLE_FILES
        .iter()
        .find(|(i, _, png)| *i == id && !png.is_empty())
        .map(|(_, _, png)| *png)
}

/// Decodes an 8-bit RGB(A) PNG.
pub fn decode_png(bytes: &[u8]) -> Option<ColorImage> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let pixels = match info.color_type {
        png::ColorType::Rgba => buf[..w * h * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
            .collect(),
        png::ColorType::Rgb => buf[..w * h * 3]
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| Color32::from_rgb(p[0], p[1], p[2]))
            .collect(),
        _ => return None,
    };
    Some(ColorImage::new([w, h], pixels))
}

/// The example named in the page's address (`?example=<id>`), on the web.
#[cfg(target_arch = "wasm32")]
pub fn from_address() -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    search
        .trim_start_matches('?')
        .split('&')
        .find_map(|kv| kv.strip_prefix("example="))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    // REQ: D-52, D-53 (every example opens cleanly), UI-9 (they are ordinary graph files)
    use super::*;
    use crate::file::from_json;

    #[test]
    fn every_example_is_listed_loads_and_has_no_errors() {
        let list = list();
        assert!(list.len() >= 12, "{} examples", list.len());
        // Every file is in the manifest and vice versa.
        for (id, _, _) in EXAMPLE_FILES {
            assert!(
                list.iter().any(|e| e.id == *id),
                "{id} not in examples.json"
            );
        }
        let manifest: Vec<Example> = serde_json::from_str(MANIFEST).unwrap();
        assert_eq!(
            manifest.len(),
            list.len(),
            "manifest entries without a file"
        );
        for e in &list {
            assert!(!e.title.is_empty() && !e.about.is_empty(), "{e:?}");
            let (mut doc, _, _) =
                from_json(graph(&e.id).unwrap()).unwrap_or_else(|err| panic!("{}: {err}", e.id));
            for row in &mut doc.rows {
                let text = row.text.clone();
                let error = row.analysis().error();
                assert!(error.is_none(), "{}: {text:?} → {error:?}", e.id);
            }
        }
        assert!(categories(&list).len() >= 4);
    }

    #[test]
    fn thumbnails_decode() {
        for e in list() {
            if let Some(png) = thumbnail(&e.id) {
                let img = decode_png(png).unwrap_or_else(|| panic!("{}: bad PNG", e.id));
                assert!(img.width() > 50 && img.height() > 50);
            }
        }
        // A tiny RGB image decodes too.
        let rgb = ColorImage::filled([3, 2], Color32::RED);
        let png = crate::export::encode_png(&rgb).unwrap();
        assert_eq!(decode_png(&png).unwrap().pixels()[5], Color32::RED);
    }
}
