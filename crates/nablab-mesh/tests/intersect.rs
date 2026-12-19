//! Intersections between plots (REQ: D-71, D-72): known curves and points for every pairing of surface forms.

#![allow(clippy::unwrap_used)]

use nablab_math::{Axis, Expr, parse_expr};
use nablab_mesh::intersect::{
    Curve, Param, Seg3, Surface, curve_curve, curve_surface, surface_surface,
};
use nablab_mesh::{
    Domain, ImplicitSettings, SliceSettings, SurfaceSettings, mesh_implicit, mesh_parametric,
};

const R: f64 = 3.0;
const BOX: [[f64; 2]; 3] = [[-R, R]; 3];

fn e(s: &str) -> Expr {
    parse_expr(s).unwrap()
}

/// `dep = expr` as a level function and a parametrisation over the box.
fn explicit(dep: Axis, expr: &str) -> (Expr, Param) {
    let f = e(expr);
    let [a, b] = dep.others();
    let mut comps = [Expr::var("x"), Expr::var("y"), Expr::var("z")];
    comps[dep as usize] = f.clone();
    let level = Expr::sub(Expr::var(dep.name()), f);
    let param = Param {
        names: [a.name().into(), b.name().into()],
        comps,
        rect: [BOX[a as usize], BOX[b as usize]],
    };
    (level, param)
}

/// The unit sphere's usual parametrisation.
fn sphere_param() -> Param {
    Param {
        names: ["u".into(), "v".into()],
        comps: [e("cos(u) sin(v)"), e("sin(u) sin(v)"), e("cos(v)")],
        rect: [[0.0, std::f64::consts::TAU], [0.0, std::f64::consts::PI]],
    }
}

fn points(segs: &[Seg3]) -> impl Iterator<Item = [f64; 3]> + '_ {
    segs.iter().flat_map(|s| s.iter().copied())
}

/// Total length of the curve.
fn length(segs: &[Seg3]) -> f64 {
    segs.iter()
        .map(|[p, q]| {
            ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
        })
        .sum()
}

#[test]
fn paraboloid_meets_a_plane_in_a_circle() {
    // REQ: D-71 — z = x² + y² and z = 1 meet in the unit circle at height 1 (explicit ∩ explicit).
    let (fa, pa) = explicit(Axis::Z, "x^2 + y^2");
    let (fb, pb) = explicit(Axis::Z, "1");
    let a = Surface {
        level: Some(&fa),
        param: Some(&pa),
        mesh: None,
    };
    let b = Surface {
        level: Some(&fb),
        param: Some(&pb),
        mesh: None,
    };
    let segs = surface_surface(&a, &b, &BOX, SliceSettings::default());
    assert!(!segs.is_empty());
    for p in points(&segs) {
        assert!((p[2] - 1.0).abs() < 1e-9, "{p:?}");
        assert!((p[0].hypot(p[1]) - 1.0).abs() < 1e-6, "{p:?}");
    }
    assert!((length(&segs) - std::f64::consts::TAU).abs() < 1e-3);
    // The same either way round.
    assert!(
        (length(&surface_surface(&b, &a, &BOX, SliceSettings::default())) - std::f64::consts::TAU)
            .abs()
            < 1e-3
    );
}

#[test]
fn sphere_meets_a_plane_and_parallel_surfaces_do_not_meet() {
    // REQ: D-71 — implicit ∩ explicit: x² + y² + z² = 4 and z = x meet in a great circle of radius 2.
    let sphere = e("x^2 + y^2 + z^2 - 4");
    let (fb, pb) = explicit(Axis::Z, "x");
    let a = Surface {
        level: Some(&sphere),
        ..Surface::default()
    };
    let b = Surface {
        level: Some(&fb),
        param: Some(&pb),
        mesh: None,
    };
    let segs = surface_surface(&a, &b, &BOX, SliceSettings::default());
    for p in points(&segs) {
        assert!((p[0] * p[0] + p[1] * p[1] + p[2] * p[2] - 4.0).abs() < 1e-6);
        assert!((p[2] - p[0]).abs() < 1e-12);
    }
    assert!((length(&segs) - 4.0 * std::f64::consts::PI).abs() < 5e-3);
    // z = 1 and z = 2 never meet.
    let (f1, p1) = explicit(Axis::Z, "1");
    let (f2, p2) = explicit(Axis::Z, "2");
    let s1 = Surface {
        level: Some(&f1),
        param: Some(&p1),
        mesh: None,
    };
    let s2 = Surface {
        level: Some(&f2),
        param: Some(&p2),
        mesh: None,
    };
    assert!(surface_surface(&s1, &s2, &BOX, SliceSettings::default()).is_empty());
}

#[test]
fn two_implicit_surfaces_meet_on_their_meshes() {
    // REQ: D-71, D-72 — sphere x² + y² + z² = 4 and cylinder x² + y² = 1 (both implicit) meet in two circles of
    // radius 1 at z = ±√3; the crossings are projected onto both surfaces.
    let sphere = e("x^2 + y^2 + z^2 - 4");
    let cylinder = e("x^2 + y^2 - 1");
    let mesh = mesh_implicit(&sphere, Domain::new(BOX), ImplicitSettings::default()).unwrap();
    let a = Surface {
        level: Some(&sphere),
        param: None,
        mesh: Some(&mesh),
    };
    let b = Surface {
        level: Some(&cylinder),
        ..Surface::default()
    };
    let segs = surface_surface(&a, &b, &BOX, SliceSettings::default());
    assert!(!segs.is_empty());
    for p in points(&segs) {
        assert!((p[0].hypot(p[1]) - 1.0).abs() < 1e-6, "{p:?}");
        assert!((p[2].abs() - 3f64.sqrt()).abs() < 1e-6, "{p:?}");
    }
    let l = length(&segs);
    assert!((l - 4.0 * std::f64::consts::PI).abs() < 0.05, "length {l}");
    // Order doesn't matter: b has no mesh, so a's is used.
    assert!(!surface_surface(&b, &a, &BOX, SliceSettings::default()).is_empty());
}

#[test]
fn parametric_surface_meets_an_implicit_one_exactly() {
    // REQ: D-71 — the parametrised unit sphere and the plane z = 0.5 (written implicitly): a circle of radius √0.75.
    let p = sphere_param();
    let plane = e("z - 0.5");
    let a = Surface {
        level: None,
        param: Some(&p),
        mesh: None,
    };
    let b = Surface {
        level: Some(&plane),
        ..Surface::default()
    };
    let segs = surface_surface(&a, &b, &BOX, SliceSettings::default());
    for q in points(&segs) {
        assert!((q[2] - 0.5).abs() < 1e-9);
        assert!((q[0].hypot(q[1]) - 0.75f64.sqrt()).abs() < 1e-9);
    }
    assert!((length(&segs) - std::f64::consts::TAU * 0.75f64.sqrt()).abs() < 1e-3);
}

#[test]
fn two_parametric_surfaces_meet_through_their_meshes() {
    // REQ: D-71, D-72 — sphere of radius 2 and cylinder of radius 1, both parametric: two circles at z = ±√3,
    // end points refined onto both surfaces.
    let sphere = Param {
        names: ["u".into(), "v".into()],
        comps: [e("2cos(u) sin(v)"), e("2sin(u) sin(v)"), e("2cos(v)")],
        rect: [[0.0, std::f64::consts::TAU], [0.0, std::f64::consts::PI]],
    };
    let cylinder = Param {
        names: ["u".into(), "v".into()],
        comps: [e("cos(u)"), e("sin(u)"), e("v")],
        rect: [[0.0, std::f64::consts::TAU], [-R, R]],
    };
    let mesh = |p: &Param| {
        mesh_parametric(
            &p.comps,
            ["u", "v"],
            p.rect,
            Domain::new(BOX),
            SurfaceSettings::default(),
        )
        .unwrap()
    };
    let (ms, mc) = (mesh(&sphere), mesh(&cylinder));
    let a = Surface {
        level: None,
        param: Some(&sphere),
        mesh: Some(&ms),
    };
    let b = Surface {
        level: None,
        param: Some(&cylinder),
        mesh: Some(&mc),
    };
    let segs = surface_surface(&a, &b, &BOX, SliceSettings::default());
    assert!(!segs.is_empty());
    for p in points(&segs) {
        assert!((p[0].hypot(p[1]) - 1.0).abs() < 1e-6, "{p:?}");
        assert!((p[2].abs() - 3f64.sqrt()).abs() < 1e-6, "{p:?}");
    }
    let l = length(&segs);
    assert!((l - 4.0 * std::f64::consts::PI).abs() < 0.1, "length {l}");
}

#[test]
fn a_curve_meets_surfaces_at_points() {
    // REQ: D-71 — the line along z meets the sphere (implicit) at its poles; a helix meets z = 0 once per turn
    // inside the box; the x axis meets the parametric unit sphere at (±1, 0, 0) (through its mesh).
    let sphere = e("x^2 + y^2 + z^2 - 4");
    let s = Surface {
        level: Some(&sphere),
        ..Surface::default()
    };
    let axis = Curve::line([0.0; 3], [0.0, 0.0, 1.0], [-R, R]);
    let mut pts = curve_surface(&axis, &s, &BOX);
    pts.sort_by(|a, b| a[2].total_cmp(&b[2]));
    assert_eq!(pts.len(), 2);
    assert!((pts[0][2] + 2.0).abs() < 1e-12 && (pts[1][2] - 2.0).abs() < 1e-12);

    let helix = Curve {
        param: "t".into(),
        comps: [e("cos(t)"), e("sin(t)"), e("t / 4")],
        range: [-10.0, 10.0],
    };
    let (f, p) = explicit(Axis::Z, "0");
    let plane = Surface {
        level: Some(&f),
        param: Some(&p),
        mesh: None,
    };
    let pts = curve_surface(&helix, &plane, &BOX);
    assert_eq!(pts.len(), 1, "{pts:?}");
    assert!((pts[0][0] - 1.0).abs() < 1e-12 && pts[0][2].abs() < 1e-12);

    let p = sphere_param();
    let m = mesh_parametric(
        &p.comps,
        ["u", "v"],
        p.rect,
        Domain::new(BOX),
        SurfaceSettings::default(),
    )
    .unwrap();
    let ps = Surface {
        level: None,
        param: Some(&p),
        mesh: Some(&m),
    };
    let x_axis = Curve::line([0.0; 3], [1.0, 0.0, 0.0], [-R, R]);
    let mut pts = curve_surface(&x_axis, &ps, &BOX);
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(pts.len(), 2, "{pts:?}");
    assert!((pts[0][0] + 1.0).abs() < 1e-9 && (pts[1][0] - 1.0).abs() < 1e-9);
}

#[test]
fn curves_crossing_inside_the_box() {
    // REQ: D-71 — a helix and the vertical line through (1, 0): one crossing per turn, only those inside the box.
    let helix = Curve {
        param: "t".into(),
        comps: [e("cos(t)"), e("sin(t)"), e("t / 4")],
        range: [-20.0, 20.0],
    };
    let line = Curve::line([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [-R, R]);
    let pts = curve_curve(&helix, &line, &BOX);
    // t = 2πk with |t/4| ≤ 3: k = −1, 0, 1.
    assert_eq!(pts.len(), 3, "{pts:?}");
    for p in &pts {
        assert!((p[0] - 1.0).abs() < 1e-9 && p[1].abs() < 1e-9);
        let k = p[2] * 4.0 / std::f64::consts::TAU;
        assert!((k - k.round()).abs() < 1e-9);
    }
}
