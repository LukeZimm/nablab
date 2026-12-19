//! Integrals over regions (REQ: D-80).
#![allow(clippy::unwrap_used)]
use nablab_math::{Expr, parse_expr};
use nablab_mesh::integrate::integrate;
use std::f64::consts::PI;

fn e(s: &str) -> Expr {
    parse_expr(s).unwrap()
}

const BOX: [[f64; 2]; 3] = [[-10.0, 10.0]; 3];

fn check(f: &str, bounds: &[&str], double: bool, want: f64, tol: f64) {
    let b: Vec<Expr> = bounds.iter().map(|s| e(s)).collect();
    let t = std::time::Instant::now();
    let r = integrate(&e(f), &b, double, BOX).unwrap();
    eprintln!(
        "{f} over {bounds:?}: {} (want {want}) in {:?}",
        r.value,
        t.elapsed()
    );
    assert!(
        (r.value - want).abs() <= tol * want.abs().max(1.0),
        "{r:?} want {want}"
    );
    assert!(!r.reaches_box, "{r:?}");
}

#[test]
fn double_integrals_over_discs_and_curved_regions() {
    // REQ: D-80 — ∬_{x²+y²≤4} (x²+y²) dA = 8π; area of the unit disc; ∬ over 0 ≤ y ≤ x ≤ 1 of xy = 1/8.
    check("x^2 + y^2", &["x^2 + y^2 - 4"], true, 8.0 * PI, 1e-7);
    check("1", &["x^2 + y^2 - 1"], true, PI, 1e-7);
    check("x y", &["-y", "y - x", "x - 1"], true, 0.125, 1e-7);
}

#[test]
fn triple_integrals_over_balls_and_solids() {
    // REQ: D-80 — volume of a ball of radius 2; ∭ under the paraboloid 0 ≤ z ≤ 4 − x² − y² = 8π; ∭_{ball} z² dV
    // = 4πR⁵/15.
    check("1", &["x^2 + y^2 + z^2 - 4"], false, 32.0 * PI / 3.0, 1e-6);
    check("1", &["-z", "z - (4 - x^2 - y^2)"], false, 8.0 * PI, 1e-6);
    check(
        "z^2",
        &["x^2 + y^2 + z^2 - 1"],
        false,
        4.0 * PI / 15.0,
        1e-6,
    );
}

#[test]
fn regions_reaching_the_box_are_flagged() {
    // REQ: D-80 — z ≤ 1 − x² − y² goes down past the box: the value is for the part inside, and says so.
    let r = integrate(&e("1"), &[e("z - (1 - x^2 - y^2)")], false, BOX).unwrap();
    assert!(r.reaches_box);
    let r = integrate(&e("1"), &[e("x - 1"), e("-x")], true, BOX).unwrap();
    assert!(r.reaches_box && (r.value - 20.0).abs() < 1e-9, "{r:?}");
}

#[test]
fn small_regions_between_samples_are_found() {
    // REQ: D-80 — a ball of radius 0.1 away from every sample point, and a thin slab 0.01 thick.
    check(
        "1",
        &["(x - 0.3)^2 + (y - 0.31)^2 + (z - 0.29)^2 - 0.01"],
        false,
        4.0 * PI / 3.0 * 1e-3,
        1e-6,
    );
    check(
        "1",
        &["(x - 0.3)^2 + (y - 0.31)^2 - 0.01"],
        true,
        PI * 0.01,
        1e-7,
    );
    check("1", &["x - 0.31", "0.3 - x", "y^2 - 1"], true, 0.02, 1e-7);
}

#[test]
fn bounds_constant_along_a_line_finish() {
    // REQ: D-80 — `0 - x` is zero (up to interval rounding) all along the line x = 0; the signed integral of x·y over
    // a rectangle is 0, and stepping the job in small pieces finishes too.
    let b: Vec<Expr> = ["0 - x", "x - 3", "-3 - y", "y - 3"]
        .iter()
        .map(|s| e(s))
        .collect();
    let mut job = nablab_mesh::integrate::IntegralJob::new(&e("x y"), &b, true, BOX).unwrap();
    let r = loop {
        if let Some(r) = job.step(20_000) {
            break r;
        }
    };
    assert!(r.value == 0.0 && !r.reaches_box, "{r:?}");
    check(
        "x + y",
        &["0 - x", "x - 3", "-3 - y", "y - 3"],
        true,
        27.0,
        1e-7,
    );
}

#[test]
fn one_dimensional_adaptive_quadrature() {
    // REQ: D-86 (line integrals use it): smooth, square-root ends, oscillating, and a kink.
    use nablab_mesh::integrate::adaptive_1d;
    type Case = (fn(f64) -> f64, f64, f64, f64);
    let cases: [Case; 4] = [
        (|x| x.sin(), 0.0, std::f64::consts::PI, 2.0),
        (
            |x| (1.0 - x * x).max(0.0).sqrt(),
            -1.0,
            1.0,
            std::f64::consts::FRAC_PI_2,
        ),
        (|x| (20.0 * x).cos(), 0.0, 1.0, 20f64.sin() / 20.0),
        (|x| (x - 0.3).abs(), 0.0, 1.0, 0.29),
    ];
    for (f, a, b, exact) in cases {
        let mut g = f;
        let (v, e) = adaptive_1d(&mut g, a, b, 1e-11, 1e-14, 200_000);
        assert!((v - exact).abs() < 1e-9, "{v} vs {exact} (error {e})");
    }
    let (v, _) = adaptive_1d(&mut |x: f64| (x - 2.0).sqrt(), 0.0, 1.0, 1e-10, 0.0, 10_000);
    assert!(v.is_nan());
}

#[test]
fn two_changes_of_the_cross_section_between_samples_are_both_found() {
    // REQ: D-80 — under z ≤ 1 − x², cut by y + z ≤ 2: at a fixed x near ±1 the corner y = 1 + x² (where the top
    // switches from the parabolic cylinder to the plane) and the edge y = 2 lie between the same two samples. Both
    // must become breakpoints, or the piece holding the corner converges slowly (this gave 6e-7 instead of ~1e-15).
    // Stewart §16.9: ∭ 3y dV over this solid = 184/35.
    check(
        "3 y",
        &["-z", "z - (1 - x^2)", "-y", "y + z - 2"],
        false,
        184.0 / 35.0,
        1e-12,
    );
}
