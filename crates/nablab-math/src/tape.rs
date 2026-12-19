//! Compiles an [`Expr`] into a flat SSA instruction list ("tape") that can be evaluated quickly
//! and repeatedly on any [`Num`] type (f64, Interval, Dual).
//!
//! Compilation does constant folding and common-subexpression elimination, rewrites derived
//! functions (sec, log_b, …) into primitives, and unrolls Σ/Π with constant bounds.

use std::collections::HashMap;
use std::fmt;

use crate::ast::{BigOpKind, BinOp, Chain, Expr, Rel};
use crate::names::Func;
use crate::num::{Binary, Num, Unary};

/// Register index (= index of the op that produced the value).
pub type Reg = u32;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Const(f64),
    Var(u16),
    Neg(Reg),
    Add(Reg, Reg),
    Sub(Reg, Reg),
    Mul(Reg, Reg),
    Div(Reg, Reg),
    Pow(Reg, Reg),
    PowI(Reg, i32),
    Root(Reg, i32),
    Un(Unary, Reg),
    Bin(Binary, Reg, Reg),
    Cmp(Rel, Reg, Reg),
    And(Reg, Reg),
    Select(Reg, Reg, Reg),
}

/// Maximum number of terms an unrolled Σ/Π may have.
pub const MAX_TERMS: i64 = 10_000;

#[derive(Debug, Clone, PartialEq)]
pub enum CompileError {
    UnknownVariable(String),
    /// Feature recognised but not evaluable yet.
    Unsupported(&'static str),
    /// Σ/Π bounds must be constants.
    NonConstantBounds,
    TooManyTerms,
    /// A derivative that can't be taken.
    Derivative(String),
    /// Nested integrals/sums would make the compiled expression too large.
    TooComplex,
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CompileError::UnknownVariable(v) => write!(f, "Unknown variable '{v}'"),
            CompileError::Unsupported(what) => write!(f, "{what} is not supported yet"),
            CompileError::NonConstantBounds => write!(f, "Sum/product limits must be constants"),
            CompileError::Derivative(e) => f.write_str(e),
            CompileError::TooComplex => {
                write!(f, "Too complex to evaluate (nested integrals/sums)")
            }
            CompileError::TooManyTerms => {
                write!(f, "Sum/product has more than {MAX_TERMS} terms")
            }
        }
    }
}

impl std::error::Error for CompileError {}

/// Compiled expression.
#[derive(Debug, Clone, PartialEq)]
pub struct Tape {
    ops: Vec<Op>,
    vars: Vec<String>,
    out: Reg,
}

impl Tape {
    /// Compiles `expr` with inputs named `vars` (input `i` is `vars[i]`).
    pub fn compile(expr: &Expr, vars: &[&str]) -> Result<Tape, CompileError> {
        let mut c = Compiler {
            ops: Vec::new(),
            memo: HashMap::new(),
            vars,
            scope: Vec::new(),
            integral_depth: 0,
        };
        let out = c.expr(expr)?;
        Ok(Tape {
            ops: c.ops,
            vars: vars.iter().map(|s| s.to_string()).collect(),
            out,
        })
    }

    pub fn ops(&self) -> &[Op] {
        &self.ops
    }

    pub fn len(&self) -> usize {
        self.ops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn vars(&self) -> &[String] {
        &self.vars
    }

    /// The constant value if the result does not depend on any input.
    pub fn constant_value(&self) -> Option<f64> {
        match self.ops[self.out as usize] {
            Op::Const(c) => Some(c),
            _ => None,
        }
    }

    /// Evaluates with a caller-provided scratch buffer (no allocation after warm-up).
    pub fn eval_with<T: Num>(&self, inputs: &[T], regs: &mut Vec<T>) -> T {
        regs.clear();
        regs.reserve(self.ops.len());
        for op in &self.ops {
            let v = apply(*op, |i| regs[i as usize], inputs);
            regs.push(v);
        }
        regs[self.out as usize]
    }

    /// Convenience evaluation (allocates).
    pub fn eval<T: Num>(&self, inputs: &[T]) -> T {
        let mut regs = Vec::new();
        self.eval_with(inputs, &mut regs)
    }
}

/// Executes one op given a register reader.
#[inline]
fn apply<T: Num>(op: Op, r: impl Fn(Reg) -> T, inputs: &[T]) -> T {
    match op {
        Op::Const(c) => T::cst(c),
        Op::Var(i) => inputs.get(i as usize).copied().unwrap_or_else(T::nan),
        Op::Neg(a) => r(a).neg(),
        Op::Add(a, b) => r(a).add(r(b)),
        Op::Sub(a, b) => r(a).sub(r(b)),
        Op::Mul(a, b) => r(a).mul(r(b)),
        Op::Div(a, b) => r(a).div(r(b)),
        Op::Pow(a, b) => r(a).pow(r(b)),
        Op::PowI(a, n) => r(a).powi(n),
        Op::Root(a, n) => r(a).root(n),
        Op::Un(f, a) => r(a).unary(f),
        Op::Bin(f, a, b) => r(a).binary(f, r(b)),
        Op::Cmp(rel, a, b) => r(a).cmp(rel, r(b)),
        Op::And(a, b) => r(a).and(r(b)),
        Op::Select(t, a, b) => T::select(r(t), r(a), r(b)),
    }
}

/// Hashable key for CSE.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Key(u8, u64, u64, u64);

fn key(op: &Op) -> Key {
    let r = |x: Reg| x as u64;
    match *op {
        Op::Const(c) => Key(0, c.to_bits(), 0, 0),
        Op::Var(i) => Key(1, i as u64, 0, 0),
        Op::Neg(a) => Key(2, r(a), 0, 0),
        Op::Add(a, b) => Key(3, r(a), r(b), 0),
        Op::Sub(a, b) => Key(4, r(a), r(b), 0),
        Op::Mul(a, b) => Key(5, r(a), r(b), 0),
        Op::Div(a, b) => Key(6, r(a), r(b), 0),
        Op::Pow(a, b) => Key(7, r(a), r(b), 0),
        Op::PowI(a, n) => Key(8, r(a), n as u64, 0),
        Op::Root(a, n) => Key(9, r(a), n as u64, 0),
        Op::Un(f, a) => Key(10, f as u64, r(a), 0),
        Op::Bin(f, a, b) => Key(11, f as u64, r(a), r(b)),
        Op::Cmp(rel, a, b) => Key(12, rel as u64, r(a), r(b)),
        Op::And(a, b) => Key(13, r(a), r(b), 0),
        Op::Select(t, a, b) => Key(14, r(t), r(a), r(b)),
    }
}

struct Compiler<'a> {
    ops: Vec<Op>,
    memo: HashMap<Key, Reg>,
    vars: &'a [&'a str],
    /// Bound variables (Σ/Π index, ∫ variable) → register, innermost last.
    scope: Vec<(String, Reg)>,
    /// How many integrals enclose the expression being compiled.
    integral_depth: u32,
}

impl Compiler<'_> {
    fn constant(&self, r: Reg) -> Option<f64> {
        match self.ops[r as usize] {
            Op::Const(c) => Some(c),
            _ => None,
        }
    }

    /// Appends `op`, folding constants and reusing identical earlier ops.
    fn push(&mut self, op: Op) -> Reg {
        let operands: Vec<Reg> = match op {
            Op::Const(_) | Op::Var(_) => vec![],
            Op::Neg(a) | Op::PowI(a, _) | Op::Root(a, _) | Op::Un(_, a) => vec![a],
            Op::Add(a, b)
            | Op::Sub(a, b)
            | Op::Mul(a, b)
            | Op::Div(a, b)
            | Op::Pow(a, b)
            | Op::Bin(_, a, b)
            | Op::Cmp(_, a, b)
            | Op::And(a, b) => vec![a, b],
            Op::Select(t, a, b) => vec![t, a, b],
        };
        if !operands.is_empty() && operands.iter().all(|&r| self.constant(r).is_some()) {
            // Fold: evaluate this single op on its constant operands.
            let value: f64 = apply(op, |r| self.constant(r).unwrap_or(f64::NAN), &[]);
            return self.push(Op::Const(value));
        }
        let k = key(&op);
        if let Some(&r) = self.memo.get(&k) {
            return r;
        }
        let r = self.ops.len() as Reg;
        self.ops.push(op);
        self.memo.insert(k, r);
        r
    }

    fn c(&mut self, v: f64) -> Reg {
        self.push(Op::Const(v))
    }

    fn un(&mut self, f: Unary, a: Reg) -> Reg {
        self.push(Op::Un(f, a))
    }

    fn expr(&mut self, e: &Expr) -> Result<Reg, CompileError> {
        Ok(match e {
            Expr::Num(v) => self.c(*v),
            Expr::Const(k) => self.c(k.value()),
            Expr::Var(name) => {
                if let Some((_, r)) = self.scope.iter().rev().find(|(n, _)| n == name) {
                    *r
                } else if let Some(i) = self.vars.iter().position(|v| v == name) {
                    self.push(Op::Var(i as u16))
                } else {
                    return Err(CompileError::UnknownVariable(name.clone()));
                }
            }
            Expr::Neg(a) => {
                let a = self.expr(a)?;
                self.push(Op::Neg(a))
            }
            Expr::Bin(op, a, b) => self.binop(*op, a, b)?,
            Expr::Call(f, args) => self.call(*f, args)?,
            Expr::Factorial(a) => {
                let a = self.expr(a)?;
                self.un(Unary::Factorial, a)
            }
            Expr::Piecewise { cases, otherwise } => {
                let mut acc = match otherwise {
                    Some(o) => self.expr(o)?,
                    None => self.c(f64::NAN),
                };
                for (cond, value) in cases.iter().rev() {
                    let t = self.cond(cond)?;
                    let v = self.expr(value)?;
                    acc = self.push(Op::Select(t, v, acc));
                }
                acc
            }
            Expr::BigOp {
                kind,
                var,
                lo,
                hi,
                body,
            } => self.big_op(*kind, var, lo, hi, body)?,
            Expr::Deriv { .. } | Expr::Grad(_) | Expr::Div(_) | Expr::Curl(_) => {
                let expanded = crate::diff::expand_derivatives(e)
                    .map_err(|err| CompileError::Derivative(err.to_string()))?;
                self.expr(&expanded)?
            }
            Expr::Integral { var, lo, hi, body } => self.integral(var, lo, hi, body)?,
            Expr::Tuple(_) => return Err(CompileError::Unsupported("Vector arithmetic")),
            Expr::Apply { name, .. } => return Err(CompileError::UnknownVariable(name.clone())),
        })
    }

    fn binop(&mut self, op: BinOp, a: &Expr, b: &Expr) -> Result<Reg, CompileError> {
        if op == BinOp::Pow {
            return self.pow(a, b);
        }
        let ra = self.expr(a)?;
        let rb = self.expr(b)?;
        Ok(self.push(match op {
            BinOp::Add => Op::Add(ra, rb),
            BinOp::Sub => Op::Sub(ra, rb),
            BinOp::Mul => Op::Mul(ra, rb),
            BinOp::Div => Op::Div(ra, rb),
            BinOp::Pow => unreachable!(),
        }))
    }

    fn pow(&mut self, a: &Expr, b: &Expr) -> Result<Reg, CompileError> {
        let rb = self.expr(b)?;
        // e^x → exp(x)
        if matches!(a, Expr::Const(crate::names::Constant::E)) {
            return Ok(self.un(Unary::Exp, rb));
        }
        let ra = self.expr(a)?;
        if let Some(p) = self.constant(rb) {
            if p.fract() == 0.0 && p.abs() <= 1_000_000.0 {
                return Ok(self.push(Op::PowI(ra, p as i32)));
            }
            if p == 0.5 {
                return Ok(self.un(Unary::Sqrt, ra));
            }
            // x^(1/n) with odd n: real root, so (-8)^(1/3) = -2 like Desmos.
            let inv = 1.0 / p;
            let n = inv.round();
            if (inv - n).abs() < 1e-9 && n.abs() <= 1_000.0 && (n as i64) % 2 != 0 {
                return Ok(self.push(Op::Root(ra, n as i32)));
            }
        }
        Ok(self.push(Op::Pow(ra, rb)))
    }

    fn call(&mut self, f: Func, args: &[Expr]) -> Result<Reg, CompileError> {
        use Func::*;
        let mut regs = Vec::with_capacity(args.len());
        for a in args {
            regs.push(self.expr(a)?);
        }
        let a = regs.first().copied().unwrap_or(0);
        Ok(match f {
            Sin => self.un(Unary::Sin, a),
            Cos => self.un(Unary::Cos, a),
            Tan => self.un(Unary::Tan, a),
            Sec => {
                let c = self.un(Unary::Cos, a);
                self.un(Unary::Recip, c)
            }
            Csc => {
                let s = self.un(Unary::Sin, a);
                self.un(Unary::Recip, s)
            }
            Cot => {
                let t = self.un(Unary::Tan, a);
                self.un(Unary::Recip, t)
            }
            Asin => self.un(Unary::Asin, a),
            Acos => self.un(Unary::Acos, a),
            Atan => self.un(Unary::Atan, a),
            Asec => {
                let r = self.un(Unary::Recip, a);
                self.un(Unary::Acos, r)
            }
            Acsc => {
                let r = self.un(Unary::Recip, a);
                self.un(Unary::Asin, r)
            }
            Acot => {
                let r = self.un(Unary::Recip, a);
                self.un(Unary::Atan, r)
            }
            Sinh => self.un(Unary::Sinh, a),
            Cosh => self.un(Unary::Cosh, a),
            Tanh => self.un(Unary::Tanh, a),
            Sech => {
                let c = self.un(Unary::Cosh, a);
                self.un(Unary::Recip, c)
            }
            Csch => {
                let s = self.un(Unary::Sinh, a);
                self.un(Unary::Recip, s)
            }
            Coth => {
                let t = self.un(Unary::Tanh, a);
                self.un(Unary::Recip, t)
            }
            Asinh => self.un(Unary::Asinh, a),
            Acosh => self.un(Unary::Acosh, a),
            Atanh => self.un(Unary::Atanh, a),
            Exp => self.un(Unary::Exp, a),
            Ln => self.un(Unary::Ln, a),
            Log => self.un(Unary::Log10, a),
            LogBase => {
                let lx = self.un(Unary::Ln, regs[1]);
                let lb = self.un(Unary::Ln, regs[0]);
                self.push(Op::Div(lx, lb))
            }
            Sqrt => self.un(Unary::Sqrt, a),
            Root => {
                let x = regs[1];
                match self.constant(regs[0]) {
                    Some(n) if n.fract() == 0.0 && n.abs() <= 1_000.0 && n != 0.0 => {
                        self.push(Op::Root(x, n as i32))
                    }
                    _ => {
                        let one = self.c(1.0);
                        let inv = self.push(Op::Div(one, regs[0]));
                        self.push(Op::Pow(x, inv))
                    }
                }
            }
            Abs => self.un(Unary::Abs, a),
            Sign => self.un(Unary::Sign, a),
            Floor => self.un(Unary::Floor, a),
            Ceil => self.un(Unary::Ceil, a),
            Round => self.un(Unary::Round, a),
            Min | Max => {
                let b = if f == Min { Binary::Min } else { Binary::Max };
                let mut acc = regs[0];
                for &r in &regs[1..] {
                    acc = self.push(Op::Bin(b, acc, r));
                }
                acc
            }
            Mod => self.push(Op::Bin(Binary::Mod, regs[0], regs[1])),
            Atan2 => self.push(Op::Bin(Binary::Atan2, regs[0], regs[1])),
        })
    }

    /// Chained comparison → truth register (`a < b < c` = `a < b and b < c`).
    fn cond(&mut self, c: &Chain) -> Result<Reg, CompileError> {
        let mut prev = self.expr(&c.first)?;
        let mut acc: Option<Reg> = None;
        for (rel, e) in &c.rest {
            let next = self.expr(e)?;
            let t = self.push(Op::Cmp(*rel, prev, next));
            acc = Some(match acc {
                Some(a) => self.push(Op::And(a, t)),
                None => t,
            });
            prev = next;
        }
        Ok(match acc {
            Some(a) => a,
            None => prev, // not a relation: treat value as truth (non-zero = true)
        })
    }

    /// Definite integral by composite 8-point Gauss–Legendre quadrature, unrolled into the tape (so it runs on every
    /// number type: dual numbers differentiate through it, including through the limits). Accurate to ~1e-12 for
    /// smooth integrands on moderate ranges; integrable singularities at the ends converge slowly. Interval results
    /// enclose the quadrature sum, not its (tiny) error.
    fn integral(
        &mut self,
        var: &str,
        lo: &Expr,
        hi: &Expr,
        body: &Expr,
    ) -> Result<Reg, CompileError> {
        const GL8: [(f64, f64); 8] = [
            (-0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
            (-0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
            (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
            (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
            (0.183_434_642_495_649_8, 0.362_683_783_378_362),
            (0.525_532_409_916_329, 0.313_706_645_877_887_3),
            (0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
            (0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
        ];
        const MAX_OPS: usize = 400_000;
        let rlo = self.expr(lo)?;
        let rhi = self.expr(hi)?;
        let panels: u32 = if self.integral_depth == 0 { 8 } else { 2 };
        let width = self.push(Op::Sub(rhi, rlo));
        let mut acc = self.c(0.0);
        self.integral_depth += 1;
        let mut result = Ok(());
        'outer: for p in 0..panels {
            for (x, w) in GL8 {
                let s = (f64::from(p) + 0.5 * (x + 1.0)) / f64::from(panels);
                let rs = self.c(s);
                let off = self.push(Op::Mul(width, rs));
                let t = self.push(Op::Add(rlo, off));
                self.scope.push((var.to_string(), t));
                let term = self.expr(body);
                self.scope.pop();
                let term = match term {
                    Ok(t) => t,
                    Err(e) => {
                        result = Err(e);
                        break 'outer;
                    }
                };
                let rw = self.c(0.5 * w / f64::from(panels));
                let wt = self.push(Op::Mul(term, rw));
                acc = self.push(Op::Add(acc, wt));
                if self.ops.len() > MAX_OPS {
                    result = Err(CompileError::TooComplex);
                    break 'outer;
                }
            }
        }
        self.integral_depth -= 1;
        result?;
        Ok(self.push(Op::Mul(acc, width)))
    }

    fn big_op(
        &mut self,
        kind: BigOpKind,
        var: &str,
        lo: &Expr,
        hi: &Expr,
        body: &Expr,
    ) -> Result<Reg, CompileError> {
        let rlo = self.expr(lo)?;
        let rhi = self.expr(hi)?;
        let (Some(lo), Some(hi)) = (self.constant(rlo), self.constant(rhi)) else {
            return Err(CompileError::NonConstantBounds);
        };
        if !lo.is_finite() || !hi.is_finite() {
            return Err(CompileError::NonConstantBounds);
        }
        let (lo, hi) = (lo.round() as i64, hi.round() as i64);
        if hi - lo + 1 > MAX_TERMS {
            return Err(CompileError::TooManyTerms);
        }
        let mut acc = self.c(match kind {
            BigOpKind::Sum => 0.0,
            BigOpKind::Prod => 1.0,
        });
        for k in lo..=hi {
            let rk = self.c(k as f64);
            self.scope.push((var.to_string(), rk));
            let term = self.expr(body);
            self.scope.pop();
            let term = term?;
            acc = self.push(match kind {
                BigOpKind::Sum => Op::Add(acc, term),
                BigOpKind::Prod => Op::Mul(acc, term),
            });
        }
        Ok(acc)
    }
}
