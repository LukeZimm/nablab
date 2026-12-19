//! Abstract syntax tree produced by the parser.

use std::collections::BTreeSet;

use crate::names::{Constant, Func};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

/// Comparison / equation relations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rel {
    Eq,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Rel {
    pub fn symbol(self) -> &'static str {
        match self {
            Rel::Eq => "=",
            Rel::Lt => "<",
            Rel::Le => "<=",
            Rel::Gt => ">",
            Rel::Ge => ">=",
        }
    }

    pub fn latex(self) -> &'static str {
        match self {
            Rel::Eq => "=",
            Rel::Lt => "<",
            Rel::Le => "\\le",
            Rel::Gt => ">",
            Rel::Ge => "\\ge",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BigOpKind {
    Sum,
    Prod,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// Non-negative literal (negation is a separate node).
    Num(f64),
    /// Variable, e.g. `x`, `theta`, `a_1`.
    Var(String),
    Const(Constant),
    Neg(Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Call(Func, Vec<Expr>),
    Factorial(Box<Expr>),
    /// `{c1: v1, c2: v2, otherwise}`; a lone `{c}` is `cases = [(c, 1)]` with no otherwise (a restriction).
    Piecewise {
        cases: Vec<(Chain, Expr)>,
        otherwise: Option<Box<Expr>>,
    },
    /// d/d`var` of `body` (partial when `body` has several variables).
    Deriv {
        var: String,
        body: Box<Expr>,
    },
    /// Gradient ∇`body`.
    Grad(Box<Expr>),
    /// Divergence ∇·`body` of a vector field (D-83).
    Div(Box<Expr>),
    /// Curl ∇×`body` of a vector field (D-83).
    Curl(Box<Expr>),
    /// Definite integral of `body` d`var` from `lo` to `hi`.
    Integral {
        var: String,
        lo: Box<Expr>,
        hi: Box<Expr>,
        body: Box<Expr>,
    },
    /// Σ / Π over integer `var` from `lo` to `hi`.
    BigOp {
        kind: BigOpKind,
        var: String,
        lo: Box<Expr>,
        hi: Box<Expr>,
        body: Box<Expr>,
    },
    /// `(a, b, c)`: point or parametric tuple.
    Tuple(Vec<Expr>),
    /// `f(a, b)` where `f` is not a built-in function or coordinate: a user function call if `f` is defined
    /// as one, otherwise a product (`a(x + 1)` = a·(x + 1)). Resolved by [`crate::defs`] before
    /// classifying or compiling.
    Apply {
        name: String,
        args: Vec<Expr>,
    },
}

/// An expression optionally followed by relations: `a`, `a = b`, `0 < x < 1`.
#[derive(Debug, Clone, PartialEq)]
pub struct Chain {
    pub first: Expr,
    pub rest: Vec<(Rel, Expr)>,
}

impl Chain {
    pub fn expr(first: Expr) -> Self {
        Self {
            first,
            rest: Vec::new(),
        }
    }

    pub fn relation(lhs: Expr, rel: Rel, rhs: Expr) -> Self {
        Self {
            first: lhs,
            rest: vec![(rel, rhs)],
        }
    }

    pub fn is_relation(&self) -> bool {
        !self.rest.is_empty()
    }

    /// All expressions in the chain.
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        std::iter::once(&self.first).chain(self.rest.iter().map(|(_, e)| e))
    }
}

/// One row of the expression list.
#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    /// Comma-separated relations: `z = x y`, `x = 1, y = 2` (a line).
    Relations(Vec<Chain>),
    /// `slice <plane>`
    Slice(Chain),
    /// `integrate <f> over <region>` (D-80): the integral of `f` over the region where every chain (comma-separated
    /// inequalities) holds.
    Integrate { integrand: Expr, region: Vec<Chain> },
    /// `integrate <f> along <path>` (D-86): ∫ F·dr when `f` is a vector field, ∫ f ds otherwise.
    LineIntegral { integrand: Expr, path: Path },
    /// `integrate <f> across <surface>` (D-89): ∬ F·n dS when `f` is a vector field, ∬ f dS otherwise.
    SurfaceIntegral { integrand: Expr, surface: Surface },
}

/// The surface of a surface integral (D-89).
#[derive(Debug, Clone, PartialEq)]
pub enum Surface {
    /// `(x(u,v), y(u,v), z(u,v))` followed by the parameters' ranges `, a <= u <= b, c <= v <= d` (each 0..1 if left
    /// out).
    Parametric { surface: Expr, ranges: Vec<Chain> },
    /// `z = f(x, y) over <inequalities>`: the graph above a region of the other two axes.
    Graph { equation: Chain, region: Vec<Chain> },
    /// `boundary of <inequalities>`: the whole surface of a solid, outward.
    Boundary(Vec<Chain>),
}

fn map_chain<E>(c: &Chain, f: &mut dyn FnMut(&Expr) -> Result<Expr, E>) -> Result<Chain, E> {
    Ok(Chain {
        first: f(&c.first)?,
        rest: c
            .rest
            .iter()
            .map(|(r, e)| Ok((*r, f(e)?)))
            .collect::<Result<_, E>>()?,
    })
}

impl Surface {
    /// Every expression in the surface.
    pub fn exprs(&self) -> Vec<&Expr> {
        match self {
            Surface::Parametric { surface, ranges } => std::iter::once(surface)
                .chain(ranges.iter().flat_map(Chain::exprs))
                .collect(),
            Surface::Graph { equation, region } => equation
                .exprs()
                .chain(region.iter().flat_map(Chain::exprs))
                .collect(),
            Surface::Boundary(region) => region.iter().flat_map(Chain::exprs).collect(),
        }
    }

    /// The surface with `f` applied to every expression.
    pub fn try_map<E>(&self, f: &mut dyn FnMut(&Expr) -> Result<Expr, E>) -> Result<Surface, E> {
        let chains = |cs: &[Chain], f: &mut dyn FnMut(&Expr) -> Result<Expr, E>| {
            cs.iter()
                .map(|c| map_chain(c, f))
                .collect::<Result<Vec<_>, E>>()
        };
        Ok(match self {
            Surface::Parametric { surface, ranges } => Surface::Parametric {
                surface: f(surface)?,
                ranges: chains(ranges, f)?,
            },
            Surface::Graph { equation, region } => Surface::Graph {
                equation: map_chain(equation, f)?,
                region: chains(region, f)?,
            },
            Surface::Boundary(region) => Surface::Boundary(chains(region, f)?),
        })
    }
}

/// The curve of a line integral (D-86).
#[derive(Debug, Clone, PartialEq)]
pub enum Path {
    /// `(x(t), y(t), z(t))`, optionally followed by `, a <= t <= b` (else 0 ≤ t ≤ 1, as for curve rows).
    Curve { curve: Expr, range: Option<Chain> },
    /// `from P to Q to R …`: straight segments through the points.
    Points(Vec<Expr>),
}

impl Path {
    /// Every expression in the path.
    pub fn exprs(&self) -> Vec<&Expr> {
        match self {
            Path::Curve { curve, range } => std::iter::once(curve)
                .chain(range.iter().flat_map(Chain::exprs))
                .collect(),
            Path::Points(points) => points.iter().collect(),
        }
    }

    /// The path with `f` applied to every expression.
    pub fn try_map<E>(&self, f: &mut dyn FnMut(&Expr) -> Result<Expr, E>) -> Result<Path, E> {
        Ok(match self {
            Path::Curve { curve, range } => Path::Curve {
                curve: f(curve)?,
                range: match range {
                    Some(c) => Some(Chain {
                        first: f(&c.first)?,
                        rest: c
                            .rest
                            .iter()
                            .map(|(r, e)| Ok((*r, f(e)?)))
                            .collect::<Result<_, E>>()?,
                    }),
                    None => None,
                },
            },
            Path::Points(points) => Path::Points(points.iter().map(f).collect::<Result<_, E>>()?),
        })
    }
}

// Builder functions named after the operation they build (not operator overloads).
#[allow(clippy::should_implement_trait)]
impl Expr {
    pub fn num(v: f64) -> Self {
        Expr::Num(v)
    }

    pub fn var(name: &str) -> Self {
        Expr::Var(name.to_string())
    }

    pub fn bin(op: BinOp, a: Expr, b: Expr) -> Self {
        Expr::Bin(op, Box::new(a), Box::new(b))
    }

    pub fn add(a: Expr, b: Expr) -> Self {
        Self::bin(BinOp::Add, a, b)
    }

    pub fn sub(a: Expr, b: Expr) -> Self {
        Self::bin(BinOp::Sub, a, b)
    }

    pub fn mul(a: Expr, b: Expr) -> Self {
        Self::bin(BinOp::Mul, a, b)
    }

    pub fn div(a: Expr, b: Expr) -> Self {
        Self::bin(BinOp::Div, a, b)
    }

    pub fn pow(a: Expr, b: Expr) -> Self {
        Self::bin(BinOp::Pow, a, b)
    }

    pub fn neg(a: Expr) -> Self {
        Expr::Neg(Box::new(a))
    }

    pub fn call1(f: Func, a: Expr) -> Self {
        Expr::Call(f, vec![a])
    }

    /// Variables this expression depends on (bound summation/integration variables excluded).
    pub fn free_vars(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        self.collect_free(&mut out);
        out
    }

    fn collect_free(&self, out: &mut BTreeSet<String>) {
        match self {
            Expr::Num(_) | Expr::Const(_) => {}
            Expr::Var(v) => {
                out.insert(v.clone());
            }
            Expr::Neg(a) | Expr::Factorial(a) | Expr::Grad(a) | Expr::Div(a) | Expr::Curl(a) => {
                a.collect_free(out)
            }
            Expr::Bin(_, a, b) => {
                a.collect_free(out);
                b.collect_free(out);
            }
            Expr::Call(_, args) | Expr::Tuple(args) | Expr::Apply { args, .. } => {
                args.iter().for_each(|a| a.collect_free(out))
            }
            Expr::Piecewise { cases, otherwise } => {
                for (c, v) in cases {
                    c.exprs().for_each(|e| e.collect_free(out));
                    v.collect_free(out);
                }
                if let Some(o) = otherwise {
                    o.collect_free(out);
                }
            }
            Expr::Deriv { body, .. } => body.collect_free(out),
            Expr::Integral { var, lo, hi, body }
            | Expr::BigOp {
                var, lo, hi, body, ..
            } => {
                lo.collect_free(out);
                hi.collect_free(out);
                let mut inner = body.free_vars();
                inner.remove(var);
                out.extend(inner);
            }
        }
    }

    /// True if a tuple appears anywhere except as the whole expression.
    pub fn contains_nested_tuple(&self) -> bool {
        let mut found = false;
        self.visit_children(&mut |e| found |= e.contains_tuple());
        found
    }

    fn contains_tuple(&self) -> bool {
        if matches!(self, Expr::Tuple(_)) {
            return true;
        }
        let mut found = false;
        self.visit_children(&mut |e| found |= e.contains_tuple());
        found
    }

    /// Calls `f` on each direct child expression.
    pub fn visit_children(&self, f: &mut dyn FnMut(&Expr)) {
        match self {
            Expr::Num(_) | Expr::Const(_) | Expr::Var(_) => {}
            Expr::Neg(a) | Expr::Factorial(a) | Expr::Grad(a) | Expr::Div(a) | Expr::Curl(a) => {
                f(a)
            }
            Expr::Bin(_, a, b) => {
                f(a);
                f(b);
            }
            Expr::Call(_, args) | Expr::Tuple(args) | Expr::Apply { args, .. } => {
                args.iter().for_each(f)
            }
            Expr::Piecewise { cases, otherwise } => {
                for (c, v) in cases {
                    c.exprs().for_each(&mut *f);
                    f(v);
                }
                if let Some(o) = otherwise {
                    f(o);
                }
            }
            Expr::Deriv { body, .. } => f(body),
            Expr::Integral { lo, hi, body, .. } | Expr::BigOp { lo, hi, body, .. } => {
                f(lo);
                f(hi);
                f(body);
            }
        }
    }

    /// Rebuilds this node with `f` applied to each direct child.
    pub fn try_map_children<E>(
        &self,
        f: &mut dyn FnMut(&Expr) -> Result<Expr, E>,
    ) -> Result<Expr, E> {
        let b = |x: &Expr, f: &mut dyn FnMut(&Expr) -> Result<Expr, E>| f(x).map(Box::new);
        Ok(match self {
            Expr::Num(_) | Expr::Const(_) | Expr::Var(_) => self.clone(),
            Expr::Neg(a) => Expr::Neg(b(a, f)?),
            Expr::Factorial(a) => Expr::Factorial(b(a, f)?),
            Expr::Grad(a) => Expr::Grad(b(a, f)?),
            Expr::Div(a) => Expr::Div(b(a, f)?),
            Expr::Curl(a) => Expr::Curl(b(a, f)?),
            Expr::Bin(op, x, y) => Expr::Bin(*op, b(x, f)?, b(y, f)?),
            Expr::Call(func, args) => {
                Expr::Call(*func, args.iter().map(&mut *f).collect::<Result<_, _>>()?)
            }
            Expr::Tuple(args) => Expr::Tuple(args.iter().map(&mut *f).collect::<Result<_, _>>()?),
            Expr::Apply { name, args } => Expr::Apply {
                name: name.clone(),
                args: args.iter().map(&mut *f).collect::<Result<_, _>>()?,
            },
            Expr::Piecewise { cases, otherwise } => {
                let mut out = Vec::with_capacity(cases.len());
                for (c, v) in cases {
                    let first = f(&c.first)?;
                    let mut rest = Vec::with_capacity(c.rest.len());
                    for (r, e) in &c.rest {
                        rest.push((*r, f(e)?));
                    }
                    out.push((Chain { first, rest }, f(v)?));
                }
                Expr::Piecewise {
                    cases: out,
                    otherwise: match otherwise {
                        Some(o) => Some(b(o, f)?),
                        None => None,
                    },
                }
            }
            Expr::Deriv { var, body } => Expr::Deriv {
                var: var.clone(),
                body: b(body, f)?,
            },
            Expr::Integral { var, lo, hi, body } => Expr::Integral {
                var: var.clone(),
                lo: b(lo, f)?,
                hi: b(hi, f)?,
                body: b(body, f)?,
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
                lo: b(lo, f)?,
                hi: b(hi, f)?,
                body: b(body, f)?,
            },
        })
    }

    /// Replaces free occurrences of several variables at once: `x - y` with x → y, y → x gives `y - x`.
    pub fn substitute_all(&self, with: &[(&str, &Expr)]) -> Expr {
        // Rename to placeholders no expression can contain, then fill them in.
        let mut e = self.clone();
        for (i, (name, _)) in with.iter().enumerate() {
            e = e.substitute(name, &Expr::Var(format!("\u{0}{i}")));
        }
        for (i, (_, w)) in with.iter().enumerate() {
            e = e.substitute(&format!("\u{0}{i}"), w);
        }
        e
    }

    /// Whether a user-function call or product written `f(…)` appears anywhere ([`Expr::Apply`]).
    pub fn contains_apply(&self) -> bool {
        if matches!(self, Expr::Apply { .. }) {
            return true;
        }
        let mut found = false;
        self.visit_children(&mut |e| found |= e.contains_apply());
        found
    }

    /// Replaces free occurrences of variable `name` with `with`.
    pub fn substitute(&self, name: &str, with: &Expr) -> Expr {
        let sub = |e: &Expr| e.substitute(name, with);
        match self {
            Expr::Var(v) if v == name => with.clone(),
            Expr::Num(_) | Expr::Const(_) | Expr::Var(_) => self.clone(),
            Expr::Neg(a) => Expr::Neg(Box::new(sub(a))),
            Expr::Factorial(a) => Expr::Factorial(Box::new(sub(a))),
            Expr::Grad(a) => Expr::Grad(Box::new(sub(a))),
            Expr::Div(a) => Expr::Div(Box::new(sub(a))),
            Expr::Curl(a) => Expr::Curl(Box::new(sub(a))),
            Expr::Bin(op, a, b) => Expr::Bin(*op, Box::new(sub(a)), Box::new(sub(b))),
            Expr::Call(func, args) => Expr::Call(*func, args.iter().map(sub).collect()),
            Expr::Tuple(args) => Expr::Tuple(args.iter().map(sub).collect()),
            Expr::Apply { name: f, args } => Expr::Apply {
                name: f.clone(),
                args: args.iter().map(sub).collect(),
            },
            Expr::Piecewise { cases, otherwise } => Expr::Piecewise {
                cases: cases
                    .iter()
                    .map(|(c, v)| {
                        let c = Chain {
                            first: sub(&c.first),
                            rest: c.rest.iter().map(|(r, e)| (*r, sub(e))).collect(),
                        };
                        (c, sub(v))
                    })
                    .collect(),
                otherwise: otherwise.as_ref().map(|o| Box::new(sub(o))),
            },
            // Differentiating with respect to the substituted variable: leave untouched.
            Expr::Deriv { var, .. } if var == name => self.clone(),
            Expr::Deriv { var, body } => Expr::Deriv {
                var: var.clone(),
                body: Box::new(sub(body)),
            },
            Expr::Integral { var, lo, hi, body } => Expr::Integral {
                var: var.clone(),
                lo: Box::new(sub(lo)),
                hi: Box::new(sub(hi)),
                body: Box::new(if var == name {
                    (**body).clone()
                } else {
                    sub(body)
                }),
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
                lo: Box::new(sub(lo)),
                hi: Box::new(sub(hi)),
                body: Box::new(if var == name {
                    (**body).clone()
                } else {
                    sub(body)
                }),
            },
        }
    }
}
