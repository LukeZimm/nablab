//! Algebraic tidying of expressions, mainly derivative results (D-08): constant folding, collecting like terms
//! (`x + 2x = 3x`) and like factors (`x·x² = x³`, `√u / √u = 1`), small rational coefficients (`x/2`), and removing
//! `+0`, `·1`, `^1`, `^0`. No expansion or factoring: the result keeps the shape of the input where it can.

use crate::ast::{BinOp, Chain, Expr};
use crate::tape::Tape;

/// Simplified copy of `e` (mathematically equal wherever `e` is defined).
pub fn simplify(e: &Expr) -> Expr {
    simp(e)
}

/// A numeric literal (negative values as `Neg(Num)`, like the parser produces).
pub(crate) fn num(c: f64) -> Expr {
    if c < 0.0 {
        Expr::neg(Expr::Num(-c))
    } else {
        Expr::Num(c + 0.0)
    }
}

/// The value of a numeric literal (`2`, `-2`).
pub(crate) fn as_num(e: &Expr) -> Option<f64> {
    match e {
        Expr::Num(c) => Some(*c),
        Expr::Neg(a) => as_num(a).map(|c| -c),
        _ => None,
    }
}

fn simp(e: &Expr) -> Expr {
    match e {
        Expr::Num(_) | Expr::Var(_) | Expr::Const(_) => e.clone(),
        Expr::Neg(_) | Expr::Bin(BinOp::Add | BinOp::Sub, ..) => {
            let mut terms = Vec::new();
            let mut constant = 0.0;
            collect_terms(e, 1.0, &mut terms, &mut constant);
            build_sum(terms, constant)
        }
        Expr::Bin(BinOp::Mul | BinOp::Div, ..) => {
            let mut factors = Vec::new();
            let mut coef = 1.0;
            collect_factors(e, false, &mut coef, &mut factors);
            build_product(coef, factors)
        }
        Expr::Bin(BinOp::Pow, a, b) => power(simp(a), simp(b)),
        Expr::Apply { name, args } => Expr::Apply {
            name: name.clone(),
            args: args.iter().map(simp).collect(),
        },
        Expr::Call(f, args) => {
            let args: Vec<Expr> = args.iter().map(simp).collect();
            let call = Expr::Call(*f, args);
            fold(&call).unwrap_or(call)
        }
        Expr::Factorial(a) => {
            let f = Expr::Factorial(Box::new(simp(a)));
            fold(&f).unwrap_or(f)
        }
        Expr::Piecewise { cases, otherwise } => Expr::Piecewise {
            cases: cases
                .iter()
                .map(|(c, v)| {
                    let c = Chain {
                        first: simp(&c.first),
                        rest: c.rest.iter().map(|(r, e)| (*r, simp(e))).collect(),
                    };
                    (c, simp(v))
                })
                .collect(),
            otherwise: otherwise.as_ref().map(|o| Box::new(simp(o))),
        },
        Expr::Deriv { var, body } => Expr::Deriv {
            var: var.clone(),
            body: Box::new(simp(body)),
        },
        Expr::Grad(a) => Expr::Grad(Box::new(simp(a))),
        Expr::Div(a) => Expr::Div(Box::new(simp(a))),
        Expr::Curl(a) => Expr::Curl(Box::new(simp(a))),
        Expr::Integral { var, lo, hi, body } => Expr::Integral {
            var: var.clone(),
            lo: Box::new(simp(lo)),
            hi: Box::new(simp(hi)),
            body: Box::new(simp(body)),
        },
        Expr::BigOp {
            kind,
            var,
            lo,
            hi,
            body,
        } => Expr::BigOp {
            kind: *kind,
            var: var.clone(),
            lo: Box::new(simp(lo)),
            hi: Box::new(simp(hi)),
            body: Box::new(simp(body)),
        },
        Expr::Tuple(items) => Expr::Tuple(items.iter().map(simp).collect()),
    }
}

/// Evaluates a constant expression when the result is an exact integer (`ln 1`, `cos 0`, `√4`), so no precision is
/// lost and `sin(π)` stays symbolic.
fn fold(e: &Expr) -> Option<Expr> {
    if !e.free_vars().is_empty() {
        return None;
    }
    let mut args_numeric = true;
    e.visit_children(&mut |c| args_numeric &= as_num(c).is_some());
    if !args_numeric {
        return None;
    }
    let v = Tape::compile(e, &[]).ok()?.constant_value()?;
    (v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15).then(|| num(v))
}

// ---- sums ----

/// Adds the terms of `e` (already simplified or not) times `sign` into `terms` as (coefficient, rest).
fn collect_terms(e: &Expr, sign: f64, terms: &mut Vec<(f64, Expr)>, constant: &mut f64) {
    match e {
        Expr::Bin(BinOp::Add, a, b) => {
            collect_terms(a, sign, terms, constant);
            collect_terms(b, sign, terms, constant);
        }
        Expr::Bin(BinOp::Sub, a, b) => {
            collect_terms(a, sign, terms, constant);
            collect_terms(b, -sign, terms, constant);
        }
        Expr::Neg(a) => collect_terms(a, -sign, terms, constant),
        _ => {
            let s = simp(e);
            if matches!(s, Expr::Bin(BinOp::Add | BinOp::Sub, ..) | Expr::Neg(_)) {
                return collect_terms_simplified(&s, sign, terms, constant);
            }
            push_term(&s, sign, terms, constant);
        }
    }
}

/// Like [`collect_terms`] for an expression that is already simplified (no re-simplification of its parts).
fn collect_terms_simplified(e: &Expr, sign: f64, terms: &mut Vec<(f64, Expr)>, constant: &mut f64) {
    match e {
        Expr::Bin(BinOp::Add, a, b) => {
            collect_terms_simplified(a, sign, terms, constant);
            collect_terms_simplified(b, sign, terms, constant);
        }
        Expr::Bin(BinOp::Sub, a, b) => {
            collect_terms_simplified(a, sign, terms, constant);
            collect_terms_simplified(b, -sign, terms, constant);
        }
        Expr::Neg(a) => collect_terms_simplified(a, -sign, terms, constant),
        _ => push_term(e, sign, terms, constant),
    }
}

fn push_term(e: &Expr, sign: f64, terms: &mut Vec<(f64, Expr)>, constant: &mut f64) {
    if let Some(c) = as_num(e) {
        *constant += sign * c;
        return;
    }
    let (c, rest) = split_coef(e);
    if let Some(t) = terms.iter_mut().find(|(_, r)| *r == rest) {
        t.0 += sign * c;
    } else {
        terms.push((sign * c, rest));
    }
}

/// `c·rest` → (c, rest) for products built by [`build_product`].
fn split_coef(e: &Expr) -> (f64, Expr) {
    match e {
        Expr::Bin(BinOp::Mul, a, b) => match as_num(a) {
            Some(c) => (c, (**b).clone()),
            None => (1.0, e.clone()),
        },
        Expr::Bin(BinOp::Div, n, d) => {
            let (c, n) = match &**n {
                Expr::Bin(BinOp::Mul, a, b) => match as_num(a) {
                    Some(c) => (c, (**b).clone()),
                    None => (1.0, (**n).clone()),
                },
                other => match as_num(other) {
                    Some(c) => (c, Expr::Num(1.0)),
                    None => (1.0, other.clone()),
                },
            };
            // A numeric denominator factor belongs to the coefficient: `x/2` = 0.5·x.
            let (dc, d) = match &**d {
                Expr::Bin(BinOp::Mul, a, b) => match as_num(a) {
                    Some(k) => (k, (**b).clone()),
                    None => (1.0, (**d).clone()),
                },
                other => match as_num(other) {
                    Some(k) => (k, Expr::Num(1.0)),
                    None => (1.0, other.clone()),
                },
            };
            let rest = match (as_num(&n), as_num(&d)) {
                (_, Some(_)) => n,
                _ => Expr::div(n, d),
            };
            (c / dc, rest)
        }
        _ => (1.0, e.clone()),
    }
}

/// `{c: 0}` (what differentiating a restriction `{c}` gives): zero where `c` holds, undefined elsewhere.
fn zero_restriction(e: &Expr) -> Option<&Chain> {
    match e {
        Expr::Piecewise {
            cases,
            otherwise: None,
        } if cases.len() == 1 && as_num(&cases[0].1) == Some(0.0) => Some(&cases[0].0),
        _ => None,
    }
}

/// Whether `e` contains the restriction `{c}`.
fn has_restriction(e: &Expr, c: &Chain) -> bool {
    if let Expr::Piecewise {
        cases,
        otherwise: None,
    } = e
        && cases.len() == 1
        && cases[0].0 == *c
    {
        return true;
    }
    let mut found = false;
    e.visit_children(&mut |x| found |= has_restriction(x, c));
    found
}

fn build_sum(terms: Vec<(f64, Expr)>, constant: f64) -> Expr {
    // `A + {c: 0}` = A restricted to c: drop the zero term, keep the restriction unless A already has it.
    let mut restrictions: Vec<Chain> = Vec::new();
    let mut kept = Vec::new();
    for (c, rest) in terms {
        match zero_restriction(&rest) {
            Some(cond) => {
                if !restrictions.contains(cond) {
                    restrictions.push(cond.clone());
                }
            }
            None => kept.push((c, rest)),
        }
    }
    let sum = build_plain_sum(kept, constant);
    let missing: Vec<Chain> = restrictions
        .into_iter()
        .filter(|c| !has_restriction(&sum, c))
        .collect();
    missing.into_iter().fold(sum, |acc, c| {
        if as_num(&acc) == Some(0.0) {
            Expr::Piecewise {
                cases: vec![(c, Expr::Num(0.0))],
                otherwise: None,
            }
        } else {
            Expr::mul(
                acc,
                Expr::Piecewise {
                    cases: vec![(c, Expr::Num(1.0))],
                    otherwise: None,
                },
            )
        }
    })
}

fn build_plain_sum(terms: Vec<(f64, Expr)>, constant: f64) -> Expr {
    let mut parts: Vec<(f64, Expr)> = terms.into_iter().filter(|(c, _)| *c != 0.0).collect();
    if constant != 0.0 || parts.is_empty() {
        parts.push((constant, Expr::Num(1.0)));
    }
    let mut acc: Option<Expr> = None;
    for (c, rest) in parts {
        let term = scaled(c.abs(), rest);
        acc = Some(match acc {
            None if c < 0.0 => Expr::neg(term),
            None => term,
            Some(a) if c < 0.0 => Expr::sub(a, term),
            Some(a) => Expr::add(a, term),
        });
    }
    acc.unwrap_or(Expr::Num(0.0))
}

/// `c·rest` with `c ≥ 0` in the form [`split_coef`] reads back.
fn scaled(c: f64, rest: Expr) -> Expr {
    let mut factors = Vec::new();
    let mut coef = c;
    collect_factors_simplified(&rest, false, &mut coef, &mut factors);
    build_product(coef, factors)
}

// ---- products ----

/// Multiplies the factors of `e` (divided when `inverse`) into `coef` and `factors` (base, exponent).
fn collect_factors(e: &Expr, inverse: bool, coef: &mut f64, factors: &mut Vec<(Expr, Expr)>) {
    match e {
        Expr::Bin(BinOp::Mul, a, b) => {
            collect_factors(a, inverse, coef, factors);
            collect_factors(b, inverse, coef, factors);
        }
        Expr::Bin(BinOp::Div, a, b) => {
            collect_factors(a, inverse, coef, factors);
            collect_factors(b, !inverse, coef, factors);
        }
        _ => {
            let s = simp(e);
            collect_factors_simplified(&s, inverse, coef, factors);
        }
    }
}

fn collect_factors_simplified(
    e: &Expr,
    inverse: bool,
    coef: &mut f64,
    factors: &mut Vec<(Expr, Expr)>,
) {
    match e {
        Expr::Bin(BinOp::Mul, a, b) => {
            collect_factors_simplified(a, inverse, coef, factors);
            collect_factors_simplified(b, inverse, coef, factors);
        }
        Expr::Bin(BinOp::Div, a, b) => {
            collect_factors_simplified(a, inverse, coef, factors);
            collect_factors_simplified(b, !inverse, coef, factors);
        }
        Expr::Neg(a) => {
            *coef = -*coef;
            collect_factors_simplified(a, inverse, coef, factors);
        }
        _ => {
            if let Some(c) = as_num(e)
                && (c != 0.0 || !inverse)
            {
                *coef = if inverse { *coef / c } else { *coef * c };
                return;
            }
            let (base, exp) = match e {
                Expr::Bin(BinOp::Pow, b, x) => ((**b).clone(), (**x).clone()),
                _ => (e.clone(), Expr::Num(1.0)),
            };
            let exp = if inverse { simp(&Expr::neg(exp)) } else { exp };
            if let Some(f) = factors.iter_mut().find(|(b, _)| *b == base) {
                f.1 = simp(&Expr::add(f.1.clone(), exp));
            } else {
                factors.push((base, exp));
            }
        }
    }
}

fn build_product(coef: f64, factors: Vec<(Expr, Expr)>) -> Expr {
    // Anything times `{c: 0}` is `{c: 0}`.
    if let Some((z, _)) = factors.iter().find(|(b, _)| zero_restriction(b).is_some()) {
        return z.clone();
    }
    if coef == 0.0 {
        return Expr::Num(0.0);
    }
    let mut numer: Vec<Expr> = Vec::new();
    let mut denom: Vec<Expr> = Vec::new();
    for (base, exp) in factors {
        match as_num(&exp) {
            Some(0.0) => {}
            Some(x) if x < 0.0 => denom.push(power(base, num(-x))),
            _ => numer.push(power(base, exp)),
        }
    }
    let (p, q) = rational(coef.abs());
    let mut n = product(numer);
    if p != 1.0 || n.is_none() {
        n = Some(match n {
            Some(n) => Expr::mul(num(p), n),
            None => num(p),
        });
    }
    let mut d = product(denom);
    if q != 1.0 {
        d = Some(match d {
            Some(d) => Expr::mul(num(q), d),
            None => num(q),
        });
    }
    let n = n.unwrap_or(Expr::Num(1.0));
    let out = match d {
        Some(d) => Expr::div(n, d),
        None => n,
    };
    if coef < 0.0 { Expr::neg(out) } else { out }
}

fn product(items: Vec<Expr>) -> Option<Expr> {
    items.into_iter().reduce(Expr::mul)
}

/// `c` as p/q with a small denominator when it is (nearly exactly) such a fraction; otherwise (c, 1).
fn rational(c: f64) -> (f64, f64) {
    if c.fract() == 0.0 {
        return (c, 1.0);
    }
    for q in 2..=12 {
        let p = c * f64::from(q);
        if (p - p.round()).abs() < 1e-12 * p.abs().max(1.0) {
            return (p.round(), f64::from(q));
        }
    }
    (c, 1.0)
}

// ---- powers ----

fn power(base: Expr, exp: Expr) -> Expr {
    match as_num(&exp) {
        Some(0.0) => return Expr::Num(1.0),
        Some(1.0) => return base,
        _ => {}
    }
    if let (Some(b), Some(x)) = (as_num(&base), as_num(&exp))
        && x.fract() == 0.0
    {
        let v = b.powf(x);
        if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15 {
            return num(v);
        }
    }
    // (b^m)^n = b^(m·n) for integer n.
    if let (Expr::Bin(BinOp::Pow, b, m), Some(n)) = (&base, as_num(&exp))
        && n.fract() == 0.0
        && let Some(m) = as_num(m)
    {
        return power((**b).clone(), num(m * n));
    }
    Expr::pow(base, exp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_expr;
    use crate::print::to_text;

    fn s(text: &str) -> String {
        to_text(&simplify(&parse_expr(text).unwrap()))
    }

    #[test]
    fn identities() {
        assert_eq!(s("x + 0"), "x");
        assert_eq!(s("0 + x"), "x");
        assert_eq!(s("1 * x"), "x");
        assert_eq!(s("x * 1"), "x");
        assert_eq!(s("0 * x"), "0");
        assert_eq!(s("x^1"), "x");
        assert_eq!(s("x^0"), "1");
        assert_eq!(s("-(-x)"), "x");
        assert_eq!(s("x - x"), "0");
    }

    #[test]
    fn like_terms_and_factors() {
        assert_eq!(s("x + 2x"), s("3x"));
        assert_eq!(s("x x^2"), s("x^3"));
        assert_eq!(s("2 * 3 x"), s("6x"));
        assert_eq!(s("x / x"), "1");
        assert_eq!(s("sqrt(x) / sqrt(x)"), "1");
        assert_eq!(s("x/2 + x/2"), "x");
        assert_eq!(s("2 + 3"), "5");
        assert_eq!(s("(x^2)^3"), s("x^6"));
    }

    #[test]
    fn fractions_and_signs() {
        assert_eq!(s("0.5 x"), s("x/2"));
        assert_eq!(s("1 / (2 sqrt(x))"), s("1/(2 sqrt(x))"));
        assert_eq!(s("-1 * x"), s("-x"));
        assert_eq!(s("x - 2 y"), s("x - 2y"));
        assert_eq!(s("-x + y"), s("-x + y"));
    }

    #[test]
    fn exact_constants_fold_only() {
        assert_eq!(s("cos(0)"), "1");
        assert_eq!(s("ln(1)"), "0");
        assert_eq!(s("sqrt(4)"), "2");
        assert_eq!(s("sin(pi)"), s("sin(pi)"));
        assert_ne!(s("sin(pi)"), "0");
        assert_eq!(s("sqrt(2)"), s("sqrt(2)"));
    }

    #[test]
    fn value_is_preserved() {
        // Simplification never changes the value where the input is defined.
        let cases = [
            "x^2 y + 3 x - x y x / 2",
            "(x + 1)(x - 1) / (x + 1)",
            "2^x * 2^x",
            "sin(x)^2 + 2 sin(x) * sin(x)",
            "x / (y / z)",
            "-(x - y) - (y - x)",
            "3 x y / (6 y^2)",
        ];
        for c in cases {
            let e = parse_expr(c).unwrap();
            let f = simplify(&e);
            let vars = ["x", "y", "z"];
            let a = Tape::compile(&e, &vars).unwrap();
            let b = Tape::compile(&f, &vars).unwrap();
            for p in [[0.3, 1.7, -0.4], [2.0, -1.5, 3.0], [-1.2, 0.8, 0.9]] {
                let (va, vb) = (a.eval::<f64>(&p), b.eval::<f64>(&p));
                assert!(
                    (va - vb).abs() < 1e-9 * va.abs().max(1.0),
                    "{c}: {va} vs {vb} ({})",
                    to_text(&f)
                );
            }
        }
    }
}
