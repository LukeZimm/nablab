//! Math typesetting (D-01, D-31, D-33): AST → display tree ([`Node`]) → laid-out boxes → egui shapes.
//!
//! The display tree is independent of egui so it can be tested on its own and reused by the future WYSIWYG
//! editor. Variables are drawn in math italic (Unicode Mathematical Alphanumeric Symbols from the bundled math
//! font); numbers and function names are upright.

pub mod layout;
pub mod widget;

use std::fmt;

use nablab_math::names::{Constant, Func, greek_char};
use nablab_math::{BigOpKind, BinOp, Chain, Expr, Path, Rel, Statement, Surface};

pub use widget::{MathLabel, install_fonts, math_family};

/// How a piece of text is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    /// Already mapped to math-italic code points (variables).
    Italic,
    /// Numbers, function names, words.
    Upright,
    /// Binary operator: medium space on both sides.
    Op,
    /// Relation: thick space on both sides.
    Rel,
    /// Comma: thin space after.
    Punct,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delim {
    Paren,
    Bar,
    Brace,
    Floor,
    Ceil,
}

impl Delim {
    pub fn chars(self) -> (char, char) {
        match self {
            Delim::Paren => ('(', ')'),
            Delim::Bar => ('|', '|'),
            Delim::Brace => ('{', '}'),
            Delim::Floor => ('⌊', '⌋'),
            Delim::Ceil => ('⌈', '⌉'),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BigSym {
    Sum,
    Prod,
    Int,
    /// ∬ and ∭ over a region (D-80): the region goes under the sign.
    Iint,
    Iiint,
    /// A line integral (D-86): ∫ or ∮ with the curve under the sign.
    CurveInt,
    Oint,
    /// A surface integral (D-89): ∬ or ∯ (a closed surface) with S at its corner.
    SurfInt,
    Oiint,
}

impl BigSym {
    pub fn char(self) -> char {
        match self {
            BigSym::Sum => '∑',
            BigSym::Prod => '∏',
            BigSym::Int => '∫',
            BigSym::Iint => '∬',
            BigSym::Iiint => '∭',
            BigSym::CurveInt => '∫',
            BigSym::Oint => '∮',
            BigSym::SurfInt => '∬',
            BigSym::Oiint => '∯',
        }
    }
}

/// Display tree.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Text(String, TextKind),
    Row(Vec<Node>),
    Frac(Box<Node>, Box<Node>),
    Scripts {
        base: Box<Node>,
        sub: Option<Box<Node>>,
        sup: Option<Box<Node>>,
    },
    Sqrt {
        index: Option<Box<Node>>,
        body: Box<Node>,
    },
    Fenced(Delim, Box<Node>),
    /// Σ / ∏ (limits under and over) or ∫ (limits as scripts).
    BigOp {
        sym: BigSym,
        lower: Option<Box<Node>>,
        upper: Option<Box<Node>>,
    },
    /// Piecewise: one row per case: value and condition (`None` = otherwise).
    Cases(Vec<(Node, Option<Node>)>),
    /// Horizontal space in em.
    Space(f32),
}

/// Compact S-expression form, used by tests and for debugging.
impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Node::Text(s, _) => write!(f, "{s}"),
            Node::Row(items) => {
                for i in items {
                    write!(f, "{i}")?;
                }
                Ok(())
            }
            Node::Frac(a, b) => write!(f, "frac({a},{b})"),
            Node::Scripts { base, sub, sup } => {
                write!(f, "{base}")?;
                if let Some(s) = sub {
                    write!(f, "_({s})")?;
                }
                if let Some(s) = sup {
                    write!(f, "^({s})")?;
                }
                Ok(())
            }
            Node::Sqrt { index, body } => match index {
                Some(i) => write!(f, "root({i},{body})"),
                None => write!(f, "sqrt({body})"),
            },
            Node::Fenced(d, body) => {
                let (o, c) = d.chars();
                write!(f, "{o}{body}{c}")
            }
            Node::BigOp { sym, lower, upper } => {
                write!(f, "{}", sym.char())?;
                if let Some(l) = lower {
                    write!(f, "_({l})")?;
                }
                if let Some(u) = upper {
                    write!(f, "^({u})")?;
                }
                Ok(())
            }
            Node::Cases(rows) => {
                write!(f, "cases(")?;
                for (i, (v, c)) in rows.iter().enumerate() {
                    if i > 0 {
                        write!(f, ";")?;
                    }
                    match c {
                        Some(c) => write!(f, "{v} if {c}")?,
                        None => write!(f, "{v} otherwise")?,
                    }
                }
                write!(f, ")")
            }
            Node::Space(_) => write!(f, " "),
        }
    }
}

// ---------------------------------------------------------------------------------------------- building

const P_LOW: u8 = 1;
const P_MUL: u8 = 2;
const P_POW: u8 = 4;
const P_ATOM: u8 = 6;

/// Precedence of an expression as displayed (fractions are atomic because they are drawn stacked).
fn prec(e: &Expr) -> u8 {
    match e {
        Expr::Bin(BinOp::Add | BinOp::Sub, ..) | Expr::Neg(_) => P_LOW,
        Expr::Deriv { .. } | Expr::Integral { .. } | Expr::BigOp { .. } | Expr::Grad(_) => P_LOW,
        Expr::Div(_) | Expr::Curl(_) => P_LOW,
        Expr::Bin(BinOp::Mul, ..) => P_MUL,
        Expr::Bin(BinOp::Pow, ..) => P_POW,
        Expr::Factorial(_) => 5,
        _ => P_ATOM,
    }
}

/// Mathematical italic form of a Latin or Greek letter (falls back to the letter itself).
pub fn italic(c: char) -> char {
    let mapped = match c {
        'h' => Some(0x210E),
        'a'..='z' => Some(0x1D44E + (c as u32 - 'a' as u32)),
        'A'..='Z' => Some(0x1D434 + (c as u32 - 'A' as u32)),
        'α'..='ω' => Some(0x1D6FC + (c as u32 - 'α' as u32)),
        'Α'..='Ω' => Some(0x1D6E2 + (c as u32 - 'Α' as u32)),
        'ϵ' => Some(0x1D716),
        'ϑ' => Some(0x1D717),
        'ϕ' => Some(0x1D719),
        _ => None,
    };
    mapped.and_then(char::from_u32).unwrap_or(c)
}

fn italic_str(s: &str) -> String {
    s.chars().map(italic).collect()
}

fn text(s: impl Into<String>, kind: TextKind) -> Node {
    Node::Text(s.into(), kind)
}

fn op(s: &str) -> Node {
    text(s, TextKind::Op)
}

fn upright(s: impl Into<String>) -> Node {
    text(s, TextKind::Upright)
}

fn fenced(d: Delim, n: Node) -> Node {
    Node::Fenced(d, Box::new(n))
}

fn row(items: Vec<Node>) -> Node {
    if items.len() == 1 {
        items.into_iter().next().unwrap_or(Node::Row(Vec::new()))
    } else {
        Node::Row(items)
    }
}

/// A variable name such as `x`, `theta`, `x_1`, `a_b` as italic base + subscript.
pub fn var_node(name: &str) -> Node {
    let (base, sub) = match name.split_once('_') {
        Some((b, s)) => (b, Some(s)),
        None => (name, None),
    };
    let base_node = match greek_char(base) {
        Some(g) => text(italic(g).to_string(), TextKind::Italic),
        None => text(italic_str(base), TextKind::Italic),
    };
    match sub {
        None => base_node,
        Some(s) => {
            let sub_node = if s.chars().all(|c| c.is_ascii_digit()) {
                upright(s)
            } else {
                var_node(s)
            };
            Node::Scripts {
                base: Box::new(base_node),
                sub: Some(Box::new(sub_node)),
                sup: None,
            }
        }
    }
}

fn num_node(v: f64) -> Node {
    upright(format!("{v}"))
}

fn func_name(f: Func) -> String {
    match f {
        Func::Asin => "arcsin".into(),
        Func::Acos => "arccos".into(),
        Func::Atan => "arctan".into(),
        _ => f.name().into(),
    }
}

fn args_row(args: &[Expr]) -> Node {
    let mut items = Vec::new();
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            items.push(text(",", TextKind::Punct));
        }
        items.push(expr_node(a));
    }
    row(items)
}

/// Child at minimum precedence `min`, parenthesised if it binds more loosely.
fn at(e: &Expr, min: u8) -> Node {
    if prec(e) < min {
        fenced(Delim::Paren, expr_node(e))
    } else {
        expr_node(e)
    }
}

/// Base of a power or factorial: fractions need parentheses there even though they are otherwise atomic.
fn script_base(e: &Expr) -> Node {
    if matches!(e, Expr::Bin(BinOp::Div, ..)) {
        fenced(Delim::Paren, expr_node(e))
    } else {
        at(e, P_ATOM)
    }
}

/// Does the displayed expression start with a digit? (Then juxtaposition would merge numbers: use `·`.)
fn starts_with_number(e: &Expr) -> bool {
    match e {
        Expr::Num(_) => true,
        Expr::Bin(BinOp::Mul | BinOp::Pow, a, _) => prec(a) >= P_MUL && starts_with_number(a),
        Expr::Factorial(a) => starts_with_number(a),
        _ => false,
    }
}

fn starts_with_word(e: &Expr) -> bool {
    match e {
        Expr::Call(f, _) => !matches!(
            f,
            Func::Abs | Func::Sqrt | Func::Root | Func::Floor | Func::Ceil
        ),
        Expr::Bin(BinOp::Mul | BinOp::Pow, a, _) => prec(a) >= P_MUL && starts_with_word(a),
        _ => false,
    }
}

fn ends_with_word(e: &Expr) -> bool {
    match e {
        Expr::Call(f, _) => !matches!(
            f,
            Func::Abs | Func::Sqrt | Func::Root | Func::Floor | Func::Ceil
        ),
        Expr::Bin(BinOp::Mul, _, b) => ends_with_word(b),
        _ => false,
    }
}

/// Display tree of an expression.
pub fn expr_node(e: &Expr) -> Node {
    match e {
        Expr::Num(v) => num_node(*v),
        Expr::Var(v) => var_node(v),
        Expr::Const(c) => match c {
            Constant::Pi => text(italic('π').to_string(), TextKind::Italic),
            Constant::E => text(italic('e').to_string(), TextKind::Italic),
            Constant::Tau => text(italic('τ').to_string(), TextKind::Italic),
        },
        Expr::Neg(a) => row(vec![upright("−"), at(a, P_MUL)]),
        Expr::Bin(o, a, b) => match o {
            BinOp::Add => row(vec![at(a, P_LOW), op("+"), at(b, P_MUL)]),
            BinOp::Sub => row(vec![at(a, P_LOW), op("−"), at(b, P_MUL)]),
            BinOp::Mul => {
                let l = at(a, P_MUL);
                let r = at(b, P_MUL);
                let right_parens = prec(b) < P_MUL;
                if !right_parens && starts_with_number(b) {
                    row(vec![l, op("·"), r])
                } else if !right_parens && (ends_with_word(a) || starts_with_word(b)) {
                    row(vec![l, Node::Space(0.17), r])
                } else {
                    row(vec![l, r])
                }
            }
            BinOp::Div => Node::Frac(Box::new(expr_node(a)), Box::new(expr_node(b))),
            BinOp::Pow => {
                let sup = Some(Box::new(expr_node(b)));
                // x_1^2: put both scripts on the same base.
                if let Node::Scripts {
                    base,
                    sub,
                    sup: None,
                } = expr_node(a)
                    && matches!(**a, Expr::Var(_))
                {
                    return Node::Scripts { base, sub, sup };
                }
                Node::Scripts {
                    base: Box::new(script_base(a)),
                    sub: None,
                    sup,
                }
            }
        },
        Expr::Call(f, args) => match f {
            Func::Sqrt => Node::Sqrt {
                index: None,
                body: Box::new(expr_node(&args[0])),
            },
            Func::Root => Node::Sqrt {
                index: Some(Box::new(expr_node(&args[0]))),
                body: Box::new(expr_node(&args[1])),
            },
            Func::Abs => fenced(Delim::Bar, expr_node(&args[0])),
            Func::Floor => fenced(Delim::Floor, expr_node(&args[0])),
            Func::Ceil => fenced(Delim::Ceil, expr_node(&args[0])),
            Func::LogBase => row(vec![
                Node::Scripts {
                    base: Box::new(upright("log")),
                    sub: Some(Box::new(expr_node(&args[0]))),
                    sup: None,
                },
                fenced(Delim::Paren, expr_node(&args[1])),
            ]),
            _ => row(vec![
                upright(func_name(*f)),
                fenced(Delim::Paren, args_row(args)),
            ]),
        },
        Expr::Factorial(a) => row(vec![script_base(a), upright("!")]),
        Expr::Piecewise { cases, otherwise } => {
            if let [(c, Expr::Num(v))] = cases.as_slice()
                && *v == 1.0
                && otherwise.is_none()
            {
                return fenced(Delim::Brace, chain_node(c));
            }
            let mut rows: Vec<(Node, Option<Node>)> = cases
                .iter()
                .map(|(c, v)| (expr_node(v), Some(chain_node(c))))
                .collect();
            if let Some(o) = otherwise {
                rows.push((expr_node(o), None));
            }
            Node::Cases(rows)
        }
        Expr::Deriv { var, body } => {
            let d = if body.free_vars().len() > 1 {
                "∂"
            } else {
                "d"
            };
            row(vec![
                Node::Frac(
                    Box::new(upright(d)),
                    Box::new(row(vec![upright(d), var_node(var)])),
                ),
                fenced(Delim::Paren, expr_node(body)),
            ])
        }
        Expr::Grad(body) => row(vec![upright("∇"), fenced(Delim::Paren, expr_node(body))]),
        Expr::Div(body) => row(vec![
            upright("∇"),
            upright("·"),
            fenced(Delim::Paren, expr_node(body)),
        ]),
        Expr::Curl(body) => row(vec![
            upright("∇"),
            upright("×"),
            fenced(Delim::Paren, expr_node(body)),
        ]),
        Expr::Integral { var, lo, hi, body } => row(vec![
            Node::BigOp {
                sym: BigSym::Int,
                lower: Some(Box::new(expr_node(lo))),
                upper: Some(Box::new(expr_node(hi))),
            },
            at(body, P_MUL),
            Node::Space(0.17),
            upright("d"),
            var_node(var),
        ]),
        Expr::BigOp {
            kind,
            var,
            lo,
            hi,
            body,
        } => row(vec![
            Node::BigOp {
                sym: match kind {
                    BigOpKind::Sum => BigSym::Sum,
                    BigOpKind::Prod => BigSym::Prod,
                },
                lower: Some(Box::new(row(vec![
                    var_node(var),
                    upright("="),
                    expr_node(lo),
                ]))),
                upper: Some(Box::new(expr_node(hi))),
            },
            at(body, P_MUL),
        ]),
        Expr::Tuple(items) => fenced(Delim::Paren, args_row(items)),
        Expr::Apply { name, args } => {
            row(vec![var_node(name), fenced(Delim::Paren, args_row(args))])
        }
    }
}

fn rel_symbol(r: Rel) -> &'static str {
    match r {
        Rel::Eq => "=",
        Rel::Lt => "<",
        Rel::Le => "≤",
        Rel::Gt => ">",
        Rel::Ge => "≥",
    }
}

pub fn chain_node(c: &Chain) -> Node {
    let mut items = vec![expr_node(&c.first)];
    for (r, e) in &c.rest {
        items.push(text(rel_symbol(*r), TextKind::Rel));
        items.push(expr_node(e));
    }
    row(items)
}

/// Display tree of a whole statement (one expression-list row).
pub fn statement_node(s: &Statement) -> Node {
    match s {
        Statement::Relations(chains) => {
            let mut items = Vec::new();
            for (i, c) in chains.iter().enumerate() {
                if i > 0 {
                    items.push(text(",", TextKind::Punct));
                    items.push(Node::Space(0.3));
                }
                items.push(chain_node(c));
            }
            row(items)
        }
        Statement::Slice(c) => row(vec![upright("slice"), Node::Space(0.4), chain_node(c)]),
        Statement::LineIntegral { integrand, path } => {
            // As written: a vector is ∫ F·dr; the classifier's verdict replaces this (see `line_integral_node`).
            let work = matches!(integrand, Expr::Tuple(_) | Expr::Grad(_) | Expr::Curl(_));
            line_integral_node(integrand, path, work, false)
        }
        Statement::SurfaceIntegral { integrand, surface } => {
            let work = matches!(integrand, Expr::Tuple(_) | Expr::Grad(_) | Expr::Curl(_));
            surface_integral_node(integrand, work, matches!(surface, Surface::Boundary(_)))
        }
        Statement::Integrate { integrand, region } => {
            let triple = integral_is_triple(integrand, region);
            let mut lower = Vec::new();
            for (i, c) in region.iter().enumerate() {
                if i > 0 {
                    lower.push(text(",", TextKind::Punct));
                    lower.push(Node::Space(0.2));
                }
                lower.push(chain_node(c));
            }
            row(vec![
                Node::BigOp {
                    sym: if triple { BigSym::Iiint } else { BigSym::Iint },
                    lower: Some(Box::new(row(lower))),
                    upper: None,
                },
                Node::Space(0.1),
                at(integrand, P_MUL),
                Node::Space(0.17),
                upright("d"),
                var_node(if triple { "V" } else { "A" }),
            ])
        }
    }
}

/// A line integral (D-86, D-87): ∫_C (∮_C when `closed`) then `F · dr` (`work`) or `f ds`. The curve C itself is
/// shown after the value ([`curve_node`]), so the value stays in view when the curve is long.
pub fn line_integral_node(integrand: &Expr, _path: &Path, work: bool, closed: bool) -> Node {
    let mut items = vec![
        Node::BigOp {
            sym: if closed {
                BigSym::Oint
            } else {
                BigSym::CurveInt
            },
            lower: Some(Box::new(var_node("C"))),
            upper: None,
        },
        Node::Space(0.1),
    ];
    if work {
        items.extend([
            at(integrand, P_MUL),
            Node::Space(0.17),
            text("·", TextKind::Op),
            Node::Space(0.17),
            upright("d"),
            var_node("r"),
        ]);
    } else {
        items.extend([
            at(integrand, P_MUL),
            Node::Space(0.17),
            upright("d"),
            var_node("s"),
        ]);
    }
    row(items)
}

/// A surface integral (D-89): ∬_S (∯_S for the boundary of a solid) then `F · n dS` (a flux) or `f dS`. The surface
/// is shown after the value ([`surface_node`]).
pub fn surface_integral_node(integrand: &Expr, flux: bool, closed: bool) -> Node {
    let mut items = vec![
        Node::BigOp {
            sym: if closed {
                BigSym::Oiint
            } else {
                BigSym::SurfInt
            },
            lower: Some(Box::new(var_node("S"))),
            upper: None,
        },
        Node::Space(0.1),
        at(integrand, P_MUL),
        Node::Space(0.17),
    ];
    if flux {
        items.extend([
            text("·", TextKind::Op),
            Node::Space(0.17),
            var_node("n"),
            Node::Space(0.17),
        ]);
    }
    items.extend([upright("d"), var_node("S")]);
    row(items)
}

/// A surface integral's surface as shown after its value: `S: (…), 0 ≤ u ≤ 1, …`, `S: z = f over …` or
/// `S: boundary of …`.
pub fn surface_node(surface: &Surface) -> Node {
    let list = |items: &mut Vec<Node>, cs: &[Chain]| {
        for (i, c) in cs.iter().enumerate() {
            if i > 0 {
                items.push(text(",", TextKind::Punct));
                items.push(Node::Space(0.2));
            }
            items.push(chain_node(c));
        }
    };
    let mut items = vec![var_node("S"), text(":", TextKind::Punct), Node::Space(0.3)];
    match surface {
        Surface::Parametric { surface, ranges } => {
            items.push(expr_node(surface));
            if !ranges.is_empty() {
                items.push(text(",", TextKind::Punct));
                items.push(Node::Space(0.2));
                list(&mut items, ranges);
            }
        }
        Surface::Graph { equation, region } => {
            items.push(chain_node(equation));
            items.extend([Node::Space(0.3), upright("over"), Node::Space(0.3)]);
            list(&mut items, region);
        }
        Surface::Boundary(region) => {
            items.extend([upright("boundary of"), Node::Space(0.3)]);
            list(&mut items, region);
        }
    }
    row(items)
}

/// A line integral's curve as shown after its value: `C: (cos t, sin t, 0), 0 ≤ t ≤ 2π` or `C: P → Q → R`.
pub fn curve_node(path: &Path) -> Node {
    let curve = match path {
        Path::Curve { curve, range } => {
            let mut items = vec![expr_node(curve)];
            if let Some(c) = range {
                items.push(text(",", TextKind::Punct));
                items.push(Node::Space(0.2));
                items.push(chain_node(c));
            }
            row(items)
        }
        Path::Points(points) => {
            let mut items = Vec::new();
            for (i, p) in points.iter().enumerate() {
                if i > 0 {
                    items.push(Node::Space(0.15));
                    items.push(text("→", TextKind::Rel));
                    items.push(Node::Space(0.15));
                }
                items.push(expr_node(p));
            }
            row(items)
        }
    };
    row(vec![
        var_node("C"),
        text(":", TextKind::Punct),
        Node::Space(0.3),
        curve,
    ])
}

/// Whether `integrate f over …` is a triple integral as written: z (or spherical ρ, φ) appears anywhere. (The
/// classifier decides the same way after definitions are written out.)
pub fn integral_is_triple(integrand: &Expr, region: &[Chain]) -> bool {
    let three = |e: &Expr| {
        let v = e.free_vars();
        ["z", "rho", "phi"].iter().any(|n| v.contains(*n))
    };
    three(integrand) || region.iter().flat_map(Chain::exprs).any(three)
}

#[cfg(test)]
mod tests {
    // REQ: UI-5 (D-31) — rendered-math preview
    use super::*;
    use nablab_math::parse_statement;

    fn show(src: &str) -> String {
        statement_node(&parse_statement(src).unwrap_or_else(|e| panic!("{src}: {e}"))).to_string()
    }

    #[test]
    fn italic_mapping() {
        assert_eq!(italic('x'), '\u{1D465}');
        assert_eq!(italic('h'), '\u{210E}');
        assert_eq!(italic('A'), '\u{1D434}');
        assert_eq!(italic('θ'), '\u{1D703}');
        assert_eq!(italic('φ'), '\u{1D711}');
        assert_eq!(italic('ρ'), '\u{1D70C}');
        assert_eq!(italic('1'), '1');
    }

    #[test]
    fn trailing_restriction_is_shown_after_the_expression() {
        // REQ: D-43
        let s = nablab_math::parse_statement("z = x y / 10 {x > 0}").unwrap();
        let shown = statement_node(&s).to_string();
        let frac = shown.find("frac(").unwrap();
        let brace = shown.find('{').unwrap();
        assert!(brace > frac, "{shown}");
        let denominator = &shown[frac..brace];
        assert!(!denominator.contains('>'), "{shown}");
    }

    #[test]
    fn display_table() {
        let x = italic('x');
        let y = italic('y');
        let z = italic('z');
        let cases: Vec<(&str, String)> = vec![
            ("x^2 + y^2 = 1", format!("{x}^(2)+{y}^(2)=1")),
            ("1/(2x)", format!("frac(1,2{x})")),
            ("1/2 x", format!("frac(1,2{x})")),
            ("(1/2) x", format!("frac(1,2){x}")),
            ("x_1^2", format!("{x}_(1)^(2)")),
            ("2x", format!("2{x}")),
            ("x*2", format!("{x}·2")),
            ("2*3", "2·3".to_string()),
            ("x(y+1)", format!("{x}({y}+1)")),
            ("(x+1)^2", format!("({x}+1)^(2)")),
            ("(1/2)^x", format!("(frac(1,2))^({x})")),
            ("x - (y - z)", format!("{x}−({y}−{z})")),
            ("-x^2", format!("−{x}^(2)")),
            ("x*(-y)", format!("{x}(−{y})")),
            ("sqrt(x)", format!("sqrt({x})")),
            ("root(3, x)", format!("root(3,{x})")),
            ("|x|", format!("|{x}|")),
            ("floor(x)", format!("⌊{x}⌋")),
            ("sin(x)cos(y)", format!("sin({x}) cos({y})")),
            ("arcsin x", format!("arcsin({x})")),
            ("log_2(x)", format!("log_(2)({x})")),
            ("x_1", format!("{x}_(1)")),
            ("theta", italic('θ').to_string()),
            ("x!", format!("{x}!")),
            (
                "{x > 0: x, -x}",
                format!("cases({x} if {x}>0;−{x} otherwise)"),
            ),
            ("z = x {x > 0}", format!("{z}={x}{{{x}>0}}")),
            ("d/dx x^2", format!("frac(d,d{x})({x}^(2))")),
            ("d/dx (xy)", format!("frac(∂,∂{x})({x}{y})")),
            ("grad(xy)", format!("∇({x}{y})")),
            ("int_0^1 x^2 dx", format!("∫_(0)^(1){x}^(2) d{x}")),
            (
                "sum_{n=1}^{10} n^2",
                format!("∑_({}=1)^(10){}^(2)", italic('n'), italic('n')),
            ),
            ("(1, 2, 3)", "(1,2,3)".to_string()),
            ("x <= 1", format!("{x}≤1")),
            ("x = 1, y = 2", format!("{x}=1, {y}=2")),
            ("slice z = 0", format!("slice {z}=0")),
            ("pi r^2", format!("{}{}^(2)", italic('π'), italic('r'))),
        ];
        let mut failures = Vec::new();
        for (src, want) in &cases {
            let got = show(src);
            if &got != want {
                failures.push(format!("{src:?}: got {got:?}, want {want:?}"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
