//! Integrals over regions (D-80): `∬_D f dA` and `∭_E f dV`, where the region is where every bound `g ≤ 0`, clipped
//! to the box.
//!
//! Iterated integration, innermost axis last (x, then y, then z). Along the innermost axis the region is a set of
//! intervals whose ends are found exactly (sign changes of each bound, refined). On every outer axis the function
//! being integrated is smooth except where the cross-section changes shape: where an interval appears or vanishes
//! (a square-root edge at the region's silhouette) or its end moves from one bound to another (a kink). Those
//! points are found by sampling the cross-section's *signature* (which bounds end which intervals) and bisecting
//! where it changes; between them, Gauss–Kronrod on a smoothstep-mapped piece turns square-root edges into
//! smooth ones, so a few nodes give many digits.
//!
//! The work is split into steps (one outer node at a time) so it can run time-sliced on the web.

use nablab_math::tape::{CompileError, Tape};
use nablab_math::{Expr, Interval};

/// What an integral came to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    pub value: f64,
    /// Estimated absolute error.
    pub error: f64,
    /// `∫|f|` over the region: the scale of the value (a value this many times smaller is rounding, shown as 0).
    pub magnitude: f64,
    /// The region reaches the edge of the box, so the value is only for the part inside it.
    pub reaches_box: bool,
}

/// QUADPACK's error estimate from the Kronrod and Gauss results: `|K − G|` overstates the error of the (much
/// more accurate) Kronrod result, so it is scaled down when small.
fn error_estimate(k: f64, g: f64, size: f64) -> f64 {
    let d = (k - g).abs();
    if size > 0.0 && d > 0.0 {
        size * (200.0 * d / size).powf(1.5).min(1.0)
    } else {
        d
    }
}

/// Whether a signature has any interval in it.
fn filled(sig: &[u32]) -> bool {
    sig.iter().any(|&v| v != SEPARATOR)
}

/// Samples per axis when looking for changes of the cross-section.
const SAMPLES: usize = 32;
/// Most changes of the cross-section looked for between two neighbouring samples.
const MAX_CHANGES_PER_GAP: usize = 8;
/// Sign-change refinement and bisection steps.
const ROOT_STEPS: usize = 60;
const BISECT_STEPS: usize = 40;
/// Gaps between samples that interval arithmetic can't prove free of the region are halved down to this fraction
/// of the axis, so small regions between samples are still found.
const MIN_GAP: f64 = 1.0 / 4096.0;
/// Along the innermost axis (cheap), zeros are looked for down to this fraction of the axis.
const MIN_ZERO_GAP: f64 = 1e-10;
/// Most halvings per bound and line when looking for zeros.
const ZERO_BUDGET: usize = 2_000;
/// Halvings of a gap's box when proving it empty.
const PROOF_DEPTH: u32 = 8;
/// Deepest halving of a piece on an outer axis / an interval on the innermost axis.
const MAX_DEPTH: u32 = 7;
/// Relative accuracy asked of the outermost axis; each axis further in is asked for 10× more, so the noise of the
/// inner results doesn't make the outer ones split forever.
const REL_TOL: f64 = 1e-7;

fn tol(depth_of_axis: usize) -> f64 {
    REL_TOL * 0.1f64.powi(depth_of_axis as i32)
}

/// Bound index marking an interval end at the box edge.
const BOX_END: u32 = u32::MAX;
/// Separates the cross-sections in a signature.
const SEPARATOR: u32 = u32::MAX - 1;

// 15-point Gauss–Kronrod nodes on [-1, 1] (non-negative half) and weights; every other node is also a 7-point
// Gauss node.
const XGK: [f64; 8] = [
    0.991_455_371_120_812_6,
    0.949_107_912_342_758_5,
    0.864_864_423_359_769_1,
    0.741_531_185_599_394_4,
    0.586_087_235_467_691_1,
    0.405_845_151_377_397_2,
    0.207_784_955_007_898_5,
    0.0,
];
const WGK: [f64; 8] = [
    0.022_935_322_010_529_22,
    0.063_092_092_629_978_55,
    0.104_790_010_322_250_2,
    0.140_653_259_715_525_9,
    0.169_004_726_639_267_9,
    0.190_350_578_064_785_4,
    0.204_432_940_075_298_9,
    0.209_482_141_084_727_8,
];
const WG: [f64; 4] = [
    0.129_484_966_168_869_7,
    0.279_705_391_489_276_7,
    0.381_830_050_505_118_9,
    0.417_959_183_673_469_4,
];

/// The 15 nodes of `[a, b]` mapped by smoothstep `a + (b − a)(3s² − 2s³)`, with their Kronrod and Gauss weights
/// (times the map's derivative). Square-root behaviour at either end becomes smooth.
fn mapped_nodes(a: f64, b: f64, map: bool) -> [(f64, f64, f64); 15] {
    let mut out = [(0.0, 0.0, 0.0); 15];
    let h = b - a;
    for (i, slot) in out.iter_mut().enumerate() {
        let (k, sign) = if i < 8 { (i, -1.0) } else { (14 - i, 1.0) };
        let t = sign * XGK[k];
        let s = 0.5 * (t + 1.0);
        let (u, du) = if map {
            (s * s * (3.0 - 2.0 * s), 6.0 * s * (1.0 - s))
        } else {
            (s, 1.0)
        };
        let wk = WGK[k];
        let wg = if k % 2 == 1 {
            WG[k / 2]
        } else if k == 7 {
            WG[3]
        } else {
            0.0
        };
        let j = 0.5 * h * du;
        *slot = (a + h * u, wk * j, wg * j);
    }
    out
}

struct Integrator {
    f: Tape,
    bounds: Vec<Tape>,
    ranges: [[f64; 2]; 3],
    /// Axes from outermost to innermost.
    axes: Vec<usize>,
    regs: Vec<f64>,
    iregs: Vec<Interval>,
    evals: usize,
    reaches_box: bool,
    nan: bool,
}

/// One interval of the innermost axis, with the bounds at its ends.
#[derive(Clone, Copy, Debug)]
struct Span {
    a: f64,
    b: f64,
    ends: [u32; 2],
}

impl Integrator {
    fn eval(&mut self, t: usize, p: [f64; 3]) -> f64 {
        self.evals += 1;
        let tape = if t == usize::MAX {
            &self.f
        } else {
            &self.bounds[t]
        };
        tape.eval_with(&p, &mut self.regs)
    }

    /// Bound `i` over a box.
    fn ieval(&mut self, i: usize, b: [Interval; 3]) -> Interval {
        self.evals += 3;
        self.bounds[i].eval_with(&b, &mut self.iregs)
    }

    /// Whether the region might meet the box: not proven empty by interval arithmetic, on the box or (down to
    /// `depth` halvings of its widest side) on every piece of it.
    fn may_meet(&mut self, b: [Interval; 3], depth: u32) -> bool {
        let out = (0..self.bounds.len()).any(|i| {
            let v = self.ieval(i, b);
            !v.is_empty() && v.lo > 0.0
        });
        if out {
            return false;
        }
        if depth == 0 {
            return true;
        }
        let k = (0..3)
            .max_by(|&i, &j| (b[i].hi - b[i].lo).total_cmp(&(b[j].hi - b[j].lo)))
            .unwrap_or(0);
        if b[k].hi <= b[k].lo {
            return true;
        }
        let m = 0.5 * (b[k].lo + b[k].hi);
        let (mut l, mut r) = (b, b);
        l[k] = Interval::new(b[k].lo, m);
        r[k] = Interval::new(m, b[k].hi);
        self.may_meet(l, depth - 1) || self.may_meet(r, depth - 1)
    }

    /// The box with `axes[..k]` fixed at `p`, `axes[k]` over `[a, b]` and the axes inside over the whole range.
    fn slab(&self, k: usize, p: [f64; 3], a: f64, b: f64) -> [Interval; 3] {
        let mut out = [Interval::new(0.0, 0.0); 3];
        for (j, &axis) in self.axes.iter().enumerate() {
            out[axis] = match j.cmp(&k) {
                std::cmp::Ordering::Less => Interval::new(p[axis], p[axis]),
                std::cmp::Ordering::Equal => Interval::new(a.min(b), a.max(b)),
                std::cmp::Ordering::Greater => {
                    Interval::new(self.ranges[axis][0], self.ranges[axis][1])
                }
            };
        }
        out
    }

    /// Zeros (sign changes) of bound `i` along `axis` through `p` between samples `a` and `b` (values `va`, `vb`):
    /// refined where the sign changes; where it doesn't but interval arithmetic can't rule a zero out, halved.
    #[allow(clippy::too_many_arguments)]
    fn zeros(
        &mut self,
        i: usize,
        mut p: [f64; 3],
        axis: usize,
        a: (f64, f64),
        b: (f64, f64),
        min: f64,
        budget: &mut usize,
        out: &mut Vec<(f64, u32)>,
    ) {
        if a.1.is_finite() && b.1.is_finite() && (a.1 <= 0.0) != (b.1 <= 0.0) {
            let r = self.refine(i, p, axis, a, b);
            out.push((r, i as u32));
            return;
        }
        if b.0 - a.0 <= min {
            return;
        }
        let mut iv = [0, 1, 2].map(|k| Interval::new(p[k], p[k]));
        iv[axis] = Interval::new(a.0, b.0);
        let v = self.ieval(i, iv);
        // No zero, or a bound that doesn't change along this piece (zero all along, up to rounding): nothing to
        // find. The budget stops pathological cases (zero on a whole stretch) from halving without end.
        let flat = v.hi - v.lo <= 1e-12 * (1.0 + v.lo.abs().max(v.hi.abs()));
        if v.is_empty() || !v.contains_zero() || flat || *budget == 0 {
            return;
        }
        *budget -= 1;
        let m = 0.5 * (a.0 + b.0);
        p[axis] = m;
        let vm = self.eval(i, p);
        self.zeros(i, p, axis, a, (m, vm), min, budget, out);
        self.zeros(i, p, axis, (m, vm), b, min, budget, out);
    }

    fn inside(&mut self, p: [f64; 3]) -> bool {
        (0..self.bounds.len()).all(|i| self.eval(i, p) <= 0.0)
    }

    /// The region's intervals along the innermost axis through `p`.
    fn spans(&mut self, mut p: [f64; 3]) -> Vec<Span> {
        let axis = *self.axes.last().unwrap_or(&2);
        let [lo, hi] = self.ranges[axis];
        let mut cuts: Vec<(f64, u32)> = vec![(lo, BOX_END), (hi, BOX_END)];
        let min = (hi - lo) * MIN_ZERO_GAP;
        for i in 0..self.bounds.len() {
            let mut prev: Option<(f64, f64)> = None;
            let mut budget = ZERO_BUDGET;
            for k in 0..=SAMPLES {
                let s = lo + (hi - lo) * k as f64 / SAMPLES as f64;
                p[axis] = s;
                let v = self.eval(i, p);
                if let Some(a) = prev {
                    self.zeros(i, p, axis, a, (s, v), min, &mut budget, &mut cuts);
                }
                prev = Some((s, v));
            }
        }
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<Span> = Vec::new();
        for w in cuts.windows(2) {
            let ((a, ea), (b, eb)) = (w[0], w[1]);
            if b - a <= 1e-14 * (hi - lo) {
                continue;
            }
            p[axis] = 0.5 * (a + b);
            if !self.inside(p) {
                continue;
            }
            // Join with the previous interval when they touch (a cut of a bound that doesn't matter here).
            if let Some(last) = out.last_mut()
                && (last.b - a).abs() <= 1e-14 * (hi - lo)
            {
                last.b = b;
                last.ends[1] = eb;
                continue;
            }
            out.push(Span {
                a,
                b,
                ends: [ea, eb],
            });
        }
        out
    }

    /// The zero of bound `i` between two samples of opposite sign (Illinois false position).
    fn refine(
        &mut self,
        i: usize,
        mut p: [f64; 3],
        axis: usize,
        a: (f64, f64),
        b: (f64, f64),
    ) -> f64 {
        let ((mut s0, mut v0), (mut s1, mut v1)) = (a, b);
        let mut side = 0;
        for _ in 0..ROOT_STEPS {
            let s = if v1 != v0 {
                (s0 * v1 - s1 * v0) / (v1 - v0)
            } else {
                0.5 * (s0 + s1)
            };
            let s = if s.is_finite() && s > s0.min(s1) && s < s0.max(s1) {
                s
            } else {
                0.5 * (s0 + s1)
            };
            p[axis] = s;
            let v = self.eval(i, p);
            if !v.is_finite() {
                // Bisect through undefined patches.
                s1 = s;
                v1 = -v0.signum();
                continue;
            }
            if (v <= 0.0) == (v0 <= 0.0) {
                s0 = s;
                v0 = v;
                if side == -1 {
                    v1 *= 0.5;
                }
                side = -1;
            } else {
                s1 = s;
                v1 = v;
                if side == 1 {
                    v0 *= 0.5;
                }
                side = 1;
            }
            if (s1 - s0).abs() <= 1e-13 * (1.0 + s0.abs()) || v == 0.0 {
                break;
            }
        }
        if v0.abs() <= v1.abs() { s0 } else { s1 }
    }

    /// Which bounds end which intervals of the cross-section with `axes[..=k]` fixed at `p` (comparable between
    /// points).
    fn signature(&mut self, k: usize, p: [f64; 3]) -> Vec<u32> {
        if k + 2 == self.axes.len() {
            return self.spans(p).iter().flat_map(|s| s.ends).collect();
        }
        let mut out: Vec<u32> = Vec::new();
        let mut last: Option<Vec<u32>> = None;
        for (_, s) in self.sampled(k + 1, p) {
            if last.as_ref() != Some(&s) {
                out.extend(&s);
                out.push(SEPARATOR);
                last = Some(s);
            }
        }
        out
    }

    /// Signatures along `axes[k]` (with `axes[..k]` fixed at `p`): evenly spaced, plus more in gaps that look empty
    /// at both ends but might hold part of the region.
    fn sampled(&mut self, k: usize, mut p: [f64; 3]) -> Vec<(f64, Vec<u32>)> {
        let axis = self.axes[k];
        let [lo, hi] = self.ranges[axis];
        let mut samples: Vec<(f64, Vec<u32>)> = Vec::with_capacity(SAMPLES + 1);
        for i in 0..=SAMPLES {
            let s = lo + (hi - lo) * i as f64 / SAMPLES as f64;
            p[axis] = s;
            samples.push((s, self.signature(k, p)));
        }
        let min = (hi - lo) * MIN_GAP;
        let mut i = 0;
        while i + 1 < samples.len() {
            let (a, b) = (samples[i].0, samples[i + 1].0);
            if filled(&samples[i].1) || filled(&samples[i + 1].1) || b - a <= min {
                i += 1;
                continue;
            }
            let slab = self.slab(k, p, a, b);
            if !self.may_meet(slab, PROOF_DEPTH) {
                i += 1;
                continue;
            }
            let m = 0.5 * (a + b);
            p[axis] = m;
            let sig = self.signature(k, p);
            samples.insert(i + 1, (m, sig));
        }
        samples
    }

    /// Integral over the innermost axis through `p`.
    /// `(∫ f, ∫ |f|)` along the innermost axis through `p`.
    fn inner(&mut self, mut p: [f64; 3]) -> (f64, f64) {
        let axis = *self.axes.last().unwrap_or(&2);
        let spans = self.spans(p);
        let [lo, hi] = self.ranges[axis];
        let mut sum = (0.0, 0.0);
        for s in spans {
            if s.ends.contains(&BOX_END) && (s.a <= lo || s.b >= hi) {
                self.reaches_box = true;
            }
            let r = self.adaptive(
                &mut |me: &mut Self, x: f64| {
                    p[axis] = x;
                    let v = me.eval(usize::MAX, p);
                    (v, v.abs())
                },
                s.a,
                s.b,
                false,
                0,
                tol(self.axes.len() - 1),
            );
            sum = (sum.0 + r.0, sum.1 + r.1);
        }
        sum
    }

    /// Gauss–Kronrod on `[a, b]` (optionally smoothstep-mapped) of `g = (value, |value| integrated further in)`,
    /// halving where the two rules disagree on the value; returns `(∫ value, ∫ |…|)`.
    fn adaptive(
        &mut self,
        g: &mut dyn FnMut(&mut Self, f64) -> (f64, f64),
        a: f64,
        b: f64,
        map: bool,
        depth: u32,
        rel: f64,
    ) -> (f64, f64) {
        let (k, e, size) = self.gk(g, a, b, map);
        if depth >= MAX_DEPTH || e <= rel * size.1 {
            return (k, size.1);
        }
        let m = 0.5 * (a + b);
        let l = self.adaptive(g, a, m, map, depth + 1, rel);
        let r = self.adaptive(g, m, b, map, depth + 1, rel);
        (l.0 + r.0, l.1 + r.1)
    }

    /// Kronrod estimate, its error (against Gauss), and the scale: `(Σ|w·v|, ∫|f|)`, the larger of which the
    /// error is judged against (the second keeps values that cancel out, like ∫ x y over a symmetric region,
    /// from being refined forever).
    fn gk(
        &mut self,
        g: &mut dyn FnMut(&mut Self, f64) -> (f64, f64),
        a: f64,
        b: f64,
        map: bool,
    ) -> (f64, f64, (f64, f64)) {
        let values: Vec<(f64, f64, f64, f64)> = mapped_nodes(a, b, map)
            .into_iter()
            .map(|(x, wk, wg)| {
                let (v, m) = g(self, x);
                (wk, wg, v, m)
            })
            .collect();
        self.combine(&values)
    }

    /// Kronrod and Gauss sums of `(weight_k, weight_g, value, |value|)`.
    fn combine(&mut self, values: &[(f64, f64, f64, f64)]) -> (f64, f64, (f64, f64)) {
        let (mut k, mut gs, mut size, mut mag) = (0.0, 0.0, 0.0, 0.0);
        for &(wk, wg, v, m) in values {
            if !v.is_finite() {
                self.nan = true;
                continue;
            }
            k += wk * v;
            gs += wg * v;
            size += (wk * v).abs();
            mag += (wk * m).abs();
        }
        let scale = size.max(mag);
        (k, error_estimate(k, gs, scale), (size, scale))
    }

    /// Breakpoints on level `k`'s axis through `p`: where the cross-section below changes shape.
    fn breakpoints(&mut self, k: usize, mut p: [f64; 3]) -> Vec<(f64, bool)> {
        let axis = self.axes[k];
        let [lo, hi] = self.ranges[axis];
        let at = |p: &mut [f64; 3], s: f64| {
            p[axis] = s;
            *p
        };
        let samples = self.sampled(k, p);
        let last = samples.len() - 1;
        if filled(&samples[0].1) || filled(&samples[last].1) {
            self.reaches_box = true;
        }
        let mut cuts = vec![(lo, filled(&samples[0].1))];
        for w in samples.windows(2) {
            let ((mut a, mut sa), (end, sb)) = (w[0].clone(), w[1].clone());
            // Several changes can lie between two samples (a kink just before the region's edge): after each one
            // found by bisection, carry on from it until the shape is the one at the next sample.
            for _ in 0..MAX_CHANGES_PER_GAP {
                if sa == sb {
                    break;
                }
                let mut b = end;
                let mut sig_b = sb.clone();
                for _ in 0..BISECT_STEPS {
                    let m = 0.5 * (a + b);
                    let q = at(&mut p, m);
                    let sm = self.signature(k, q);
                    if sm == sa {
                        a = m;
                    } else {
                        b = m;
                        sig_b = sm;
                    }
                }
                cuts.push((0.5 * (a + b), true));
                (a, sa) = (b, sig_b);
            }
        }
        cuts.push((hi, true));
        cuts
    }

    /// Integral over `axes[k + 1..]` with `axes[..=k]` fixed at `p`.
    fn level(&mut self, k: usize, p: [f64; 3]) -> (f64, f64) {
        if k + 2 == self.axes.len() {
            return self.inner(p);
        }
        let axis = self.axes[k + 1];
        let mut p = p;
        let cuts = self.breakpoints(k + 1, p);
        let mut sum = (0.0, 0.0);
        for w in cuts.windows(2) {
            let (a, b) = (w[0].0, w[1].0);
            if b <= a {
                continue;
            }
            let r = self.adaptive(
                &mut |me: &mut Self, x: f64| {
                    p[axis] = x;
                    me.level(k + 1, p)
                },
                a,
                b,
                true,
                0,
                tol(k + 1),
            );
            sum = (sum.0 + r.0, sum.1 + r.1);
        }
        sum
    }
}

/// A panel of the outermost axis being integrated node by node.
struct Panel {
    a: f64,
    b: f64,
    depth: u32,
    values: Vec<(f64, f64)>,
}

enum Phase {
    Cuts,
    Panels {
        todo: Vec<Panel>,
        value: f64,
        error: f64,
        magnitude: f64,
    },
    Done(Estimate),
}

/// An integral being computed step by step.
pub struct IntegralJob {
    it: Integrator,
    phase: Phase,
}

impl IntegralJob {
    /// `∫ f` over where every `bounds[i] ≤ 0`, within `ranges`; `double`: over x and y only (at z = 0).
    pub fn new(
        f: &Expr,
        bounds: &[Expr],
        double: bool,
        ranges: [[f64; 2]; 3],
    ) -> Result<Self, CompileError> {
        let names = ["x", "y", "z"];
        let mut ranges = ranges;
        if double {
            ranges[2] = [0.0, 0.0];
        }
        Ok(IntegralJob {
            it: Integrator {
                f: Tape::compile(f, &names)?,
                bounds: bounds
                    .iter()
                    .map(|b| Tape::compile(b, &names))
                    .collect::<Result<_, _>>()?,
                ranges,
                axes: if double { vec![0, 1] } else { vec![0, 1, 2] },
                regs: Vec::new(),
                iregs: Vec::new(),
                evals: 0,
                reaches_box: false,
                nan: false,
            },
            phase: Phase::Cuts,
        })
    }

    /// Does about `budget` evaluations of work; the estimate once finished.
    pub fn step(&mut self, budget: usize) -> Option<Estimate> {
        let stop = self.it.evals + budget;
        loop {
            match &mut self.phase {
                Phase::Done(e) => return Some(*e),
                Phase::Cuts => {
                    let cuts = self.it.breakpoints(0, [0.0; 3]);
                    let todo = cuts
                        .windows(2)
                        .filter(|w| w[1].0 > w[0].0)
                        .map(|w| Panel {
                            a: w[0].0,
                            b: w[1].0,
                            depth: 0,
                            values: Vec::new(),
                        })
                        .collect();
                    self.phase = Phase::Panels {
                        todo,
                        value: 0.0,
                        error: 0.0,
                        magnitude: 0.0,
                    };
                }
                Phase::Panels {
                    todo,
                    value,
                    error,
                    magnitude,
                } => {
                    let Some(panel) = todo.last_mut() else {
                        // Rounding noise of a value that cancels out (∫ x y over a symmetric region) is 0.
                        let v = if value.abs() <= 1e-12 * *magnitude {
                            0.0
                        } else {
                            *value
                        };
                        let e = Estimate {
                            value: if self.it.nan { f64::NAN } else { v },
                            error: *error,
                            magnitude: *magnitude,
                            reaches_box: self.it.reaches_box,
                        };
                        self.phase = Phase::Done(e);
                        continue;
                    };
                    let nodes = mapped_nodes(panel.a, panel.b, true);
                    if panel.values.len() < nodes.len() {
                        let x = nodes[panel.values.len()].0;
                        let mut p = [0.0; 3];
                        p[self.it.axes[0]] = x;
                        let v = self.it.level(0, p);
                        panel.values.push(v);
                    } else {
                        let values: Vec<_> = nodes
                            .iter()
                            .zip(&panel.values)
                            .map(|((_, wk, wg), (v, m))| (*wk, *wg, *v, *m))
                            .collect();
                        let (k, e, (_, size)) = self.it.combine(&values);
                        let (a, b, depth) = (panel.a, panel.b, panel.depth);
                        todo.pop();
                        if depth < MAX_DEPTH && e > tol(0) * size {
                            let m = 0.5 * (a + b);
                            for (a, b) in [(a, m), (m, b)] {
                                todo.push(Panel {
                                    a,
                                    b,
                                    depth: depth + 1,
                                    values: Vec::new(),
                                });
                            }
                        } else {
                            *value += k;
                            *error += e;
                            *magnitude += size;
                        }
                    }
                }
            }
            if self.it.evals >= stop {
                return None;
            }
        }
    }
}

/// Runs a whole integral (tests, small cases).
pub fn integrate(
    f: &Expr,
    bounds: &[Expr],
    double: bool,
    ranges: [[f64; 2]; 3],
) -> Result<Estimate, CompileError> {
    let mut job = IntegralJob::new(f, bounds, double, ranges)?;
    loop {
        if let Some(e) = job.step(usize::MAX / 2) {
            return Ok(e);
        }
    }
}

/// A 1D integral by globally adaptive 15-point Gauss–Kronrod (QUADPACK-style error estimate): the piece with the
/// largest error is halved until the total error is below `rel_tol` × ∫|f| (or `abs_tol`), or `max_evals` is
/// reached. Square-root ends are handled by the smoothstep map. Returns the value and its error estimate; a NaN
/// anywhere makes the value NaN. (Line integrals, D-86.)
pub fn adaptive_1d(
    f: &mut dyn FnMut(f64) -> f64,
    a: f64,
    b: f64,
    rel_tol: f64,
    abs_tol: f64,
    max_evals: usize,
) -> (f64, f64) {
    struct Piece {
        a: f64,
        b: f64,
        value: f64,
        abs: f64,
        error: f64,
    }
    let evals = std::cell::Cell::new(0usize);
    let piece = |a: f64, b: f64, f: &mut dyn FnMut(f64) -> f64| -> Piece {
        let (mut k, mut g, mut abs) = (0.0, 0.0, 0.0);
        for (x, wk, wg) in mapped_nodes(a, b, true) {
            let v = f(x);
            k += wk * v;
            g += wg * v;
            abs += wk * v.abs();
        }
        evals.set(evals.get() + 15);
        Piece {
            a,
            b,
            value: k,
            abs,
            error: error_estimate(k, g, abs),
        }
    };
    if !(a.is_finite() && b.is_finite()) || a == b {
        return (0.0, 0.0);
    }
    // Start from a few pieces so features between the first nodes are seen.
    let n0 = 8;
    let mut pieces: Vec<Piece> = (0..n0)
        .map(|i| {
            let (x0, x1) = (
                a + (b - a) * i as f64 / n0 as f64,
                a + (b - a) * (i + 1) as f64 / n0 as f64,
            );
            piece(x0, x1, f)
        })
        .collect();
    loop {
        let value: f64 = pieces.iter().map(|p| p.value).sum();
        let error: f64 = pieces.iter().map(|p| p.error).sum();
        let abs: f64 = pieces.iter().map(|p| p.abs).sum();
        if value.is_nan() {
            return (f64::NAN, f64::NAN);
        }
        if error <= (rel_tol * abs).max(abs_tol) || evals.get() >= max_evals {
            return (value, error);
        }
        let Some((i, _)) = pieces
            .iter()
            .enumerate()
            .max_by(|x, y| x.1.error.total_cmp(&y.1.error))
        else {
            return (value, error);
        };
        let p = pieces.swap_remove(i);
        let m = 0.5 * (p.a + p.b);
        if !(m > p.a && m < p.b) {
            // Can't split further: keep it as it is.
            pieces.push(Piece { error: 0.0, ..p });
            continue;
        }
        pieces.push(piece(p.a, m, f));
        pieces.push(piece(m, p.b, f));
    }
}
