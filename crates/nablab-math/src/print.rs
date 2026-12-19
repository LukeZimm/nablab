//! AST → canonical plain text and → LaTeX. Both outputs re-parse to the same AST
//! (checked by property tests), which makes them usable for copy/paste and saving.

use crate::ast::{BigOpKind, BinOp, Chain, Expr, Path, Statement, Surface};
use crate::names::{Func, greek_char};

/// Precedence levels used to decide parentheses.
const P_LOW: u8 = 1; // + -, unary minus, operator forms (sum/int/d/dx)
const P_MUL: u8 = 2; // * /
const P_POW: u8 = 4; // ^
const P_ATOM: u8 = 6;

fn prec(e: &Expr) -> u8 {
    match e {
        Expr::Bin(BinOp::Add | BinOp::Sub, ..) | Expr::Neg(_) => P_LOW,
        Expr::Deriv { .. }
        | Expr::Integral { .. }
        | Expr::BigOp { .. }
        | Expr::Grad(_)
        | Expr::Div(_)
        | Expr::Curl(_) => P_LOW,
        Expr::Bin(BinOp::Mul | BinOp::Div, ..) => P_MUL,
        Expr::Bin(BinOp::Pow, ..) => P_POW,
        Expr::Factorial(_) => 5,
        _ => P_ATOM,
    }
}

// ------------------------------------------------------------------ plain text

/// Canonical plain-text form of a statement.
pub fn statement_to_text(s: &Statement) -> String {
    match s {
        Statement::Relations(chains) => chains
            .iter()
            .map(chain_to_text)
            .collect::<Vec<_>>()
            .join(", "),
        Statement::Slice(c) => format!("slice {}", chain_to_text(c)),
        Statement::LineIntegral { integrand, path } => {
            format!(
                "integrate {} along {}",
                to_text(integrand),
                path_to_text(path)
            )
        }
        Statement::SurfaceIntegral { integrand, surface } => {
            format!(
                "integrate {} across {}",
                to_text(integrand),
                surface_to_text(surface)
            )
        }
        Statement::Integrate { integrand, region } => {
            format!(
                "integrate {} over {}",
                to_text(integrand),
                region
                    .iter()
                    .map(chain_to_text)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    }
}

/// A line integral's path as typed: `(cos t, sin t, 0), 0 <= t <= 2pi` or `from (0, 0, 0) to (1, 1, 1)`.
pub fn path_to_text(p: &Path) -> String {
    match p {
        Path::Curve { curve, range } => match range {
            Some(c) => format!("{}, {}", to_text(curve), chain_to_text(c)),
            None => to_text(curve),
        },
        Path::Points(points) => format!(
            "from {}",
            points.iter().map(to_text).collect::<Vec<_>>().join(" to ")
        ),
    }
}

/// A surface integral's surface as typed (D-89).
pub fn surface_to_text(s: &Surface) -> String {
    let chains = |cs: &[Chain]| cs.iter().map(chain_to_text).collect::<Vec<_>>().join(", ");
    match s {
        Surface::Parametric { surface, ranges } if ranges.is_empty() => to_text(surface),
        Surface::Parametric { surface, ranges } => {
            format!("{}, {}", to_text(surface), chains(ranges))
        }
        Surface::Graph { equation, region } if region.is_empty() => chain_to_text(equation),
        Surface::Graph { equation, region } => {
            format!("{} over {}", chain_to_text(equation), chains(region))
        }
        Surface::Boundary(region) => format!("boundary of {}", chains(region)),
    }
}

pub fn chain_to_text(c: &Chain) -> String {
    let mut s = to_text(&c.first);
    for (rel, e) in &c.rest {
        s.push_str(&format!(" {} {}", rel.symbol(), to_text(e)));
    }
    s
}

/// Canonical plain-text form of an expression.
pub fn to_text(e: &Expr) -> String {
    let mut s = String::new();
    text(e, &mut s);
    s
}

fn text_at(e: &Expr, min: u8, out: &mut String) {
    if prec(e) < min {
        out.push('(');
        text(e, out);
        out.push(')');
    } else {
        text(e, out);
    }
}

fn num_text(v: f64) -> String {
    format!("{v}")
}

fn text(e: &Expr, out: &mut String) {
    match e {
        Expr::Num(v) => out.push_str(&num_text(*v)),
        Expr::Var(v) => out.push_str(v),
        Expr::Const(c) => out.push_str(c.name()),
        Expr::Neg(a) => {
            out.push('-');
            text_at(a, P_MUL, out);
        }
        Expr::Bin(op, a, b) => match op {
            BinOp::Add | BinOp::Sub => {
                text_at(a, P_LOW, out);
                out.push_str(if *op == BinOp::Add { " + " } else { " - " });
                text_at(b, P_MUL, out);
            }
            BinOp::Mul | BinOp::Div => {
                text_at(a, P_MUL, out);
                out.push_str(if *op == BinOp::Mul { " * " } else { " / " });
                text_at(b, P_POW, out);
            }
            BinOp::Pow => {
                text_at(a, P_ATOM, out);
                out.push('^');
                text_at(b, P_ATOM, out);
            }
        },
        Expr::Call(f, args) => match f {
            Func::LogBase => {
                out.push_str("log_(");
                text(&args[0], out);
                out.push_str(")(");
                text(&args[1], out);
                out.push(')');
            }
            _ => {
                out.push_str(f.name());
                out.push('(');
                join_text(args, out);
                out.push(')');
            }
        },
        Expr::Factorial(a) => {
            text_at(a, P_ATOM, out);
            out.push('!');
        }
        Expr::Piecewise { cases, otherwise } => {
            out.push('{');
            if let [(c, Expr::Num(v))] = cases.as_slice()
                && *v == 1.0
                && otherwise.is_none()
            {
                out.push_str(&chain_to_text(c));
            } else {
                let mut parts: Vec<String> = cases
                    .iter()
                    .map(|(c, v)| format!("{}: {}", chain_to_text(c), to_text(v)))
                    .collect();
                if let Some(o) = otherwise {
                    parts.push(to_text(o));
                }
                out.push_str(&parts.join(", "));
            }
            out.push('}');
        }
        Expr::Deriv { var, body } => {
            out.push_str(&format!("d/d{var}("));
            text(body, out);
            out.push(')');
        }
        Expr::Grad(body) => {
            out.push_str("grad(");
            text(body, out);
            out.push(')');
        }
        Expr::Div(body) => {
            out.push_str("div(");
            text(body, out);
            out.push(')');
        }
        Expr::Curl(body) => {
            out.push_str("curl(");
            text(body, out);
            out.push(')');
        }
        Expr::Integral { var, lo, hi, body } => {
            out.push_str("int_(");
            text(lo, out);
            out.push_str(")^(");
            text(hi, out);
            out.push_str(") (");
            text(body, out);
            out.push_str(&format!(") d{var}"));
        }
        Expr::BigOp {
            kind,
            var,
            lo,
            hi,
            body,
        } => {
            out.push_str(match kind {
                BigOpKind::Sum => "sum",
                BigOpKind::Prod => "prod",
            });
            out.push_str(&format!("_({var} = "));
            text(lo, out);
            out.push_str(")^(");
            text(hi, out);
            out.push_str(") (");
            text(body, out);
            out.push(')');
        }
        Expr::Tuple(items) => {
            out.push('(');
            join_text(items, out);
            out.push(')');
        }
        Expr::Apply { name, args } => {
            out.push_str(name);
            out.push('(');
            join_text(args, out);
            out.push(')');
        }
    }
}

fn join_text(items: &[Expr], out: &mut String) {
    for (i, a) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        text(a, out);
    }
}

// ------------------------------------------------------------------ LaTeX

/// LaTeX form of a statement (Desmos-compatible subset).
pub fn statement_to_latex(s: &Statement) -> String {
    match s {
        Statement::Relations(chains) => chains
            .iter()
            .map(chain_to_latex)
            .collect::<Vec<_>>()
            .join(", "),
        Statement::Slice(c) => format!("\\operatorname{{slice}} {}", chain_to_latex(c)),
        Statement::LineIntegral { integrand, path } => {
            let curve = match path {
                Path::Curve { curve, range } => match range {
                    Some(c) => format!("{}, {}", to_latex(curve), chain_to_latex(c)),
                    None => to_latex(curve),
                },
                Path::Points(points) => points
                    .iter()
                    .map(to_latex)
                    .collect::<Vec<_>>()
                    .join(" \\to "),
            };
            format!("\\int_{{{curve}}} {}", to_latex(integrand))
        }
        Statement::SurfaceIntegral { integrand, surface } => {
            let chains =
                |cs: &[Chain]| cs.iter().map(chain_to_latex).collect::<Vec<_>>().join(", ");
            let s = match surface {
                Surface::Parametric { surface, ranges } if ranges.is_empty() => to_latex(surface),
                Surface::Parametric { surface, ranges } => {
                    format!("{}, {}", to_latex(surface), chains(ranges))
                }
                Surface::Graph { equation, region } => {
                    format!(
                        "{} \\text{{ over }} {}",
                        chain_to_latex(equation),
                        chains(region)
                    )
                }
                Surface::Boundary(region) => format!("\\partial\\left({}\\right)", chains(region)),
            };
            format!("\\iint_{{{s}}} {}", to_latex(integrand))
        }
        Statement::Integrate { integrand, region } => format!(
            "\\int_{{{}}} {}",
            region
                .iter()
                .map(chain_to_latex)
                .collect::<Vec<_>>()
                .join(", "),
            to_latex(integrand)
        ),
    }
}

pub fn chain_to_latex(c: &Chain) -> String {
    let mut s = to_latex(&c.first);
    for (rel, e) in &c.rest {
        s.push_str(&format!(" {} {}", rel.latex(), to_latex(e)));
    }
    s
}

pub fn to_latex(e: &Expr) -> String {
    let mut s = String::new();
    latex(e, &mut s);
    s
}

fn latex_at(e: &Expr, min: u8, out: &mut String) {
    if latex_prec(e) < min {
        out.push_str("\\left(");
        latex(e, out);
        out.push_str("\\right)");
    } else {
        latex(e, out);
    }
}

/// Division prints as `\frac`, which is atomic in LaTeX.
fn latex_prec(e: &Expr) -> u8 {
    match e {
        Expr::Bin(BinOp::Div, ..) => P_ATOM,
        _ => prec(e),
    }
}

fn var_latex(name: &str) -> String {
    let (base, sub) = match name.split_once('_') {
        Some((b, s)) => (b, Some(s)),
        None => (name, None),
    };
    let mut s = if greek_char(base).is_some() {
        format!("\\{base}")
    } else {
        base.to_string()
    };
    if let Some(sub) = sub {
        s.push_str(&format!("_{{{sub}}}"));
    }
    s
}

fn latex(e: &Expr, out: &mut String) {
    match e {
        Expr::Num(v) => out.push_str(&num_text(*v)),
        Expr::Var(v) => out.push_str(&var_latex(v)),
        Expr::Const(c) => out.push_str(c.latex()),
        Expr::Neg(a) => {
            out.push('-');
            latex_at(a, P_MUL, out);
        }
        Expr::Bin(op, a, b) => match op {
            BinOp::Add | BinOp::Sub => {
                latex_at(a, P_LOW, out);
                out.push_str(if *op == BinOp::Add { "+" } else { "-" });
                latex_at(b, P_MUL, out);
            }
            BinOp::Mul => {
                latex_at(a, P_MUL, out);
                out.push_str("\\cdot ");
                latex_at(b, P_POW, out);
            }
            BinOp::Div => {
                out.push_str("\\frac{");
                latex(a, out);
                out.push_str("}{");
                latex(b, out);
                out.push('}');
            }
            BinOp::Pow => {
                latex_at(a, P_ATOM, out);
                out.push_str("^{");
                latex(b, out);
                out.push('}');
            }
        },
        Expr::Call(f, args) => match f {
            Func::Sqrt => {
                out.push_str("\\sqrt{");
                latex(&args[0], out);
                out.push('}');
            }
            Func::Root => {
                out.push_str("\\sqrt[");
                latex(&args[0], out);
                out.push_str("]{");
                latex(&args[1], out);
                out.push('}');
            }
            Func::Abs => {
                out.push_str("\\left|");
                latex(&args[0], out);
                out.push_str("\\right|");
            }
            Func::LogBase => {
                out.push_str("\\log_{");
                latex(&args[0], out);
                out.push_str("}\\left(");
                latex(&args[1], out);
                out.push_str("\\right)");
            }
            _ => {
                out.push_str(&f.latex());
                out.push_str("\\left(");
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    latex(a, out);
                }
                out.push_str("\\right)");
            }
        },
        Expr::Factorial(a) => {
            latex_at(a, P_ATOM, out);
            out.push('!');
        }
        Expr::Piecewise { cases, otherwise } => {
            out.push_str("\\left\\{");
            if let [(c, Expr::Num(v))] = cases.as_slice()
                && *v == 1.0
                && otherwise.is_none()
            {
                out.push_str(&chain_to_latex(c));
            } else {
                let mut parts: Vec<String> = cases
                    .iter()
                    .map(|(c, v)| format!("{}: {}", chain_to_latex(c), to_latex(v)))
                    .collect();
                if let Some(o) = otherwise {
                    parts.push(to_latex(o));
                }
                out.push_str(&parts.join(", "));
            }
            out.push_str("\\right\\}");
        }
        Expr::Deriv { var, body } => {
            out.push_str(&format!("\\frac{{d}}{{d{}}}\\left(", var_latex(var)));
            latex(body, out);
            out.push_str("\\right)");
        }
        Expr::Grad(body) => {
            out.push_str("\\nabla\\left(");
            latex(body, out);
            out.push_str("\\right)");
        }
        Expr::Div(body) => {
            out.push_str("\\nabla\\cdot\\left(");
            latex(body, out);
            out.push_str("\\right)");
        }
        Expr::Curl(body) => {
            out.push_str("\\nabla\\times\\left(");
            latex(body, out);
            out.push_str("\\right)");
        }
        Expr::Integral { var, lo, hi, body } => {
            out.push_str("\\int_{");
            latex(lo, out);
            out.push_str("}^{");
            latex(hi, out);
            out.push_str("}\\left(");
            latex(body, out);
            out.push_str(&format!("\\right)\\,d{}", var_latex(var)));
        }
        Expr::BigOp {
            kind,
            var,
            lo,
            hi,
            body,
        } => {
            out.push_str(match kind {
                BigOpKind::Sum => "\\sum",
                BigOpKind::Prod => "\\prod",
            });
            out.push_str(&format!("_{{{}=", var_latex(var)));
            latex(lo, out);
            out.push_str("}^{");
            latex(hi, out);
            out.push_str("}\\left(");
            latex(body, out);
            out.push_str("\\right)");
        }
        Expr::Apply { name, args } => {
            out.push_str(&var_latex(name));
            latex(&Expr::Tuple(args.clone()), out);
        }
        Expr::Tuple(items) => {
            out.push_str("\\left(");
            for (i, a) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                latex(a, out);
            }
            out.push_str("\\right)");
        }
    }
}
