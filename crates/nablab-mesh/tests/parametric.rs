//! Parametric surfaces, polar forms and parametric curves (REQ: IN-3, IN-5, UI-8, T-1; M5).

#![allow(clippy::unwrap_used)]

use std::f64::consts::{PI, TAU};

use nablab_math::{Plot, classify, parse_statement};
use nablab_mesh::{
    CurveJob, CurveSettings, Domain, EmptyReason, Step, SurfaceJob, SurfaceMesh, SurfaceSettings,
    mesh_curve, mesh_explicit, mesh_parametric,
};

fn cube(h: f64) -> Domain {
    Domain::new([[-h, h]; 3])
}

fn plot(src: &str) -> Plot {
    classify(&parse_statement(src).unwrap()).unwrap()
}

/// Meshes a parametric surface row; unbounded parameter ranges are given by `fill`.
fn surface(src: &str, uv: Option<[[f64; 2]; 2]>, domain: Domain) -> SurfaceMesh {
    let Plot::ParametricSurface {
        params,
        comps,
        ranges,
    } = plot(src)
    else {
        panic!("{src}: not a parametric surface");
    };
    let uv = uv.unwrap_or_else(|| ranges.map(|(a, b)| [a.unwrap(), b.unwrap()]));
    mesh_parametric(
        &comps,
        [&params[0], &params[1]],
        uv,
        domain,
        SurfaceSettings::default(),
    )
    .unwrap()
}

fn curve(src: &str, range: [f64; 2], domain: Domain) -> SurfaceMesh {
    let Plot::ParametricCurve { param, comps, .. } = plot(src) else {
        panic!("{src}: not a curve");
    };
    mesh_curve(&comps, &param, range, domain, CurveSettings::default()).unwrap()
}

fn world_lines(m: &SurfaceMesh) -> Vec<[[f64; 3]; 2]> {
    let d = m.domain.unwrap();
    m.lines
        .iter()
        .map(|s| s.map(|p| std::array::from_fn(|k| d.denormalize(k, f64::from(p[k])))))
        .collect()
}

#[test]
fn spherical_rho_is_a_closed_sphere_with_normals_at_the_poles() {
    // REQ: IN-3, IN-5 — ρ = 1 meshed through its (θ, φ) parametrisation.
    let m = surface("rho = 1", None, cube(2.0));
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        assert!((r - 1.0).abs() < 1e-5);
        let n = m.normals[i].map(f64::from);
        let dot = (n[0] * p[0] + n[1] * p[1] + n[2] * p[2]) / r;
        assert!(dot.abs() > 0.99, "normal at {p:?} not radial: {dot}");
    }
    let area = m.area();
    assert!((area - 4.0 * PI).abs() / (4.0 * PI) < 0.01, "area {area}");

    let m = surface("rho = 1 + 0.2 sin(5 theta) sin(5 phi)", None, cube(2.0));
    assert!(!m.is_empty());
    assert!(
        m.triangle_count() > 2000,
        "bumpy sphere refines: {}",
        m.triangle_count()
    );
}

#[test]
fn cylindrical_forms() {
    // REQ: IN-3 — r = f(θ, z) and z = f(r, θ).
    let m = surface(
        "r = 1 + cos(theta)",
        Some([[0.0, TAU], [-2.0, 2.0]]),
        cube(2.0),
    );
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        let (r, th) = (p[0].hypot(p[1]), p[1].atan2(p[0]));
        // (θ is undefined where the surface passes through the axis.)
        assert!(r < 1e-6 || (r - (1.0 + th.cos())).abs() < 1e-4, "{p:?}");
    }
    let m = surface(
        "z = r cos(theta)",
        Some([[0.0, 2.0], [0.0, TAU]]),
        cube(3.0),
    );
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        assert!((p[2] - p[0]).abs() < 1e-4);
    }
    // A disc of radius 2 seen from above.
    let a = m.projected_area(0, 1);
    assert!((a - 4.0 * PI).abs() / (4.0 * PI) < 0.01, "{a}");
}

#[test]
fn torus_from_a_tuple() {
    // REQ: IN-5
    let src = "((2 + cos(v)) cos(u), (2 + cos(v)) sin(u), sin(v))";
    let m = surface(src, Some([[0.0, TAU], [0.0, TAU]]), cube(3.0));
    let exact = 4.0 * PI * PI * 2.0;
    assert!((m.area() - exact).abs() / exact < 0.01, "area {}", m.area());
    // Default tuple ranges are 0 ≤ u, v ≤ 1: a small patch.
    let patch = surface(src, None, cube(3.0));
    assert!(patch.area() < m.area() / 20.0);
}

#[test]
fn explicit_is_the_parametric_map_u_v_f() {
    // The explicit mesher is the parametric one with the map (a, b) ↦ (a, b, f): identical output.
    let Plot::Explicit { dep, expr } = plot("z = x y / 3") else {
        panic!()
    };
    let e = mesh_explicit(dep, &expr, cube(3.0), SurfaceSettings::default()).unwrap();
    let Plot::ParametricSurface { comps, .. } = plot("(u, v, u v / 3)") else {
        panic!()
    };
    let p = mesh_parametric(
        &comps,
        ["u", "v"],
        [[-3.0, 3.0], [-3.0, 3.0]],
        cube(3.0),
        SurfaceSettings::default(),
    )
    .unwrap();
    assert_eq!(e.positions, p.positions);
    assert_eq!(e.indices, p.indices);
}

#[test]
fn helix_is_accurate_and_clipped_to_the_box() {
    // REQ: IN-3, IN-6 — the helix leaves the box at z = 2 (t = 10).
    let m = curve("(cos(t), sin(t), t/5)", [0.0, 4.0 * PI], cube(2.0));
    let segs = world_lines(&m);
    let mut length = 0.0;
    for [a, b] in &segs {
        for p in [a, b] {
            assert!((p[0].hypot(p[1]) - 1.0).abs() < 2e-3, "{p:?} off the helix");
            assert!(p[2] <= 2.0 + 1e-4);
        }
        length += ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
    }
    let expected = (1.0f64 + 1.0 / 25.0).sqrt() * 10.0;
    assert!(
        (length - expected).abs() / expected < 0.005,
        "{length} vs {expected}"
    );
}

#[test]
fn curves_break_at_poles_and_domain_edges() {
    // REQ: UI-8, T-1
    let m = curve("(t, 1/t, 0)", [-2.0, 2.0], cube(3.0));
    assert!(!m.lines.is_empty());
    for [a, b] in world_lines(&m) {
        assert!(
            !(a[0] < -1e-9 && b[0] > 1e-9) && !(b[0] < -1e-9 && a[0] > 1e-9),
            "segment crosses the pole"
        );
        assert!(a[1].abs() <= 3.0 + 1e-4 && b[1].abs() <= 3.0 + 1e-4);
    }
    let m = curve("(t, sqrt(t), 0)", [-1.0, 1.0], cube(2.0));
    let xmin = world_lines(&m)
        .iter()
        .flat_map(|s| [s[0][0], s[1][0]])
        .fold(f64::INFINITY, f64::min);
    assert!(
        xmin.abs() < 1e-6,
        "curve starts where sqrt becomes defined: {xmin}"
    );

    let m = curve("(t + 10, 0, 0)", [0.0, 1.0], cube(2.0));
    assert_eq!(m.empty, Some(EmptyReason::OutsideView));
    let m = curve("(sqrt(-1 - t^2), t, 0)", [0.0, 1.0], cube(2.0));
    assert_eq!(m.empty, Some(EmptyReason::NoRealValues));
}

#[test]
fn incremental_steps_match_one_shot() {
    // REQ: D-07
    let Plot::ParametricCurve { param, comps, .. } = plot("(cos(3t), sin(2t), t/4)") else {
        panic!()
    };
    let one = mesh_curve(
        &comps,
        &param,
        [0.0, 6.0],
        cube(2.0),
        CurveSettings::default(),
    )
    .unwrap();
    let mut job = CurveJob::new(
        &comps,
        &param,
        [0.0, 6.0],
        cube(2.0),
        CurveSettings::default(),
    )
    .unwrap();
    let stepped = loop {
        if let Step::Done(m) = job.step(50) {
            break *m;
        }
    };
    assert_eq!(one.lines, stepped.lines);

    let Plot::ParametricSurface { comps, params, .. } = plot("(u cos(v), u sin(v), u)") else {
        panic!()
    };
    let uv = [[0.0, 2.0], [0.0, TAU]];
    let s = SurfaceSettings::default();
    let one = mesh_parametric(&comps, [&params[0], &params[1]], uv, cube(2.0), s).unwrap();
    let mut job =
        SurfaceJob::parametric(&comps, [&params[0], &params[1]], uv, cube(2.0), s).unwrap();
    let stepped = loop {
        if let Step::Done(m) = job.step(300) {
            break *m;
        }
    };
    assert_eq!(one.positions, stepped.positions);
    assert_eq!(one.indices, stepped.indices);
}

#[test]
fn restrictions_clip_curves() {
    // REQ: IN-1 (restrictions `{}`), M5 — the circle stops where t < 3 stops holding.
    let m = curve("(cos(t), sin(t), 0) {t < 3}", [0.0, 6.0], cube(2.0));
    let end = world_lines(&m)
        .iter()
        .flat_map(|s| [s[0], s[1]])
        .map(|p| p[1].atan2(p[0]).rem_euclid(TAU))
        .fold(0.0, f64::max);
    assert!((end - 3.0).abs() < 1e-6, "curve ends at t = 3: {end}");
}
