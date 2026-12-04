//! Tape evaluation with f64 (REQ: IN-1, IN-2).

#![allow(clippy::unwrap_used)]

use std::f64::consts::{E, PI};

use nablab_math::{CompileError, Tape, parse_expr};

fn eval(src: &str, x: f64, y: f64, z: f64) -> f64 {
    let e = parse_expr(src).unwrap_or_else(|err| panic!("{src}: {err}"));
    let tape = Tape::compile(&e, &["x", "y", "z"]).unwrap_or_else(|err| panic!("{src}: {err}"));
    tape.eval::<f64>(&[x, y, z])
}

fn close(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan()) || (a - b).abs() <= 1e-12 * (1.0 + b.abs())
}

#[test]
fn value_table() {
    let cases: &[(&str, [f64; 3], f64)] = &[
        ("1 + 2 * 3", [0.0; 3], 7.0),
        ("2^3^2", [0.0; 3], 512.0),
        ("-2^2", [0.0; 3], -4.0),
        ("1/2x", [4.0, 0.0, 0.0], 0.125),
        ("x y z", [2.0, 3.0, 4.0], 24.0),
        ("sin(x)y", [PI / 2.0, 3.0, 0.0], 3.0),
        ("sin^2 x + cos^2 x", [0.7, 0.0, 0.0], 1.0),
        ("asin(1)", [0.0; 3], PI / 2.0),
        ("sin^-1 1", [0.0; 3], PI / 2.0),
        ("sec(0) + csc(pi/2) + cot(pi/4)", [0.0; 3], 3.0),
        ("cosh(0) + sinh(0) + tanh(0)", [0.0; 3], 1.0),
        ("asinh(sinh(1.5))", [0.0; 3], 1.5),
        ("acosh(cosh(2))", [0.0; 3], 2.0),
        ("atanh(tanh(0.3))", [0.0; 3], 0.3),
        ("sech(0) + coth(1) * tanh(1)", [0.0; 3], 2.0),
        ("asec(2)", [0.0; 3], PI / 3.0),
        ("e^1", [0.0; 3], E),
        ("exp(2)", [0.0; 3], E * E),
        ("ln(e^3)", [0.0; 3], 3.0),
        ("log(1000)", [0.0; 3], 3.0),
        ("log_2 8", [0.0; 3], 3.0),
        ("sqrt(16)", [0.0; 3], 4.0),
        ("root(3, -8)", [0.0; 3], -2.0),
        ("x^(1/3)", [-27.0, 0.0, 0.0], -3.0),
        ("x^0.5", [9.0, 0.0, 0.0], 3.0),
        ("|x| + abs(y)", [-2.0, -3.0, 0.0], 5.0),
        ("sign(x) + sign(0)", [-5.0, 0.0, 0.0], -1.0),
        ("floor(2.7) + ceil(2.2) + round(2.5)", [0.0; 3], 8.0),
        ("min(3, 1, 2) + max(3, 1, 2)", [0.0; 3], 4.0),
        ("mod(7, 3) + mod(-1, 3)", [0.0; 3], 3.0),
        ("atan2(1, -1)", [0.0; 3], 3.0 * PI / 4.0),
        ("5!", [0.0; 3], 120.0),
        ("0.5!", [0.0; 3], 0.886_226_925_452_758),
        ("pi + tau", [0.0; 3], 3.0 * PI),
        ("sum_{n=1}^{100} n", [0.0; 3], 5050.0),
        ("sum_{n=1}^{3} x^n", [2.0, 0.0, 0.0], 14.0),
        ("prod_{k=1}^{5} k", [0.0; 3], 120.0),
        ("sum_{n=5}^{1} n", [0.0; 3], 0.0),
        ("{x > 0: 1, -1}", [2.0, 0.0, 0.0], 1.0),
        ("{x > 0: 1, -1}", [-2.0, 0.0, 0.0], -1.0),
        ("{x < 0: -1, x > 0: 1, 0}", [0.0, 0.0, 0.0], 0.0),
        ("{0 < x < 1: 5, 7}", [0.5, 0.0, 0.0], 5.0),
        ("{0 < x < 1: 5, 7}", [1.5, 0.0, 0.0], 7.0),
        ("x {x > 0}", [3.0, 0.0, 0.0], 3.0),
        ("x {x > 0}", [-3.0, 0.0, 0.0], f64::NAN),
        ("sqrt(-1)", [0.0; 3], f64::NAN),
        ("ln(0)", [0.0; 3], f64::NEG_INFINITY),
        ("1/0", [0.0; 3], f64::INFINITY),
        ("(-2)^0.5", [0.0; 3], f64::NAN),
        ("(-2)^3", [0.0; 3], -8.0),
    ];
    for (src, [x, y, z], expected) in cases {
        let got = eval(src, *x, *y, *z);
        assert!(
            close(got, *expected),
            "{src} at ({x},{y},{z}) = {got}, expected {expected}"
        );
    }
}

#[test]
fn constant_folding_and_cse() {
    let tape = Tape::compile(&parse_expr("2 * 3 + 4").unwrap(), &[]).unwrap();
    assert_eq!(tape.constant_value(), Some(10.0));
    // sin(x) is computed once even though it appears twice.
    let tape = Tape::compile(&parse_expr("sin(x) + sin(x)").unwrap(), &["x"]).unwrap();
    assert_eq!(tape.len(), 3, "{:?}", tape.ops());
    // A sum whose terms are constant folds completely.
    let tape = Tape::compile(&parse_expr("sum_{n=1}^{1000} 1/n^2").unwrap(), &[]).unwrap();
    assert!(tape.constant_value().is_some());
}

#[test]
fn compile_errors() {
    let c = |s: &str| Tape::compile(&parse_expr(s).unwrap(), &["x", "y", "z"]);
    assert_eq!(c("a + x"), Err(CompileError::UnknownVariable("a".into())));
    // REQ: D-08 — derivatives compile (symbolically expanded); impossible ones explain why.
    assert!(c("d/dx x^2").is_ok());
    assert!(matches!(c("d/dx (x!)"), Err(CompileError::Derivative(_))));
    assert!(c("int_0^1 x dx").is_ok());
    assert_eq!(c("sum_{n=1}^{x} n"), Err(CompileError::NonConstantBounds));
    assert_eq!(c("sum_{n=1}^{100000} n"), Err(CompileError::TooManyTerms));
    assert!(matches!(c("(1, 2) + x"), Err(CompileError::Unsupported(_))));
}

#[test]
fn summation_index_shadows_inputs() {
    // `x` inside the sum is the index, not the input.
    assert_eq!(eval("sum_{x=1}^{3} x", 100.0, 0.0, 0.0), 6.0);
}

#[test]
fn definite_integrals_are_numeric() {
    // REQ: IN-2, D-08
    let v = |s: &str, x: f64| {
        Tape::compile(&parse_expr(s).unwrap(), &["x"])
            .unwrap()
            .eval::<f64>(&[x])
    };
    assert!((v("int_0^pi sin(t) dt", 0.0) - 2.0).abs() < 1e-12);
    assert!((v("int_0^x t^2 dt", 3.0) - 9.0).abs() < 1e-12);
    assert!(
        (v("int_x^0 t^2 dt", 3.0) + 9.0).abs() < 1e-12,
        "reversed limits"
    );
    assert!((v("int_0^1 e^(-t^2) dt", 0.0) - 0.746_824_132_812_427).abs() < 1e-12);
    assert!(
        (v("int_0^1 int_0^1 x y dx dy", 0.0) - 0.25).abs() < 1e-12,
        "nested"
    );
    // The integration variable shadows an input of the same name.
    assert!((v("int_0^2 x dx", 100.0) - 2.0).abs() < 1e-12);
    // Inside a sum.
    assert!((v("sum_{n=1}^{3} int_0^1 t^n dt", 0.0) - (0.5 + 1.0 / 3.0 + 0.25)).abs() < 1e-12);
    // LaTeX form.
    let e = nablab_math::parse_expr("\\int_0^1 x^2 dx").unwrap();
    assert!((Tape::compile(&e, &[]).unwrap().eval::<f64>(&[]) - 1.0 / 3.0).abs() < 1e-12);
    // Dual numbers differentiate through the limits and the integrand (Leibniz rule).
    let tape = Tape::compile(&parse_expr("int_0^x sin(x t) dt").unwrap(), &["x"]).unwrap();
    let d: nablab_math::Dual<1> = tape.eval(&[nablab_math::Dual::var(1.3, 0)]);
    // d/dx ∫_0^x sin(x t) dt = sin(x²) + ∫_0^x t cos(x t) dt
    let check = v("sin(x^2) + int_0^x t cos(x t) dt", 1.3);
    assert!((d.d[0] - check).abs() < 1e-10, "{} vs {check}", d.d[0]);
    // Intervals enclose the values.
    let i: nablab_math::Interval = tape.eval(&[nablab_math::Interval::new(1.0, 1.5)]);
    for x in [1.0, 1.2, 1.5] {
        let y = v("int_0^x sin(x t) dt", x);
        assert!(i.lo <= y && y <= i.hi, "{y} in {i:?}");
    }
}
