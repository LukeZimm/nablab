//! Interval soundness and dual-number gradients for every operation (REQ: UI-8, IN-5 groundwork).

#![allow(clippy::unwrap_used)]

use nablab_math::{Dual, Interval, Tape, parse_expr};
use proptest::prelude::*;

/// Expressions covering every tape operation.
const EXPRS: &[&str] = &[
    "x + y - z",
    "x y z",
    "x / (y + 3.5)",
    "x^2 + y^3 - z^4",
    "x^-2",
    "x^y",
    "x^0.5 + root(3, y)",
    "x^(1/3)",
    "sqrt(x^2 + y^2 + z^2) - 1",
    "exp(x) - ln(y) + log(z)",
    "sin(x) cos(y) tan(z)",
    "asin(x/5) + acos(y/5) + atan(z)",
    "sinh(x) + cosh(y) + tanh(z)",
    "asinh(x) + acosh(y) + atanh(z/6)",
    "sec(x) + csc(y) + cot(z)",
    "|x| - abs(y z)",
    "sign(x) + floor(y) + ceil(z) + round(x y)",
    "min(x, y, z) + max(x, y)",
    "mod(x, 2.5)",
    "atan2(y, x)",
    "x!",
    "{x > 0: y, z}",
    "{x < y < z: 1, 0}",
    "x {y > 0}",
    "sin(x) y - cos(z y)",
    "x^2 + y^2 + z^2 - 1",
    "sum_{n=1}^{4} x^n / n",
    "e^(-x^2 - y^2)",
    "log_2(x)",
];

fn tapes() -> Vec<(String, Tape)> {
    EXPRS
        .iter()
        .map(|s| {
            let e = parse_expr(s).unwrap();
            (s.to_string(), Tape::compile(&e, &["x", "y", "z"]).unwrap())
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// For random boxes and random points inside them, f(point) lies in F(box).
    #[test]
    fn interval_enclosure_is_sound(
        c in prop::array::uniform3(-6.0f64..6.0),
        w in prop::array::uniform3(0.0f64..3.0),
        t in prop::collection::vec(prop::array::uniform3(0.0f64..=1.0), 8),
    ) {
        for (src, tape) in tapes() {
            let bx: Vec<Interval> = (0..3).map(|k| Interval::new(c[k] - w[k], c[k] + w[k])).collect();
            let enclosure = tape.eval(&bx);
            for s in &t {
                let p: Vec<f64> = (0..3).map(|k| c[k] - w[k] + 2.0 * w[k] * s[k]).collect();
                let v: f64 = tape.eval(&p);
                if v.is_finite() {
                    prop_assert!(
                        enclosure.contains(v),
                        "{src}: f{p:?} = {v} not in {enclosure:?} over box {bx:?}"
                    );
                }
            }
        }
    }

    /// Dual-number gradients match central finite differences where the function is smooth.
    #[test]
    fn dual_gradient_matches_finite_differences(p in prop::array::uniform3(-3.0f64..3.0)) {
        let h = 1e-6;
        for (src, tape) in tapes() {
            let d: Dual<3> = tape.eval(&[Dual::var(p[0], 0), Dual::var(p[1], 1), Dual::var(p[2], 2)]);
            let v: f64 = tape.eval(&p);
            prop_assert!(d.v == v || (d.v.is_nan() && v.is_nan()), "{src}: value mismatch");
            if !v.is_finite() {
                continue;
            }
            for k in 0..3 {
                let mut a = p;
                let mut b = p;
                a[k] -= h;
                b[k] += h;
                let (fa, fb): (f64, f64) = (tape.eval(&a), tape.eval(&b));
                // Skip kinks/jumps (abs, floor, piecewise…) and singular points.
                let mut a2 = p;
                let mut b2 = p;
                a2[k] -= 2.0 * h;
                b2[k] += 2.0 * h;
                let (fa2, fb2): (f64, f64) = (tape.eval(&a2), tape.eval(&b2));
                let fd = (fb - fa) / (2.0 * h);
                let fd2 = (fb2 - fa2) / (4.0 * h);
                if !fd.is_finite() || !fd2.is_finite() || (fd - fd2).abs() > 1e-4 * (1.0 + fd.abs()) || fd.abs() > 1e6 {
                    continue;
                }
                prop_assert!(
                    (d.d[k] - fd).abs() <= 1e-4 * (1.0 + fd.abs()),
                    "{src}: d/dx{k} at {p:?}: dual {} vs fd {fd}", d.d[k]
                );
            }
        }
    }
}

#[test]
fn interval_proves_impossible_sphere_empty() {
    // x² + y² + z² = −1 has no real solutions: F > 0 over the whole domain (REQ: T-1 "impossible plot").
    let tape = Tape::compile(
        &parse_expr("x^2 + y^2 + z^2 + 1").unwrap(),
        &["x", "y", "z"],
    )
    .unwrap();
    let domain = [Interval::new(-10.0, 10.0); 3];
    let f = tape.eval(&domain);
    assert!(f.lo > 0.0, "{f:?}");
}

#[test]
fn interval_cannot_exclude_real_sphere() {
    let tape = Tape::compile(
        &parse_expr("x^2 + y^2 + z^2 - 1").unwrap(),
        &["x", "y", "z"],
    )
    .unwrap();
    let f = tape.eval(&[Interval::new(-10.0, 10.0); 3]);
    assert!(f.contains_zero());
    // …but a box far away is excluded.
    let far = [
        Interval::new(2.0, 3.0),
        Interval::new(0.0, 1.0),
        Interval::new(0.0, 1.0),
    ];
    assert!(!tape.eval(&far).contains_zero());
}

#[test]
fn interval_flags_tan_asymptote() {
    let tape = Tape::compile(&parse_expr("tan(x)").unwrap(), &["x"]).unwrap();
    let f = tape.eval(&[Interval::new(1.5, 1.6)]);
    assert!(f.lo.is_infinite() && f.hi.is_infinite());
}
