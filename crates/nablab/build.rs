//! Bundles the example graphs (D-52, D-53): every `docs/examples/<id>.json` (except the `examples.json` manifest)
//! and its thumbnail `docs/examples/thumbs/<id>.png` become `EXAMPLE_FILES` in `$OUT_DIR/examples_gen.rs`, so adding
//! an example takes no code: drop in the files and list it in the manifest.

use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut ids: Vec<String> = std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .filter(|s| s != "examples")
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    let mut out = String::from(
        "/// Example graphs: (id, graph JSON, thumbnail PNG or empty).\n\
         pub static EXAMPLE_FILES: &[(&str, &str, &[u8])] = &[\n",
    );
    for id in &ids {
        let json = dir.join(format!("{id}.json"));
        let thumb = dir.join("thumbs").join(format!("{id}.png"));
        let thumb = if thumb.exists() {
            format!("include_bytes!({:?})", thumb.display().to_string())
        } else {
            "&[]".to_owned()
        };
        let _ = writeln!(
            out,
            "    ({id:?}, include_str!({:?}), {thumb}),",
            json.display().to_string()
        );
    }
    out.push_str("];\n");
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap_or_default()).join("examples_gen.rs");
    if let Err(e) = std::fs::write(&dest, out) {
        panic!("can't write {}: {e}", dest.display());
    }
}
