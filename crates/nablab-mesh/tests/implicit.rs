//! Implicit-surface meshing (REQ: IN-3, IN-4, IN-5, IN-8, UI-8, T-1; D-06; M4 exit criteria).

#![allow(clippy::unwrap_used)]

use nablab_math::{Plot, Tape, classify, parse_statement};
use nablab_mesh::{
    Domain, EmptyReason, ImplicitJob, ImplicitSettings, Step, SurfaceMesh, mesh_implicit,
};

fn cube(h: f64) -> Domain {
    Domain::new([[-h, h]; 3])
}

fn implicit(src: &str) -> nablab_math::Expr {
    match classify(&parse_statement(src).unwrap()).unwrap() {
        Plot::Implicit { f } => f,
        p => panic!("{src}: not implicit: {p:?}"),
    }
}

fn mesh_with(src: &str, domain: Domain, settings: ImplicitSettings) -> SurfaceMesh {
    mesh_implicit(&implicit(src), domain, settings).unwrap()
}

fn mesh(src: &str, domain: Domain) -> SurfaceMesh {
    mesh_with(src, domain, ImplicitSettings::default())
}

/// Area of the triangles whose centroid lies inside the view box (the mesh extends slightly past the box faces,
/// where the renderer clips it).
fn area_in_box(m: &SurfaceMesh, a: Option<(usize, usize)>) -> f64 {
    let d = m.domain.unwrap();
    m.world_triangles()
        .filter(|t| {
            (0..3).all(|k| {
                let c = (t[0][k] + t[1][k] + t[2][k]) / 3.0;
                (d.ranges[k][0]..=d.ranges[k][1]).contains(&c)
            })
        })
        .map(|t| {
            let u: [f64; 3] = std::array::from_fn(|k| t[1][k] - t[0][k]);
            let v: [f64; 3] = std::array::from_fn(|k| t[2][k] - t[0][k]);
            match a {
                Some((i, j)) => 0.5 * (u[i] * v[j] - u[j] * v[i]).abs(),
                None => {
                    let c = [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ];
                    0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
                }
            }
        })
        .sum()
}

/// Largest |F| over the vertices divided by |∇F| there: roughly the distance of the vertices from the surface.
fn max_vertex_distance(src: &str, m: &SurfaceMesh) -> f64 {
    let tape = Tape::compile(&implicit(src), &["x", "y", "z"]).unwrap();
    (0..m.positions.len())
        .map(|i| {
            let p = m.world_position(i);
            let d: nablab_math::Dual<3> = tape.eval(&[
                nablab_math::Dual::var(p[0], 0),
                nablab_math::Dual::var(p[1], 1),
                nablab_math::Dual::var(p[2], 2),
            ]);
            let g = (d.d.iter().map(|v| v * v).sum::<f64>()).sqrt();
            d.v.abs() / g.max(1e-12)
        })
        .fold(0.0, f64::max)
}

#[test]
fn sphere_is_closed_on_the_surface_with_the_right_area() {
    // REQ: IN-5 — sphere mesh closed, vertices on surface, area ≈ 4πr².
    let m = mesh("x^2 + y^2 + z^2 = 1", cube(2.0));
    assert!(m.triangle_count() > 1000, "{}", m.triangle_count());
    assert!(m.boundary_edges().is_empty(), "sphere must be watertight");
    assert_eq!(m.non_manifold_edges(), 0);
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        assert!((r - 1.0).abs() < 1e-4, "vertex off the sphere: r = {r}");
        // Normals are radial (either orientation).
        let n = m.normals[i].map(f64::from);
        let dot = (n[0] * p[0] + n[1] * p[1] + n[2] * p[2]) / r;
        assert!(dot.abs() > 0.999, "normal not radial: {dot}");
    }
    let area = m.area();
    let exact = 4.0 * std::f64::consts::PI;
    assert!(
        (area - exact).abs() / exact < 0.01,
        "area {area} vs {exact}"
    );
    assert!(m.empty.is_none());
}

#[test]
fn torus_and_variables_in_any_order() {
    // REQ: IN-4, IN-5
    let src = "(sqrt(x^2 + y^2) - 2)^2 + z^2 = 0.25";
    let m = mesh(src, cube(3.0));
    assert!(m.boundary_edges().is_empty(), "torus must be watertight");
    assert!(max_vertex_distance(src, &m) < 1e-4);
    let exact = 4.0 * std::f64::consts::PI.powi(2) * 2.0 * 0.5;
    assert!(
        (m.area() - exact).abs() / exact < 0.015,
        "area {}",
        m.area()
    );

    for src in [
        "x + y + z = 1",
        "sin(x) y = cos(z y)",
        "x y z = 1",
        "z^2 = x^2 + y^2",
    ] {
        let m = mesh(src, cube(4.0));
        assert!(!m.is_empty(), "{src} gave no mesh");
        let d = max_vertex_distance(src, &m);
        // Within 0.1 % of the box half-width (Newton may stop early near points where ∇F is small).
        assert!(d < 5e-3, "{src}: vertices up to {d} off the surface");
        assert_eq!(m.non_manifold_edges(), 0, "{src}");
    }
}

#[test]
fn plane_is_clipped_to_the_box() {
    // REQ: IN-6 — plane x + y + z = 1 clipped to [-2, 2]³.
    let m = mesh("x + y + z = 1", cube(2.0));
    // Past the box faces by at most the padding (the renderer clips exactly at the faces).
    let pad = 2.0 * nablab_mesh::implicit::PAD as f32 + 1e-6;
    for p in &m.positions {
        assert!(p.iter().all(|v| v.abs() <= 1.0 + pad));
    }
    // Projected onto xy, the cut is the part of the square [-2, 2]² where -2 ≤ 1 - x - y ≤ 2:
    // area 16 - ½·1² - ½·3².
    let projected = area_in_box(&m, Some((0, 1)));
    let expected = 16.0 - 0.5 * 1.0 - 0.5 * 9.0;
    assert!(
        (projected - expected).abs() / expected < 0.03,
        "{projected} vs {expected}"
    );
}

#[test]
fn missing_variable_is_extruded_cylinder() {
    // REQ: IN-8 — x² + y² = 1 is a cylinder along z through the whole box.
    let m = mesh("x^2 + y^2 = 1", cube(2.0));
    let zs: Vec<f64> = (0..m.positions.len())
        .map(|i| m.world_position(i)[2])
        .collect();
    let (lo, hi) = zs
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &z| {
            (a.min(z), b.max(z))
        });
    assert!(
        lo <= -2.0 && hi >= 2.0,
        "cylinder reaches the box faces: {lo}..{hi}"
    );
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - 1.0).abs() < 1e-4);
    }
    let exact = 2.0 * std::f64::consts::PI * 4.0;
    let area = area_in_box(&m, None);
    assert!((area - exact).abs() / exact < 0.01, "area {area}");
}

#[test]
fn cylindrical_and_spherical_coordinates() {
    // REQ: IN-3 — r and ρ, θ, φ are rewritten to Cartesian (D-03) and mesh like any implicit surface.
    let m = mesh("r = 2", cube(3.0));
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - 2.0).abs() < 1e-4);
    }
    let m = mesh("rho^2 = 2 r^2", cube(2.0)); // a double cone z² = x² + y²
    assert!(!m.is_empty());
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
        assert!((p[2].abs() - r).abs() < 0.02, "{p:?} not on the cone");
    }
    // θ = 1 is a half-plane; the branch cut of θ at ±π must not become a wall.
    let m = mesh("theta = 1", cube(2.0));
    assert!(!m.is_empty());
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        if p[0].hypot(p[1]) > 0.05 {
            assert!(
                (p[1].atan2(p[0]) - 1.0).abs() < 1e-3,
                "{p:?} off the half-plane"
            );
        }
    }
}

#[test]
fn impossible_and_invisible_equations_are_empty_with_reason() {
    // REQ: T-1 — impossible to plot ⇒ no mesh + diagnostic.
    let m = mesh("x^2 + y^2 + z^2 = -1", cube(2.0));
    assert!(m.is_empty());
    assert_eq!(m.empty, Some(EmptyReason::NoSolutions));
    let m = mesh("(x - 10)^2 + y^2 + z^2 = 1", cube(2.0));
    assert_eq!(m.empty, Some(EmptyReason::OutsideView));
    let m = mesh("x^2 + y^2 = 0", cube(2.0)); // the z axis: a line, not a surface
    assert_eq!(m.empty, Some(EmptyReason::NoSurface));
}

#[test]
fn poles_and_jumps_do_not_become_walls() {
    // REQ: UI-8 — sign changes across a pole (1/x) or a jump (floor) are not roots.
    let m = mesh("1/(x - 0.3) = y + z^3", cube(2.0));
    assert!(!m.is_empty());
    for t in m.world_triangles() {
        let lo = t.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let hi = t.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
        assert!(
            !(lo < 0.3 && hi > 0.3),
            "triangle spans the pole x = 0.3: {t:?}"
        );
    }
    assert!(m.stats.discontinuities > 0);
    let src = "floor(x) + 0.5 = y + z";
    let m = mesh(src, cube(2.0));
    assert!(max_vertex_distance(src, &m) < 1e-3, "no vertex on a jump");
}

#[test]
fn incremental_steps_match_one_shot() {
    // REQ: D-07
    let f = implicit("x^2 + y^2/4 + z^2 = 1");
    let one = mesh_implicit(&f, cube(2.0), ImplicitSettings::default()).unwrap();
    let mut job = ImplicitJob::new(&f, cube(2.0), ImplicitSettings::default()).unwrap();
    let mut steps = 0;
    let stepped = loop {
        steps += 1;
        if let Step::Done(m) = job.step(500) {
            break *m;
        }
    };
    assert!(steps > 10);
    assert_eq!(one.positions, stepped.positions);
    assert_eq!(one.indices, stepped.indices);
}

#[test]
fn budget_caps_the_cell_count() {
    // REQ: UI-8 — pathological input stops at the budget instead of running away.
    let settings = ImplicitSettings {
        max_cells: 5_000,
        ..ImplicitSettings::default()
    };
    let m = mesh_with("sin(5 x y z) = 0.1", cube(4.0), settings);
    assert!(m.stats.budget_hit);
    assert!(m.stats.leaves <= 5_000);
}

#[test]
fn mesh_lines_are_contours_on_the_mesh() {
    // REQ: D-34 — mesh lines on implicit surfaces: constant-x/y/z contours at the spacing.
    let settings = ImplicitSettings {
        line_spacing: [0.5; 3],
        ..ImplicitSettings::default()
    };
    let m = mesh_with("x^2 + y^2 + z^2 = 1", cube(2.0), settings);
    assert!(m.lines.len() > 100);
    let d = m.domain.unwrap();
    for seg in &m.lines {
        let w =
            seg.map(|p| std::array::from_fn::<f64, 3, _>(|k| d.denormalize(k, f64::from(p[k]))));
        for p in w {
            let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            assert!((r - 1.0).abs() < 0.01, "line point off the sphere: {r}");
        }
        // Each segment lies in one plane axis = m·0.5.
        let on_plane = (0..3).any(|k| {
            let c = w[0][k] / 0.5;
            (c - c.round()).abs() < 1e-4 && (w[1][k] - w[0][k]).abs() < 1e-4
        });
        assert!(on_plane, "{w:?}");
    }
}
