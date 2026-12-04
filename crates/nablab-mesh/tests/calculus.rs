//! Learning-tool calculus (§8, D-09): linearisation, critical points + Hessian test, Lagrange multipliers.

#![allow(clippy::unwrap_used)]

use nablab_math::{Tape, parse_expr};
use nablab_mesh::calculus::{
    ConstrainedKind, Kind, SolveSettings, constrained_extrema, critical_points, linearize,
};

const BOX: [[f64; 2]; 2] = [[-10.0, 10.0], [-10.0, 10.0]];
const XY: [&str; 2] = ["x", "y"];

fn crit(f: &str) -> nablab_mesh::calculus::Criticals {
    critical_points(&parse_expr(f).unwrap(), XY, BOX, SolveSettings::default()).unwrap()
}

fn near(p: [f64; 2], q: [f64; 2]) -> bool {
    (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-9
}

#[test]
fn tangent_plane_and_directional_derivative() {
    // f = x² + 2y² at (1, 2): f = 9, ∇f = (2, 8).
    let t = Tape::compile(&parse_expr("x^2 + 2y^2").unwrap(), &XY).unwrap();
    let l = linearize(&t, [1.0, 2.0]).unwrap();
    assert_eq!(l.value, 9.0);
    assert_eq!(l.grad, [2.0, 8.0]);
    assert!((l.eval([1.1, 2.0]) - 9.2).abs() < 1e-12);
    assert!((l.directional([3.0, 4.0]).unwrap() - (2.0 * 0.6 + 8.0 * 0.8)).abs() < 1e-12);
    assert!(l.directional([0.0, 0.0]).is_none());
    // Undefined or not differentiable: none.
    let t = Tape::compile(&parse_expr("sqrt(x)").unwrap(), &XY).unwrap();
    assert!(linearize(&t, [-1.0, 0.0]).is_none());
}

#[test]
fn second_derivative_test_classifies() {
    let c = crit("x^2 + y^2");
    assert_eq!(c.points.len(), 1);
    assert!(near(c.points[0].at, [0.0, 0.0]));
    assert_eq!(c.points[0].kind, Kind::Min);
    assert_eq!(crit("4 - x^2 - y^2").points[0].kind, Kind::Max);
    assert_eq!(crit("x^2 - y^2").points[0].kind, Kind::Saddle);
    assert_eq!(crit("x^4 + y^4").points[0].kind, Kind::Inconclusive);
    // A classic exercise: f = x³ − 3x + y² → min at (1, 0), saddle at (−1, 0).
    let c = crit("x^3 - 3x + y^2");
    assert_eq!(c.points.len(), 2, "{c:?}");
    assert!(near(c.points[0].at, [-1.0, 0.0]) && c.points[0].kind == Kind::Saddle);
    assert!(near(c.points[1].at, [1.0, 0.0]) && c.points[1].kind == Kind::Min);
    assert!((c.points[1].value + 2.0).abs() < 1e-12);
}

#[test]
fn many_critical_points_are_all_found() {
    // sin x sin y on [−10, 10]²: maxima/minima at (π/2 + kπ, π/2 + lπ), saddles at (kπ, lπ).
    let c = crit("sin(x) sin(y)");
    assert!(!c.curve);
    let n = |a: f64| {
        ((10.0 - a) / std::f64::consts::PI).floor() as i64
            - ((-10.0 - a) / std::f64::consts::PI).ceil() as i64
            + 1
    };
    let half = std::f64::consts::FRAC_PI_2;
    let expected = n(0.0) * n(0.0) + n(half) * n(half);
    assert_eq!(c.points.len() as i64, expected, "{}", c.points.len());
    for p in &c.points {
        let on_grid = (p.at[0] / std::f64::consts::PI).fract().abs() < 1e-9;
        assert_eq!(
            p.kind == Kind::Saddle,
            on_grid || (p.at[0] / std::f64::consts::PI).fract().abs() > 1.0 - 1e-9,
            "{p:?}"
        );
    }
}

#[test]
fn critical_curves_are_reported() {
    // f = x²: every point of x = 0 is critical.
    let c = crit("x^2");
    assert!(c.curve);
    assert!(c.points.iter().all(|p| p.at[0].abs() < 1e-9));
    // No critical points at all.
    let c = crit("x + y");
    assert!(c.points.is_empty() && !c.curve);
}

#[test]
fn lagrange_multipliers() {
    let s = SolveSettings::default();
    // min of x² + y² on x + y = 1 is at (1/2, 1/2), λ = 1.
    let r = constrained_extrema(
        &parse_expr("x^2 + y^2").unwrap(),
        &parse_expr("x + y - 1").unwrap(),
        XY,
        BOX,
        s,
    )
    .unwrap();
    assert_eq!(r.points.len(), 1, "{r:?}");
    let p = &r.points[0];
    assert!(near(p.at, [0.5, 0.5]));
    assert!((p.lambda - 1.0).abs() < 1e-9);
    assert_eq!(p.kind, ConstrainedKind::Min);
    // f = x y on the circle x² + y² = 2: max 1 at (1, 1) and (−1, −1), min −1 at (1, −1) and (−1, 1).
    let r = constrained_extrema(
        &parse_expr("x y").unwrap(),
        &parse_expr("x^2 + y^2 - 2").unwrap(),
        XY,
        BOX,
        s,
    )
    .unwrap();
    assert_eq!(r.points.len(), 4, "{r:?}");
    for p in &r.points {
        let want = if p.at[0] * p.at[1] > 0.0 {
            ConstrainedKind::Max
        } else {
            ConstrainedKind::Min
        };
        assert_eq!(p.kind, want, "{p:?}");
        assert!((p.value.abs() - 1.0).abs() < 1e-9);
    }
}
