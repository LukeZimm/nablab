//! Interval arithmetic with outward rounding.
//!
//! An `Interval` is a guaranteed enclosure: for every point `p` in the input box, the plain value
//! `f(p)` (when defined) lies inside the interval computed for `f` over the box. Parts of the box
//! where `f` is undefined (e.g. `sqrt` of negatives) are clipped away, so the result encloses the
//! defined values only. An empty interval (`lo = hi = NaN`) means "undefined everywhere".
//!
//! Results of libm functions are padded by a few ulps because they are not correctly rounded.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use super::{Binary, Num, Unary, real_root};
use crate::ast::Rel;
use crate::special;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Interval {
    pub lo: f64,
    pub hi: f64,
}

/// ulps of padding for library (not correctly rounded) functions.
const LIB_PAD: f64 = 4.0;

fn down(v: f64) -> f64 {
    if v.is_nan() { v } else { v.next_down() }
}

fn up(v: f64) -> f64 {
    if v.is_nan() { v } else { v.next_up() }
}

/// Pads by `k` relative ulps (and at least one absolute ulp).
fn pad_down(v: f64, k: f64) -> f64 {
    if !v.is_finite() {
        return v;
    }
    down(v - v.abs() * k * f64::EPSILON)
}

fn pad_up(v: f64, k: f64) -> f64 {
    if !v.is_finite() {
        return v;
    }
    up(v + v.abs() * k * f64::EPSILON)
}

fn min4(a: f64, b: f64, c: f64, d: f64) -> f64 {
    a.min(b).min(c).min(d)
}

fn max4(a: f64, b: f64, c: f64, d: f64) -> f64 {
    a.max(b).max(c).max(d)
}

impl Interval {
    pub const EMPTY: Interval = Interval {
        lo: f64::NAN,
        hi: f64::NAN,
    };
    pub const ENTIRE: Interval = Interval {
        lo: f64::NEG_INFINITY,
        hi: f64::INFINITY,
    };
    pub const TRUE: Interval = Interval { lo: 1.0, hi: 1.0 };
    pub const FALSE: Interval = Interval { lo: 0.0, hi: 0.0 };
    pub const MAYBE: Interval = Interval { lo: 0.0, hi: 1.0 };

    /// `[lo, hi]`; returns EMPTY if either bound is NaN or `lo > hi`.
    pub fn new(lo: f64, hi: f64) -> Self {
        if lo.is_nan() || hi.is_nan() || lo > hi {
            Self::EMPTY
        } else {
            Self { lo, hi }
        }
    }

    pub fn point(v: f64) -> Self {
        Self::new(v, v)
    }

    pub fn is_empty(self) -> bool {
        self.lo.is_nan()
    }

    pub fn contains(self, v: f64) -> bool {
        !self.is_empty() && self.lo <= v && v <= self.hi
    }

    pub fn contains_zero(self) -> bool {
        self.contains(0.0)
    }

    pub fn width(self) -> f64 {
        self.hi - self.lo
    }

    pub fn mid(self) -> f64 {
        0.5 * (self.lo + self.hi)
    }

    pub fn is_point(self) -> bool {
        self.lo == self.hi
    }

    /// Smallest interval containing both (EMPTY is the identity).
    pub fn hull(self, o: Self) -> Self {
        if self.is_empty() {
            return o;
        }
        if o.is_empty() {
            return self;
        }
        Self::new(self.lo.min(o.lo), self.hi.max(o.hi))
    }

    pub fn intersect(self, o: Self) -> Self {
        if self.is_empty() || o.is_empty() {
            return Self::EMPTY;
        }
        Self::new(self.lo.max(o.lo), self.hi.min(o.hi))
    }

    /// Restricts to a function's domain `[a, b]`.
    fn clip(self, a: f64, b: f64) -> Self {
        self.intersect(Interval { lo: a, hi: b })
    }

    /// Outward-rounded interval from exactly-rounded results (±1 ulp).
    fn exact(lo: f64, hi: f64) -> Self {
        Self::fix(down(lo), up(hi))
    }

    /// Outward-rounded interval from library results (±LIB_PAD ulps).
    fn lib(lo: f64, hi: f64) -> Self {
        Self::fix(pad_down(lo, LIB_PAD), pad_up(hi, LIB_PAD))
    }

    /// NaN bounds after a computation on a non-empty input mean "unbounded".
    fn fix(lo: f64, hi: f64) -> Self {
        let lo = if lo.is_nan() { f64::NEG_INFINITY } else { lo };
        let hi = if hi.is_nan() { f64::INFINITY } else { hi };
        Self::new(lo, hi)
    }

    /// Monotone increasing library function.
    fn mono_inc(self, f: impl Fn(f64) -> f64) -> Self {
        if self.is_empty() {
            return Self::EMPTY;
        }
        Self::lib(f(self.lo), f(self.hi))
    }

    /// Monotone decreasing library function.
    fn mono_dec(self, f: impl Fn(f64) -> f64) -> Self {
        if self.is_empty() {
            return Self::EMPTY;
        }
        Self::lib(f(self.hi), f(self.lo))
    }

    fn mul_impl(self, o: Self) -> Self {
        if self.is_empty() || o.is_empty() {
            return Self::EMPTY;
        }
        if (self.lo == 0.0 && self.hi == 0.0) || (o.lo == 0.0 && o.hi == 0.0) {
            return Self::point(0.0);
        }
        // 0 · ∞ products count as 0 (the zero factor is exact).
        let m = |a: f64, b: f64| {
            let p = a * b;
            if p.is_nan() { 0.0 } else { p }
        };
        let (a, b, c, d) = (
            m(self.lo, o.lo),
            m(self.lo, o.hi),
            m(self.hi, o.lo),
            m(self.hi, o.hi),
        );
        Self::exact(min4(a, b, c, d), max4(a, b, c, d))
    }

    fn div_impl(self, o: Self) -> Self {
        if self.is_empty() || o.is_empty() {
            return Self::EMPTY;
        }
        if o.lo == 0.0 && o.hi == 0.0 {
            return Self::EMPTY;
        }
        if o.contains_zero() {
            // Could refine into two pieces; the hull is unbounded either way unless self is 0.
            if self.lo == 0.0 && self.hi == 0.0 {
                return Self::point(0.0);
            }
            return Self::ENTIRE;
        }
        let (a, b, c, d) = (
            self.lo / o.lo,
            self.lo / o.hi,
            self.hi / o.lo,
            self.hi / o.hi,
        );
        Self::exact(min4(a, b, c, d), max4(a, b, c, d))
    }

    fn powi_impl(self, n: i32) -> Self {
        if self.is_empty() {
            return Self::EMPTY;
        }
        if n == 0 {
            return Self::point(1.0);
        }
        if n < 0 {
            return Self::point(1.0).div_impl(self.powi_impl(-n));
        }
        let k = n as f64 + 2.0;
        let p = |v: f64| v.powi(n);
        if n % 2 == 0 {
            if self.lo >= 0.0 {
                Self::fix(pad_down(p(self.lo), k), pad_up(p(self.hi), k))
            } else if self.hi <= 0.0 {
                Self::fix(pad_down(p(self.hi), k), pad_up(p(self.lo), k))
            } else {
                Self::fix(0.0, pad_up(p(self.lo).max(p(self.hi)), k))
            }
        } else {
            Self::fix(pad_down(p(self.lo), k), pad_up(p(self.hi), k))
        }
    }

    fn pow_impl(self, o: Self) -> Self {
        if self.is_empty() || o.is_empty() {
            return Self::EMPTY;
        }
        if o.is_point() && o.lo.fract() == 0.0 && o.lo.abs() <= i32::MAX as f64 {
            return self.powi_impl(o.lo as i32);
        }
        // Non-integer exponents: base must be non-negative.
        let x = self.clip(0.0, f64::INFINITY);
        if x.is_empty() {
            return Self::EMPTY;
        }
        // x^y is monotone in each argument on each side of x = 1 and y = 0, so the extremes are
        // at the corners, plus the value 1 if the box crosses x = 1 or y = 0.
        let c = [
            x.lo.powf(o.lo),
            x.lo.powf(o.hi),
            x.hi.powf(o.lo),
            x.hi.powf(o.hi),
        ];
        let mut lo = min4(c[0], c[1], c[2], c[3]);
        let mut hi = max4(c[0], c[1], c[2], c[3]);
        if x.contains(1.0) || o.contains_zero() {
            lo = lo.min(1.0);
            hi = hi.max(1.0);
        }
        Self::lib(lo, hi)
    }

    fn root_impl(self, n: i32) -> Self {
        if self.is_empty() || n == 0 {
            return Self::EMPTY;
        }
        if n < 0 {
            return Self::point(1.0).div_impl(self.root_impl(-n));
        }
        let x = if n % 2 == 0 {
            self.clip(0.0, f64::INFINITY)
        } else {
            self
        };
        x.mono_inc(|v| real_root(v, n))
    }

    fn sin_impl(self) -> Self {
        if self.is_empty() {
            return Self::EMPTY;
        }
        if !self.lo.is_finite() || !self.hi.is_finite() || self.width() >= TAU {
            return Self::new(-1.0, 1.0);
        }
        let (a, b) = (self.lo.sin(), self.hi.sin());
        let mut lo = a.min(b);
        let mut hi = a.max(b);
        // Does the interval contain a maximum at π/2 + 2kπ or a minimum at −π/2 + 2kπ?
        let has = |center: f64| {
            let k = ((self.lo - center) / TAU).ceil();
            center + k * TAU <= self.hi + 1e-12
        };
        if has(FRAC_PI_2) {
            hi = 1.0;
        }
        if has(-FRAC_PI_2) {
            lo = -1.0;
        }
        Self::lib(lo, hi).clip(-1.0, 1.0)
    }

    fn tan_impl(self) -> Self {
        if self.is_empty() {
            return Self::EMPTY;
        }
        if !self.lo.is_finite() || !self.hi.is_finite() || self.width() >= PI {
            return Self::ENTIRE;
        }
        // Asymptote at π/2 + kπ inside?
        let k = ((self.lo - FRAC_PI_2) / PI).ceil();
        if FRAC_PI_2 + k * PI <= self.hi + 1e-12 {
            return Self::ENTIRE;
        }
        self.mono_inc(f64::tan)
    }

    fn factorial_impl(self) -> Self {
        if self.is_empty() {
            return Self::EMPTY;
        }
        if self.is_point() {
            let v = special::factorial(self.lo);
            return Self::lib(v, v);
        }
        // Γ(x+1) is increasing for x + 1 ≥ 1.4616… (its minimum).
        if self.lo >= 0.4616 {
            return self.mono_inc(special::factorial);
        }
        Self::ENTIRE
    }

    fn atan2_impl(y: Self, x: Self) -> Self {
        if y.is_empty() || x.is_empty() {
            return Self::EMPTY;
        }
        // atan2 is discontinuous on the negative x-axis and undefined-ish at the origin.
        let touches_cut = x.lo <= 0.0 && y.contains_zero();
        if touches_cut {
            return Self::new(-PI, PI);
        }
        // No interior critical points: extremes are at the corners.
        let c = [
            y.lo.atan2(x.lo),
            y.lo.atan2(x.hi),
            y.hi.atan2(x.lo),
            y.hi.atan2(x.hi),
        ];
        Self::lib(min4(c[0], c[1], c[2], c[3]), max4(c[0], c[1], c[2], c[3])).clip(-PI, PI)
    }

    fn mod_impl(a: Self, b: Self) -> Self {
        if a.is_empty() || b.is_empty() {
            return Self::EMPTY;
        }
        if b.is_point() && b.lo > 0.0 {
            let p = b.lo;
            let (k1, k2) = ((a.lo / p).floor(), (a.hi / p).floor());
            if k1 == k2 && k1.is_finite() {
                return Self::lib(a.lo - k1 * p, a.hi - k1 * p);
            }
            return Self::new(0.0, p);
        }
        if b.lo > 0.0 {
            Self::new(0.0, b.hi)
        } else if b.hi < 0.0 {
            Self::new(b.lo, 0.0)
        } else {
            Self::ENTIRE
        }
    }
}

impl Num for Interval {
    fn cst(c: f64) -> Self {
        Self::point(c)
    }

    fn nan() -> Self {
        Self::EMPTY
    }

    fn add(self, o: Self) -> Self {
        if self.is_empty() || o.is_empty() {
            return Self::EMPTY;
        }
        Self::exact(self.lo + o.lo, self.hi + o.hi)
    }

    fn sub(self, o: Self) -> Self {
        self.add(o.neg())
    }

    fn mul(self, o: Self) -> Self {
        self.mul_impl(o)
    }

    fn div(self, o: Self) -> Self {
        self.div_impl(o)
    }

    fn neg(self) -> Self {
        if self.is_empty() {
            return Self::EMPTY;
        }
        Self {
            lo: -self.hi,
            hi: -self.lo,
        }
    }

    fn powi(self, n: i32) -> Self {
        self.powi_impl(n)
    }

    fn pow(self, o: Self) -> Self {
        self.pow_impl(o)
    }

    fn root(self, n: i32) -> Self {
        self.root_impl(n)
    }

    fn unary(self, f: Unary) -> Self {
        use Unary::*;
        if self.is_empty() {
            return Self::EMPTY;
        }
        let inf = f64::INFINITY;
        match f {
            Sqrt => {
                let x = self.clip(0.0, inf);
                if x.is_empty() {
                    return x;
                }
                Self::exact(x.lo.sqrt(), x.hi.sqrt()).clip(0.0, inf)
            }
            Exp => self.mono_inc(f64::exp).clip(0.0, inf),
            Ln => self.clip(0.0, inf).mono_inc(f64::ln),
            Log10 => self.clip(0.0, inf).mono_inc(f64::log10),
            Sin => self.sin_impl(),
            Cos => self.add(Self::point(FRAC_PI_2)).sin_impl(),
            Tan => self.tan_impl(),
            Asin => self.clip(-1.0, 1.0).mono_inc(f64::asin),
            Acos => self.clip(-1.0, 1.0).mono_dec(f64::acos),
            Atan => self.mono_inc(f64::atan),
            Sinh => self.mono_inc(f64::sinh),
            Cosh => {
                if self.contains_zero() {
                    let m = self.lo.cosh().max(self.hi.cosh());
                    Self::lib(1.0, m).clip(1.0, inf)
                } else if self.lo > 0.0 {
                    self.mono_inc(f64::cosh)
                } else {
                    self.mono_dec(f64::cosh)
                }
            }
            Tanh => self.mono_inc(f64::tanh).clip(-1.0, 1.0),
            Asinh => self.mono_inc(f64::asinh),
            Acosh => self.clip(1.0, inf).mono_inc(f64::acosh),
            Atanh => self.clip(-1.0, 1.0).mono_inc(f64::atanh),
            Abs => {
                if self.lo >= 0.0 {
                    self
                } else if self.hi <= 0.0 {
                    self.neg()
                } else {
                    Self::new(0.0, (-self.lo).max(self.hi))
                }
            }
            Sign => Self::new(
                super::unary_f64(self.lo, Sign),
                super::unary_f64(self.hi, Sign),
            ),
            Floor => Self::new(self.lo.floor(), self.hi.floor()),
            Ceil => Self::new(self.lo.ceil(), self.hi.ceil()),
            Round => Self::new(self.lo.round(), self.hi.round()),
            Factorial => self.factorial_impl(),
            Recip => Self::point(1.0).div_impl(self),
        }
    }

    fn binary(self, f: Binary, o: Self) -> Self {
        if self.is_empty() || o.is_empty() {
            return Self::EMPTY;
        }
        match f {
            Binary::Atan2 => Self::atan2_impl(self, o),
            Binary::Min => Self::new(self.lo.min(o.lo), self.hi.min(o.hi)),
            Binary::Max => Self::new(self.lo.max(o.lo), self.hi.max(o.hi)),
            Binary::Mod => Self::mod_impl(self, o),
        }
    }

    fn cmp(self, rel: Rel, o: Self) -> Self {
        if self.is_empty() || o.is_empty() {
            return Self::EMPTY;
        }
        let (always, never) = match rel {
            Rel::Lt => (self.hi < o.lo, self.lo >= o.hi),
            Rel::Le => (self.hi <= o.lo, self.lo > o.hi),
            Rel::Gt => (self.lo > o.hi, self.hi <= o.lo),
            Rel::Ge => (self.lo >= o.hi, self.hi < o.lo),
            Rel::Eq => (
                self.is_point() && o.is_point() && self.lo == o.lo,
                self.hi < o.lo || o.hi < self.lo,
            ),
        };
        if always {
            Self::TRUE
        } else if never {
            Self::FALSE
        } else {
            Self::MAYBE
        }
    }

    fn and(self, o: Self) -> Self {
        if self.is_empty() || o.is_empty() {
            return Self::EMPTY;
        }
        if self == Self::FALSE || o == Self::FALSE {
            Self::FALSE
        } else if self == Self::TRUE && o == Self::TRUE {
            Self::TRUE
        } else {
            Self::MAYBE
        }
    }

    fn select(t: Self, a: Self, b: Self) -> Self {
        if t.is_empty() {
            Self::EMPTY
        } else if t == Self::TRUE {
            a
        } else if t == Self::FALSE {
            b
        } else {
            a.hull(b)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iv(lo: f64, hi: f64) -> Interval {
        Interval::new(lo, hi)
    }

    #[test]
    fn arithmetic_encloses() {
        let r = iv(1.0, 2.0).mul(iv(-3.0, 4.0));
        assert!(r.lo <= -6.0 && r.hi >= 8.0);
        assert_eq!(iv(1.0, 2.0).div(iv(-1.0, 1.0)), Interval::ENTIRE);
        assert!(iv(0.0, 1.0).div(iv(0.0, 0.0)).is_empty());
    }

    #[test]
    fn even_power_contains_zero() {
        let r = iv(-2.0, 1.0).powi(2);
        assert_eq!(r.lo, 0.0);
        assert!(r.hi >= 4.0);
    }

    #[test]
    fn sin_extrema_detected() {
        let r = iv(0.0, 2.0).unary(Unary::Sin);
        assert_eq!(r.hi, 1.0);
        assert!(r.lo <= 0.0);
        let r = iv(4.0, 5.0).unary(Unary::Sin);
        assert_eq!(r.lo, -1.0);
    }

    #[test]
    fn tan_asymptote_is_entire() {
        assert_eq!(iv(1.0, 2.0).unary(Unary::Tan), Interval::ENTIRE);
    }

    #[test]
    fn domain_clipping() {
        let r = iv(-4.0, 9.0).unary(Unary::Sqrt);
        assert!(r.lo == 0.0 && r.hi >= 3.0);
        assert!(iv(-4.0, -1.0).unary(Unary::Sqrt).is_empty());
    }

    #[test]
    fn comparisons_are_three_valued() {
        assert_eq!(iv(0.0, 1.0).cmp(Rel::Lt, iv(2.0, 3.0)), Interval::TRUE);
        assert_eq!(iv(0.0, 1.0).cmp(Rel::Gt, iv(2.0, 3.0)), Interval::FALSE);
        assert_eq!(iv(0.0, 2.5).cmp(Rel::Lt, iv(2.0, 3.0)), Interval::MAYBE);
    }

    #[test]
    fn select_maybe_is_hull() {
        let r = Interval::select(Interval::MAYBE, iv(0.0, 1.0), iv(5.0, 6.0));
        assert_eq!(r, iv(0.0, 6.0));
        // A restriction's "else" is undefined: the hull ignores it.
        let r = Interval::select(Interval::MAYBE, iv(0.0, 1.0), Interval::EMPTY);
        assert_eq!(r, iv(0.0, 1.0));
    }
}
