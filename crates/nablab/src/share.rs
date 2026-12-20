//! Share links (REQ: UI-10, D-102): the whole graph, as saved, compressed into the part of the website's address
//! after `#` (`…/nablab/#g=<deflate, base64url>`). Nothing is uploaded: the link is the graph. The part after `#`
//! never reaches the web server, and the app reads it at start.

use miniz_oxide::deflate::compress_to_vec;
use miniz_oxide::inflate::decompress_to_vec_with_limit;

/// The website (links made by the desktop app open there).
pub const SITE: &str = "https://lukezimm.github.io/nablab/";
/// What starts a graph in the address.
const PREFIX: &str = "#g=";
/// Largest graph a link may unpack to (bytes of JSON): far above any real graph, well below harm.
const MAX_JSON: usize = 4 << 20;

/// A link to `json` (a saved graph) on `base` (the website's address, without `#…`).
pub fn link(base: &str, json: &str) -> String {
    let packed = compress_to_vec(json.as_bytes(), 9);
    format!("{base}{PREFIX}{}", base64url(&packed))
}

/// The saved graph in an address's `#…` part (with or without the `#`): `None` if it holds none, `Err` if it is
/// damaged (cut short when copied, say).
pub fn graph_in(fragment: &str) -> Option<Result<String, String>> {
    let data = fragment
        .strip_prefix('#')
        .unwrap_or(fragment)
        .strip_prefix(&PREFIX[1..])?;
    Some(unpack(data))
}

fn unpack(data: &str) -> Result<String, String> {
    const DAMAGED: &str = "the link is damaged (perhaps cut short when it was copied)";
    let packed = from_base64url(data).ok_or(DAMAGED)?;
    let json = decompress_to_vec_with_limit(&packed, MAX_JSON).map_err(|_| DAMAGED)?;
    String::from_utf8(json).map_err(|_| DAMAGED.to_owned())
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// URL-safe base64 without padding (RFC 4648 §5): safe anywhere in an address.
fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn from_base64url(text: &str) -> Option<Vec<u8>> {
    let text = text.trim().trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Where links point: this page on the web (so a test copy links to itself), the website in the desktop app.
pub fn base() -> String {
    #[cfg(target_arch = "wasm32")]
    if let Some(l) = web_sys::window().map(|w| w.location())
        && let (Ok(origin), Ok(path)) = (l.origin(), l.pathname())
    {
        return format!("{origin}{path}");
    }
    SITE.to_owned()
}

/// The graph in this page's address, if any (web), and takes it out of the address: from then on the page shows
/// your own changes, and reloading it shouldn't throw them away for the shared graph.
pub fn from_address() -> Option<Result<String, String>> {
    #[cfg(target_arch = "wasm32")]
    {
        let window = web_sys::window()?;
        let hash = window.location().hash().ok()?;
        let graph = graph_in(&hash)?;
        if let (Ok(history), Ok(path), Ok(search)) = (
            window.history(),
            window.location().pathname(),
            window.location().search(),
        ) {
            let _ = history.replace_state_with_url(
                &eframe::wasm_bindgen::JsValue::NULL,
                "",
                Some(&format!("{path}{search}")),
            );
        }
        Some(graph)
    }
    #[cfg(not(target_arch = "wasm32"))]
    None
}

/// Shares `url`: the phone's share sheet where there is one (on a touch screen), else the clipboard. Returns the
/// message to show.
pub fn share(ctx: &eframe::egui::Context, url: &str, touch: bool) -> String {
    #[cfg(target_arch = "wasm32")]
    if touch && share_sheet(url) {
        return "Sharing the link…".to_owned();
    }
    let _ = touch;
    ctx.copy_text(url.to_owned());
    "Link copied: paste it anywhere to share this graph".to_owned()
}

/// `navigator.share({ url })` where the browser has it (looked up at run time: web-sys only has it behind its
/// unstable flag). The returned promise is left alone: cancelling the sheet is fine.
#[cfg(target_arch = "wasm32")]
fn share_sheet(url: &str) -> bool {
    use eframe::wasm_bindgen::{JsCast, JsValue};
    let Some(navigator) = web_sys::window().map(|w| w.navigator()) else {
        return false;
    };
    let Ok(share) = js_sys::Reflect::get(&navigator, &JsValue::from_str("share")) else {
        return false;
    };
    let Some(share) = share.dyn_ref::<js_sys::Function>() else {
        return false;
    };
    let data = js_sys::Object::new();
    if js_sys::Reflect::set(&data, &"url".into(), &url.into()).is_err() {
        return false;
    }
    let _ = js_sys::Reflect::set(&data, &"title".into(), &"Nablab graph".into());
    share.call1(&navigator, &data).is_ok()
}

#[cfg(test)]
mod tests {
    // REQ: UI-10, D-102
    use super::*;

    #[test]
    fn base64url_round_trips_every_length() {
        for n in 0..64 {
            let bytes: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            let text = base64url(&bytes);
            assert!(
                text.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
            );
            assert_eq!(from_base64url(&text).unwrap(), bytes, "length {n}");
        }
        // Known value (RFC 4648 test vector, URL-safe, no padding).
        assert_eq!(base64url(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64url(b"fo"), "Zm8");
    }

    #[test]
    fn a_link_holds_the_graph_and_gives_it_back() {
        let json = r#"{"format":"nablab","version":1,"expressions":[{"text":"z = x^2 + y^2"}]}"#;
        let url = link(SITE, json);
        assert!(url.starts_with("https://lukezimm.github.io/nablab/#g="));
        let fragment = &url[url.find('#').unwrap()..];
        assert_eq!(graph_in(fragment).unwrap().unwrap(), json);
        assert_eq!(graph_in(&fragment[1..]).unwrap().unwrap(), json);
    }

    #[test]
    fn other_addresses_hold_no_graph_and_damaged_links_say_so() {
        assert!(graph_in("").is_none());
        assert!(graph_in("#guide").is_none());
        let url = link(SITE, &"z = sin(x) ".repeat(50));
        let cut = &url[url.find('#').unwrap()..url.len() - 10];
        assert!(graph_in(cut).unwrap().is_err());
        assert!(graph_in("#g=not*base64").unwrap().is_err());
    }

    #[test]
    fn links_to_the_examples_are_short() {
        // Every example as a link: compressed, a typical graph is a few hundred characters at most.
        for e in crate::examples::list() {
            let json = crate::examples::graph(&e.id).unwrap();
            let url = link(SITE, json);
            assert!(url.len() < 600, "{}: {} characters", e.id, url.len());
            assert_eq!(graph_in(&url[SITE.len()..]).unwrap().unwrap(), json);
        }
        // A graph saved from the app (camera, view box, display settings and all) with a few rows.
        let mut doc = crate::state::Document::default();
        for row in [
            "z = x^2 - y^2",
            "x^2 + y^2 + z^2 = 4",
            "(cos t, sin t, t/5)",
            "a = 2",
        ] {
            doc.push_row(row);
        }
        let json = crate::file::to_json(&doc, &crate::camera::Camera::default(), None);
        let url = link(SITE, &json);
        assert!(
            url.len() < 1000,
            "{} characters from {} of JSON",
            url.len(),
            json.len()
        );
        assert_eq!(graph_in(&url[SITE.len()..]).unwrap().unwrap(), json);
    }
}
