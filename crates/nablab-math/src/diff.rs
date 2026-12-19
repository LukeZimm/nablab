//! Symbolic differentiation (REQ: IN-2; D-08): `d/dx`, `∂/∂x` and `∇` are replaced by their derivatives before
//! classification and compilation, so derivative rows plot and evaluate like any other expression.
//!
//! Coordinates (D-03): differentiating with respect to x or y (or z, when the body uses spherical ρ/φ) first rewrites
//! r, ρ, θ, φ in Cartesian form, so `d/dx (r^2)` = 2x. Differentiating with respect to r, θ, ρ or φ needs a body in
//! the same coordinates; `∇` always gives Cartesian components.

use std::fmt;

use crate::ast::{BigOpKind, BinOp, Chain, Expr, Statement};
use crate::classify::to_cartesian;
use crate::names::{Constant, Func};
use crate::simplify::{num, simplify};

#[derive(Debug, Clone, PartialEq)]
pub enum DiffError {
    /// No derivative rule (e.g. `x!`).
    Unsupported(String),
    /// d/dθ of an expression written in x, y, z.
    MixedCoordinates(String),
}

impl fmt::Display for DiffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiffError::Unsupported(what) => write!(f, "Can't differentiate {what} yet"),
            DiffError::MixedCoordinates(var) => write!(
                f,
                "To differentiate with respect to {var}, write the expression in the same coordinates"
            ),
        }
    }
}

impl std::error::Error for DiffError {}

const CARTESIAN: [&str; 3] = ["x", "y", "z"];
const POLAR: [&str; 4] = ["r", "theta", "rho", "phi"];

/// Whether `e` contains `d/dx`, `∂` or `∇` anywhere.
pub fn has_derivatives(e: &Expr) -> bool {
    if matches!(
        e,
        Expr::Deriv { .. } | Expr::Grad(_) | Expr::Div(_) | Expr::Curl(_)
    ) {
        return true;
    }
    let mut found = false;
    e.visit_children(&mut |c| found |= has_derivatives(c));
    found
}

/// Whether any expression of the statement contains a derivative.
pub fn statement_has_derivatives(s: &Statement) -> bool {
    let chains: Vec<&Chain> = match s {
        Statement::Relations(cs) => cs.iter().collect(),
        Statement::Slice(c) => vec![c],
        Statement::Integrate { integrand, region } => {
            return has_derivatives(integrand)
                || region.iter().any(|c| c.exprs().any(has_derivatives));
        }
        Statement::LineIntegral { integrand, path } => {
            return has_derivatives(integrand) || path.exprs().into_iter().any(has_derivatives);
        }
        Statement::SurfaceIntegral { integrand, surface } => {
            return has_derivatives(integrand) || surface.exprs().into_iter().any(has_derivatives);
        }
    };
    chains.iter().any(|c| c.exprs().any(has_derivatives))
}

/// Replaces every derivative in `e` with its (simplified) result.
pub fn expand_derivatives(e: &Expr) -> Result<Expr, DiffError> {
    Ok(match e {
        Expr::Deriv { var, body } => {
            let body = expand_derivatives(body)?;
            derivative(&body, var)?
        }
        Expr::Grad(body) => {
            let body = expand_derivatives(body)?;
            gradient(&body)?
        }
        Expr::Div(body) => divergence(&expand_derivatives(body)?)?,
        Expr::Curl(body) => curl(&expand_derivatives(body)?)?,
        _ => map_children(e, &mut |c| expand_derivatives(c))?,
    })
}

/// The statement with every derivative expanded.
pub fn expand_statement(s: &Statement) -> Result<Statement, DiffError> {
    let chain = |c: &Chain| -> Result<Chain, DiffError> {
        Ok(Chain {
            first: expand_derivatives(&c.first)?,
            rest: c
                .rest
                .iter()
                .map(|(r, e)| Ok((*r, expand_derivatives(e)?)))
                .collect::<Result<_, DiffError>>()?,
        })
    };
    Ok(match s {
        Statement::Relations(cs) => {
            Statement::Relations(cs.iter().map(chain).collect::<Result<_, _>>()?)
        }
        Statement::Slice(c) => Statement::Slice(chain(c)?),
        Statement::Integrate { integrand, region } => Statement::Integrate {
            integrand: expand_derivatives(integrand)?,
            region: region.iter().map(chain).collect::<Result<_, _>>()?,
        },
        Statement::LineIntegral { integrand, path } => Statement::LineIntegral {
            integrand: expand_derivatives(integrand)?,
            path: path.try_map(&mut |e| expand_derivatives(e))?,
        },
        Statement::SurfaceIntegral { integrand, surface } => Statement::SurfaceIntegral {
            integrand: expand_derivatives(integrand)?,
            surface: surface.try_map(&mut |e| expand_derivatives(e))?,
        },
    })
}

/// ∂`body`/∂`var`, simplified. `body` must not contain unexpanded derivatives.
pub fn derivative(body: &Expr, var: &str) -> Result<Expr, DiffError> {
    let vars = body.free_vars();
    let polar = vars.iter().any(|v| POLAR.contains(&v.as_str()));
    let spherical = vars.contains("rho") || vars.contains("phi");
    let body = if polar && (var == "x" || var == "y" || (var == "z" && spherical)) {
        to_cartesian(body)
    } else if POLAR.contains(&var) && vars.iter().any(|v| v == "x" || v == "y") {
        return Err(DiffError::MixedCoordinates(display_name(var).into()));
    } else {
        body.clone()
    };
    Ok(simplify(&d(&body, var)?))
}

/// ∇`body` in Cartesian components: (∂/∂x, ∂/∂y), plus ∂/∂z when the body depends on z (or on ρ/φ).
pub fn gradient(body: &Expr) -> Result<Expr, DiffError> {
    let cart = to_cartesian(body);
    if let Some(v) = cart
        .free_vars()
        .into_iter()
        .find(|v| !CARTESIAN.contains(&v.as_str()))
    {
        return Err(DiffError::Unsupported(format!(
            "∇ of an expression in '{v}' (use x, y, z)"
        )));
    }
    if matches!(cart, Expr::Tuple(_)) {
        return Err(DiffError::Unsupported("∇ of a vector".into()));
    }
    let n = if cart.free_vars().contains("z") { 3 } else { 2 };
    let comps = CARTESIAN[..n]
        .iter()
        .map(|v| Ok(simplify(&d(&cart, v)?)))
        .collect::<Result<Vec<_>, DiffError>>()?;
    Ok(Expr::Tuple(comps))
}

/// The three Cartesian components of a vector field `(P, Q)` or `(P, Q, R)` (a missing R is 0).
fn field_components(body: &Expr, op: &str) -> Result<[Expr; 3], DiffError> {
    let cart = to_cartesian(body);
    let Expr::Tuple(items) = &cart else {
        return Err(DiffError::Unsupported(format!(
            "{op} of a number: it needs a vector field like (P, Q, R)"
        )));
    };
    if let Some(v) = cart
        .free_vars()
        .into_iter()
        .find(|v| !CARTESIAN.contains(&v.as_str()))
    {
        return Err(DiffError::Unsupported(format!(
            "{op} of a field in '{v}' (use x, y, z)"
        )));
    }
    match items.as_slice() {
        [p, q] => Ok([p.clone(), q.clone(), Expr::num(0.0)]),
        [p, q, r] => Ok([p.clone(), q.clone(), r.clone()]),
        _ => Err(DiffError::Unsupported(format!(
            "{op} of a vector with {} components",
            items.len()
        ))),
    }
}

/// ∇·F = ∂P/∂x + ∂Q/∂y + ∂R/∂z (D-83).
pub fn divergence(body: &Expr) -> Result<Expr, DiffError> {
    let [p, q, r] = field_components(body, "div")?;
    Ok(simplify(&Expr::add(
        Expr::add(d(&p, "x")?, d(&q, "y")?),
        d(&r, "z")?,
    )))
}

/// ∇×F = (∂R/∂y − ∂Q/∂z, ∂P/∂z − ∂R/∂x, ∂Q/∂x − ∂P/∂y) (D-83).
pub fn curl(body: &Expr) -> Result<Expr, DiffError> {
    let [p, q, r] = field_components(body, "curl")?;
    let c = |a: Expr, b: Expr| simplify(&Expr::sub(a, b));
    Ok(Expr::Tuple(vec![
        c(d(&r, "y")?, d(&q, "z")?),
        c(d(&p, "z")?, d(&r, "x")?),
        c(d(&q, "x")?, d(&p, "y")?),
    ]))
}

fn display_name(var: &str) -> &str {
    match var {
        "theta" => "θ",
        "phi" => "φ",
        "rho" => "ρ",
        v => v,
    }
}

fn depends(e: &Expr, var: &str) -> bool {
    e.free_vars().contains(var)
}

fn zero() -> Expr {
    Expr::Num(0.0)
}

fn one() -> Expr {
    Expr::Num(1.0)
}

fn sq(e: Expr) -> Expr {
    Expr::pow(e, Expr::Num(2.0))
}

fn call(f: Func, a: Expr) -> Expr {
    Expr::call1(f, a)
}

/// Raw derivative (unsimplified).
fn d(e: &Expr, var: &str) -> Result<Expr, DiffError> {
    if !depends(e, var) && !matches!(e, Expr::Piecewise { .. } | Expr::Tuple(_)) {
        return Ok(zero());
    }
    Ok(match e {
        Expr::Num(_) | Expr::Const(_) => zero(),
        Expr::Var(v) => {
            if v == var {
                one()
            } else {
                zero()
            }
        }
        Expr::Neg(a) => Expr::neg(d(a, var)?),
        Expr::Bin(op, a, b) => {
            let (da, db) = (d(a, var)?, d(b, var)?);
            let (a, b) = ((**a).clone(), (**b).clone());
            match op {
                BinOp::Add => Expr::add(da, db),
                BinOp::Sub => Expr::sub(da, db),
                BinOp::Mul => Expr::add(Expr::mul(da, b), Expr::mul(a, db)),
                BinOp::Div => {
                    Expr::div(Expr::sub(Expr::mul(da, b.clone()), Expr::mul(a, db)), sq(b))
                }
                BinOp::Pow => pow_rule(a, b, da, db, var),
            }
        }
        Expr::Call(f, args) => call_rule(*f, args, var)?,
        Expr::Factorial(_) => return Err(DiffError::Unsupported("x! (factorial)".into())),
        Expr::Apply { name, .. } => {
            return Err(DiffError::Unsupported(format!(
                "{name}(…) before {name} is defined"
            )));
        }
        Expr::Piecewise { cases, otherwise } => Expr::Piecewise {
            cases: cases
                .iter()
                .map(|(c, v)| Ok((c.clone(), d(v, var)?)))
                .collect::<Result<_, DiffError>>()?,
            otherwise: otherwise
                .as_ref()
                .map(|o| d(o, var).map(Box::new))
                .transpose()?,
        },
        Expr::Tuple(items) => {
            Expr::Tuple(items.iter().map(|i| d(i, var)).collect::<Result<_, _>>()?)
        }
        Expr::Deriv { var: inner, body } => {
            let first = derivative(&expand_derivatives(body)?, inner)?;
            d(&first, var)?
        }
        Expr::Grad(body) => d(&gradient(&expand_derivatives(body)?)?, var)?,
        Expr::Div(body) => d(&divergence(&expand_derivatives(body)?)?, var)?,
        Expr::Curl(body) => d(&curl(&expand_derivatives(body)?)?, var)?,
        Expr::Integral {
            var: t,
            lo,
            hi,
            body,
        } => {
            // Leibniz rule: f(hi)·hi' − f(lo)·lo' + ∫ ∂f/∂var dt (the last term only when var isn't the bound one).
            let (dlo, dhi) = (d(lo, var)?, d(hi, var)?);
            let at = |p: &Expr| body.substitute(t, p);
            let mut out = Expr::sub(Expr::mul(at(hi), dhi), Expr::mul(at(lo), dlo));
            if t != var && depends(body, var) {
                out = Expr::add(
                    out,
                    Expr::Integral {
                        var: t.clone(),
                        lo: lo.clone(),
                        hi: hi.clone(),
                        body: Box::new(d(body, var)?),
                    },
                );
            }
            out
        }
        Expr::BigOp {
            kind,
            var: n,
            lo,
            hi,
            body,
        } => {
            if n == var {
                return Ok(zero());
            }
            let db = d(body, var)?;
            match kind {
                BigOpKind::Sum => Expr::BigOp {
                    kind: BigOpKind::Sum,
                    var: n.clone(),
                    lo: lo.clone(),
                    hi: hi.clone(),
                    body: Box::new(db),
                },
                // (Π f)' = Π f · Σ f'/f
                BigOpKind::Prod => Expr::mul(
                    e.clone(),
                    Expr::BigOp {
                        kind: BigOpKind::Sum,
                        var: n.clone(),
                        lo: lo.clone(),
                        hi: hi.clone(),
                        body: Box::new(Expr::div(db, (**body).clone())),
                    },
                ),
            }
        }
    })
}

fn pow_rule(a: Expr, b: Expr, da: Expr, db: Expr, var: &str) -> Expr {
    if !depends(&b, var) {
        // b·a^(b−1)·a'
        let exp = match crate::simplify::as_num(&b) {
            Some(c) => num(c - 1.0),
            None => Expr::sub(b.clone(), one()),
        };
        return Expr::mul(Expr::mul(b, Expr::pow(a, exp)), da);
    }
    if !depends(&a, var) {
        // a^b·ln(a)·b'
        let ln_a = match a {
            Expr::Const(Constant::E) => one(),
            _ => call(Func::Ln, a.clone()),
        };
        return Expr::mul(Expr::mul(Expr::pow(a, b), ln_a), db);
    }
    // a^b·(b'·ln a + b·a'/a)
    Expr::mul(
        Expr::pow(a.clone(), b.clone()),
        Expr::add(
            Expr::mul(db, call(Func::Ln, a.clone())),
            Expr::div(Expr::mul(b, da), a),
        ),
    )
}

fn call_rule(f: Func, args: &[Expr], var: &str) -> Result<Expr, DiffError> {
    use Func::*;
    let u = args.first().cloned().unwrap_or_else(zero);
    let du = || d(&u, var);
    let chain = |outer: Expr| -> Result<Expr, DiffError> { Ok(Expr::mul(outer, du()?)) };
    let sqrt = |e: Expr| call(Sqrt, e);
    let abs = |e: Expr| call(Abs, e);
    Ok(match f {
        Sin => chain(call(Cos, u.clone()))?,
        Cos => chain(Expr::neg(call(Sin, u.clone())))?,
        Tan => chain(sq(call(Sec, u.clone())))?,
        Sec => chain(Expr::mul(call(Sec, u.clone()), call(Tan, u.clone())))?,
        Csc => chain(Expr::neg(Expr::mul(
            call(Csc, u.clone()),
            call(Cot, u.clone()),
        )))?,
        Cot => chain(Expr::neg(sq(call(Csc, u.clone()))))?,
        Asin => Expr::div(du()?, sqrt(Expr::sub(one(), sq(u.clone())))),
        Acos => Expr::neg(Expr::div(du()?, sqrt(Expr::sub(one(), sq(u.clone()))))),
        Atan => Expr::div(du()?, Expr::add(one(), sq(u.clone()))),
        Asec => Expr::div(
            du()?,
            Expr::mul(abs(u.clone()), sqrt(Expr::sub(sq(u.clone()), one()))),
        ),
        Acsc => Expr::neg(Expr::div(
            du()?,
            Expr::mul(abs(u.clone()), sqrt(Expr::sub(sq(u.clone()), one()))),
        )),
        Acot => Expr::neg(Expr::div(du()?, Expr::add(one(), sq(u.clone())))),
        Sinh => chain(call(Cosh, u.clone()))?,
        Cosh => chain(call(Sinh, u.clone()))?,
        Tanh => chain(sq(call(Sech, u.clone())))?,
        Sech => chain(Expr::neg(Expr::mul(
            call(Sech, u.clone()),
            call(Tanh, u.clone()),
        )))?,
        Csch => chain(Expr::neg(Expr::mul(
            call(Csch, u.clone()),
            call(Coth, u.clone()),
        )))?,
        Coth => chain(Expr::neg(sq(call(Csch, u.clone()))))?,
        Asinh => Expr::div(du()?, sqrt(Expr::add(sq(u.clone()), one()))),
        Acosh => Expr::div(du()?, sqrt(Expr::sub(sq(u.clone()), one()))),
        Atanh => Expr::div(du()?, Expr::sub(one(), sq(u.clone()))),
        Exp => chain(call(Exp, u.clone()))?,
        Ln => Expr::div(du()?, u.clone()),
        Log => Expr::div(du()?, Expr::mul(u.clone(), call(Ln, Expr::Num(10.0)))),
        LogBase => {
            // log_b(x) = ln x / ln b
            let (b, x) = (args[0].clone(), args[1].clone());
            d(&Expr::div(call(Ln, x), call(Ln, b)), var)?
        }
        Sqrt => Expr::div(du()?, Expr::mul(Expr::Num(2.0), sqrt(u.clone()))),
        Root => {
            // root(n, x) = x^(1/n) (real root): d = root(n, x)/(n·x)·x'
            let (n, x) = (args[0].clone(), args[1].clone());
            if depends(&n, var) {
                return Err(DiffError::Unsupported(
                    "a root whose index depends on the variable".into(),
                ));
            }
            Expr::div(
                Expr::mul(Expr::Call(Root, vec![n.clone(), x.clone()]), d(&x, var)?),
                Expr::mul(n, x),
            )
        }
        Abs => chain(call(Sign, u.clone()))?,
        Sign | Floor | Ceil | Round => {
            // Zero wherever the function is differentiable; keep where the argument is defined.
            Expr::mul(zero(), u.clone())
        }
        Min | Max => {
            // The derivative of the argument that is currently the min/max.
            let rel = if f == Min {
                crate::ast::Rel::Le
            } else {
                crate::ast::Rel::Ge
            };
            let mut acc = d(args.last().unwrap_or(&u), var)?;
            for k in (0..args.len().saturating_sub(1)).rev() {
                let rest = Expr::Call(f, args[k + 1..].to_vec());
                let rest = if args.len() - k - 1 == 1 {
                    args[k + 1].clone()
                } else {
                    rest
                };
                acc = Expr::Piecewise {
                    cases: vec![(
                        Chain::relation(args[k].clone(), rel, rest),
                        d(&args[k], var)?,
                    )],
                    otherwise: Some(Box::new(acc)),
                };
            }
            acc
        }
        Mod => {
            // mod(a, b) = a − b·floor(a/b)
            let (a, b) = (args[0].clone(), args[1].clone());
            Expr::sub(
                d(&a, var)?,
                Expr::mul(call(Floor, Expr::div(a, b.clone())), d(&b, var)?),
            )
        }
        Atan2 => {
            // atan2(y, x)' = (x·y' − y·x') / (x² + y²)
            let (y, x) = (args[0].clone(), args[1].clone());
            Expr::div(
                Expr::sub(
                    Expr::mul(x.clone(), d(&y, var)?),
                    Expr::mul(y.clone(), d(&x, var)?),
                ),
                Expr::add(sq(x), sq(y)),
            )
        }
    })
}

/// Applies `f` to each direct child of `e`, rebuilding the node.
fn map_children(
    e: &Expr,
    f: &mut dyn FnMut(&Expr) -> Result<Expr, DiffError>,
) -> Result<Expr, DiffError> {
    let mut b = |x: &Expr| f(x).map(Box::new);
    Ok(match e {
        Expr::Num(_) | Expr::Const(_) | Expr::Var(_) => e.clone(),
        Expr::Neg(a) => Expr::Neg(b(a)?),
        Expr::Factorial(a) => Expr::Factorial(b(a)?),
        Expr::Grad(a) => Expr::Grad(b(a)?),
        Expr::Div(a) => Expr::Div(b(a)?),
        Expr::Curl(a) => Expr::Curl(b(a)?),
        Expr::Bin(op, x, y) => Expr::Bin(*op, b(x)?, b(y)?),
        Expr::Call(func, args) => {
            Expr::Call(*func, args.iter().map(&mut *f).collect::<Result<_, _>>()?)
        }
        Expr::Tuple(args) => Expr::Tuple(args.iter().map(&mut *f).collect::<Result<_, _>>()?),
        Expr::Apply { name, args } => Expr::Apply {
            name: name.clone(),
            args: args.iter().map(&mut *f).collect::<Result<_, _>>()?,
        },
        Expr::Piecewise { cases, otherwise } => Expr::Piecewise {
            cases: cases
                .iter()
                .map(|(c, v)| {
                    let c = Chain {
                        first: f(&c.first)?,
                        rest: c
                            .rest
                            .iter()
                            .map(|(r, e)| Ok((*r, f(e)?)))
                            .collect::<Result<_, DiffError>>()?,
                    };
                    Ok((c, f(v)?))
                })
                .collect::<Result<_, DiffError>>()?,
            otherwise: otherwise.as_ref().map(|o| f(o).map(Box::new)).transpose()?,
        },
        Expr::Deriv { var, body } => Expr::Deriv {
            var: var.clone(),
            body: b(body)?,
        },
        Expr::Integral { var, lo, hi, body } => Expr::Integral {
            var: var.clone(),
            lo: b(lo)?,
            hi: b(hi)?,
            body: b(body)?,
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
            lo: b(lo)?,
            hi: b(hi)?,
            body: b(body)?,
        },
    })
}
