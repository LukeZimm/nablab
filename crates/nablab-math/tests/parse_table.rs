//! Parser behaviour table (REQ: IN-1, IN-2, IN-3, IN-4).
//!
//! Each case says "typing A means the same as the explicit form B" — both must parse to the same AST.

#![allow(clippy::unwrap_used)]

use nablab_math::{ParseErrorKind as K, parse_statement};

/// Predicate on the expected error.
type Check = fn(&K) -> bool;

const EQUIVALENT: &[(&str, &str)] = &[
    // implicit multiplication
    ("2x", "2*x"),
    ("xy", "x*y"),
    ("2xy", "2*x*y"),
    ("xyz", "x*y*z"),
    ("2(x+1)", "2*(x+1)"),
    ("(x+1)(x-1)", "(x+1)*(x-1)"),
    ("x(y)", "x*y"),
    ("(x)(y)(z)", "x*y*z"),
    ("2(3)", "2*3"),
    ("2pi", "2*pi"),
    ("2pir", "2*pi*r"),
    ("pix", "pi*x"),
    ("ex", "e*x"),
    ("xe^x", "x*e^x"),
    ("x(y+1)^2", "x*((y+1)^2)"),
    ("sin(x)cos(x)", "sin(x)*cos(x)"),
    (".5x", "0.5*x"),
    ("2.50", "2.5"),
    // precedence & associativity
    ("1/2x", "1/(2*x)"),
    ("1/2*x", "(1/2)*x"),
    ("x/y/z", "(x/y)/z"),
    ("x-y-z", "(x-y)-z"),
    ("x^y^z", "x^(y^z)"),
    ("2^3^2", "2^(3^2)"),
    ("2^-x", "2^(-x)"),
    ("-x^2", "-(x^2)"),
    ("-2x", "-(2*x)"),
    ("-x-y", "(-x)-y"),
    ("x*-y", "x*(-y)"),
    ("x--y", "x-(-y)"),
    ("+x", "x"),
    ("x^2y", "(x^2)*y"),
    ("x^{2y}", "x^(2*y)"),
    ("2x^2", "2*(x^2)"),
    ("x^2+2x+1", "(x^2)+(2*x)+1"),
    ("e^-x^2", "e^(-(x^2))"),
    ("x!y", "(x!)*y"),
    ("2x!", "2*(x!)"),
    ("x^2!", "x^(2!)"),
    ("  x  +  y ", "x+y"),
    // functions
    ("sin x", "sin(x)"),
    ("sinx", "sin(x)"),
    ("sin 2x", "sin(2*x)"),
    ("sin xy", "sin(x*y)"),
    ("sin x cos y", "sin(x)*cos(y)"),
    ("sin(x)y", "sin(x)*y"),
    ("sin x^2", "sin(x^2)"),
    ("sin -x", "sin(-x)"),
    ("sin x/2", "sin(x)/2"),
    ("sin(x)/2y", "sin(x)/(2*y)"),
    ("sin(x)^2", "(sin(x))^2"),
    ("sin^2 x", "(sin(x))^2"),
    ("sin^2(x)", "sin(x)^2"),
    ("sin^-1 x", "asin(x)"),
    ("sin^{-1}(x)", "asin(x)"),
    ("cos^-1 x", "acos(x)"),
    ("tanh^-1 x", "atanh(x)"),
    ("arcsin x", "asin(x)"),
    ("arctan(x)", "atan(x)"),
    ("cosh x", "cosh(x)"),
    ("sinhx", "sinh(x)"),
    ("acosh x", "acosh(x)"),
    ("arsinh x", "asinh(x)"),
    ("sec x", "sec(x)"),
    ("csc x", "csc(x)"),
    ("cot x tan y", "cot(x)*tan(y)"),
    ("sech x", "sech(x)"),
    ("ln x + 1", "ln(x) + 1"),
    ("ln 2x", "ln(2*x)"),
    ("lnx", "ln(x)"),
    ("log x", "log(x)"),
    ("log_2 x", "log_(2)(x)"),
    ("log_{10}(x)", "log_(10)(x)"),
    ("exp x", "exp(x)"),
    ("sqrt x", "sqrt(x)"),
    ("sqrtx", "sqrt(x)"),
    ("sqrt(x)y", "sqrt(x)*y"),
    ("√x", "sqrt(x)"),
    ("√(x+1)", "sqrt(x+1)"),
    ("nthroot(3, x)", "root(3, x)"),
    ("min(x, y, z)", "min(x,y,z)"),
    ("atan2(y, x)", "atan2(y,x)"),
    ("abs(x)", "|x|"),
    ("|x|y", "abs(x)*y"),
    ("2|x|", "2*abs(x)"),
    ("|x-|y||", "abs(x - abs(y))"),
    ("sign x", "sign(x)"),
    ("sgn x", "sign(x)"),
    ("floor(x/2)", "floor(x / 2)"),
    ("mod(x, 3)", "mod(x,3)"),
    // Greek, constants, subscripts, coordinates
    ("θ", "theta"),
    ("2θ", "2*theta"),
    ("rcos(theta)", "r*cos(theta)"),
    ("rhosin(phi)", "rho*sin(phi)"),
    ("ρ", "rho"),
    ("φ", "phi"),
    ("ϕ", "phi"),
    ("τ", "tau"),
    ("π r^2", "pi*r^2"),
    ("x_1 y", "x_1*y"),
    ("x_{10}", "x_10"),
    ("a_b", "a_b"),
    // unicode operators
    ("x·y", "x*y"),
    ("x×y", "x*y"),
    ("x÷y", "x/y"),
    ("x−y", "x-y"),
    // relations
    ("x^2+y^2+z^2=1", "(x^2)+(y^2)+(z^2) = 1"),
    ("sin(x)y = cos(zy)", "sin(x)*y = cos(z*y)"),
    ("x+y+z=1", "(x+y)+z = 1"),
    ("z<=x", "z <= x"),
    ("x≤1", "x<=1"),
    ("x≥1", "x>=1"),
    ("0<x<1", "0 < x < 1"),
    ("x=1, y=2", "x = 1 , y = 2"),
    // piecewise & restrictions
    ("{x>0: x, -x}", "{x > 0: x, -x}"),
    ("{x<0: -1, x>0: 1, 0}", "{x < 0: -1, x > 0: 1, 0}"),
    ("z = xy {x > 0}", "z = x*y*{x>0}"),
    // REQ: D-43 — a trailing restriction applies to the whole last expression.
    ("z = x y / 10 {x > 0}", "z = (x*y/10)*{x>0}"),
    ("z = x + y {y < 1}", "z = (x + y)*{y<1}"),
    ("z = -x^2 {x > 0}", "z = (-x^2)*{x>0}"),
    ("z = sin x {x > 0}", "z = sin(x)*{x>0}"),
    ("x^2 + y^2 = 4 {z > 0}", "x^2 + y^2 = 4*{z>0}"),
    ("z = x {x > 0} + y", "z = x*{x>0} + y"),
    ("{0<x<1}", "{0 < x < 1}"),
    // calculus
    ("d/dx x^2", "diff(x^2, x)"),
    ("d/dx(x^2)", "diff(x^2, x)"),
    ("d/dy sin(xy)", "diff(sin(x*y), y)"),
    ("∂/∂x (xy)", "diff(x*y, x)"),
    ("d/dtheta cos theta", "diff(cos(theta), theta)"),
    ("int_0^1 x^2 dx", "int(x^2, x, 0, 1)"),
    ("int_0^pi sin(x) dx", "int(sin(x), x, 0, pi)"),
    ("int_{-1}^{1} x dx", "int(x, x, -1, 1)"),
    ("∫_0^1 x+1 dx", "int(x+1, x, 0, 1)"),
    ("int_0^1 x dx + 1", "int(x, x, 0, 1) + 1"),
    (
        "int_0^1 int_0^1 xy dx dy",
        "int(int(x*y, x, 0, 1), y, 0, 1)",
    ),
    ("sum_{n=1}^{10} n^2", "sum(n^2, n, 1, 10)"),
    ("sum_(n=1)^10 1/n", "sum(1/n, n, 1, 10)"),
    ("sum_{n=1}^{10} n + 1", "sum(n, n, 1, 10) + 1"),
    ("prod_{k=1}^{5} k", "prod(k, k, 1, 5)"),
    ("Σ_{n=0}^{3} x^n", "sum(x^n, n, 0, 3)"),
    ("∏_{k=1}^{3} (x+k)", "prod(x+k, k, 1, 3)"),
    ("grad(x^2+y^2)", "grad (x^2+y^2)"),
    ("∇(xy)", "grad(x*y)"),
    ("div((y, -x, z))", "div (y, -x, z)"),
    ("∇·(y, -x, z)", "div((y, -x, z))"),
    ("curl(F)", "curl (F)"),
    ("∇×(y, -x, z)", "curl((y, -x, z))"),
    // tuples
    ("(1, 2, 3)", "(1,2,3)"),
    ("(cos t, sin t, t)", "(cos(t), sin(t), t)"),
    ("(u cos v, u sin v, u)", "(u*cos(v), u*sin(v), u)"),
    // slice
    ("slice z = 0", "slice z=0"),
    ("slice x + 2y - z = 3", "slice x + 2*y - z = 3"),
];

#[test]
fn equivalence_table() {
    assert!(
        EQUIVALENT.len() >= 100,
        "table has {} cases",
        EQUIVALENT.len()
    );
    let mut failures = Vec::new();
    for (typed, explicit) in EQUIVALENT {
        let a = parse_statement(typed);
        let b = parse_statement(explicit);
        match (&a, &b) {
            (Ok(a), Ok(b)) if a == b => {}
            _ => failures.push(format!("{typed:?} vs {explicit:?}:\n  {a:?}\n  {b:?}")),
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn error_table() {
    let cases: &[(&str, Check)] = &[
        ("", |k| matches!(k, K::Empty)),
        ("   ", |k| matches!(k, K::Empty)),
        ("x +", |k| matches!(k, K::UnexpectedEnd { .. })),
        ("(x", |k| matches!(k, K::UnexpectedEnd { .. })),
        ("x)", |k| matches!(k, K::UnexpectedToken { .. })),
        ("2 +* 3", |k| matches!(k, K::UnexpectedToken { .. })),
        ("sin", |k| matches!(k, K::MissingArgument(_))),
        ("sin + 1", |k| matches!(k, K::MissingArgument(_))),
        ("x $ y", |k| matches!(k, K::UnexpectedChar('$'))),
        ("x ? y", |k| matches!(k, K::UnexpectedChar('?'))),
        ("\\mathbb{R}", |k| matches!(k, K::UnknownCommand(_))),
        ("atan2(x)", |k| {
            matches!(k, K::WrongArgumentCount { found: 1, .. })
        }),
        ("root(x)", |k| matches!(k, K::WrongArgumentCount { .. })),
        ("sqrt(x, y)", |k| {
            matches!(k, K::WrongArgumentCount { found: 2, .. })
        }),
        ("log_2(x, y)", |k| {
            matches!(k, K::WrongArgumentCount { found: 2, .. })
        }),
        ("[1, 2]", |k| matches!(k, K::Unsupported(_))),
        ("x_+", |k| matches!(k, K::InvalidSubscript)),
        ("int_0^1 x", |k| matches!(k, K::UnexpectedEnd { .. })),
        ("int x dx", |k| matches!(k, K::UnexpectedToken { .. })),
        ("sum_{n}^{3} n", |k| matches!(k, K::UnexpectedToken { .. })),
        ("{x: 1}", |k| matches!(k, K::UnexpectedToken { .. })),
        ("|x", |k| matches!(k, K::UnexpectedEnd { .. })),
        ("x slice", |k| matches!(k, K::UnexpectedToken { .. })),
        ("diff(x^2)", |k| matches!(k, K::UnexpectedToken { .. })),
        ("\\frac{1}", |k| matches!(k, K::UnexpectedEnd { .. })),
        ("x = ", |k| matches!(k, K::UnexpectedEnd { .. })),
    ];
    for (src, check) in cases {
        match parse_statement(src) {
            Ok(s) => panic!("{src:?} should fail, parsed as {s:?}"),
            Err(e) => assert!(check(&e.kind), "{src:?}: unexpected error {:?}", e.kind),
        }
    }
}

#[test]
fn error_spans_point_at_the_problem() {
    let e = parse_statement("x + )").unwrap_err();
    assert_eq!((e.span.start, e.span.end), (4, 5));
    let e = parse_statement("sin").unwrap_err();
    assert_eq!((e.span.start, e.span.end), (0, 3));
    let e = parse_statement("x +").unwrap_err();
    assert_eq!(e.span.start, 3);
}

#[test]
fn error_messages_are_friendly() {
    let msg = parse_statement("sin").unwrap_err().to_string();
    assert!(msg.contains("sin(x)"), "{msg}");
    let msg = parse_statement("atan2(x)").unwrap_err().to_string();
    assert!(msg.contains('2'), "{msg}");
}
