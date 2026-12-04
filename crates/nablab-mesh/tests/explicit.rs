//! Explicit-surface meshing (REQ: IN-3, IN-8, UI-8, T-1; M3 exit criteria).

#![allow(clippy::unwrap_used)]

use nablab_math::{Axis, Plot, Tape, classify, parse_statement};
use nablab_mesh::{
    Domain, EmptyReason, ExplicitJob, ExplicitSettings, Step, SurfaceMesh, mesh_explicit,
};

fn cube(h: f64) -> Domain {
    Domain::new([[-h, h]; 3])
}

fn explicit(src: &str) -> (Axis, nablab_math::Expr) {
    match classify(&parse_statement(src).unwrap()).unwrap() {
        Plot::Explicit { dep, expr } => (dep, expr),
        p => panic!("{src}: not explicit: {p:?}"),
    }
}

fn mesh(src: &str, domain: Domain) -> SurfaceMesh {
    let (dep, expr) = explicit(src);
    mesh_explicit(dep, &expr, domain, ExplicitSettings::default()).unwrap()
}

/// Max |f(p) − mesh(p)| sampled at triangle centroids and edge midpoints, in normalised units of the dependent axis.
fn max_vertical_error(src: &str, m: &SurfaceMesh, domain: Domain) -> f64 {
    let (dep, expr) = explicit(src);
    let [a, b] = dep.others();
    let d = dep as usize;
    let (ia, ib) = (a as usize, b as usize);
    let tape = Tape::compile(&expr, &[a.name(), b.name()]).unwrap();
    let mut worst: f64 = 0.0;
    for t in m.world_triangles() {
        for w in [
            [1.0 / 3.0; 3],
            [0.5, 0.5, 0.0],
            [0.0, 0.5, 0.5],
            [0.5, 0.0, 0.5],
        ] {
            let p: [f64; 3] =
                std::array::from_fn(|k| w[0] * t[0][k] + w[1] * t[1][k] + w[2] * t[2][k]);
            let f: f64 = tape.eval(&[p[ia], p[ib]]);
            if f.is_finite() && (domain.ranges[d][0]..=domain.ranges[d][1]).contains(&f) {
                worst = worst.max((f - p[d]).abs() / domain.half(d));
            }
        }
    }
    worst
}

/// Boundary edges not lying on the outer rectangle of the domain (cracks would show up here).
fn interior_boundary_edges(m: &SurfaceMesh, dep: Axis) -> usize {
    let [a, b] = dep.others();
    let (ia, ib) = (a as usize, b as usize);
    let on_rect = |p: [f32; 3]| {
        let e = 1e-5;
        (p[ia].abs() - 1.0).abs() < e || (p[ib].abs() - 1.0).abs() < e
    };
    m.boundary_edges()
        .into_iter()
        .filter(|[u, v]| !(on_rect(m.positions[*u as usize]) && on_rect(m.positions[*v as usize])))
        .count()
}

#[test]
fn saddle_is_accurate_and_crack_free() {
    // M3 exit: z = x² − y²
    let d = Domain::new([[-3.0, 3.0], [-3.0, 3.0], [-10.0, 10.0]]);
    let m = mesh("z = x^2 - y^2", d);
    assert!(m.triangle_count() > 1000, "{}", m.triangle_count());
    assert_eq!(
        interior_boundary_edges(&m, Axis::Z),
        0,
        "cracks in the mesh"
    );
    let err = max_vertical_error("z = x^2 - y^2", &m, d);
    assert!(err < 0.01, "error {err}");
    // vertices lie exactly on the surface
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        assert!(
            (p[2] - (p[0] * p[0] - p[1] * p[1])).abs() < 1e-4 * (1.0 + p[2].abs()),
            "{p:?}"
        );
    }
    // covers the whole square
    assert!((m.projected_area(0, 1) - 36.0).abs() < 0.05);
    assert_eq!(m.normals.len(), m.positions.len());
}

#[test]
fn refinement_adapts_to_curvature() {
    // REQ: UI-8 — a plane needs only the base grid; a bumpy surface gets more cells.
    let flat = mesh("z = (x + y) / 4", cube(10.0));
    let bumpy = mesh("z = 5 sin(x) cos(y)", cube(10.0));
    assert_eq!(flat.stats.leaves, 32 * 32);
    assert!(
        bumpy.stats.leaves > 4 * flat.stats.leaves,
        "{}",
        bumpy.stats.leaves
    );
    assert!(max_vertical_error("z = 5 sin(x) cos(y)", &bumpy, cube(10.0)) < 0.01);
}

#[test]
fn tan_has_no_walls_across_asymptotes() {
    // M3 exit: z = tan x — no triangle spans x = π/2 + kπ.
    let d = cube(5.0);
    let (dep, expr) = explicit("z = tan(x)");
    let s = ExplicitSettings {
        line_spacing: [1.0, 1.0],
        ..ExplicitSettings::default()
    };
    let m = mesh_explicit(dep, &expr, d, s).unwrap();
    assert!(m.triangle_count() > 100);
    let half_pi = std::f64::consts::FRAC_PI_2;
    for t in m.world_triangles() {
        let lo = t.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let hi = t.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        for k in -3..=3 {
            let a = half_pi + k as f64 * std::f64::consts::PI;
            assert!(
                !(lo < a && a < hi),
                "triangle spans asymptote at {a}: {t:?}"
            );
        }
        // and no near-vertical triangle connects +big to −big
        let zlo = t.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let zhi = t.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
        assert!(!(zlo < -5.0 && zhi > 5.0), "wall: {t:?}");
    }
    assert!(m.stats.discontinuities > 0);
    assert!(
        !m.stats.budget_hit,
        "anisotropic refinement keeps tan x within budget"
    );
    for seg in &m.lines {
        assert!(
            seg.iter().all(|p| p[2].abs() <= 1.0201),
            "mesh lines are clipped to the box"
        );
    }
    // all branches present: some triangles in each strip between asymptotes
    for k in -2..=1 {
        let (a, b) = (
            half_pi + k as f64 * std::f64::consts::PI,
            half_pi + (k + 1) as f64 * std::f64::consts::PI,
        );
        assert!(
            m.world_triangles()
                .any(|t| t.iter().all(|p| p[0] > a && p[0] < b)),
            "strip {k} empty"
        );
    }
}

#[test]
fn jumps_are_not_bridged() {
    let m = mesh("z = floor(x)", cube(3.0));
    for t in m.world_triangles() {
        let zlo = t.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let zhi = t.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
        assert!(zhi - zlo < 0.5, "triangle bridges a step: {t:?}");
    }
    let m = mesh("z = 1/x", cube(3.0));
    for t in m.world_triangles() {
        let lo = t.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let hi = t.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        assert!(!(lo < -1e-9 && hi > 1e-9), "triangle spans x = 0: {t:?}");
    }
}

#[test]
fn hemisphere_has_smooth_rim() {
    // M3 exit: hemisphere z = sqrt(1 − x² − y²): projected area π, rim on the unit circle.
    let d = Domain::new([[-1.5, 1.5], [-1.5, 1.5], [-1.5, 1.5]]);
    let m = mesh("z = sqrt(1 - x^2 - y^2)", d);
    let area = m.projected_area(0, 1);
    assert!(
        (area - std::f64::consts::PI).abs() < 0.01 * std::f64::consts::PI,
        "area {area}"
    );
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
        assert!(r <= 1.0 + 1e-6 && p[2] >= -1e-6, "{p:?}");
    }
    // Boundary vertices sit on the rim.
    let mut rim = 0;
    for [u, v] in m.boundary_edges() {
        for w in [u, v] {
            let p = m.world_position(w as usize);
            let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
            assert!((r - 1.0).abs() < 1e-3, "boundary vertex off the rim: {p:?}");
            rim += 1;
        }
    }
    assert!(rim > 100);
    assert_eq!(
        interior_boundary_edges(&m, Axis::Z),
        m.boundary_edges().len(),
        "only the rim is open"
    );
}

#[test]
fn impossible_and_invisible_surfaces_are_empty_with_reason() {
    // REQ: T-1 negative cases
    let m = mesh("z = sqrt(-1 - x^2)", cube(10.0));
    assert!(m.is_empty());
    assert_eq!(m.empty, Some(EmptyReason::NoRealValues));
    let m = mesh("z = x + 1000", cube(10.0));
    assert!(m.is_empty());
    assert_eq!(m.empty, Some(EmptyReason::OutsideView));
    // Cells above the box are skipped, not refined.
    let m = mesh("z = x^2 + y^2", cube(10.0));
    assert!(m.projected_area(0, 1) < 400.0);
    assert!(m.projected_area(0, 1) > std::f64::consts::PI * 10.0 * 0.9);
}

#[test]
fn other_dependent_axes_and_extrusion() {
    // REQ: IN-8 — y = x² is extruded along z.
    let d = cube(4.0);
    let m = mesh("y = x^2", d);
    assert!(!m.is_empty());
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        assert!((p[1] - p[0] * p[0]).abs() < 1e-4 * (1.0 + p[1].abs()));
    }
    let zs: Vec<f64> = (0..m.positions.len())
        .map(|i| m.world_position(i)[2])
        .collect();
    assert!(
        zs.iter().any(|z| *z < -3.9) && zs.iter().any(|z| *z > 3.9),
        "spans all of z"
    );
    let m = mesh("x = sin(y z)", d);
    assert!(!m.is_empty());
    assert_eq!(interior_boundary_edges(&m, Axis::X), 0);
}

#[test]
fn incremental_steps_match_one_shot() {
    // REQ: D-07 — time-sliced meshing gives the same result.
    let (dep, expr) = explicit("z = sin(x y) / 2");
    let s = ExplicitSettings {
        line_spacing: [1.0, 1.0],
        ..ExplicitSettings::default()
    };
    let one = mesh_explicit(dep, &expr, cube(4.0), s).unwrap();
    let mut job = ExplicitJob::new(dep, &expr, cube(4.0), s).unwrap();
    let mut steps = 0;
    let sliced = loop {
        steps += 1;
        if let Step::Done(m) = job.step(500) {
            break *m;
        }
    };
    assert!(steps > 10, "{steps}");
    assert_eq!(one.positions, sliced.positions);
    assert_eq!(one.indices, sliced.indices);
    assert_eq!(one.lines, sliced.lines);
}

#[test]
fn mesh_lines_lie_on_the_surface_at_the_spacing() {
    let (dep, expr) = explicit("z = x^2 / 4 - y");
    let d = cube(5.0);
    let s = ExplicitSettings {
        line_spacing: [1.0, 2.0],
        ..ExplicitSettings::default()
    };
    let m = mesh_explicit(dep, &expr, d, s).unwrap();
    assert!(!m.lines.is_empty());
    let mut xs = std::collections::BTreeSet::new();
    let mut ys = std::collections::BTreeSet::new();
    for seg in &m.lines {
        for p in seg {
            let w: [f64; 3] = std::array::from_fn(|k| d.denormalize(k, f64::from(p[k])));
            // On the surface up to the chord error of the (short) segments; clipped ends lie on the chord.
            assert!((w[2] - (w[0] * w[0] / 4.0 - w[1])).abs() < 0.01, "{w:?}");
            assert!(p[2].abs() <= 1.0201, "line not clipped to the box: {w:?}");
        }
        let a: [f64; 3] = std::array::from_fn(|k| d.denormalize(k, f64::from(seg[0][k])));
        let b: [f64; 3] = std::array::from_fn(|k| d.denormalize(k, f64::from(seg[1][k])));
        if (a[0] - b[0]).abs() < 1e-6 {
            xs.insert((a[0] * 1000.0).round() as i64);
        }
        if (a[1] - b[1]).abs() < 1e-6 {
            ys.insert((a[1] * 1000.0).round() as i64);
        }
    }
    assert_eq!(xs.len(), 11, "x = -5..5 step 1: {xs:?}");
    assert_eq!(ys.len(), 5, "y = -4..4 step 2: {ys:?}");
    // none without spacing
    let m = mesh_explicit(dep, &expr, d, ExplicitSettings::default()).unwrap();
    assert!(m.lines.is_empty());
}

#[test]
fn budget_caps_the_cell_count() {
    let (dep, expr) = explicit("z = sin(10 x) sin(10 y)");
    let s = ExplicitSettings {
        max_cells: 3000,
        ..ExplicitSettings::default()
    };
    let m = mesh_explicit(dep, &expr, cube(10.0), s).unwrap();
    assert!(m.stats.budget_hit);
    assert!(m.stats.leaves <= 3000 + 4 * 1024, "{}", m.stats.leaves);
}
