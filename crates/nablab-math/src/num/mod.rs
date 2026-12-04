//! Number types the evaluation [`Tape`](crate::tape::Tape) runs on.
//!
//! - `f64`: plain values (plotting).
//! - [`Interval`]: guaranteed enclosures over a box (empty-space pruning, root isolation).
//! - [`Dual`]: value + gradient (normals, Newton steps, tangent planes).
//!
//! Truth values of comparisons are encoded in the number type itself: 1 = true, 0 = false,
//! the interval [0, 1] = "maybe", NaN = undefined.

pub mod dual;
pub mod interval;

pub use dual::Dual;
pub use interval::Interval;

use crate::ast::Rel;
use crate::special;

/// One-argument operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unary {
    Sqrt,
    Exp,
    Ln,
    Log10,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Asinh,
    Acosh,
    Atanh,
    Abs,
    Sign,
    Floor,
    Ceil,
    Round,
    Factorial,
    Recip,
}

/// Two-argument operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Binary {
    /// `atan2(y, x)`
    Atan2,
    Min,
    Max,
    /// `a mod b` = a − b·floor(a/b) (result has the sign of b).
    Mod,
}

/// Arithmetic needed by the tape.
pub trait Num: Copy + std::fmt::Debug {
    fn cst(c: f64) -> Self;
    fn nan() -> Self;
    fn add(self, o: Self) -> Self;
    fn sub(self, o: Self) -> Self;
    fn mul(self, o: Self) -> Self;
    fn div(self, o: Self) -> Self;
    fn neg(self) -> Self;
    fn powi(self, n: i32) -> Self;
    fn pow(self, o: Self) -> Self;
    /// Real n-th root; odd `n` accepts negative inputs.
    fn root(self, n: i32) -> Self;
    fn unary(self, f: Unary) -> Self;
    fn binary(self, f: Binary, o: Self) -> Self;
    /// Comparison truth value.
    fn cmp(self, rel: Rel, o: Self) -> Self;
    /// Logical AND of truth values.
    fn and(self, o: Self) -> Self;
    /// `t ? a : b`.
    fn select(t: Self, a: Self, b: Self) -> Self;
}

/// Real n-th root of a plain number.
pub fn real_root(x: f64, n: i32) -> f64 {
    if n == 0 {
        return f64::NAN;
    }
    if n < 0 {
        return 1.0 / real_root(x, -n);
    }
    if n == 2 {
        return x.sqrt();
    }
    if n == 3 {
        return x.cbrt();
    }
    if x < 0.0 {
        if n % 2 == 1 {
            -(-x).powf(1.0 / n as f64)
        } else {
            f64::NAN
        }
    } else {
        x.powf(1.0 / n as f64)
    }
}

/// `a mod b` for plain numbers.
pub fn modulo(a: f64, b: f64) -> f64 {
    a - b * (a / b).floor()
}

pub fn unary_f64(x: f64, f: Unary) -> f64 {
    use Unary::*;
    match f {
        Sqrt => x.sqrt(),
        Exp => x.exp(),
        Ln => x.ln(),
        Log10 => x.log10(),
        Sin => x.sin(),
        Cos => x.cos(),
        Tan => x.tan(),
        Asin => x.asin(),
        Acos => x.acos(),
        Atan => x.atan(),
        Sinh => x.sinh(),
        Cosh => x.cosh(),
        Tanh => x.tanh(),
        Asinh => x.asinh(),
        Acosh => x.acosh(),
        Atanh => x.atanh(),
        Abs => x.abs(),
        Sign => {
            if x.is_nan() {
                f64::NAN
            } else if x == 0.0 {
                0.0
            } else {
                x.signum()
            }
        }
        Floor => x.floor(),
        Ceil => x.ceil(),
        Round => x.round(),
        Factorial => special::factorial(x),
        Recip => 1.0 / x,
    }
}

pub fn binary_f64(a: f64, f: Binary, b: f64) -> f64 {
    match f {
        Binary::Atan2 => a.atan2(b),
        Binary::Min => {
            if a.is_nan() || b.is_nan() {
                f64::NAN
            } else {
                a.min(b)
            }
        }
        Binary::Max => {
            if a.is_nan() || b.is_nan() {
                f64::NAN
            } else {
                a.max(b)
            }
        }
        Binary::Mod => modulo(a, b),
    }
}

pub fn cmp_f64(a: f64, rel: Rel, b: f64) -> bool {
    match rel {
        Rel::Eq => a == b,
        Rel::Lt => a < b,
        Rel::Le => a <= b,
        Rel::Gt => a > b,
        Rel::Ge => a >= b,
    }
}

fn truth(b: bool) -> f64 {
    if b { 1.0 } else { 0.0 }
}

impl Num for f64 {
    fn cst(c: f64) -> Self {
        c
    }
    fn nan() -> Self {
        f64::NAN
    }
    fn add(self, o: Self) -> Self {
        self + o
    }
    fn sub(self, o: Self) -> Self {
        self - o
    }
    fn mul(self, o: Self) -> Self {
        self * o
    }
    fn div(self, o: Self) -> Self {
        self / o
    }
    fn neg(self) -> Self {
        -self
    }
    fn powi(self, n: i32) -> Self {
        f64::powi(self, n)
    }
    fn pow(self, o: Self) -> Self {
        self.powf(o)
    }
    fn root(self, n: i32) -> Self {
        real_root(self, n)
    }
    fn unary(self, f: Unary) -> Self {
        unary_f64(self, f)
    }
    fn binary(self, f: Binary, o: Self) -> Self {
        binary_f64(self, f, o)
    }
    fn cmp(self, rel: Rel, o: Self) -> Self {
        if self.is_nan() || o.is_nan() {
            return f64::NAN;
        }
        truth(cmp_f64(self, rel, o))
    }
    fn and(self, o: Self) -> Self {
        if self.is_nan() || o.is_nan() {
            return f64::NAN;
        }
        truth(self != 0.0 && o != 0.0)
    }
    fn select(t: Self, a: Self, b: Self) -> Self {
        if t.is_nan() {
            f64::NAN
        } else if t != 0.0 {
            a
        } else {
            b
        }
    }
}
