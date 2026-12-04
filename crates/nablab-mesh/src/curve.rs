//! Parametric curves `(x(t), y(t), z(t))` for `t` in a range (REQ: IN-3, UI-8; overview §6.4).
//!
//! The range is cut into equal pieces; each piece is split recursively while its midpoint deviates from the chord
//! (in normalised, screen-proportional, units) or the curve turns too sharply. Undefined stretches break the curve,
//! with the break located by bisection; a piece that is still long at the finest level although the derivatives at
//! its ends are small is a jump and is not drawn. Pieces outside the box are dropped and the rest clipped to it.
//! Output: line segments in [`SurfaceMesh::lines`] (no triangles). Incremental like the surface meshers (D-07).

use nablab_math::{CompileError, Dual, Expr, Tape};

use crate::mesh::{Domain, EmptyReason, Step, SurfaceMesh};
use crate::quadtree::clip_segment;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveSettings {
    /// Initial number of pieces.
    pub pieces: u32,
    /// Maximum number of halvings of a piece.
    pub max_depth: u32,
    /// Allowed deviation from the chord, in normalised units (the box spans 2).
    pub tol: f64,
    /// Refine while consecutive chords turn by more than this (radians).
    pub max_angle: f64,
    /// Stop refining beyond this many evaluations.
    pub max_evals: usize,
}

impl Default for CurveSettings {
    fn default() -> Self {
        Self {
            pieces: 128,
            max_depth: 12,
            tol: 0.001,
            max_angle: 0.08,
            max_evals: 400_000,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    t: f64,
    /// Normalised position, NaN where undefined.
    p: [f64; 3],
    /// dp/dt in the normalised frame.
    d: [f64; 3],
}

impl Sample {
    fn ok(&self) -> bool {
        self.p[0].is_finite()
    }
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// An in-progress curve.
pub struct CurveJob {
    tapes: [Tape; 3],
    range: [f64; 2],
    domain: Domain,
    settings: CurveSettings,
    /// Pieces to examine: (start, end, depth).
    stack: Vec<(Sample, Sample, u32)>,
    next_piece: u32,
    prev: Option<Sample>,
    evals: usize,
    outside: usize,
    regs: Vec<f64>,
    dregs: Vec<Dual<1>>,
    out: SurfaceMesh,
}

impl CurveJob {
    pub fn new(
        comps: &[Expr; 3],
        param: &str,
        range: [f64; 2],
        domain: Domain,
        settings: CurveSettings,
    ) -> Result<Self, CompileError> {
        let tapes = [
            Tape::compile(&comps[0], &[param])?,
            Tape::compile(&comps[1], &[param])?,
            Tape::compile(&comps[2], &[param])?,
        ];
        let valid = range[0].is_finite() && range[1].is_finite() && range[0] < range[1];
        Ok(Self {
            tapes,
            range,
            domain,
            settings: CurveSettings {
                pieces: settings.pieces.max(1),
                ..settings
            },
            stack: Vec::new(),
            next_piece: if valid { 0 } else { u32::MAX },
            prev: None,
            evals: 0,
            outside: 0,
            regs: Vec::new(),
            dregs: Vec::new(),
            out: SurfaceMesh {
                domain: Some(domain),
                ..SurfaceMesh::default()
            },
        })
    }

    pub fn run(mut self) -> SurfaceMesh {
        loop {
            if let Step::Done(m) = self.step(usize::MAX) {
                return *m;
            }
        }
    }

    /// Does roughly `budget` function evaluations of work. Returns the curve once finished.
    pub fn step(&mut self, budget: usize) -> Step {
        let stop = self.evals.saturating_add(budget.max(1));
        loop {
            if self.evals >= stop {
                return Step::Working;
            }
            if let Some((a, b, depth)) = self.stack.pop() {
                self.piece(a, b, depth);
                continue;
            }
            if self.next_piece <= self.settings.pieces {
                let k = self.next_piece;
                self.next_piece += 1;
                let [t0, t1] = self.range;
                let t = t0 + (t1 - t0) * f64::from(k) / f64::from(self.settings.pieces);
                let s = self.eval(t);
                if let Some(p) = self.prev {
                    self.stack.push((p, s, 0));
                }
                self.prev = Some(s);
                continue;
            }
            self.out.stats.evaluations = self.evals;
            if self.out.lines.is_empty() {
                self.out.empty = Some(if self.outside > 0 {
                    EmptyReason::OutsideView
                } else {
                    EmptyReason::NoRealValues
                });
            }
            return Step::Done(Box::new(std::mem::take(&mut self.out)));
        }
    }

    fn eval(&mut self, t: f64) -> Sample {
        self.evals += 1;
        let mut s = Sample {
            t,
            p: [f64::NAN; 3],
            d: [f64::NAN; 3],
        };
        for k in 0..3 {
            let v: Dual<1> = self.tapes[k].eval_with(&[Dual::var(t, 0)], &mut self.dregs);
            if !v.v.is_finite() {
                s.p = [f64::NAN; 3];
                return s;
            }
            s.p[k] = self.domain.normalize(k, v.v);
            s.d[k] = v.d[0] / self.domain.half(k);
        }
        s
    }

    fn defined(&mut self, t: f64) -> bool {
        self.evals += 1;
        (0..3).all(|k| {
            let v: f64 = self.tapes[k].eval_with(&[t], &mut self.regs);
            v.is_finite()
        })
    }

    fn piece(&mut self, a: Sample, b: Sample, depth: u32) {
        let out_of_budget = self.evals >= self.settings.max_evals;
        let finest = depth >= self.settings.max_depth || out_of_budget;
        if out_of_budget {
            self.out.stats.budget_hit = true;
        }
        if !a.ok() && !b.ok() {
            // Look a little closer for short defined stretches, then give up.
            if depth < 4 && !out_of_budget {
                self.split(a, b, depth);
            }
            return;
        }
        if a.ok() != b.ok() {
            if finest {
                // Close the curve where it stops being defined.
                let (mut good, mut bad) = if a.ok() { (a.t, b.t) } else { (b.t, a.t) };
                for _ in 0..40 {
                    let m = 0.5 * (good + bad);
                    if self.defined(m) {
                        good = m;
                    } else {
                        bad = m;
                    }
                }
                let e = self.eval(good);
                let g = if a.ok() { a } else { b };
                if e.ok() {
                    self.emit(g.p, e.p);
                }
                return;
            }
            self.split(a, b, depth);
            return;
        }
        // Both defined. Entirely beyond one face of the box: drop (after a couple of checks for a loop back in).
        let beyond =
            (0..3).any(|k| (a.p[k] > 1.0 && b.p[k] > 1.0) || (a.p[k] < -1.0 && b.p[k] < -1.0));
        if beyond && depth >= 2 {
            self.outside += 1;
            return;
        }
        let m = self.eval(0.5 * (a.t + b.t));
        let chord = dist(a.p, b.p);
        let straight = m.ok() && {
            let mid = [0, 1, 2].map(|k| 0.5 * (a.p[k] + b.p[k]));
            let dev = dist(m.p, mid);
            let turn = {
                let u = [0, 1, 2].map(|k| m.p[k] - a.p[k]);
                let v = [0, 1, 2].map(|k| b.p[k] - m.p[k]);
                let (lu, lv) = (dist(m.p, a.p), dist(b.p, m.p));
                if lu < 1e-12 || lv < 1e-12 {
                    0.0
                } else {
                    ((u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) / (lu * lv))
                        .clamp(-1.0, 1.0)
                        .acos()
                }
            };
            dev <= self.settings.tol
                && (turn <= self.settings.max_angle || chord < self.settings.tol)
        };
        if straight && depth >= 1 {
            if beyond {
                self.outside += 1;
            } else {
                self.emit(a.p, b.p);
            }
            return;
        }
        if finest {
            // Still not straight: a jump if the chord is far longer than the derivatives allow.
            let speed = |s: &Sample| (s.d[0] * s.d[0] + s.d[1] * s.d[1] + s.d[2] * s.d[2]).sqrt();
            let allowed = 4.0 * speed(&a).max(speed(&b)) * (b.t - a.t) + 4.0 * self.settings.tol;
            if chord > allowed && speed(&a).is_finite() && speed(&b).is_finite() {
                self.out.stats.discontinuities += 1;
            } else if !beyond {
                self.emit(a.p, b.p);
            }
            return;
        }
        self.stack.push((m, b, depth + 1));
        self.stack.push((a, m, depth + 1));
    }

    fn split(&mut self, a: Sample, b: Sample, depth: u32) {
        let m = self.eval(0.5 * (a.t + b.t));
        self.stack.push((m, b, depth + 1));
        self.stack.push((a, m, depth + 1));
    }

    fn emit(&mut self, p: [f64; 3], q: [f64; 3]) {
        if let Some(seg) = clip_segment(p, q, 1.0) {
            self.out.lines.push(seg);
        }
    }
}

/// Convenience: mesh a curve in one go.
pub fn mesh_curve(
    comps: &[Expr; 3],
    param: &str,
    range: [f64; 2],
    domain: Domain,
    settings: CurveSettings,
) -> Result<SurfaceMesh, CompileError> {
    Ok(CurveJob::new(comps, param, range, domain, settings)?.run())
}
