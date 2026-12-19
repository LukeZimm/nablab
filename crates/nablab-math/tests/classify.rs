//! Classification of statements into plot kinds (REQ: IN-3, IN-4, IN-5, IN-8, UI-3, UI-4, UI-6).

#![allow(clippy::unwrap_used)]

use nablab_math::{Axis, Diagnostic, Plot, classify, parse_statement};

/// Predicate on the expected error.
type Check = fn(&Diagnostic) -> bool;

fn plot(src: &str) -> Result<Plot, Diagnostic> {
    classify(&parse_statement(src).unwrap_or_else(|e| panic!("{src}: {e}")))
}

fn kind(src: &str) -> String {
    match plot(src) {
        Ok(Plot::Explicit { dep, .. }) => format!("explicit-{}", dep.name()),
        Ok(Plot::Implicit { .. }) => "implicit".into(),
        Ok(Plot::ParametricCurve { param, .. }) => format!("curve-{param}"),
        Ok(Plot::ParametricSurface { params, .. }) => {
            format!("surface-{}-{}", params[0], params[1])
        }
        Ok(Plot::Point(_)) => "point".into(),
        Ok(Plot::Line { .. }) => "line".into(),
        Ok(Plot::Slice { .. }) => "slice".into(),
        Ok(Plot::Value(_)) => "value".into(),
        Ok(Plot::Region { bounds }) => format!("region-{}", bounds.len()),
        Ok(Plot::Integral { double, .. }) => format!("integral-{}", if double { 2 } else { 3 }),
        Ok(Plot::VectorField { .. }) => "field".into(),
        Ok(Plot::LineIntegral { .. }) => "line-integral".into(),
        Ok(Plot::SurfaceIntegral { .. }) => "surface-integral".into(),
        Err(d) => format!("error: {d:?}"),
    }
}

#[test]
fn classification_table() {
    let cases: &[(&str, &str)] = &[
        ("z = x^2 - y^2", "explicit-z"),
        ("x^2 + y^2", "explicit-z"),
        ("x^2 + y^2 = z", "explicit-z"),
        ("x = sin(y z)", "explicit-x"),
        ("y = x^2", "explicit-y"), // extruded along z (IN-8)
        ("z = r^2", "explicit-z"), // cylindrical, no θ → Cartesian
        ("x^2 + y^2 + z^2 = 1", "implicit"),
        ("x + y + z = 1", "implicit"),
        ("sin(x) y = cos(z y)", "implicit"),
        ("x^2 + y^2 = 1", "implicit"), // cylinder (extruded)
        ("z = z^2 + x", "implicit"),
        ("rho = 1", "surface-theta-phi"),
        ("rho = 1 + 0.2 sin(5 theta) sin(5 phi)", "surface-theta-phi"),
        ("r = 2 + cos(theta)", "surface-theta-z"),
        ("r = 2", "implicit"), // cylinder via r = √(x²+y²)
        ("z = r cos(theta)", "surface-r-theta"),
        ("rho = phi", "surface-theta-phi"),
        ("(cos t, sin t, t / 5)", "curve-t"),
        ("(u cos v, u sin v, u)", "surface-u-v"),
        ("(1, 2, 3)", "point"),
        ("(1 + 1, sqrt(4), pi)", "point"),
        ("x = 1, y = 2", "line"),
        ("x + y = 1, z = 0", "line"),
        ("slice z = 0", "slice"),
        ("slice x + 2y - z = 3", "slice"),
        ("2 + 3", "value"),
        ("sum_{n=1}^{10} n", "value"),
        ("z = x y {x > 0}", "explicit-z"),
        ("(cos t, sin t, t) {t < 3}", "curve-t"), // restriction on a tuple: clips each component (M5)
        ("(u, v, u v) {u > 0} {v > 0}", "surface-u-v"),
    ];
    let mut failures = Vec::new();
    for (src, expected) in cases {
        let got = kind(src);
        if got != *expected {
            failures.push(format!("{src:?}: got {got}, expected {expected}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn diagnostics_table() {
    let cases: &[(&str, Check)] = &[
        ("1 = 2", |d| matches!(d, Diagnostic::NeverTrue)),
        ("1 + 1 = 2", |d| matches!(d, Diagnostic::AlwaysTrue)),
        (
            "a = 2",
            |d| matches!(d, Diagnostic::Definition(v) if v == "a"),
        ),
        (
            "f(x) = x^2",
            |d| matches!(d, Diagnostic::Definition(v) if v == "f"),
        ),
        (
            "z = a x",
            |d| matches!(d, Diagnostic::Undefined(v) if v.as_slice() == ["a"]),
        ),
        ("slice z < 1", |d| {
            matches!(d, Diagnostic::InequalityNotSupported)
        }),
        ("0 < z = 1", |d| matches!(d, Diagnostic::MixedRelations)),
        ("2 < 1 < z", |d| matches!(d, Diagnostic::NeverTrue)),
        ("1 < 2", |d| matches!(d, Diagnostic::AlwaysTrue)),
        ("x + y + z", |d| matches!(d, Diagnostic::MissingEquals)),
        (
            "z = t x",
            |d| matches!(d, Diagnostic::ParameterOutsideTuple(v) if v == "t"),
        ),
        ("(x, t, 1)", |d| matches!(d, Diagnostic::BadTuple(_))),
        ("(t, u, v)", |d| matches!(d, Diagnostic::BadTuple(_))),
        ("(1, 2)", |d| matches!(d, Diagnostic::WrongTupleSize(2))),
        ("(1, 2, 3) + x", |d| {
            matches!(d, Diagnostic::VectorArithmetic)
        }),
        ("slice x^2 + y = 1", |d| matches!(d, Diagnostic::NotAPlane)),
        ("slice x + y", |d| matches!(d, Diagnostic::MissingEquals)),
        ("x = 1, x = 2", |d| matches!(d, Diagnostic::NotALine)),
        ("x = 1, y^2 = 2", |d| matches!(d, Diagnostic::NotALine)),
        ("x = 1, y = 2, z = 3", |d| {
            matches!(d, Diagnostic::TooManyEquations)
        }),
        ("z = d/dx (x!)", |d| matches!(d, Diagnostic::Derivative(_))),
        ("curl(x y)", |d| matches!(d, Diagnostic::Derivative(_))),
        ("∇(x t)", |d| matches!(d, Diagnostic::Derivative(_))),
    ];
    for (src, check) in cases {
        match plot(src) {
            Ok(p) => panic!("{src:?} should be rejected, got {p:?}"),
            Err(d) => {
                assert!(check(&d), "{src:?}: unexpected diagnostic {d:?}");
                assert!(!d.to_string().is_empty());
            }
        }
    }
}

#[test]
fn integrals_are_values() {
    // REQ: IN-2, D-08 (numeric integrals)
    match plot("int_0^1 x dx") {
        Ok(Plot::Value(v)) => assert!((v - 0.5).abs() < 1e-12),
        other => panic!("{other:?}"),
    }
}

#[test]
fn point_and_value_contents() {
    assert_eq!(
        plot("(1 + 1, sqrt(9), 2^3)"),
        Ok(Plot::Point([2.0, 3.0, 8.0]))
    );
    assert_eq!(plot("sum_{n=1}^{4} n"), Ok(Plot::Value(10.0)));
}

#[test]
fn line_from_two_planes() {
    let Ok(Plot::Line { point, dir }) = plot("x = 1, y = 2") else {
        panic!("not a line")
    };
    assert!(
        (point[0] - 1.0).abs() < 1e-12 && (point[1] - 2.0).abs() < 1e-12 && point[2].abs() < 1e-12
    );
    assert!(dir[0].abs() < 1e-12 && dir[1].abs() < 1e-12 && dir[2].abs() > 0.0);
}

#[test]
fn slice_plane_normal_and_offset() {
    let Ok(Plot::Slice { normal, offset }) = plot("slice x + 2y - z = 3") else {
        panic!("not a slice")
    };
    assert_eq!(normal, [1.0, 2.0, -1.0]);
    assert!((offset - 3.0).abs() < 1e-12);
}

#[test]
fn explicit_dependent_axis_and_extrusion() {
    let Ok(Plot::Explicit { dep, expr }) = plot("y = x^2") else {
        panic!()
    };
    assert_eq!(dep, Axis::Y);
    assert!(!expr.free_vars().contains("z"), "extruded along z");
}

#[test]
fn coordinates_resolve_to_cartesian() {
    let Ok(Plot::Implicit { f }) = plot("r = 2") else {
        panic!()
    };
    let vars = f.free_vars();
    assert!(vars.contains("x") && vars.contains("y") && !vars.contains("r"));
}

#[test]
fn inequalities_are_regions() {
    // REQ: IN-10, D-75 — each inequality in x, y, z is a bound `level ≤ 0` with its boundary surface.
    use nablab_math::Bound;
    let region = |src: &str| -> Vec<Bound> {
        match plot(src) {
            Ok(Plot::Region { bounds }) => bounds,
            other => panic!("{src}: {other:?}"),
        }
    };
    let level_at = |b: &Bound, p: [f64; 3]| {
        nablab_math::Tape::compile(&b.level, &["x", "y", "z"])
            .unwrap()
            .eval::<f64>(&p)
    };
    // Below a surface: z − f ≤ 0, boundary explicit.
    let b = region("z <= x^2 + y^2");
    assert_eq!(b.len(), 1);
    assert!(!b[0].strict);
    assert!(matches!(b[0].surface, Plot::Explicit { dep: Axis::Z, .. }));
    assert!(level_at(&b[0], [1.0, 1.0, 0.0]) < 0.0 && level_at(&b[0], [1.0, 1.0, 5.0]) > 0.0);
    // ≥ and > flip the sides.
    let b = region("z > x");
    assert!(b[0].strict);
    assert!(level_at(&b[0], [0.0, 0.0, 1.0]) < 0.0);
    // A solid ball (implicit boundary) and a solid cylinder (extruded).
    let b = region("x^2 + y^2 + z^2 < 4");
    assert!(matches!(b[0].surface, Plot::Implicit { .. }));
    assert!(level_at(&b[0], [0.0; 3]) < 0.0);
    assert!(matches!(
        region("x^2 + y^2 <= 1")[0].surface,
        Plot::Implicit { .. }
    ));
    // Between two surfaces.
    let b = region("0 <= z <= 4 - x^2 - y^2");
    assert_eq!(b.len(), 2);
    assert!(b.iter().all(|b| level_at(b, [0.0, 0.0, 1.0]) < 0.0));
    assert!(level_at(&b[0], [0.0, 0.0, -1.0]) > 0.0);
    assert!(level_at(&b[1], [0.0, 0.0, 5.0]) > 0.0);
    // Spherical: a shell between two spheres, drawn with the seam-free parametric form.
    let b = region("1 <= rho <= 2");
    assert!(
        b.iter()
            .all(|b| matches!(b.surface, Plot::ParametricSurface { .. }))
    );
    assert!(b.iter().all(|b| level_at(b, [1.5, 0.0, 0.0]) < 0.0));
    assert!(level_at(&b[1], [0.0, 0.0, 3.0]) > 0.0);
    // A constant link that holds is dropped.
    assert_eq!(region("1 < 2 < z").len(), 1);
    // An inequality restriction is one more bound (so the cut gets a face): x ≥ 0 → −x ≤ 0, boundary x = 0.
    let b = region("z <= 4 - x^2 - y^2 {x >= 0}{y >= 0}");
    assert_eq!(b.len(), 3);
    let p = [1.0, 1.0, 0.0];
    assert!(b.iter().all(|b| level_at(b, p) < 0.0));
    assert!(b.iter().any(|b| level_at(b, [-1.0, 1.0, 0.0]) > 0.0));
    assert!(
        b.iter()
            .any(|b| matches!(b.surface, Plot::Explicit { dep: Axis::X, .. }))
    );
    // A restriction that isn't an inequality stays a restriction: outside it the level is not a number.
    let b = region("z <= 4 - x^2 - y^2 {x^2 = 1}");
    assert_eq!(b.len(), 1);
    assert!(level_at(&b[0], [0.0, 0.0, 0.0]).is_nan());
}

#[test]
fn integrals_over_regions() {
    // REQ: D-80 — `integrate f over <region>`: comma-separated inequalities make the region; no z anywhere → a
    // double integral, else triple; polar forms are made Cartesian; the text form reads back the same.
    let integral = |src: &str| match plot(src) {
        Ok(Plot::Integral {
            integrand,
            bounds,
            double,
        }) => (integrand, bounds, double),
        other => panic!("{src}: {other:?}"),
    };
    let (_, b, double) = integral("integrate x^2 + y^2 over x^2 + y^2 <= 4");
    assert!(double && b.len() == 1);
    let (_, b, double) = integral("integrate x y over 0 <= x <= 1, 0 <= y <= x");
    assert!(double && b.len() == 4);
    let (_, b, double) = integral("integrate 1 over 0 <= z <= 4 - x^2 - y^2");
    assert!(!double && b.len() == 2);
    let (_, _, double) = integral("integrate z over x^2 + y^2 + z^2 <= 9 {z >= 0}");
    assert!(!double);
    let (f, _, double) = integral("integrate r^2 over r <= 2");
    assert!(double);
    assert!(!f.free_vars().contains("r"), "{f:?}");
    for src in [
        "integrate x^2 + y^2 over x^2 + y^2 <= 4",
        "integrate x * y over 0 <= x <= 1, 0 <= y <= x",
    ] {
        let s = parse_statement(src).unwrap();
        assert_eq!(nablab_math::print::statement_to_text(&s), src);
    }
    // Errors: a region needs inequalities; 'over' is required; parameters t, u, v aren't allowed.
    assert_eq!(plot("integrate x over x = 1"), Err(Diagnostic::NotARegion));
    assert_eq!(plot("integrate x over x"), Err(Diagnostic::NotARegion));
    assert!(parse_statement("integrate x y").is_err());
    assert!(parse_statement("z = integrate x").is_err());
    assert!(matches!(
        plot("integrate t over x <= 1"),
        Err(Diagnostic::ParameterOutsideTuple(_))
    ));
}

#[test]
fn line_integrals_along_curves_and_segments() {
    // REQ: D-86 — `integrate f along <curve>`: a vector gives ∫ F·dr, a function ∫ f ds; curves with a parameter
    // range (default 0 ≤ t ≤ 1), segments `from P to Q`, chains `from P to Q to R`; the text form reads back the
    // same.
    use nablab_math::{CurvePath, LineIntegrand};
    let line = |src: &str| match plot(src) {
        Ok(Plot::LineIntegral { integrand, path }) => (integrand, path),
        other => panic!("{src}: {other:?}"),
    };
    let (f, p) = line("integrate (-y, x, 0) along (cos t, sin t, 0), 0 <= t <= 2pi");
    assert!(matches!(f, LineIntegrand::Work(_)));
    let CurvePath::Curve { param, range, .. } = p else {
        panic!()
    };
    assert_eq!(param, "t");
    assert!((range[1] - std::f64::consts::TAU).abs() < 1e-12);
    // Default range, two-component curves and fields lie in the xy-plane; a function is ∫ f ds.
    let (f, p) = line("integrate x y along (t, t^2)");
    assert!(matches!(f, LineIntegrand::Scalar(_)));
    assert!(matches!(
        p,
        CurvePath::Curve {
            range: [0.0, 1.0],
            ..
        }
    ));
    let (f, _) = line("integrate (y, x) along (t, t^2)");
    assert!(matches!(f, LineIntegrand::Work([_, _, ref r]) if *r == nablab_math::Expr::num(0.0)));
    // ∇f is a field; the range can be written either way round.
    let (f, _) = line("integrate ∇(x y z) along (t, 2t, 3t), 1 >= t >= 0");
    assert!(matches!(f, LineIntegrand::Work(_)));
    let (_, p) = line("integrate x along from (0, 0, 0) to (1, 2, 3) to (1, 1 + 1, 0)");
    assert_eq!(
        p,
        CurvePath::Polyline(vec![[0.0, 0.0, 0.0], [1.0, 2.0, 3.0], [1.0, 2.0, 0.0]])
    );
    for src in [
        "integrate (-y, x, 0) along (cos(t), sin(t), 0), 0 <= t <= 2 * pi",
        "integrate x along from (0, 0, 0) to (1, 2, 3) to (1, 2, 0)",
    ] {
        let s = parse_statement(src).unwrap();
        assert_eq!(nablab_math::print::statement_to_text(&s), src);
    }
    // Errors.
    let err = |src: &str| plot(src).unwrap_err();
    assert!(
        err("integrate x along (x, y, 0)")
            .to_string()
            .contains("parameters like t")
    );
    assert!(matches!(
        err("integrate x along (t, u, 0)"),
        Diagnostic::BadTuple(_)
    ));
    assert!(matches!(
        err("integrate x along (t, t, t), 0 <= t <= x"),
        Diagnostic::BadParameterRange(_)
    ));
    assert!(matches!(
        err("integrate x along (t, t, t), 2 <= t <= 1"),
        Diagnostic::BadParameterRange(_)
    ));
    assert_eq!(
        err("integrate x along from (t, 0, 0) to (1, 1, 1)"),
        Diagnostic::NotAPoint
    );
    assert_eq!(err("integrate x along 5"), Diagnostic::NotACurve);
    assert!(matches!(
        err("integrate t along (t, t, t)"),
        Diagnostic::ParameterOutsideTuple(_)
    ));
    assert!(parse_statement("integrate x along from (0, 0, 0)").is_err());
    assert!(parse_statement("z = x to y").is_err());
}

#[test]
fn surface_integrals_across_parametric_surfaces_graphs_and_boundaries() {
    // REQ: D-89 — `integrate f across <surface>`: parametric surfaces with ranges (default 0..1, parameters in
    // alphabetical order), graphs over a region of the other two axes, boundaries of solids; a vector gives the flux.
    use nablab_math::{LineIntegrand, SurfacePlot};
    let surf = |src: &str| match plot(src) {
        Ok(Plot::SurfaceIntegral { integrand, surface }) => (integrand, surface),
        other => panic!("{src}: {other:?}"),
    };
    let (f, s) = surf(
        "integrate (x, y, z) across (cos u sin v, sin u sin v, cos v), 0 <= v <= pi, 0 <= u <= 2pi",
    );
    assert!(matches!(f, LineIntegrand::Work(_)));
    let SurfacePlot::Parametric { params, ranges, .. } = s else {
        panic!()
    };
    assert_eq!(params, ["u".to_owned(), "v".to_owned()]);
    assert!((ranges[0][1] - std::f64::consts::TAU).abs() < 1e-12);
    assert!((ranges[1][1] - std::f64::consts::PI).abs() < 1e-12);
    let (_, s) = surf("integrate 1 across (u, v, u v)");
    assert!(matches!(
        s,
        SurfacePlot::Parametric {
            ranges: [[0.0, 1.0], [0.0, 1.0]],
            ..
        }
    ));
    let (f, s) = surf("integrate x across z = 4 - x^2 - y^2 over x^2 + y^2 <= 4");
    assert!(matches!(f, LineIntegrand::Scalar(_)));
    assert!(matches!(s, SurfacePlot::Graph { dep: Axis::Z, ref region, .. } if region.len() == 1));
    let (_, s) = surf("integrate 1 across x = y z over 0 <= y <= 1, 0 <= z <= 1");
    assert!(matches!(s, SurfacePlot::Graph { dep: Axis::X, ref region, .. } if region.len() == 4));
    let (_, s) = surf("integrate (x, y, z) across boundary of 0 <= z <= 4 - x^2 - y^2");
    assert!(matches!(s, SurfacePlot::Boundary { ref bounds } if bounds.len() == 2));
    for src in [
        "integrate (x, y, z) across (u, v, u * v), 0 <= u <= 1, 0 <= v <= 2",
        "integrate 1 across z = x * y over x^2 + y^2 <= 1",
        "integrate (x, y, z) across boundary of x^2 + y^2 + z^2 <= 4",
    ] {
        let s = parse_statement(src).unwrap();
        assert_eq!(nablab_math::print::statement_to_text(&s), src);
    }
    // Errors.
    let err = |src: &str| plot(src).unwrap_err();
    assert!(matches!(
        err("integrate 1 across z = x y"),
        Diagnostic::GraphRegion(_)
    ));
    assert!(matches!(
        err("integrate 1 across z = x y over z <= 1"),
        Diagnostic::GraphRegion(_)
    ));
    assert!(matches!(
        err("integrate 1 across x^2 + y^2 + z^2 = 4 over x <= 1"),
        Diagnostic::GraphRegion(_)
    ));
    assert!(matches!(
        err("integrate 1 across (t, t, t)"),
        Diagnostic::BadTuple(_)
    ));
    assert!(matches!(
        err("integrate 1 across (u, v, x)"),
        Diagnostic::BadTuple(_)
    ));
    assert!(matches!(
        err("integrate 1 across (u, v, 0), 0 <= t <= 1"),
        Diagnostic::BadParameterRange(_)
    ));
    assert_eq!(
        err("integrate 1 across boundary of x = 1"),
        Diagnostic::NotARegion
    );
    assert_eq!(err("integrate 1 across 5"), Diagnostic::NotASurface);
    assert!(parse_statement("integrate 1 across boundary x <= 1").is_err());
    assert!(parse_statement("z = boundary").is_err());
}
