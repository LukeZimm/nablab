//! LaTeX input/output (REQ: IN-7, D-17).

#![allow(clippy::unwrap_used)]

use nablab_math::{parse_statement, statement_to_latex, statement_to_text};

/// LaTeX input (as Desmos copies it, or as written in documents) → equivalent natural syntax.
const LATEX: &[(&str, &str)] = &[
    ("\\frac{1}{2}x", "1/2*x"),
    ("\\frac{1}{2x}", "1/(2x)"),
    ("\\frac{x+1}{y}", "(x+1)/y"),
    ("\\sqrt{x^2+y^2}", "sqrt(x^2+y^2)"),
    ("\\sqrt[3]{x}", "root(3,x)"),
    ("x^{2}+y^{2}=1", "x^2+y^2=1"),
    ("z=x^{2}-y^{2}", "z=x^2-y^2"),
    ("y=\\sin\\left(x\\right)", "y=sin(x)"),
    ("\\sin\\left(x\\right)y", "sin(x)*y"),
    ("\\sin^{2}x", "sin(x)^2"),
    ("\\sin^{-1}\\left(x\\right)", "asin(x)"),
    ("\\arctan x", "atan(x)"),
    ("\\theta\\cdot\\pi", "theta*pi"),
    ("2\\times3", "2*3"),
    ("\\left|x\\right|", "abs(x)"),
    ("\\ln\\left(x\\right)", "ln(x)"),
    ("\\log_{2}\\left(x\\right)", "log_2(x)"),
    ("\\operatorname{sech}\\left(x\\right)", "sech(x)"),
    ("e^{x}", "e^x"),
    ("\\int_{0}^{1}x^{2}\\,dx", "int(x^2,x,0,1)"),
    ("\\int_0^1 x^2 \\mathrm{d}x", "int(x^2,x,0,1)"),
    ("\\sum_{n=1}^{10}n^{2}", "sum(n^2,n,1,10)"),
    ("\\prod_{k=1}^{5}k", "prod(k,k,1,5)"),
    ("\\frac{d}{dx}x^{2}", "diff(x^2,x)"),
    (
        "\\frac{\\partial}{\\partial y}\\left(xy\\right)",
        "diff(x*y, y)",
    ),
    ("\\nabla\\left(xy\\right)", "grad(x*y)"),
    ("\\nabla\\cdot\\left(F\\right)", "div(F)"),
    ("\\nabla\\times\\left(F\\right)", "curl(F)"),
    ("\\left\\{x>0:x,-x\\right\\}", "{x>0: x, -x}"),
    ("x\\le1", "x<=1"),
    ("x\\geq 1", "x>=1"),
    ("\\left(1,2,3\\right)", "(1,2,3)"),
    ("\\left(\\cos t,\\sin t,t\\right)", "(cos t, sin t, t)"),
    ("\\rho=1", "rho=1"),
    ("\\varphi", "phi"),
    ("x_{1}", "x_1"),
    ("\\operatorname{slice} z=0", "slice z = 0"),
];

#[test]
fn latex_input_matches_natural_syntax() {
    let mut failures = Vec::new();
    for (latex, natural) in LATEX {
        let a = parse_statement(latex);
        let b = parse_statement(natural);
        match (&a, &b) {
            (Ok(a), Ok(b)) if a == b => {}
            _ => failures.push(format!("{latex:?} vs {natural:?}:\n  {a:?}\n  {b:?}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn latex_output_examples() {
    let cases = [
        ("x^2 + y^2 = 1", "x^{2}+y^{2} = 1"),
        ("1/(2x)", "\\frac{1}{2\\cdot x}"),
        ("sqrt(x) + root(3, y)", "\\sqrt{x}+\\sqrt[3]{y}"),
        ("sin(theta)", "\\sin\\left(\\theta\\right)"),
        ("|x|", "\\left|x\\right|"),
        (
            "z = x y {x > 0}",
            "z = x\\cdot y\\cdot \\left\\{x > 0\\right\\}",
        ),
    ];
    for (natural, latex) in cases {
        let s = parse_statement(natural).unwrap();
        assert_eq!(statement_to_latex(&s), latex, "for {natural}");
    }
}

#[test]
fn every_latex_case_round_trips_through_both_printers() {
    for (latex, _) in LATEX {
        let s = parse_statement(latex).unwrap();
        let via_latex = parse_statement(&statement_to_latex(&s)).unwrap();
        assert_eq!(via_latex, s, "LaTeX round trip of {latex}");
        let via_text = parse_statement(&statement_to_text(&s)).unwrap();
        assert_eq!(via_text, s, "text round trip of {latex}");
    }
}
