//! Surfaces given as a map of two parameters, `(u, v) ↦ (x, y, z)`: explicit surfaces `d = f(a, b)` (the map
//! `(a, b) ↦ (a, b, f)`), parametric surfaces `(x(u,v), y(u,v), z(u,v))` and the polar forms classification turns into
//! them (`ρ = f(θ, φ)`, `r = f(θ, z)`, `z = f(r, θ)`). REQ: IN-3, IN-8, UI-8; overview §6.2, §6.4.
//!
//! Adaptive quadtree over the parameter rectangle:
//! - a cell is skipped when interval arithmetic proves the map undefined there or entirely outside the view box;
//! - otherwise it is refined, separately along u and v, while the surface deviates from the bilinear patch by more
//!   than a tolerance (in normalised, i.e. screen-proportional, units), while corner normals disagree, or while the
//!   cell straddles the edge of the map's domain;
//! - leaves are triangulated as fans over *all* leaf corners on their boundary, so neighbouring leaves of different
//!   sizes share vertices and the mesh has no cracks (no 2:1 balancing needed);
//! - where the domain ends (a hemisphere's rim), the boundary is found by bisection between defined and undefined
//!   samples, giving a smooth edge;
//! - at the finest level, a cell whose secant slope is inconsistent with the derivatives at its ends (dual numbers)
//!   contains a jump or an asymptote and is left out, so `tan x` or `floor x` never get vertical "walls".
//!
//! Mesh lines follow constant u and constant v. The work is incremental ([`SurfaceJob::step`] takes an evaluation
//! budget) so the web build can time-slice it and native threads can cancel it between steps (D-07).

use std::collections::VecDeque;

use nablab_math::{Axis, CompileError, Dual, Expr, Interval, Tape};

use crate::fxhash::{FxHashMap as HashMap, FxHashSet as HashSet};
use crate::mesh::{Domain, EmptyReason, Step, SurfaceMesh};

/// Tuning knobs. Defaults suit a view a few hundred pixels across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceSettings {
    /// Cells per side of the initial grid.
    pub base: u32,
    /// Maximum number of halvings below the base grid.
    pub max_depth: u32,
    /// Allowed deviation from the bilinear patch, in normalised units (the box spans 2).
    pub tol: f64,
    /// Refine while the angle between corner normals exceeds this (radians).
    pub max_normal_angle: f64,
    /// Stop refining (keep coarser cells) beyond this many cells.
    pub max_cells: usize,
    /// Spacing of the mesh lines of constant u and of constant v, in parameter units (`<= 0` = none).
    pub line_spacing: [f64; 2],
}

impl Default for SurfaceSettings {
    fn default() -> Self {
        Self {
            base: 32,
            max_depth: 5,
            tol: 0.002,
            max_normal_angle: 0.35,
            max_cells: 120_000,
            line_spacing: [0.0, 0.0],
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    i: u32,
    j: u32,
    /// Sizes along u and v in lattice units (cells may be rectangular: refinement is anisotropic).
    si: u32,
    sj: u32,
    /// Halvings so far along u and v.
    di: u32,
    dj: u32,
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    /// Position in the normalised frame; NaN where undefined or infinite.
    p: [f64; 3],
    /// ∂p/∂u and ∂p/∂v in the normalised frame.
    du: [f64; 3],
    dv: [f64; 3],
}

const UNDEFINED: Sample = Sample {
    p: [f64::NAN; 3],
    du: [f64::NAN; 3],
    dv: [f64::NAN; 3],
};

impl Sample {
    fn ok(&self) -> bool {
        self.p[0].is_finite()
    }
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn mid(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|k| 0.5 * (a[k] + b[k]))
}

/// Infinite derivatives (a vertical tangent) become huge finite ones so cross products still point the right way.
fn tame(v: f64) -> f64 {
    v.clamp(-1e150, 1e150)
}

type Key = (u32, u32);

enum Phase {
    Refine,
    Triangulate,
    Lines { family: usize, index: i64 },
    Done,
}

/// An in-progress surface mesh.
pub struct SurfaceJob {
    /// x, y, z as functions of (u, v).
    tapes: [Tape; 3],
    /// Parameter rectangle.
    uv: [[f64; 2]; 2],
    domain: Domain,
    settings: SurfaceSettings,
    /// Lattice size: cell corners have even coordinates in `0..=lattice`.
    lattice: u32,
    phase: Phase,
    queue: VecDeque<Cell>,
    leaves: Vec<Cell>,
    samples: HashMap<Key, Sample>,
    evals: usize,
    cells_seen: usize,
    skipped_outside: usize,
    regs: Vec<f64>,
    dregs: Vec<Dual<2>>,
    iregs: Vec<Interval>,
    out: SurfaceMesh,
    vertex_of: HashMap<Key, u32>,
    rim_of: HashMap<(Key, Key), Option<u32>>,
}

impl SurfaceJob {
    /// `dep = expr(other two axes)` over `domain` (the independent axes span their view ranges). Fails if `expr`
    /// uses a variable other than the two independent axes (classification guarantees it doesn't).
    pub fn explicit(
        dep: Axis,
        expr: &Expr,
        domain: Domain,
        settings: SurfaceSettings,
    ) -> Result<Self, CompileError> {
        let [a, b] = dep.others();
        let comps = [Axis::X, Axis::Y, Axis::Z].map(|ax| {
            if ax == dep {
                expr.clone()
            } else {
                Expr::var(ax.name())
            }
        });
        let uv = [domain.ranges[a as usize], domain.ranges[b as usize]];
        Self::new(&comps, [a.name(), b.name()], uv, domain, settings)
    }

    /// `(x, y, z)(u, v)` for `(u, v)` in the rectangle `uv`, drawn in `domain`.
    pub fn parametric(
        comps: &[Expr; 3],
        params: [&str; 2],
        uv: [[f64; 2]; 2],
        domain: Domain,
        settings: SurfaceSettings,
    ) -> Result<Self, CompileError> {
        Self::new(comps, params, uv, domain, settings)
    }

    fn new(
        comps: &[Expr; 3],
        params: [&str; 2],
        uv: [[f64; 2]; 2],
        domain: Domain,
        settings: SurfaceSettings,
    ) -> Result<Self, CompileError> {
        let tapes = [
            Tape::compile(&comps[0], &params)?,
            Tape::compile(&comps[1], &params)?,
            Tape::compile(&comps[2], &params)?,
        ];
        let base = settings.base.max(1);
        let lattice = base * (1 << settings.max_depth.min(12)) * 2;
        let cell = lattice / base;
        let valid = uv
            .iter()
            .all(|[a, b]| a.is_finite() && b.is_finite() && a < b);
        let queue = if valid {
            (0..base)
                .flat_map(|j| {
                    (0..base).map(move |i| Cell {
                        i: i * cell,
                        j: j * cell,
                        si: cell,
                        sj: cell,
                        di: 0,
                        dj: 0,
                    })
                })
                .collect()
        } else {
            VecDeque::new()
        };
        Ok(Self {
            tapes,
            uv,
            domain,
            settings,
            lattice,
            phase: Phase::Refine,
            queue,
            leaves: Vec::new(),
            samples: HashMap::default(),
            evals: 0,
            cells_seen: 0,
            skipped_outside: 0,
            regs: Vec::new(),
            dregs: Vec::new(),
            iregs: Vec::new(),
            out: SurfaceMesh {
                domain: Some(domain),
                ..SurfaceMesh::default()
            },
            vertex_of: HashMap::default(),
            rim_of: HashMap::default(),
        })
    }

    /// Runs to completion (tests, native worker threads without cancellation).
    pub fn run(mut self) -> SurfaceMesh {
        loop {
            if let Step::Done(m) = self.step(usize::MAX) {
                return *m;
            }
        }
    }

    /// Does roughly `budget` function evaluations of work. Returns the mesh once finished.
    pub fn step(&mut self, budget: usize) -> Step {
        let stop = self.evals.saturating_add(budget.max(1));
        loop {
            if self.evals >= stop {
                return Step::Working;
            }
            match self.phase {
                Phase::Refine => match self.queue.pop_front() {
                    Some(c) => self.refine(c),
                    None => self.phase = Phase::Triangulate,
                },
                Phase::Triangulate => {
                    self.triangulate();
                    self.phase = Phase::Lines {
                        family: 0,
                        index: self.first_line(0),
                    };
                }
                Phase::Lines { family, index } => {
                    if family >= 2 {
                        self.phase = Phase::Done;
                        continue;
                    }
                    let spacing = self.settings.line_spacing[family];
                    let c = index as f64 * spacing;
                    if spacing <= 0.0 || c > self.uv[family][1] || !c.is_finite() {
                        let next = family + 1;
                        self.phase = Phase::Lines {
                            family: next,
                            index: if next < 2 { self.first_line(next) } else { 0 },
                        };
                        continue;
                    }
                    self.line(family, c);
                    self.phase = Phase::Lines {
                        family,
                        index: index + 1,
                    };
                }
                Phase::Done => {
                    self.finish();
                    return Step::Done(Box::new(std::mem::take(&mut self.out)));
                }
            }
        }
    }

    // ------------------------------------------------------------------ evaluation

    fn param(&self, axis: usize, k: f64) -> f64 {
        let [lo, hi] = self.uv[axis];
        lo + (hi - lo) * k / f64::from(self.lattice)
    }

    fn uv_of(&self, key: Key) -> (f64, f64) {
        (
            self.param(0, f64::from(key.0)),
            self.param(1, f64::from(key.1)),
        )
    }

    fn eval_at(&mut self, u: f64, v: f64) -> Sample {
        self.evals += 1;
        let mut s = UNDEFINED;
        for k in 0..3 {
            let d: Dual<2> =
                self.tapes[k].eval_with(&[Dual::var(u, 0), Dual::var(v, 1)], &mut self.dregs);
            if !d.v.is_finite() {
                return UNDEFINED;
            }
            let h = self.domain.half(k);
            s.p[k] = self.domain.normalize(k, d.v);
            s.du[k] = d.d[0] / h;
            s.dv[k] = d.d[1] / h;
        }
        s
    }

    fn sample(&mut self, key: Key) -> Sample {
        if let Some(s) = self.samples.get(&key) {
            return *s;
        }
        let (u, v) = self.uv_of(key);
        let s = self.eval_at(u, v);
        self.samples.insert(key, s);
        s
    }

    /// Whether the map is defined at (u, v) (cheap: no derivatives).
    fn defined(&mut self, u: f64, v: f64) -> bool {
        self.evals += 1;
        (0..3).all(|k| {
            let x: f64 = self.tapes[k].eval_with(&[u, v], &mut self.regs);
            x.is_finite()
        })
    }

    fn cell_intervals(&mut self, c: &Cell) -> [Interval; 3] {
        self.evals += 1;
        let (u0, v0) = self.uv_of((c.i, c.j));
        let (u1, v1) = self.uv_of((c.i + c.si, c.j + c.sj));
        let iv = [Interval::new(u0, u1), Interval::new(v0, v1)];
        [0, 1, 2].map(|k| self.tapes[k].eval_with(&iv, &mut self.iregs))
    }

    /// Unit normal (∂p/∂u × ∂p/∂v) in the normalised frame, if defined.
    fn normal(s: &Sample) -> Option<[f64; 3]> {
        if s.du.iter().chain(&s.dv).any(|v| v.is_nan()) {
            return None;
        }
        let (a, b) = (s.du.map(tame), s.dv.map(tame));
        // Scale down first so products of huge (tamed) derivatives cannot overflow.
        let m = a.iter().chain(&b).fold(0.0f64, |m, v| m.max(v.abs()));
        if m == 0.0 {
            return None;
        }
        let (a, b) = (a.map(|v| v / m), b.map(|v| v / m));
        let n = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        (len.is_finite() && len > 1e-12).then(|| n.map(|v| v / len))
    }

    // ------------------------------------------------------------------ refinement

    fn refine(&mut self, c: Cell) {
        self.cells_seen += 1;
        let max = self.settings.max_depth;
        let budget_hit = self.cells_seen + self.queue.len() + 4 >= self.settings.max_cells;
        let can_a = !budget_hit && c.di < max && c.si > 2;
        let can_b = !budget_hit && c.dj < max && c.sj > 2;

        let iv = self.cell_intervals(&c);
        if iv.iter().any(|i| i.is_empty()) {
            return;
        }
        let outside = (0..3).any(|k| {
            let [lo, hi] = self.domain.ranges[k];
            iv[k].lo > hi || iv[k].hi < lo
        });
        if outside {
            self.skipped_outside += 1;
            return;
        }

        let (hi, hj) = (c.si / 2, c.sj / 2);
        let keys = [
            (c.i, c.j),
            (c.i + c.si, c.j),
            (c.i + c.si, c.j + c.sj),
            (c.i, c.j + c.sj),
            (c.i + hi, c.j),
            (c.i + c.si, c.j + hj),
            (c.i + hi, c.j + c.sj),
            (c.i, c.j + hj),
            (c.i + hi, c.j + hj),
        ];
        let s: Vec<Sample> = keys.iter().map(|k| self.sample(*k)).collect();
        let finite = s.iter().filter(|x| x.ok()).count();
        let unbounded = iv.iter().any(|i| i.lo.is_infinite() || i.hi.is_infinite());

        let (need_a, need_b) = if finite < 9 {
            // Undefined somewhere (domain edge or a small island): look closer in both directions.
            (true, true)
        } else {
            let (a, b) = self.too_coarse(&s);
            if unbounded && !a && !b {
                (true, true)
            } else {
                (a, b)
            }
        };
        let split_a = need_a && can_a;
        let split_b = need_b && can_b;
        if budget_hit && (need_a || need_b) {
            self.out.stats.budget_hit = true;
        }

        if split_a || split_b {
            let (si, di) = if split_a {
                (hi, c.di + 1)
            } else {
                (c.si, c.di)
            };
            let (sj, dj) = if split_b {
                (hj, c.dj + 1)
            } else {
                (c.sj, c.dj)
            };
            for oi in [0, si] {
                if oi > 0 && !split_a {
                    continue;
                }
                for oj in [0, sj] {
                    if oj > 0 && !split_b {
                        continue;
                    }
                    self.queue.push_back(Cell {
                        i: c.i + oi,
                        j: c.j + oj,
                        si,
                        sj,
                        di,
                        dj,
                    });
                }
            }
            return;
        }
        if finite == 0 {
            return;
        }
        // Wanted to refine but can't (finest level or budget): a jump or asymptote must not become a wall.
        if finite == 9 && (need_a || need_b) && self.has_jump(&c, &s, &iv) {
            self.out.stats.discontinuities += 1;
            return;
        }
        self.leaves.push(c);
    }

    /// Whether the cell is too coarse along u and along v.
    /// Sample order in `s`: 0..4 corners (ccw from (i, j)), 4..8 edge midpoints (bottom, right, top, left), 8 centre.
    fn too_coarse(&self, s: &[Sample]) -> (bool, bool) {
        let tol = self.settings.tol;
        let off = |p: usize, q: usize, m: usize| dist(s[m].p, mid(s[p].p, s[q].p)) > tol;
        let mut a = off(0, 1, 4) || off(3, 2, 6);
        let mut b = off(1, 2, 5) || off(3, 0, 7);
        let cos_max = self.settings.max_normal_angle.cos();
        let n: Vec<Option<[f64; 3]>> = s[..4].iter().map(Self::normal).collect();
        let bent = |p: usize, q: usize| match (n[p], n[q]) {
            (Some(x), Some(y)) => x[0] * y[0] + x[1] * y[1] + x[2] * y[2] < cos_max,
            _ => false,
        };
        a |= bent(0, 1) || bent(3, 2);
        b |= bent(0, 3) || bent(1, 2);
        if !a && !b {
            let bilinear = mid(mid(s[0].p, s[2].p), mid(s[1].p, s[3].p));
            if dist(s[8].p, bilinear) > tol {
                return (true, true);
            }
        }
        (a, b)
    }

    /// A finest-level cell contains a jump or asymptote if, for some coordinate, the secant slope along an edge falls
    /// outside the range spanned by the end-point derivatives (impossible for a smooth function on such a small
    /// interval, up to a margin), or if an interval enclosure is unbounded while the samples spread widely.
    fn has_jump(&self, c: &Cell, s: &[Sample], iv: &[Interval; 3]) -> bool {
        let (u0, v0) = self.uv_of((c.i, c.j));
        let (u1, v1) = self.uv_of((c.i + c.si, c.j + c.sj));
        let (du, dv) = (u1 - u0, v1 - v0);
        // (p, q, along v?, step)
        let edges = [
            (0, 1, false, du),
            (3, 2, false, du),
            (0, 3, true, dv),
            (1, 2, true, dv),
        ];
        let small = 4.0 * self.settings.tol;
        for (p, q, along_v, step) in edges {
            for k in 0..3 {
                let df = s[q].p[k] - s[p].p[k];
                if df.abs() <= small {
                    continue;
                }
                let (gp, gq) = if along_v {
                    (s[p].dv[k], s[q].dv[k])
                } else {
                    (s[p].du[k], s[q].du[k])
                };
                if !gp.is_finite() || !gq.is_finite() {
                    continue;
                }
                let slope = df / step;
                let lo = gp.min(gq);
                let hi = gp.max(gq);
                let margin = 0.5 * (hi - lo) + 0.25 * gp.abs().max(gq.abs()) + small / step;
                if slope < lo - margin || slope > hi + margin {
                    return true;
                }
            }
        }
        for (k, i) in iv.iter().enumerate() {
            if i.lo.is_infinite() || i.hi.is_infinite() {
                let lo = s.iter().map(|x| x.p[k]).fold(f64::INFINITY, f64::min);
                let hi = s.iter().map(|x| x.p[k]).fold(f64::NEG_INFINITY, f64::max);
                if hi - lo > 10.0 * small {
                    return true;
                }
            }
        }
        false
    }

    // ------------------------------------------------------------------ triangulation

    fn push_vertex(&mut self, s: &Sample, uv: (f64, f64)) -> u32 {
        self.out.uv.push([uv.0, uv.1]);
        self.out
            .positions
            .push(s.p.map(|v| v.clamp(-1e6, 1e6) as f32));
        // Zero marks "no normal here" (e.g. a sphere's pole); `finish` fills it from the adjacent triangles.
        self.out
            .normals
            .push(Self::normal(s).map_or([0.0; 3], |n| n.map(|v| v as f32)));
        (self.out.positions.len() - 1) as u32
    }

    fn vertex(&mut self, key: Key) -> Option<u32> {
        if let Some(v) = self.vertex_of.get(&key) {
            return Some(*v);
        }
        let s = self.sample(key);
        if !s.ok() {
            return None;
        }
        let v = self.push_vertex(&s, self.uv_of(key));
        self.vertex_of.insert(key, v);
        Some(v)
    }

    /// Boundary point between a defined sample `p` and an undefined one `q`, found by bisection.
    fn rim(&mut self, p: Key, q: Key) -> Option<u32> {
        let key = if p < q { (p, q) } else { (q, p) };
        if let Some(v) = self.rim_of.get(&key) {
            return *v;
        }
        // Bisect from the canonical end so both neighbouring cells get the identical point.
        let (good, bad) = if self.sample(key.0).ok() {
            (key.0, key.1)
        } else {
            (key.1, key.0)
        };
        let (mut gu, mut gv) = self.uv_of(good);
        let (mut bu, mut bv) = self.uv_of(bad);
        for _ in 0..40 {
            let (mu, mv) = (0.5 * (gu + bu), 0.5 * (gv + bv));
            if self.defined(mu, mv) {
                (gu, gv) = (mu, mv);
            } else {
                (bu, bv) = (mu, mv);
            }
        }
        let s = self.eval_at(gu, gv);
        let v = s.ok().then(|| self.push_vertex(&s, (gu, gv)));
        self.rim_of.insert(key, v);
        v
    }

    fn triangulate(&mut self) {
        let corners: HashSet<Key> = self
            .leaves
            .iter()
            .flat_map(|c| {
                [
                    (c.i, c.j),
                    (c.i + c.si, c.j),
                    (c.i + c.si, c.j + c.sj),
                    (c.i, c.j + c.sj),
                ]
            })
            .collect();
        let leaves = std::mem::take(&mut self.leaves);
        self.out.stats.leaves = leaves.len();
        for c in &leaves {
            let boundary = boundary_keys(c, &corners);
            let centre = (c.i + c.si / 2, c.j + c.sj / 2);
            let all_ok = boundary
                .iter()
                .all(|k| self.samples.get(k).is_some_and(Sample::ok));
            if all_ok {
                let vs: Vec<u32> = boundary.iter().filter_map(|k| self.vertex(*k)).collect();
                if vs.len() == 4 {
                    // Split along the diagonal that better matches the centre.
                    let p = |k: Key| self.samples.get(&k).map_or([0.0; 3], |s| s.p);
                    let pc = p(centre);
                    let d02 = dist(mid(p(boundary[0]), p(boundary[2])), pc);
                    let d13 = dist(mid(p(boundary[1]), p(boundary[3])), pc);
                    if d02 <= d13 {
                        self.tri(vs[0], vs[1], vs[2]);
                        self.tri(vs[0], vs[2], vs[3]);
                    } else {
                        self.tri(vs[1], vs[2], vs[3]);
                        self.tri(vs[1], vs[3], vs[0]);
                    }
                } else if let Some(cv) = self.vertex(centre) {
                    for k in 0..vs.len() {
                        self.tri(cv, vs[k], vs[(k + 1) % vs.len()]);
                    }
                } else {
                    self.fan(&vs);
                }
                continue;
            }
            // Partly undefined: clip the boundary polygon at the domain edge.
            let mut poly = Vec::new();
            let n = boundary.len();
            for k in 0..n {
                let p = boundary[k];
                let q = boundary[(k + 1) % n];
                let pok = self.sample(p).ok();
                let qok = self.sample(q).ok();
                if pok && let Some(v) = self.vertex(p) {
                    poly.push(v);
                }
                if pok != qok
                    && let Some(v) = self.rim(p, q)
                {
                    poly.push(v);
                }
            }
            self.fan(&poly);
        }
    }

    fn fan(&mut self, vs: &[u32]) {
        for k in 1..vs.len().saturating_sub(1) {
            self.tri(vs[0], vs[k], vs[k + 1]);
        }
    }

    fn tri(&mut self, a: u32, b: u32, c: u32) {
        if a != b && b != c && a != c {
            self.out.indices.extend_from_slice(&[a, b, c]);
        }
    }

    // ------------------------------------------------------------------ mesh lines

    fn first_line(&self, family: usize) -> i64 {
        let spacing = self
            .settings
            .line_spacing
            .get(family)
            .copied()
            .unwrap_or(0.0);
        if spacing <= 0.0 {
            return 0;
        }
        (self.uv[family][0] / spacing).ceil() as i64
    }

    /// Samples the curve `param(family) = c` across the other parameter and emits segments, breaking at undefined
    /// points and jumps.
    fn line(&mut self, family: usize, c: f64) {
        let [t0, t1] = self.uv[1 - family];
        let n = (self.settings.base * 2) as usize;
        let mut prev: Option<(f64, Sample)> = None;
        for m in 0..=n {
            let t = t0 + (t1 - t0) * m as f64 / n as f64;
            let (u, v) = Self::point(family, c, t);
            let s = self.eval_at(u, v);
            if let Some((tp, sp)) = prev {
                self.line_segment(family, c, (tp, sp), (t, s), 0);
            }
            prev = Some((t, s));
        }
    }

    fn point(family: usize, c: f64, t: f64) -> (f64, f64) {
        if family == 0 { (c, t) } else { (t, c) }
    }

    fn line_segment(
        &mut self,
        family: usize,
        c: f64,
        p: (f64, Sample),
        q: (f64, Sample),
        depth: u32,
    ) {
        let (tp, sp) = p;
        let (tq, sq) = q;
        let max_depth = self.settings.max_depth + 2;
        if !sp.ok() && !sq.ok() {
            return;
        }
        if sp.ok() != sq.ok() {
            if depth >= max_depth {
                // Close the line at the domain edge.
                let (mut good, mut bad) = if sp.ok() { (tp, tq) } else { (tq, tp) };
                for _ in 0..40 {
                    let m = 0.5 * (good + bad);
                    let (u, v) = Self::point(family, c, m);
                    if self.defined(u, v) {
                        good = m;
                    } else {
                        bad = m;
                    }
                }
                let (u, v) = Self::point(family, c, good);
                let se = self.eval_at(u, v);
                if se.ok() {
                    let sg = if sp.ok() { sp } else { sq };
                    self.emit(sg.p, se.p);
                }
                return;
            }
        } else {
            // Both defined: accept if straight enough.
            let tm = 0.5 * (tp + tq);
            let (u, v) = Self::point(family, c, tm);
            let sm = self.eval_at(u, v);
            if sm.ok() && dist(sm.p, mid(sp.p, sq.p)) <= 0.5 * self.settings.tol {
                let beyond_same_face = (0..3).any(|k| {
                    (sp.p[k] > 1.0 && sq.p[k] > 1.0) || (sp.p[k] < -1.0 && sq.p[k] < -1.0)
                });
                if !beyond_same_face {
                    self.emit(sp.p, sq.p);
                }
                return;
            }
            if depth >= max_depth {
                // Still not straight at the finest level: a jump if a slope disagrees with the derivatives.
                let small = 4.0 * self.settings.tol;
                let jump = (0..3).any(|k| {
                    let df = sq.p[k] - sp.p[k];
                    let (gp, gq) = if family == 0 {
                        (sp.dv[k], sq.dv[k])
                    } else {
                        (sp.du[k], sq.du[k])
                    };
                    if df.abs() <= small || !gp.is_finite() || !gq.is_finite() {
                        return false;
                    }
                    let slope = df / (tq - tp);
                    let lo = gp.min(gq);
                    let hi = gp.max(gq);
                    let margin = 0.5 * (hi - lo) + 0.25 * gp.abs().max(gq.abs());
                    slope < lo - margin || slope > hi + margin
                });
                if !jump {
                    self.emit(sp.p, sq.p);
                }
                return;
            }
        }
        let tm = 0.5 * (tp + tq);
        let (u, v) = Self::point(family, c, tm);
        let sm = self.eval_at(u, v);
        self.line_segment(family, c, p, (tm, sm), depth + 1);
        self.line_segment(family, c, (tm, sm), q, depth + 1);
    }

    /// Emits a mesh-line segment clipped to slightly beyond the box (lines that shoot far outside the box would
    /// pass behind the camera and break the screen-space line expansion).
    fn emit(&mut self, p: [f64; 3], q: [f64; 3]) {
        if let Some(seg) = clip_segment(p, q, 1.02) {
            self.out.lines.push(seg);
        }
    }

    fn finish(&mut self) {
        self.out.stats.evaluations = self.evals;
        if self.out.indices.is_empty() {
            self.out.empty = Some(
                if self.skipped_outside > 0 && self.out.stats.discontinuities == 0 {
                    EmptyReason::OutsideView
                } else {
                    EmptyReason::NoRealValues
                },
            );
        }
        fill_missing_normals(&mut self.out);
        self.samples = HashMap::default();
        self.vertex_of = HashMap::default();
        self.rim_of = HashMap::default();
    }
}

/// Clips the segment `p q` (normalised frame) to the cube `[-limit, limit]³`.
pub(crate) fn clip_segment(p: [f64; 3], q: [f64; 3], limit: f64) -> Option<[[f32; 3]; 2]> {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for k in 0..3 {
        let d = q[k] - p[k];
        for (bound, sign) in [(limit, 1.0), (-limit, -1.0)] {
            // Keep sign * (p + t d) <= sign * bound.
            let (a, b) = (sign * p[k] - sign * bound, sign * d);
            if b.abs() < 1e-300 {
                if a > 0.0 {
                    return None;
                }
                continue;
            }
            let t = -a / b;
            if b > 0.0 {
                t1 = t1.min(t);
            } else {
                t0 = t0.max(t);
            }
        }
    }
    if t0 >= t1 {
        return None;
    }
    let at = |t: f64| [0, 1, 2].map(|k| (p[k] + (q[k] - p[k]) * t) as f32);
    Some([at(t0), at(t1)])
}

/// Vertices without a normal (marked zero) get the average of their triangles' normals.
fn fill_missing_normals(m: &mut SurfaceMesh) {
    let missing: Vec<bool> = m.normals.iter().map(|n| *n == [0.0; 3]).collect();
    if !missing.contains(&true) {
        return;
    }
    let mut acc = vec![[0.0f64; 3]; m.positions.len()];
    for t in m.indices.as_chunks::<3>().0 {
        let p = t.map(|i| m.positions[i as usize].map(f64::from));
        let (a, b) = (
            [0, 1, 2].map(|k| p[1][k] - p[0][k]),
            [0, 1, 2].map(|k| p[2][k] - p[0][k]),
        );
        let n = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        for &i in t {
            if missing[i as usize] {
                for k in 0..3 {
                    acc[i as usize][k] += n[k];
                }
            }
        }
    }
    let mut still = vec![false; m.positions.len()];
    for (i, n) in acc.iter().enumerate() {
        if missing[i] {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if len > 0.0 {
                m.normals[i] = n.map(|v| (v / len) as f32);
            } else {
                still[i] = true;
            }
        }
    }
    if !still.contains(&true) {
        return;
    }
    // Only degenerate triangles around it (a pole where many vertices coincide): average the neighbours' normals.
    let mut acc = vec![[0.0f64; 3]; m.positions.len()];
    for t in m.indices.as_chunks::<3>().0 {
        for &i in t {
            if still[i as usize] {
                for &j in t {
                    if !still[j as usize] {
                        for k in 0..3 {
                            acc[i as usize][k] += f64::from(m.normals[j as usize][k]);
                        }
                    }
                }
            }
        }
    }
    for (i, n) in acc.iter().enumerate() {
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if still[i] && len > 0.0 {
            m.normals[i] = n.map(|v| (v / len) as f32);
        }
    }
}

/// Leaf boundary keys in counter-clockwise order, including other leaves' corners lying on its edges.
fn boundary_keys(c: &Cell, corners: &HashSet<Key>) -> Vec<Key> {
    let (i0, j0, si, sj) = (c.i, c.j, c.si, c.sj);
    let mut out = Vec::with_capacity(8);
    let mut edge = |start: Key, along: (i64, i64), len: u32| {
        out.push(start);
        for d in (2..len).step_by(2) {
            let k = (
                (i64::from(start.0) + along.0 * i64::from(d)) as u32,
                (i64::from(start.1) + along.1 * i64::from(d)) as u32,
            );
            if corners.contains(&k) {
                out.push(k);
            }
        }
    };
    edge((i0, j0), (1, 0), si); // bottom
    edge((i0 + si, j0), (0, 1), sj); // right
    edge((i0 + si, j0 + sj), (-1, 0), si); // top
    edge((i0, j0 + sj), (0, -1), sj); // left
    out
}

/// Convenience: mesh `dep = expr` over `domain` in one go.
pub fn mesh_explicit(
    dep: Axis,
    expr: &Expr,
    domain: Domain,
    settings: SurfaceSettings,
) -> Result<SurfaceMesh, CompileError> {
    Ok(SurfaceJob::explicit(dep, expr, domain, settings)?.run())
}

/// Convenience: mesh a parametric surface in one go.
pub fn mesh_parametric(
    comps: &[Expr; 3],
    params: [&str; 2],
    uv: [[f64; 2]; 2],
    domain: Domain,
    settings: SurfaceSettings,
) -> Result<SurfaceMesh, CompileError> {
    Ok(SurfaceJob::parametric(comps, params, uv, domain, settings)?.run())
}
