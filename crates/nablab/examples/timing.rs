//! Meshing time per expression against the §10.3 budget ("fully refined typical surface < 500 ms native").
//! Run with `cargo run --release -p nablab --example timing`.

use std::time::Instant;

use nablab::jobs::MeshJobs;
use nablab::scene;
use nablab::state::Document;

const CASES: &[&str] = &[
    "z = x^2 - y^2",
    "z = sin(x) cos(y)",
    "z = tan(x y / 10)",
    "z = sqrt(25 - x^2 - y^2)",
    "x^2 + y^2 + z^2 = 25",
    "(sqrt(x^2 + y^2) - 5)^2 + z^2 = 4",
    "sin(x) y = cos(z y)",
    "x^2 + y^2 = 16",
    "ρ = 5 + sin(5θ) sin(5φ)",
    "((5 + 2cos v) cos u, (5 + 2cos v) sin u, 2 sin v)",
    "(5 cos(t), 5 sin(t), t/3)",
    "z = d/dx (x^3 y - x y^3)/100",
    "z = int_0^x sin(t y / 5) dt",
];

fn main() {
    println!(
        "{:<46} {:>9} {:>9} {:>8}",
        "expression", "ms", "vertices", "budget"
    );
    for text in CASES {
        let mut doc = Document::default();
        doc.rows[0].text = (*text).to_owned();
        if let Some(r) = doc.rows[0].analysis().error() {
            println!("{text:<46} error: {r}");
            continue;
        }
        let mut jobs = MeshJobs::default();
        let start = Instant::now();
        let wanted = scene::wanted(&mut doc);
        jobs.update(&wanted, &|| {});
        jobs.wait_all(&|| {});
        let ms = start.elapsed().as_secs_f64() * 1e3;
        let (verts, hit) = jobs.ready(doc.rows[0].id).map_or((0, false), |r| {
            (r.mesh.positions.len(), r.mesh.stats.budget_hit)
        });
        println!(
            "{text:<46} {ms:>9.1} {verts:>9} {:>8}",
            if hit { "hit" } else { "" }
        );
    }
}
