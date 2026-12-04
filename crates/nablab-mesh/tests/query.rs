//! Geometric queries (REQ: UI-2, UI-4; overview §7, §9 "Queries").

#![allow(clippy::unwrap_used)]

use nablab_math::{Plot, Tape, classify, parse_statement};
use nablab_mesh::{
    Bvh, Domain, ImplicitSettings, SurfaceSettings, line_roots, mesh_implicit, mesh_parametric,
};

fn cube(h: f64) -> Domain {
    Domain::new([[-h, h]; 3])
}

fn implicit_tape(src: &str) -> (nablab_math::Expr, Tape) {
    let Plot::Implicit { f } = classify(&parse_statement(src).unwrap()).unwrap() else {
        panic!("{src}: not implicit")
    };
    let t = Tape::compile(&f, &["x", "y", "z"]).unwrap();
    (f, t)
}

#[test]
fn ray_pick_hits_the_sphere_where_expected() {
    // REQ: UI-2 — a ray down the z axis hits the unit sphere at (0, 0, 1); refined on the true F it is exact.
    let (f, tape) = implicit_tape("x^2 + y^2 + z^2 = 1");
    let d = cube(2.0);
    let m = mesh_implicit(&f, d, ImplicitSettings::default()).unwrap();
    let bvh = Bvh::build(&m);
    // Ray in the mesh frame: world / 2.
    let o = [0.1 / 2.0, 0.2 / 2.0, 1.0];
    let dir = [0.0, 0.0, -1.0];
    let h = bvh.ray(&m, o, dir).unwrap();
    let hit_world_z = d.denormalize(2, o[2] + dir[2] * h.t);
    let exact = (1.0f64 - 0.01 - 0.04).sqrt();
    assert!(
        (hit_world_z - exact).abs() < 5e-3,
        "mesh hit {hit_world_z} vs {exact}"
    );
    // Refine along the ray (world coordinates) near the mesh hit.
    let p = [0.1, 0.2, 2.0];
    let roots = line_roots(
        &tape,
        p,
        [0.0, 0.0, -1.0],
        [2.0 - hit_world_z - 0.05, 2.0 - hit_world_z + 0.05],
    );
    assert_eq!(roots.len(), 1);
    assert!((2.0 - roots[0] - exact).abs() < 1e-12);
    // A ray that misses.
    assert!(bvh.ray(&m, [0.9, 0.9, 1.0], dir).is_none());
    // Nearest of several: from below, the first hit is the bottom of the sphere.
    let h = bvh.ray(&m, [0.0, 0.0, -1.0], [0.0, 0.0, 1.0]).unwrap();
    assert!(d.denormalize(2, -1.0 + h.t) < -0.99);
}

#[test]
fn line_meets_sphere_at_the_poles() {
    // REQ: UI-4 — sphere ∩ (x = 0, y = 0) ⇒ z = ±1.
    let (_, tape) = implicit_tape("x^2 + y^2 + z^2 = 1");
    let r = line_roots(&tape, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [-10.0, 10.0]);
    assert_eq!(r.len(), 2);
    assert!((r[0] + 1.0).abs() < 1e-12 && (r[1] - 1.0).abs() < 1e-12);
    // Tangent line touches once (no sign change).
    let r = line_roots(&tape, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [-10.0, 10.0]);
    assert_eq!(r.len(), 1, "{r:?}");
    assert!(r[0].abs() < 1e-3);
    // A miss.
    assert!(line_roots(&tape, [2.0, 0.0, 0.0], [0.0, 0.0, 1.0], [-10.0, 10.0]).is_empty());
}

#[test]
fn line_roots_find_many_and_skip_poles() {
    let (_, tape) = implicit_tape("sin(x) = z + y");
    // Along the x axis: sin x = 0 at multiples of π in [-10, 10]: 7 roots.
    let r = line_roots(&tape, [0.0; 3], [1.0, 0.0, 0.0], [-10.0, 10.0]);
    assert_eq!(r.len(), 7, "{r:?}");
    for (k, root) in r.iter().enumerate() {
        assert!((root - (k as f64 - 3.0) * std::f64::consts::PI).abs() < 1e-10);
    }
    // 1/x = y + z: along y = z = 0 there is no root, only a pole at 0.
    let (_, tape) = implicit_tape("1/x = y + z^3");
    assert!(line_roots(&tape, [0.0; 3], [1.0, 0.0, 0.0], [-3.0, 3.0]).is_empty());
}

#[test]
fn bvh_line_finds_every_crossing_of_a_parametric_sphere() {
    // REQ: UI-4 — for (u,v) surfaces the line is intersected with the mesh, then refined in (u, v).
    let Plot::ParametricSurface {
        params,
        comps,
        ranges,
    } = classify(&parse_statement("rho = 1").unwrap()).unwrap()
    else {
        panic!()
    };
    let uv = ranges.map(|(a, b)| [a.unwrap(), b.unwrap()]);
    let m = mesh_parametric(
        &comps,
        [&params[0], &params[1]],
        uv,
        cube(2.0),
        SurfaceSettings::default(),
    )
    .unwrap();
    assert_eq!(m.uv.len(), m.positions.len());
    let bvh = Bvh::build(&m);
    let hits = bvh.line(&m, [0.1, 0.05, 0.0], [0.0, 0.0, 1.0]);
    // Two crossings (a hit exactly on a shared edge may be reported by both triangles: dedupe by t).
    let mut ts: Vec<f64> = hits.iter().map(|h| h.t).collect();
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    assert_eq!(ts.len(), 2, "{ts:?}");
    let expect = (1.0f64 - 0.04 - 0.01).sqrt() / 2.0;
    assert!(
        (ts[0] + expect).abs() < 3e-3 && (ts[1] - expect).abs() < 3e-3,
        "{ts:?}"
    );
}
