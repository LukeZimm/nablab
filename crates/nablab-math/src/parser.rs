//! Pratt parser: tokens → [`Statement`] / [`Expr`].
//!
//! Precedence (loosest → tightest): relations, `+ -`, `* /`, implicit multiplication, unary minus
//! operand, `^` (right-assoc), postfix `!`. Implicit multiplication binds tighter than `/`, so
//! `1/2x` = 1/(2x) (as typed in Desmos). A function without parentheses takes the following
//! implicit product: `sin 2x` = sin(2x), `sin x cos y` = sin(x)·cos(y), `sin(x)y` = sin(x)·y.

use crate::ast::{BigOpKind, BinOp, Chain, Expr, Path, Rel, Statement, Surface};
use crate::error::{ParseError, ParseErrorKind as K, Span};
use crate::lexer::{Tok, Token, lex};
use crate::names::{Arity, Func, Keyword};

/// Parses one expression-list row.
pub fn parse_statement(src: &str) -> Result<Statement, ParseError> {
    let mut p = Parser::new(src)?;
    let stmt = if p.eat(&Tok::Kw(Keyword::Slice)) {
        Statement::Slice(p.chain()?)
    } else if p.eat(&Tok::Kw(Keyword::Integrate)) {
        let integrand = p.expr(0)?;
        if p.eat(&Tok::Kw(Keyword::Along)) {
            // A line integral (D-86): `from P to Q to …`, or a curve with an optional parameter range.
            let path = if p.eat(&Tok::Kw(Keyword::From)) {
                let mut points = vec![p.expr(0)?];
                p.expect(
                    &Tok::Kw(Keyword::To),
                    "'to' and the next point, e.g. from (0, 0, 0) to (1, 2, 3)",
                )?;
                points.push(p.expr(0)?);
                while p.eat(&Tok::Kw(Keyword::To)) {
                    points.push(p.expr(0)?);
                }
                Path::Points(points)
            } else {
                let curve = p.expr(0)?;
                let range = if p.eat(&Tok::Comma) {
                    Some(p.chain()?)
                } else {
                    None
                };
                Path::Curve { curve, range }
            };
            Statement::LineIntegral { integrand, path }
        } else if p.eat(&Tok::Kw(Keyword::Across)) {
            // A surface integral (D-89): `boundary of <region>`, `z = f over <region>`, or a parametric surface.
            let surface = if p.eat(&Tok::Kw(Keyword::Boundary)) {
                p.expect(
                    &Tok::Kw(Keyword::Of),
                    "'of' and the solid, e.g. boundary of x^2 + y^2 + z^2 <= 4",
                )?;
                let mut region = vec![p.chain()?];
                while p.eat(&Tok::Comma) {
                    region.push(p.chain()?);
                }
                Surface::Boundary(region)
            } else {
                let first = p.chain()?;
                if p.eat(&Tok::Kw(Keyword::Over)) {
                    let mut region = vec![p.chain()?];
                    while p.eat(&Tok::Comma) {
                        region.push(p.chain()?);
                    }
                    Surface::Graph {
                        equation: first,
                        region,
                    }
                } else {
                    let mut ranges = Vec::new();
                    while p.eat(&Tok::Comma) {
                        ranges.push(p.chain()?);
                    }
                    if first.is_relation() {
                        // `z = f` without a region: keep it as a graph with no region, for a clear message.
                        Surface::Graph {
                            equation: first,
                            region: ranges,
                        }
                    } else {
                        Surface::Parametric {
                            surface: first.first,
                            ranges,
                        }
                    }
                }
            };
            Statement::SurfaceIntegral { integrand, surface }
        } else {
            p.expect(
                &Tok::Kw(Keyword::Over),
                "'over' and the region, e.g. integrate x y over 0 <= x <= 1, or 'along' and a curve",
            )?;
            let mut region = vec![p.chain()?];
            while p.eat(&Tok::Comma) {
                region.push(p.chain()?);
            }
            Statement::Integrate { integrand, region }
        }
    } else {
        let mut chains = vec![p.chain()?];
        while p.eat(&Tok::Comma) {
            chains.push(p.chain()?);
        }
        Statement::Relations(chains)
    };
    p.expect_end()?;
    let mut stmt = stmt;
    hoist_trailing_restriction(&mut stmt);
    Ok(stmt)
}

/// D-43: a restriction `{cond}` at the very end of a statement applies to the whole last expression, not just the
/// factor it is glued to by precedence: `z = x y / 10 {x > 0}` means `z = (x y / 10)·{x > 0}`, not
/// `x y / (10·{x > 0})`. (Same values either way; this keeps the display and the meaning obvious.)
fn hoist_trailing_restriction(stmt: &mut Statement) {
    let chain = match stmt {
        Statement::Slice(c) => c,
        Statement::Relations(cs) | Statement::Integrate { region: cs, .. } => match cs.last_mut() {
            Some(c) => c,
            None => return,
        },
        Statement::LineIntegral { .. } | Statement::SurfaceIntegral { .. } => return,
    };
    let last = match chain.rest.last_mut() {
        Some((_, e)) => e,
        None => &mut chain.first,
    };
    // Already at the top: `a·{c}`.
    if let Expr::Bin(BinOp::Mul, _, r) = last
        && is_restriction(r)
    {
        return;
    }
    if let Some(r) = take_trailing_restriction(last) {
        let body = std::mem::replace(last, Expr::Num(0.0));
        *last = Expr::mul(body, r);
    }
}

fn is_restriction(e: &Expr) -> bool {
    matches!(e, Expr::Piecewise { cases, otherwise: None } if cases.len() == 1 && cases[0].1 == Expr::Num(1.0))
}

/// Removes the restriction factor at the end of `e`'s right spine (through `+ − · /`, unary minus and a function
/// applied without parentheses), returning it.
pub(crate) fn take_trailing_restriction(e: &mut Expr) -> Option<Expr> {
    match e {
        Expr::Bin(BinOp::Mul, a, b) if is_restriction(b) => {
            let r = std::mem::replace(&mut **b, Expr::Num(1.0));
            let a = std::mem::replace(&mut **a, Expr::Num(0.0));
            *e = a;
            Some(r)
        }
        Expr::Bin(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, _, b) => {
            take_trailing_restriction(b)
        }
        Expr::Neg(a) => take_trailing_restriction(a),
        Expr::Call(_, args) if args.len() == 1 => take_trailing_restriction(&mut args[0]),
        _ => None,
    }
}

/// Parses a single expression (no relations).
pub fn parse_expr(src: &str) -> Result<Expr, ParseError> {
    let mut p = Parser::new(src)?;
    let e = p.expr(0)?;
    p.expect_end()?;
    Ok(e)
}

// Binding powers.
const BP_ADD: u8 = 10;
const BP_MUL: u8 = 20;
const BP_IMPLICIT: u8 = 25;

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    src_len: usize,
    /// Open `|…|` pairs: a `|` in operator position closes instead of starting a new factor.
    abs_depth: usize,
    /// Inside `int … dx`: `d` followed by a letter ends the integrand.
    int_depth: usize,
}

impl Parser {
    fn new(src: &str) -> Result<Self, ParseError> {
        let toks = lex(src)?;
        if toks.is_empty() {
            return Err(ParseError::new(K::Empty, Span::new(0, src.len())));
        }
        Ok(Self {
            toks,
            pos: 0,
            src_len: src.len(),
            abs_depth: 0,
            int_depth: 0,
        })
    }

    // ---- token helpers ----

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|t| &t.tok)
    }

    fn peek_n(&self, n: usize) -> Option<&Tok> {
        self.toks.get(self.pos + n).map(|t| &t.tok)
    }

    fn span(&self) -> Span {
        self.toks
            .get(self.pos)
            .map(|t| t.span)
            .unwrap_or(Span::new(self.src_len, self.src_len))
    }

    fn bump(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).map(|t| t.tok.clone());
        self.pos += 1;
        t
    }

    fn eat(&mut self, tok: &Tok) -> bool {
        if self.peek() == Some(tok) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn err_expected(&self, expected: &'static str) -> ParseError {
        match self.peek() {
            Some(t) => ParseError::new(
                K::UnexpectedToken {
                    found: t.describe(),
                    expected,
                },
                self.span(),
            ),
            None => ParseError::new(K::UnexpectedEnd { expected }, self.span()),
        }
    }

    fn expect(&mut self, tok: &Tok, expected: &'static str) -> Result<(), ParseError> {
        if self.eat(tok) {
            Ok(())
        } else {
            Err(self.err_expected(expected))
        }
    }

    fn expect_end(&self) -> Result<(), ParseError> {
        if self.peek().is_none() {
            Ok(())
        } else {
            Err(self.err_expected("end of expression"))
        }
    }

    fn ident(&mut self, expected: &'static str) -> Result<String, ParseError> {
        match self.peek() {
            Some(Tok::Ident(name)) => {
                let name = name.clone();
                self.pos += 1;
                Ok(name)
            }
            _ => Err(self.err_expected(expected)),
        }
    }

    // ---- grammar ----

    /// `expr (rel expr)*`
    fn chain(&mut self) -> Result<Chain, ParseError> {
        let first = self.expr(0)?;
        let mut rest = Vec::new();
        while let Some(Tok::Rel(rel)) = self.peek() {
            let rel = *rel;
            self.pos += 1;
            rest.push((rel, self.expr(0)?));
        }
        Ok(Chain { first, rest })
    }

    fn expr(&mut self, min_bp: u8) -> Result<Expr, ParseError> {
        let mut lhs = self.prefix()?;
        loop {
            let (op, l_bp, explicit) = match self.peek() {
                Some(Tok::Plus) => (BinOp::Add, BP_ADD, true),
                Some(Tok::Minus) => (BinOp::Sub, BP_ADD, true),
                Some(Tok::Star) => (BinOp::Mul, BP_MUL, true),
                Some(Tok::Slash) => (BinOp::Div, BP_MUL, true),
                _ if self.starts_operand() => (BinOp::Mul, BP_IMPLICIT, false),
                _ => break,
            };
            if l_bp < min_bp {
                break;
            }
            if explicit {
                self.pos += 1;
            }
            let rhs = self.expr(l_bp + 1)?;
            lhs = Expr::bin(op, lhs, rhs);
        }
        Ok(lhs)
    }

    /// Unary minus/plus, then a power term.
    fn prefix(&mut self) -> Result<Expr, ParseError> {
        match self.peek() {
            Some(Tok::Minus) => {
                self.pos += 1;
                Ok(Expr::neg(self.expr(BP_MUL)?))
            }
            Some(Tok::Plus) => {
                self.pos += 1;
                self.expr(BP_MUL)
            }
            _ => self.power(),
        }
    }

    /// `postfix ('^' exponent)?`
    fn power(&mut self) -> Result<Expr, ParseError> {
        let base = self.postfix()?;
        if self.eat(&Tok::Caret) {
            let exp = self.exponent()?;
            return Ok(Expr::pow(base, exp));
        }
        Ok(base)
    }

    /// Exponent: optional unary minus, then a single power term (right-assoc): `x^-2`, `x^{2y}`, `2^3^2`.
    fn exponent(&mut self) -> Result<Expr, ParseError> {
        if self.eat(&Tok::Minus) {
            return Ok(Expr::neg(self.exponent()?));
        }
        if self.eat(&Tok::Plus) {
            return self.exponent();
        }
        self.power()
    }

    /// Atom followed by `!`s.
    fn postfix(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.atom()?;
        while self.eat(&Tok::Bang) {
            e = Expr::Factorial(Box::new(e));
        }
        Ok(e)
    }

    /// Whether the next token can begin an implicit-multiplication operand.
    fn starts_operand(&self) -> bool {
        match self.peek() {
            Some(Tok::Num { .. } | Tok::Const(_) | Tok::Func(_) | Tok::LParen | Tok::LBrace) => {
                true
            }
            Some(Tok::Kw(k)) => !matches!(
                k,
                Keyword::Slice
                    | Keyword::Integrate
                    | Keyword::Over
                    | Keyword::Along
                    | Keyword::From
                    | Keyword::To
                    | Keyword::Across
                    | Keyword::Boundary
                    | Keyword::Of
            ),
            Some(Tok::Pipe) => self.abs_depth == 0,
            Some(Tok::Ident(name)) => {
                !(self.int_depth > 0
                    && name == "d"
                    && matches!(self.peek_n(1), Some(Tok::Ident(_))))
            }
            _ => false,
        }
    }

    fn starts_function(&self) -> bool {
        matches!(self.peek(), Some(Tok::Func(_) | Tok::Kw(_))) || self.derivative_ahead().is_some()
    }

    fn atom(&mut self) -> Result<Expr, ParseError> {
        let start = self.span();
        let Some(tok) = self.peek().cloned() else {
            return Err(self.err_expected("a number, variable or '('"));
        };
        match tok {
            Tok::Num { value, .. } => {
                self.pos += 1;
                Ok(Expr::Num(value))
            }
            Tok::Const(c) => {
                self.pos += 1;
                Ok(Expr::Const(c))
            }
            Tok::Ident(_) => {
                if let Some(var) = self.derivative_ahead() {
                    self.pos += 4;
                    let body = self.fn_arg()?;
                    return Ok(Expr::Deriv {
                        var,
                        body: Box::new(body),
                    });
                }
                let mut name = self.ident("a variable")?;
                if self.eat(&Tok::Underscore) {
                    let sub = self.subscript_text()?;
                    name = format!("{name}_{sub}");
                }
                // `f(…)`: a user function call or a product, decided once definitions are known (crate::defs).
                if self.peek() == Some(&Tok::LParen) && !crate::classify::is_reserved_var(&name) {
                    self.pos += 1;
                    let saved = self.abs_depth;
                    self.abs_depth = 0;
                    let mut args = vec![self.expr(0)?];
                    while self.eat(&Tok::Comma) {
                        args.push(self.expr(0)?);
                    }
                    self.abs_depth = saved;
                    self.expect(&Tok::RParen, "')'")?;
                    return Ok(Expr::Apply { name, args });
                }
                Ok(Expr::Var(name))
            }
            Tok::Func(f) => {
                self.pos += 1;
                self.function(f, start)
            }
            Tok::LParen => {
                self.pos += 1;
                let saved = self.abs_depth;
                self.abs_depth = 0;
                let first = self.expr(0)?;
                let e = if self.eat(&Tok::Comma) {
                    let mut items = vec![first, self.expr(0)?];
                    while self.eat(&Tok::Comma) {
                        items.push(self.expr(0)?);
                    }
                    Expr::Tuple(items)
                } else {
                    first
                };
                self.abs_depth = saved;
                self.expect(&Tok::RParen, "')'")?;
                Ok(e)
            }
            Tok::LBracket => Err(ParseError::new(K::Unsupported("Lists in [ ]"), start)),
            Tok::LBrace => self.brace(),
            Tok::Pipe => {
                self.pos += 1;
                self.abs_depth += 1;
                let inner = self.expr(0)?;
                self.abs_depth -= 1;
                self.expect(&Tok::Pipe, "closing '|'")?;
                Ok(Expr::call1(Func::Abs, inner))
            }
            Tok::Kw(Keyword::Frac) => {
                self.pos += 1;
                self.frac()
            }
            Tok::Kw(Keyword::Partial) => {
                if let Some(var) = self.derivative_ahead() {
                    self.pos += 4;
                    let body = self.fn_arg()?;
                    Ok(Expr::Deriv {
                        var,
                        body: Box::new(body),
                    })
                } else {
                    Err(self.err_expected("∂/∂x"))
                }
            }
            Tok::Kw(Keyword::Int) => {
                self.pos += 1;
                self.integral()
            }
            Tok::Kw(Keyword::Sum) => {
                self.pos += 1;
                self.big_op(BigOpKind::Sum)
            }
            Tok::Kw(Keyword::Prod) => {
                self.pos += 1;
                self.big_op(BigOpKind::Prod)
            }
            Tok::Kw(Keyword::Diff) => {
                self.pos += 1;
                self.expect(&Tok::LParen, "'(' after diff")?;
                let body = self.expr(0)?;
                self.expect(&Tok::Comma, "',' then the variable, e.g. diff(x^2, x)")?;
                let var = self.ident("a variable")?;
                self.expect(&Tok::RParen, "')'")?;
                Ok(Expr::Deriv {
                    var,
                    body: Box::new(body),
                })
            }
            Tok::Kw(Keyword::Grad) => {
                self.pos += 1;
                Ok(Expr::Grad(Box::new(self.fn_arg()?)))
            }
            Tok::Kw(Keyword::Div) => {
                self.pos += 1;
                Ok(Expr::Div(Box::new(self.fn_arg()?)))
            }
            Tok::Kw(Keyword::Curl) => {
                self.pos += 1;
                Ok(Expr::Curl(Box::new(self.fn_arg()?)))
            }
            Tok::Kw(Keyword::Integrate | Keyword::Over) => Err(ParseError::new(
                K::UnexpectedToken {
                    found: if matches!(tok, Tok::Kw(Keyword::Over)) {
                        "over".into()
                    } else {
                        "integrate".into()
                    },
                    expected: "'integrate' only at the start, e.g. integrate x y over 0 <= x <= 1",
                },
                start,
            )),
            Tok::Kw(Keyword::Along | Keyword::From | Keyword::To) => Err(ParseError::new(
                K::UnexpectedToken {
                    found: match tok {
                        Tok::Kw(Keyword::Along) => "along",
                        Tok::Kw(Keyword::From) => "from",
                        _ => "to",
                    }
                    .into(),
                    expected: "'along', 'from' and 'to' only in a line integral, e.g. integrate x along from (0, 0, 0) to (1, 1, 1)",
                },
                start,
            )),
            Tok::Kw(Keyword::Across | Keyword::Boundary | Keyword::Of) => Err(ParseError::new(
                K::UnexpectedToken {
                    found: match tok {
                        Tok::Kw(Keyword::Across) => "across",
                        Tok::Kw(Keyword::Boundary) => "boundary",
                        _ => "of",
                    }
                    .into(),
                    expected: "'across' and 'boundary of' only in a surface integral, e.g. integrate 1 across boundary of x^2 + y^2 + z^2 <= 4",
                },
                start,
            )),
            Tok::Kw(Keyword::Slice) => Err(ParseError::new(
                K::UnexpectedToken {
                    found: "slice".into(),
                    expected: "'slice' only at the start, e.g. slice z = 0",
                },
                start,
            )),
            _ => Err(self.err_expected("a number, variable or '('")),
        }
    }

    /// Detects `d/dx` or `∂/∂x` at the cursor; returns the variable name.
    fn derivative_ahead(&self) -> Option<String> {
        let is_d = |t: Option<&Tok>| match t {
            Some(Tok::Ident(n)) => n == "d",
            Some(Tok::Kw(Keyword::Partial)) => true,
            _ => false,
        };
        if is_d(self.peek())
            && self.peek_n(1) == Some(&Tok::Slash)
            && is_d(self.peek_n(2))
            && let Some(Tok::Ident(v)) = self.peek_n(3)
        {
            return Some(v.clone());
        }
        None
    }

    /// Subscript after `_` on a variable: `1`, `12`, `a`, `{max}`.
    fn subscript_text(&mut self) -> Result<String, ParseError> {
        let span = self.span();
        match self.bump() {
            Some(Tok::Num { text, .. }) => Ok(text),
            Some(Tok::Ident(s)) => Ok(s),
            Some(Tok::LBrace) => {
                let mut text = String::new();
                loop {
                    match self.bump() {
                        Some(Tok::RBrace) => break,
                        Some(Tok::Num { text: t, .. }) | Some(Tok::Ident(t)) => text.push_str(&t),
                        _ => return Err(ParseError::new(K::InvalidSubscript, span)),
                    }
                }
                if text.is_empty() {
                    return Err(ParseError::new(K::InvalidSubscript, span));
                }
                Ok(text)
            }
            _ => Err(ParseError::new(K::InvalidSubscript, span)),
        }
    }

    /// Argument of a function written without parentheses: an implicit product of power terms,
    /// stopping at explicit operators and at the next function name.
    fn fn_arg(&mut self) -> Result<Expr, ParseError> {
        if self.eat(&Tok::Minus) {
            return Ok(Expr::neg(self.fn_arg()?));
        }
        let mut e = self.power()?;
        while self.starts_operand() && !self.starts_function() {
            let rhs = self.power()?;
            e = Expr::mul(e, rhs);
        }
        Ok(e)
    }

    fn function(&mut self, mut f: Func, start: Span) -> Result<Expr, ParseError> {
        let mut power = None;
        let mut extra = Vec::new();
        // f^2 x, f^-1 x
        if f.allows_power_notation() && self.peek() == Some(&Tok::Caret) {
            self.pos += 1;
            let e = self.exponent()?;
            if e == Expr::neg(Expr::Num(1.0)) {
                f = f.inverse().unwrap_or(f);
            } else {
                power = Some(e);
            }
        }
        // log_b x
        if f == Func::Log && self.eat(&Tok::Underscore) {
            extra.push(self.bound()?);
            f = Func::LogBase;
        }
        // \sqrt[n]{x}
        if f == Func::Sqrt && self.eat(&Tok::LBracket) {
            extra.push(self.expr(0)?);
            self.expect(&Tok::RBracket, "']'")?;
            f = Func::Root;
        }
        let name = f.name().to_string();
        let n_extra = extra.len();
        let mut args = extra;
        match self.peek() {
            Some(Tok::LParen) => {
                self.pos += 1;
                let saved = self.abs_depth;
                self.abs_depth = 0;
                args.push(self.expr(0)?);
                while self.eat(&Tok::Comma) {
                    args.push(self.expr(0)?);
                }
                self.abs_depth = saved;
                self.expect(&Tok::RParen, "')'")?;
            }
            Some(Tok::LBrace) => {
                // LaTeX-style argument group: \sqrt{x}
                self.pos += 1;
                args.push(self.expr(0)?);
                self.expect(&Tok::RBrace, "'}'")?;
            }
            _ if self.starts_operand() || self.peek() == Some(&Tok::Minus) => {
                args.push(self.fn_arg()?);
            }
            _ => return Err(ParseError::new(K::MissingArgument(name), start)),
        }
        // Arity counts only the arguments the user wrote in the call (not log_b / sqrt[n] prefixes).
        let given = args.len() - n_extra;
        let (ok, expected) = match f.arity() {
            Arity::Fixed(n) => (
                given == n - n_extra,
                if n - n_extra == 1 { "1" } else { "2" },
            ),
            Arity::AtLeast(n) => (given >= n, "at least 1"),
        };
        if !ok {
            return Err(ParseError::new(
                K::WrongArgumentCount {
                    func: name,
                    expected,
                    found: given,
                },
                start.join(self.span()),
            ));
        }
        let call = Expr::Call(f, args);
        Ok(match power {
            Some(p) => Expr::pow(call, p),
            None => call,
        })
    }

    /// Bound after `_` or `^` in integrals, sums and `log_b`: a single power-free atom, or a group.
    fn bound(&mut self) -> Result<Expr, ParseError> {
        if self.eat(&Tok::Minus) {
            return Ok(Expr::neg(self.bound()?));
        }
        self.postfix()
    }

    /// `{…}` in operand position: group, restriction `{x > 0}` or piecewise `{c: v, …, else}`.
    fn brace(&mut self) -> Result<Expr, ParseError> {
        self.expect(&Tok::LBrace, "'{'")?;
        let saved = self.abs_depth;
        self.abs_depth = 0;
        let first = self.chain()?;
        let result = if !first.is_relation() {
            if self.peek() == Some(&Tok::Colon) {
                return Err(self.err_expected("a condition such as x > 0 before ':'"));
            }
            first.first
        } else {
            let mut cases = Vec::new();
            let mut otherwise = None;
            if self.eat(&Tok::Colon) {
                cases.push((first, self.expr(0)?));
                while self.eat(&Tok::Comma) {
                    let c = self.chain()?;
                    if !c.is_relation() {
                        otherwise = Some(Box::new(c.first));
                        break;
                    }
                    self.expect(&Tok::Colon, "':' after the condition")?;
                    cases.push((c, self.expr(0)?));
                }
            } else {
                // Restriction: value 1 where the condition holds, undefined elsewhere.
                cases.push((first, Expr::Num(1.0)));
            }
            Expr::Piecewise { cases, otherwise }
        };
        self.abs_depth = saved;
        self.expect(&Tok::RBrace, "'}'")?;
        Ok(result)
    }

    /// `\frac{a}{b}`, `\frac{d}{dx} f`, `\frac{\partial}{\partial x} f`.
    fn frac(&mut self) -> Result<Expr, ParseError> {
        // Derivative operator: { d } { d x }
        let is_d = |t: Option<&Tok>| match t {
            Some(Tok::Ident(n)) => n == "d",
            Some(Tok::Kw(Keyword::Partial)) => true,
            _ => false,
        };
        if self.peek() == Some(&Tok::LBrace)
            && is_d(self.peek_n(1))
            && self.peek_n(2) == Some(&Tok::RBrace)
            && self.peek_n(3) == Some(&Tok::LBrace)
            && is_d(self.peek_n(4))
            && self.peek_n(6) == Some(&Tok::RBrace)
            && let Some(Tok::Ident(var)) = self.peek_n(5).cloned()
        {
            self.pos += 7;
            let body = self.fn_arg()?;
            return Ok(Expr::Deriv {
                var,
                body: Box::new(body),
            });
        }
        let num = self.group("'{' for the numerator")?;
        let den = self.group("'{' for the denominator")?;
        Ok(Expr::div(num, den))
    }

    /// `{ expr }`
    fn group(&mut self, expected: &'static str) -> Result<Expr, ParseError> {
        self.expect(&Tok::LBrace, expected)?;
        let saved = self.abs_depth;
        self.abs_depth = 0;
        let e = self.expr(0)?;
        self.abs_depth = saved;
        self.expect(&Tok::RBrace, "'}'")?;
        Ok(e)
    }

    /// `int_a^b f dx` or `int(f, x, a, b)`.
    fn integral(&mut self) -> Result<Expr, ParseError> {
        if self.peek() == Some(&Tok::LParen) {
            let (body, var, lo, hi) = self.operator_call("int(f, x, a, b)")?;
            return Ok(Expr::Integral {
                var,
                lo: Box::new(lo),
                hi: Box::new(hi),
                body: Box::new(body),
            });
        }
        self.expect(
            &Tok::Underscore,
            "'_' for the lower limit, e.g. int_0^1 x dx",
        )?;
        let lo = self.bound()?;
        self.expect(&Tok::Caret, "'^' for the upper limit")?;
        let hi = self.bound()?;
        self.int_depth += 1;
        let body = self.expr(0);
        self.int_depth -= 1;
        let body = body?;
        match (self.peek(), self.peek_n(1)) {
            (Some(Tok::Ident(d)), Some(Tok::Ident(v))) if d == "d" => {
                let var = v.clone();
                self.pos += 2;
                Ok(Expr::Integral {
                    var,
                    lo: Box::new(lo),
                    hi: Box::new(hi),
                    body: Box::new(body),
                })
            }
            _ => Err(self.err_expected("'dx' (or d + variable) to end the integral")),
        }
    }

    /// `sum_{n=1}^{10} f`, `sum_(n=1)^10 f` or `sum(f, n, 1, 10)`. The body is one product term.
    fn big_op(&mut self, kind: BigOpKind) -> Result<Expr, ParseError> {
        if self.peek() == Some(&Tok::LParen) {
            let (body, var, lo, hi) = self.operator_call("sum(f, n, 1, 10)")?;
            return Ok(Expr::BigOp {
                kind,
                var,
                lo: Box::new(lo),
                hi: Box::new(hi),
                body: Box::new(body),
            });
        }
        self.expect(&Tok::Underscore, "'_' for the index, e.g. sum_{n=1}^{10} n")?;
        let close = if self.eat(&Tok::LBrace) {
            Tok::RBrace
        } else if self.eat(&Tok::LParen) {
            Tok::RParen
        } else {
            return Err(self.err_expected("'{' then the index, e.g. sum_{n=1}^{10}"));
        };
        let var = self.ident("the index variable")?;
        self.expect(&Tok::Rel(Rel::Eq), "'=' after the index")?;
        let lo = self.expr(0)?;
        self.expect(&close, "closing bracket of the index")?;
        self.expect(&Tok::Caret, "'^' for the upper limit")?;
        let hi = self.bound()?;
        let body = self.expr(BP_MUL)?;
        Ok(Expr::BigOp {
            kind,
            var,
            lo: Box::new(lo),
            hi: Box::new(hi),
            body: Box::new(body),
        })
    }

    /// `(body, var, lo, hi)` for function-call forms of int/sum/prod.
    fn operator_call(
        &mut self,
        example: &'static str,
    ) -> Result<(Expr, String, Expr, Expr), ParseError> {
        self.expect(&Tok::LParen, "'('")?;
        let body = self.expr(0)?;
        self.expect(&Tok::Comma, example)?;
        let var = self.ident("the variable")?;
        self.expect(&Tok::Comma, example)?;
        let lo = self.expr(0)?;
        self.expect(&Tok::Comma, example)?;
        let hi = self.expr(0)?;
        self.expect(&Tok::RParen, "')'")?;
        Ok((body, var, lo, hi))
    }
}
