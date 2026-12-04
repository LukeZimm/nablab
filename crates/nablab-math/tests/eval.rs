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
    assert!(matches!(c("d/dx x^2"), Err(CompileError::Unsupported(_))));
    assert!(matches!(
        c("int_0^1 x dx"),
        Err(CompileError::Unsupported(_))
    ));
    assert_eq!(c("sum_{n=1}^{x} n"), Err(CompileError::NonConstantBounds));
    assert_eq!(c("sum_{n=1}^{100000} n"), Err(CompileError::TooManyTerms));
    assert!(matches!(c("(1, 2) + x"), Err(CompileError::Unsupported(_))));
}

#[test]
fn summation_index_shadows_inputs() {
    // `x` inside the sum is the index, not the input.
    assert_eq!(eval("sum_{x=1}^{3} x", 100.0, 0.0, 0.0), 6.0);
}
