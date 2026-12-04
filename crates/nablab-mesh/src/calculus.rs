//! Calculus for the learning tools (§8; D-09): linearisation (tangent plane, gradient, directional derivative),
//! critical points of `f(a, b)` with second-derivative classification, and extrema of `f` on a constraint curve
//! `g(a, b) = 0` by Lagrange multipliers.
//!
//! Both searches solve a 2×2 system `F₁ = F₂ = 0` over a rectangle: interval subdivision discards cells where either
//! equation provably has no zero, then Newton's method (Jacobian from dual numbers) polishes each surviving leaf;
//! duplicates are merged. When the solutions form a curve instead of isolated points (e.g. `f = x²`, critical along
//! `x = 0`), the result is marked `curve` and only a sample of points is returned.

use std::collections::VecDeque;

use nablab_math::{Dual, Expr, Interval, Tape, derivative};

/// Value and gradient of `f` at a point: the tangent plane is `z = value + grad·(p − at)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Linearization {
    pub at: [f64; 2],
    pub value: f64,
    pub grad: [f64; 2],
}

impl Linearization {
    /// `f(at) + ∇f·(p − at)`.
    pub fn eval(&self, p: [f64; 2]) -> f64 {
        self.value + self.grad[0] * (p[0] - self.at[0]) + self.grad[1] * (p[1] - self.at[1])
    }

    /// Rate of change in direction `dir` (normalised); `None` for a zero direction.
    pub fn directional(&self, dir: [f64; 2]) -> Option<f64> {
        let n = dir[0].hypot(dir[1]);
        (n > 0.0).then(|| (self.grad[0] * dir[0] + self.grad[1] * dir[1]) / n)
    }
}

/// Linearises a two-input tape at `at`; `None` where it is undefined or not differentiable.
pub fn linearize(f: &Tape, at: [f64; 2]) -> Option<Linearization> {
    let d: Dual<2> = f.eval(&[Dual::var(at[0], 0), Dual::var(at[1], 1)]);
    (d.v.is_finite() && d.d.iter().all(|g| g.is_finite())).then_some(Linearization {
        at,
        value: d.v,
        grad: d.d,
    })
}

/// What the second-derivative test says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Min,
    Max,
    Saddle,
    /// The test is inconclusive (determinant ≈ 0).
    Inconclusive,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Critical {
    pub at: [f64; 2],
    pub value: f64,
    /// `[[f_aa, f_ab], [f_ab, f_bb]]`
    pub hessian: [[f64; 2]; 2],
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Criticals {
    pub points: Vec<Critical>,
    /// The solutions form curves (not isolated points); `points` is a sample.
    pub curve: bool,
}

/// What a Lagrange point is on the constraint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstrainedKind {
    /// Local maximum of f along the constraint.
    Max,
    Min,
    Inconclusive,
    /// ∇g = 0 here: the method does not apply (the constraint curve may have a corner or cross itself).
    Singular,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConstrainedPoint {
    pub at: [f64; 2],
    pub value: f64,
    /// ∇f = λ∇g.
    pub lambda: f64,
    pub kind: ConstrainedKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Constrained {
    pub points: Vec<ConstrainedPoint>,
    pub curve: bool,
}

/// Limits of the 2D root search.
#[derive(Clone, Copy, Debug)]
pub struct SolveSettings {
    /// Cells per side of the initial grid.
    pub base: u32,
    /// Subdivision levels below the base grid.
    pub depth: u32,
    /// Leaf cells beyond which the solution set is treated as a curve.
    pub max_leaves: usize,
}

impl Default for SolveSettings {
    fn default() -> Self {
        Self {
            base: 16,
            depth: 8,
            max_leaves: 4000,
        }
    }
}

/// Errors from building the equations.
#[derive(Clone, Debug, PartialEq)]
pub enum CalculusError {
    Derivative(String),
    Compile(String),
}

impl std::fmt::Display for CalculusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Derivative(e) | Self::Compile(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for CalculusError {}

fn partials(f: &Expr, vars: [&str; 2]) -> Result<[Tape; 2], CalculusError> {
    let mut out = Vec::with_capacity(2);
    for v in vars {
        let d = derivative(f, v).map_err(|e| CalculusError::Derivative(e.to_string()))?;
        out.push(compile(&d, vars)?);
    }
    let [a, b]: [Tape; 2] = out
        .try_into()
        .map_err(|_| CalculusError::Compile(String::new()))?;
    Ok([a, b])
}

fn compile(e: &Expr, vars: [&str; 2]) -> Result<Tape, CalculusError> {
    Tape::compile(e, &vars).map_err(|e| CalculusError::Compile(e.to_string()))
}

fn dual(t: &Tape, p: [f64; 2]) -> Dual<2> {
    t.eval(&[Dual::var(p[0], 0), Dual::var(p[1], 1)])
}

/// Critical points (∇f = 0) of `f(vars)` in `rect`, classified by the second-derivative test.
pub fn critical_points(
    f: &Expr,
    vars: [&str; 2],
    rect: [[f64; 2]; 2],
    settings: SolveSettings,
) -> Result<Criticals, CalculusError> {
    let ftape = compile(f, vars)?;
    let [fa, fb] = partials(f, vars)?;
    let roots = solve2(&fa, &fb, rect, settings);
    let points = roots
        .roots
        .into_iter()
        .filter_map(|at| {
            let value = ftape.eval::<f64>(&at);
            if !value.is_finite() {
                return None;
            }
            let (da, db) = (dual(&fa, at), dual(&fb, at));
            let off = 0.5 * (da.d[1] + db.d[0]);
            let hessian = [[da.d[0], off], [off, db.d[1]]];
            Some(Critical {
                at,
                value,
                kind: classify(hessian),
                hessian,
            })
        })
        .collect();
    Ok(Criticals {
        points,
        curve: roots.curve,
    })
}

fn classify(h: [[f64; 2]; 2]) -> Kind {
    let det = h[0][0] * h[1][1] - h[0][1] * h[1][0];
    let scale = h[0][0].abs() + h[1][1].abs() + h[0][1].abs();
    if !det.is_finite() || det.abs() <= 1e-9 * scale * scale + 1e-14 {
        Kind::Inconclusive
    } else if det < 0.0 {
        Kind::Saddle
    } else if h[0][0] > 0.0 {
        Kind::Min
    } else {
        Kind::Max
    }
}

/// Extrema of `f` on the curve `g = 0` in `rect` (Lagrange: ∇f = λ∇g), classified with the bordered Hessian.
pub fn constrained_extrema(
    f: &Expr,
    g: &Expr,
    vars: [&str; 2],
    rect: [[f64; 2]; 2],
    settings: SolveSettings,
) -> Result<Constrained, CalculusError> {
    let ftape = compile(f, vars)?;
    let gtape = compile(g, vars)?;
    let [fa, fb] = partials(f, vars)?;
    let [ga, gb] = partials(g, vars)?;
    // ∇f ∥ ∇g ⇔ f_a g_b − f_b g_a = 0.
    let fa_e = derivative(f, vars[0]).map_err(|e| CalculusError::Derivative(e.to_string()))?;
    let fb_e = derivative(f, vars[1]).map_err(|e| CalculusError::Derivative(e.to_string()))?;
    let ga_e = derivative(g, vars[0]).map_err(|e| CalculusError::Derivative(e.to_string()))?;
    let gb_e = derivative(g, vars[1]).map_err(|e| CalculusError::Derivative(e.to_string()))?;
    let cross = Expr::sub(Expr::mul(fa_e, gb_e), Expr::mul(fb_e, ga_e));
    let cross = compile(&nablab_math::simplify(&cross), vars)?;
    let roots = solve2(&gtape, &cross, rect, settings);
    let points = roots
        .roots
        .into_iter()
        .filter_map(|at| {
            let value = ftape.eval::<f64>(&at);
            if !value.is_finite() {
                return None;
            }
            let (dfa, dfb) = (dual(&fa, at), dual(&fb, at));
            let (dga, dgb) = (dual(&ga, at), dual(&gb, at));
            let (gx, gy) = (dga.v, dgb.v);
            let n2 = gx * gx + gy * gy;
            let grad_f = dfa.v.abs() + dfb.v.abs();
            if n2.sqrt() <= 1e-9 * (1.0 + grad_f) {
                return Some(ConstrainedPoint {
                    at,
                    value,
                    lambda: f64::NAN,
                    kind: ConstrainedKind::Singular,
                });
            }
            let lambda = (dfa.v * gx + dfb.v * gy) / n2;
            let lxx = dfa.d[0] - lambda * dga.d[0];
            let lyy = dfb.d[1] - lambda * dgb.d[1];
            let lxy = 0.5 * (dfa.d[1] + dfb.d[0]) - lambda * 0.5 * (dga.d[1] + dgb.d[0]);
            // Bordered Hessian determinant: > 0 → max, < 0 → min (two variables, one constraint).
            let det = -gx * gx * lyy + 2.0 * gx * gy * lxy - gy * gy * lxx;
            let scale = n2 * (lxx.abs() + lyy.abs() + lxy.abs());
            let kind = if det.abs() <= 1e-9 * scale + 1e-14 {
                ConstrainedKind::Inconclusive
            } else if det > 0.0 {
                ConstrainedKind::Max
            } else {
                ConstrainedKind::Min
            };
            Some(ConstrainedPoint {
                at,
                value,
                lambda,
                kind,
            })
        })
        .collect();
    Ok(Constrained {
        points,
        curve: roots.curve,
    })
}

/// Solutions of `F₁ = F₂ = 0` in a rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct Roots {
    pub roots: Vec<[f64; 2]>,
    /// Too many candidate cells: the solutions form curves; `roots` is a sample.
    pub curve: bool,
}

/// All isolated solutions of `f1 = f2 = 0` (two-input tapes) in `rect`.
pub fn solve2(f1: &Tape, f2: &Tape, rect: [[f64; 2]; 2], s: SolveSettings) -> Roots {
    let [[a0, a1], [b0, b1]] = rect;
    let base = s.base.max(1);
    let (wa, wb) = ((a1 - a0) / f64::from(base), (b1 - b0) / f64::from(base));
    let mut queue: VecDeque<([f64; 2], [f64; 2], u32)> = VecDeque::new();
    for j in 0..base {
        for i in 0..base {
            let lo = [a0 + wa * f64::from(i), b0 + wb * f64::from(j)];
            queue.push_back((lo, [lo[0] + wa, lo[1] + wb], 0));
        }
    }
    let mut leaves: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let mut curve = false;
    while let Some((lo, hi, depth)) = queue.pop_front() {
        let iv = [Interval::new(lo[0], hi[0]), Interval::new(lo[1], hi[1])];
        let (r1, r2): (Interval, Interval) = (f1.eval(&iv), f2.eval(&iv));
        if !r1.contains_zero() || !r2.contains_zero() {
            continue;
        }
        if depth >= s.depth {
            leaves.push((lo, hi));
            if leaves.len() > s.max_leaves {
                curve = true;
                break;
            }
            continue;
        }
        let mid = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1])];
        for (l, h) in [
            ([lo[0], lo[1]], [mid[0], mid[1]]),
            ([mid[0], lo[1]], [hi[0], mid[1]]),
            ([lo[0], mid[1]], [mid[0], hi[1]]),
            ([mid[0], mid[1]], [hi[0], hi[1]]),
        ] {
            queue.push_back((l, h, depth + 1));
        }
    }
    let size = (a1 - a0).abs().max((b1 - b0).abs());
    let merge = 1e-6 * size;
    let mut roots: Vec<[f64; 2]> = Vec::new();
    for (lo, hi) in &leaves {
        let start = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1])];
        let Some(p) = newton2(f1, f2, start, size) else {
            continue;
        };
        let inside = p[0] >= a0.min(a1) - merge
            && p[0] <= a1.max(a0) + merge
            && p[1] >= b0.min(b1) - merge
            && p[1] <= b1.max(b0) + merge;
        if inside
            && !roots
                .iter()
                .any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) <= merge)
        {
            roots.push(p);
        }
    }
    if curve {
        roots.truncate(64);
    }
    roots.sort_by(|p, q| p[0].total_cmp(&q[0]).then(p[1].total_cmp(&q[1])));
    Roots { roots, curve }
}

/// Newton's method for the 2×2 system; returns a point where both residuals are tiny.
fn newton2(f1: &Tape, f2: &Tape, mut p: [f64; 2], size: f64) -> Option<[f64; 2]> {
    for _ in 0..40 {
        let (a, b) = (dual(f1, p), dual(f2, p));
        let det = a.d[0] * b.d[1] - a.d[1] * b.d[0];
        if !det.is_finite() || det == 0.0 || !a.v.is_finite() || !b.v.is_finite() {
            return None;
        }
        let dx = (a.v * b.d[1] - b.v * a.d[1]) / det;
        let dy = (b.v * a.d[0] - a.v * b.d[0]) / det;
        // Damp huge steps (keeps the iteration near its cell).
        let step = dx.hypot(dy);
        let k = if step > 0.25 * size {
            0.25 * size / step
        } else {
            1.0
        };
        p = [p[0] - k * dx, p[1] - k * dy];
        if step <= 1e-14 * (1.0 + p[0].abs().max(p[1].abs())) {
            break;
        }
    }
    let (a, b) = (dual(f1, p), dual(f2, p));
    let tol = |d: &Dual<2>| {
        1e-9 * (1.0 + (d.d[0].abs() + d.d[1].abs()) * (1.0 + p[0].abs() + p[1].abs()))
    };
    (a.v.abs() <= tol(&a) && b.v.abs() <= tol(&b)).then_some(p)
}
