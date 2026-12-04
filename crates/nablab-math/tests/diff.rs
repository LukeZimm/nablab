//! Symbolic derivatives (REQ: IN-2; D-08): exact forms for textbook cases, and agreement with forward-mode
//! automatic differentiation (dual numbers) for every built-in function.

#![allow(clippy::unwrap_used)]

use nablab_math::{
    DiffError, Dual, Expr, Plot, Tape, classify, derivative, expand_derivatives, gradient,
    parse_expr, parse_statement, simplify, to_text,
};

fn deriv(text: &str, var: &str) -> String {
    to_text(&derivative(&parse_expr(text).unwrap(), var).unwrap())
}

/// The canonical text of `text` after simplification (so expected forms don't depend on printer details).
fn canon(text: &str) -> String {
    to_text(&simplify(&parse_expr(text).unwrap()))
}

#[test]
fn textbook_derivatives() {
    // REQ: IN-2
    let cases = [
        ("x^2", "x", "2x"),
        ("x^3 + 2x", "x", "3x^2 + 2"),
        ("x^2 y", "x", "2x y"),
        ("x^2 y", "y", "x^2"),
        ("sin x", "x", "cos x"),
        ("cos(2x)", "x", "-2 sin(2x)"),
        ("e^x", "x", "e^x"),
        ("ln x", "x", "1/x"),
        ("sqrt x", "x", "1/(2 sqrt(x))"),
        ("1/x", "x", "-1/x^2"),
        ("x y + y z + z x", "y", "x + z"),
        ("5", "x", "0"),
        ("y", "x", "0"),
        ("atan x", "x", "1/(1 + x^2)"),
    ];
    for (f, v, want) in cases {
        assert_eq!(deriv(f, v), canon(want), "d/d{v} {f}");
    }
}

#[test]
fn derivative_rows_plot_like_their_results() {
    // REQ: IN-2, D-08: `z = d/dx(x^2 y)` is the surface z = 2xy.
    let s = parse_statement("z = d/dx (x^2 y)").unwrap();
    let Ok(Plot::Explicit { expr, .. }) = classify(&s) else {
        panic!("{:?}", classify(&s));
    };
    let tape = Tape::compile(&expr, &["x", "y"]).unwrap();
    assert!((tape.eval::<f64>(&[3.0, 2.0]) - 12.0).abs() < 1e-12);
    // A bare expression with a partial derivative.
    let s = parse_statement("d/dy sin(x y)").unwrap();
    assert!(
        matches!(classify(&s), Ok(Plot::Explicit { .. })),
        "{:?}",
        classify(&s)
    );
    // A derivative that is a constant is a value.
    let s = parse_statement("d/dx (3x + 1)").unwrap();
    assert_eq!(classify(&s), Ok(Plot::Value(3.0)));
    // The tape compiles derivatives directly too.
    let e = parse_expr("d/dx (x^3)").unwrap();
    let t = Tape::compile(&e, &["x"]).unwrap();
    assert!((t.eval::<f64>(&[2.0]) - 12.0).abs() < 1e-12);
}

#[test]
fn nested_and_mixed_partials() {
    assert_eq!(deriv("d/dy (x^2 y^3)", "x"), canon("6x y^2"));
    let e = expand_derivatives(&parse_expr("d/dx d/dx (x^4)").unwrap()).unwrap();
    assert_eq!(to_text(&e), canon("12x^2"));
}

#[test]
fn gradient_components() {
    // REQ: IN-2
    let g = gradient(&parse_expr("x^2 + y^2").unwrap()).unwrap();
    assert_eq!(to_text(&g), "(2 * x, 2 * y)");
    let g = gradient(&parse_expr("x y z").unwrap()).unwrap();
    let Expr::Tuple(items) = g else { panic!() };
    assert_eq!(items.len(), 3);
    assert_eq!(to_text(&items[2]), canon("x y"));
    // Polar input is differentiated in Cartesian form: ∇(r²) = (2x, 2y).
    let g = gradient(&parse_expr("r^2").unwrap()).unwrap();
    let Expr::Tuple(items) = g else { panic!() };
    let t = Tape::compile(&items[0], &["x", "y"]).unwrap();
    assert!((t.eval::<f64>(&[1.5, -2.0]) - 3.0).abs() < 1e-12);
    // ∇ rows are vector fields: explained, not plotted (yet).
    let s = parse_statement("∇(x^2 + y^2)").unwrap();
    let err = classify(&s).unwrap_err().to_string();
    assert!(err.contains("ector field"), "{err}");
}

#[test]
fn coordinates() {
    // d/dx of a cylindrical expression: r² = x² + y² → 2x.
    let e = derivative(&parse_expr("r^2").unwrap(), "x").unwrap();
    let t = Tape::compile(&e, &["x", "y"]).unwrap();
    assert!((t.eval::<f64>(&[1.25, 7.0]) - 2.5).abs() < 1e-12);
    // d/dθ in its own coordinates.
    assert_eq!(deriv("r cos(theta)", "theta"), canon("-r sin(theta)"));
    // d/dθ of a Cartesian expression is ambiguous.
    assert!(matches!(
        derivative(&parse_expr("x^2").unwrap(), "theta"),
        Err(DiffError::MixedCoordinates(_))
    ));
}

#[test]
fn restrictions_and_piecewise_keep_their_domain() {
    let e = derivative(&parse_expr("x^2 {x > 0}").unwrap(), "x").unwrap();
    let t = Tape::compile(&e, &["x"]).unwrap();
    assert!((t.eval::<f64>(&[2.0]) - 4.0).abs() < 1e-12);
    assert!(t.eval::<f64>(&[-2.0]).is_nan(), "{}", to_text(&e));
    let e = derivative(&parse_expr("{x < 0: -x, x^2}").unwrap(), "x").unwrap();
    let t = Tape::compile(&e, &["x"]).unwrap();
    assert_eq!(t.eval::<f64>(&[-1.0]), -1.0);
    assert_eq!(t.eval::<f64>(&[3.0]), 6.0);
}

#[test]
fn integrals_and_sums() {
    // Leibniz: d/dx ∫_0^x t² dt = x².
    let e = derivative(&parse_expr("int_0^x t^2 dt").unwrap(), "x").unwrap();
    assert_eq!(to_text(&e), canon("x^2"));
    // d/dx Σ_{n=1}^{3} x^n = 1 + 2x + 3x².
    let e = derivative(&parse_expr("sum_{n=1}^{3} x^n").unwrap(), "x").unwrap();
    let t = Tape::compile(&e, &["x"]).unwrap();
    assert!((t.eval::<f64>(&[2.0]) - 17.0).abs() < 1e-12);
}

#[test]
fn unsupported_derivatives_explain() {
    let err = derivative(&parse_expr("x!").unwrap(), "x").unwrap_err();
    assert!(err.to_string().contains("factorial"), "{err}");
    let s = parse_statement("z = d/dx (x!)").unwrap();
    assert!(classify(&s).unwrap_err().to_string().contains("factorial"));
}

/// Every built-in function: the symbolic derivative agrees with dual numbers at several points.
#[test]
fn agrees_with_automatic_differentiation() {
    // REQ: IN-2, T-1
    let exprs = [
        "sin(x y) + cos(x) - tan(y/3)",
        "sec(x/4) + csc(1 + x/5) + cot(1 + y/4)",
        "asin(x/4) + acos(y/5) + atan(x y)",
        "asec(2 + x^2) + acsc(2 + y^2) + acot(x)",
        "sinh(x/2) cosh(y/3) + tanh(x y)",
        "sech(x) + csch(1 + y^2) + coth(1 + x^2)",
        "asinh(x y) + acosh(2 + x^2) + atanh(y/5)",
        "exp(x/3) ln(2 + y^2) + log(3 + x^2)",
        "log_2(1 + x^2) + log_(2 + y^2)(3 + x^2)",
        "sqrt(1 + x^2 y^2) + root(3, x + 5) + abs(x - 0.1)",
        "x^y + (1 + x^2)^(sin y)",
        "min(x, y, 0.3) + max(x^2, y)",
        "mod(x^2 + 7, 3) + atan2(y, x)",
        "(x^2 + 1)/(y^2 + 2) - x/(1 + y^2)^3",
        "{x > 0: x^3, y^2 x} + 2^x e^(x y)",
    ];
    let pts = [[0.37, 1.21], [-0.83, 0.45], [1.6, -0.7]];
    for text in exprs {
        let e = parse_expr(text).unwrap();
        let f = Tape::compile(&e, &["x", "y"]).unwrap();
        for (k, var) in ["x", "y"].iter().enumerate() {
            let de = derivative(&e, var).unwrap_or_else(|err| panic!("{text}: {err}"));
            let t = Tape::compile(&de, &["x", "y"]).unwrap();
            for p in pts {
                let want: Dual<2> = f.eval(&[Dual::var(p[0], 0), Dual::var(p[1], 1)]);
                let got = t.eval::<f64>(&p);
                let w = want.d[k];
                assert!(
                    (got - w).abs() < 1e-8 * w.abs().max(1.0) || (got.is_nan() && w.is_nan()),
                    "d/d{var} {text} at {p:?}: {got} vs {w}\n  = {}",
                    to_text(&de)
                );
            }
        }
    }
}
