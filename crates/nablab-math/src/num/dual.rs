//! Forward-mode automatic differentiation: a value plus its gradient with respect to N inputs.

use super::{Binary, Num, Unary, binary_f64, cmp_f64, real_root, unary_f64};
use crate::ast::Rel;
use crate::special;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dual<const N: usize> {
    pub v: f64,
    pub d: [f64; N],
}

impl<const N: usize> Dual<N> {
    pub fn constant(v: f64) -> Self {
        Self { v, d: [0.0; N] }
    }

    /// Input variable number `i` with value `v` (gradient = unit vector e_i).
    pub fn var(v: f64, i: usize) -> Self {
        let mut d = [0.0; N];
        if i < N {
            d[i] = 1.0;
        }
        Self { v, d }
    }

    /// Chain rule: f(self) with f' = `df`.
    fn chain(self, v: f64, df: f64) -> Self {
        let mut d = self.d;
        for x in &mut d {
            *x *= df;
        }
        Self { v, d }
    }

    fn zip(self, o: Self, v: f64, da: f64, db: f64) -> Self {
        let mut d = [0.0; N];
        for (i, x) in d.iter_mut().enumerate() {
            let a = if da == 0.0 { 0.0 } else { da * self.d[i] };
            let b = if db == 0.0 { 0.0 } else { db * o.d[i] };
            *x = a + b;
        }
        Self { v, d }
    }

    fn has_derivative(self) -> bool {
        self.d.iter().any(|&x| x != 0.0)
    }
}

impl<const N: usize> Num for Dual<N> {
    fn cst(c: f64) -> Self {
        Self::constant(c)
    }

    fn nan() -> Self {
        Self::constant(f64::NAN)
    }

    fn add(self, o: Self) -> Self {
        self.zip(o, self.v + o.v, 1.0, 1.0)
    }

    fn sub(self, o: Self) -> Self {
        self.zip(o, self.v - o.v, 1.0, -1.0)
    }

    fn mul(self, o: Self) -> Self {
        self.zip(o, self.v * o.v, o.v, self.v)
    }

    fn div(self, o: Self) -> Self {
        let v = self.v / o.v;
        self.zip(o, v, 1.0 / o.v, -v / o.v)
    }

    fn neg(self) -> Self {
        self.chain(-self.v, -1.0)
    }

    fn powi(self, n: i32) -> Self {
        let df = if n == 0 {
            0.0
        } else {
            n as f64 * self.v.powi(n - 1)
        };
        self.chain(self.v.powi(n), df)
    }

    fn pow(self, o: Self) -> Self {
        let v = self.v.powf(o.v);
        let da = o.v * self.v.powf(o.v - 1.0);
        // d/db a^b = a^b ln a; skip when b is constant to avoid NaN for a ≤ 0.
        let db = if o.has_derivative() {
            v * self.v.ln()
        } else {
            0.0
        };
        self.zip(o, v, da, db)
    }

    fn root(self, n: i32) -> Self {
        let v = real_root(self.v, n);
        self.chain(v, v / (n as f64 * self.v))
    }

    fn unary(self, f: Unary) -> Self {
        use Unary::*;
        let x = self.v;
        let v = unary_f64(x, f);
        let df = match f {
            Sqrt => 0.5 / v,
            Exp => v,
            Ln => 1.0 / x,
            Log10 => 1.0 / (x * std::f64::consts::LN_10),
            Sin => x.cos(),
            Cos => -x.sin(),
            Tan => 1.0 + v * v,
            Asin => 1.0 / (1.0 - x * x).sqrt(),
            Acos => -1.0 / (1.0 - x * x).sqrt(),
            Atan => 1.0 / (1.0 + x * x),
            Sinh => x.cosh(),
            Cosh => x.sinh(),
            Tanh => 1.0 - v * v,
            Asinh => 1.0 / (x * x + 1.0).sqrt(),
            Acosh => 1.0 / (x * x - 1.0).sqrt(),
            Atanh => 1.0 / (1.0 - x * x),
            Abs => unary_f64(x, Sign),
            Sign | Floor | Ceil | Round => 0.0,
            Factorial => v * special::digamma(x + 1.0),
            Recip => -v * v,
        };
        self.chain(v, df)
    }

    fn binary(self, f: Binary, o: Self) -> Self {
        let v = binary_f64(self.v, f, o.v);
        match f {
            Binary::Atan2 => {
                // atan2(y, x): ∂/∂y = x/(x²+y²), ∂/∂x = −y/(x²+y²)
                let r2 = self.v * self.v + o.v * o.v;
                self.zip(o, v, o.v / r2, -self.v / r2)
            }
            Binary::Min => {
                if self.v <= o.v {
                    Self { v, d: self.d }
                } else {
                    Self { v, d: o.d }
                }
            }
            Binary::Max => {
                if self.v >= o.v {
                    Self { v, d: self.d }
                } else {
                    Self { v, d: o.d }
                }
            }
            Binary::Mod => self.zip(o, v, 1.0, -(self.v / o.v).floor()),
        }
    }

    fn cmp(self, rel: Rel, o: Self) -> Self {
        if self.v.is_nan() || o.v.is_nan() {
            return Self::nan();
        }
        Self::constant(if cmp_f64(self.v, rel, o.v) { 1.0 } else { 0.0 })
    }

    fn and(self, o: Self) -> Self {
        Self::constant(self.v.and(o.v))
    }

    fn select(t: Self, a: Self, b: Self) -> Self {
        if t.v.is_nan() {
            Self::nan()
        } else if t.v != 0.0 {
            a
        } else {
            b
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_rule() {
        let x = Dual::<2>::var(3.0, 0);
        let y = Dual::<2>::var(4.0, 1);
        let p = x.mul(y);
        assert_eq!(p.v, 12.0);
        assert_eq!(p.d, [4.0, 3.0]);
    }

    #[test]
    fn chain_rule_sin() {
        let x = Dual::<1>::var(0.5, 0);
        let s = x.mul(x).unary(Unary::Sin); // sin(x²)
        assert!((s.d[0] - 2.0 * 0.5 * (0.25f64).cos()).abs() < 1e-15);
    }
}
