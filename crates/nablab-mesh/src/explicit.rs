//! Explicit surfaces `d = f(a, b)` (REQ: IN-3, IN-8, UI-8; overview §6.2).
//!
//! Adaptive quadtree over the (a, b) rectangle of the view:
//! - a cell is skipped when interval arithmetic proves `f` undefined there or entirely outside the visible range of
//!   the dependent axis;
//! - otherwise it is refined while the surface deviates from the bilinear patch by more than a tolerance (in
//!   normalised, i.e. screen-proportional, units), while corner normals disagree, or while the cell straddles the
//!   edge of the function's domain;
//! - leaves are triangulated as fans over *all* leaf corners on their boundary, so neighbouring leaves of different
//!   sizes share vertices and the mesh has no cracks (no 2:1 balancing needed);
//! - where the domain ends (a hemisphere's rim), the boundary is found by bisection between defined and undefined
//!   samples, giving a smooth edge;
//! - at the finest level, a cell whose secant slope is inconsistent with the derivatives at its ends (dual numbers)
//!   contains a jump or an asymptote and is left out, so `tan x` or `floor x` never get vertical "walls".
//!
//! The work is incremental ([`ExplicitJob::step`] takes an evaluation budget) so the web build can time-slice it and
//! native threads can cancel it between steps (D-07).

use std::collections::{HashMap, HashSet};

use nablab_math::{Axis, CompileError, Dual, Expr, Interval, Tape};

use crate::mesh::{Domain, EmptyReason, SurfaceMesh};

/// Tuning knobs. Defaults suit a view a few hundred pixels across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExplicitSettings {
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
    /// Spacing of the mesh lines along the two independent axes, in world units (`<= 0` = none).
    pub line_spacing: [f64; 2],
}

impl Default for ExplicitSettings {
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

/// Progress of a step.
#[derive(Debug)]
pub enum Step {
    Working,
    Done(Box<SurfaceMesh>),
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    i: u32,
    j: u32,
    /// Sizes along a and b in lattice units (cells may be rectangular: refinement is anisotropic).
    si: u32,
    sj: u32,
    /// Halvings so far along a and b.
    di: u32,
    dj: u32,
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    /// NaN where undefined or infinite.
    f: f64,
    /// ∂f/∂a, ∂f/∂b.
    g: [f64; 2],
}

impl Sample {
    fn ok(&self) -> bool {
        self.f.is_finite()
    }
}

type Key = (u32, u32);

enum Phase {
    Refine,
    Triangulate,
    Lines { family: usize, index: i64 },
    Done,
}

/// An in-progress explicit-surface mesh.
pub struct ExplicitJob {
    tape: Tape,
    domain: Domain,
    settings: ExplicitSettings,
    /// World axis indices of a, b and the dependent axis.
    ia: usize,
    ib: usize,
    id: usize,
    /// Lattice size: cell corners have even coordinates in `0..=lattice`.
    lattice: u32,
    phase: Phase,
    stack: Vec<Cell>,
    leaves: Vec<Cell>,
    samples: HashMap<Key, Sample>,
    evals: usize,
    cells_seen: usize,
    skipped_undefined: usize,
    skipped_outside: usize,
    regs: Vec<f64>,
    dregs: Vec<Dual<2>>,
    iregs: Vec<Interval>,
    out: SurfaceMesh,
    vertex_of: HashMap<Key, u32>,
    rim_of: HashMap<(Key, Key), Option<u32>>,
}

impl ExplicitJob {
    /// `dep = expr(other two axes)` over `domain`. Fails if `expr` uses a variable other than the two independent
    /// axes (classification guarantees it doesn't).
    pub fn new(
        dep: Axis,
        expr: &Expr,
        domain: Domain,
        settings: ExplicitSettings,
    ) -> Result<Self, CompileError> {
        let [a, b] = dep.others();
        let tape = Tape::compile(expr, &[a.name(), b.name()])?;
        let idx = |ax: Axis| match ax {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        };
        let base = settings.base.max(1);
        let lattice = base * (1 << settings.max_depth.min(12)) * 2;
        let cell = lattice / base;
        let stack = (0..base)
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
            .collect();
        Ok(Self {
            tape,
            domain,
            settings,
            ia: idx(a),
            ib: idx(b),
            id: idx(dep),
            lattice,
            phase: Phase::Refine,
            stack,
            leaves: Vec::new(),
            samples: HashMap::new(),
            evals: 0,
            cells_seen: 0,
            skipped_undefined: 0,
            skipped_outside: 0,
            regs: Vec::new(),
            dregs: Vec::new(),
            iregs: Vec::new(),
            out: SurfaceMesh {
                domain: Some(domain),
                ..SurfaceMesh::default()
            },
            vertex_of: HashMap::new(),
            rim_of: HashMap::new(),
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
                Phase::Refine => match self.stack.pop() {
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
                    let axis = if family == 0 { self.ia } else { self.ib };
                    let c = index as f64 * spacing;
                    if spacing <= 0.0 || c > self.domain.ranges[axis][1] || !c.is_finite() {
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

    fn coord(&self, axis_lo: f64, axis_hi: f64, k: f64) -> f64 {
        axis_lo + (axis_hi - axis_lo) * k / f64::from(self.lattice)
    }

    fn ab(&self, key: Key) -> (f64, f64) {
        let [a0, a1] = self.domain.ranges[self.ia];
        let [b0, b1] = self.domain.ranges[self.ib];
        (
            self.coord(a0, a1, f64::from(key.0)),
            self.coord(b0, b1, f64::from(key.1)),
        )
    }

    fn eval_at(&mut self, a: f64, b: f64) -> Sample {
        self.evals += 1;
        let d: Dual<2> = self
            .tape
            .eval_with(&[Dual::var(a, 0), Dual::var(b, 1)], &mut self.dregs);
        if d.v.is_finite() {
            Sample { f: d.v, g: d.d }
        } else {
            Sample {
                f: f64::NAN,
                g: [f64::NAN; 2],
            }
        }
    }

    fn sample(&mut self, key: Key) -> Sample {
        if let Some(s) = self.samples.get(&key) {
            return *s;
        }
        let (a, b) = self.ab(key);
        let s = self.eval_at(a, b);
        self.samples.insert(key, s);
        s
    }

    fn eval_f(&mut self, a: f64, b: f64) -> f64 {
        self.evals += 1;
        let v: f64 = self.tape.eval_with(&[a, b], &mut self.regs);
        if v.is_finite() { v } else { f64::NAN }
    }

    fn cell_interval(&mut self, c: &Cell) -> Interval {
        self.evals += 1;
        let (a0, b0) = self.ab((c.i, c.j));
        let (a1, b1) = self.ab((c.i + c.si, c.j + c.sj));
        self.tape.eval_with(
            &[Interval::new(a0, a1), Interval::new(b0, b1)],
            &mut self.iregs,
        )
    }

    /// Unit normal in the normalised frame, in (a, b, d) order.
    fn normal_abd(&self, s: &Sample) -> [f64; 3] {
        let ha = self.domain.half(self.ia);
        let hb = self.domain.half(self.ib);
        let hd = self.domain.half(self.id);
        let n = [-s.g[0] * ha / hd, -s.g[1] * hb / hd, 1.0];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len.is_finite() && len > 0.0 {
            n.map(|v| v / len)
        } else {
            // Vertical (infinite slope, e.g. a hemisphere's rim): point away from the cell along the gradient.
            let g = [-s.g[0].signum(), -s.g[1].signum(), 0.0];
            let l = (g[0] * g[0] + g[1] * g[1]).sqrt();
            if l > 0.0 {
                g.map(|v| v / l)
            } else {
                [0.0, 0.0, 1.0]
            }
        }
    }

    // ------------------------------------------------------------------ refinement

    fn refine(&mut self, c: Cell) {
        self.cells_seen += 1;
        let max = self.settings.max_depth;
        let budget_hit = self.cells_seen + self.stack.len() >= self.settings.max_cells;
        let can_a = !budget_hit && c.di < max && c.si > 2;
        let can_b = !budget_hit && c.dj < max && c.sj > 2;

        let iv = self.cell_interval(&c);
        if iv.is_empty() {
            self.skipped_undefined += 1;
            return;
        }
        let [d0, d1] = self.domain.ranges[self.id];
        if iv.lo > d1 || iv.hi < d0 {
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
        let unbounded = iv.lo.is_infinite() || iv.hi.is_infinite();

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
                    self.stack.push(Cell {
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
            self.skipped_undefined += 1;
            return;
        }
        // Wanted to refine but can't (finest level or budget): a jump or asymptote must not become a wall.
        if finite == 9 && (need_a || need_b) && self.has_jump(&c, &s, iv) {
            self.out.stats.discontinuities += 1;
            return;
        }
        self.leaves.push(c);
    }

    /// Whether the cell is too coarse along a and along b.
    /// Sample order in `s`: 0..4 corners (ccw from (i, j)), 4..8 edge midpoints (bottom, right, top, left), 8 centre.
    fn too_coarse(&self, s: &[Sample]) -> (bool, bool) {
        let hd = self.domain.half(self.id);
        let tol = self.settings.tol * hd;
        let off = |p: usize, q: usize, m: usize| (s[m].f - 0.5 * (s[p].f + s[q].f)).abs() > tol;
        let mut a = off(0, 1, 4) || off(3, 2, 6);
        let mut b = off(1, 2, 5) || off(3, 0, 7);
        let cos_max = self.settings.max_normal_angle.cos();
        let n: Vec<[f64; 3]> = s[..4].iter().map(|x| self.normal_abd(x)).collect();
        let bent = |p: usize, q: usize| {
            n[p][0] * n[q][0] + n[p][1] * n[q][1] + n[p][2] * n[q][2] < cos_max
        };
        a |= bent(0, 1) || bent(3, 2);
        b |= bent(0, 3) || bent(1, 2);
        if !a && !b {
            let bilinear = 0.25 * (s[0].f + s[1].f + s[2].f + s[3].f);
            if (s[8].f - bilinear).abs() > tol {
                return (true, true);
            }
        }
        (a, b)
    }

    /// A finest-level cell contains a jump or asymptote if the secant slope along an edge falls outside the range
    /// spanned by the end-point derivatives (impossible for a smooth function on such a small interval up to a
    /// margin), or if the interval enclosure is unbounded while the samples are not.
    fn has_jump(&self, c: &Cell, s: &[Sample], iv: Interval) -> bool {
        let hd = self.domain.half(self.id);
        let (a0, b0) = self.ab((c.i, c.j));
        let (a1, b1) = self.ab((c.i + c.si, c.j + c.sj));
        let (da, db) = (a1 - a0, b1 - b0);
        // (p, q, axis, step)
        let edges = [(0, 1, 0, da), (3, 2, 0, da), (0, 3, 1, db), (1, 2, 1, db)];
        let small = 4.0 * self.settings.tol * hd;
        for (p, q, k, step) in edges {
            let df = s[q].f - s[p].f;
            if df.abs() <= small {
                continue;
            }
            let (gp, gq) = (s[p].g[k], s[q].g[k]);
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
        if iv.lo.is_infinite() || iv.hi.is_infinite() {
            let lo = s.iter().map(|x| x.f).fold(f64::INFINITY, f64::min);
            let hi = s.iter().map(|x| x.f).fold(f64::NEG_INFINITY, f64::max);
            return hi - lo > 10.0 * small;
        }
        false
    }

    // ------------------------------------------------------------------ triangulation

    fn push_vertex(&mut self, a: f64, b: f64, s: &Sample) -> u32 {
        let mut p = [0.0f32; 3];
        p[self.ia] = self.domain.normalize(self.ia, a) as f32;
        p[self.ib] = self.domain.normalize(self.ib, b) as f32;
        p[self.id] = self.domain.normalize(self.id, s.f).clamp(-1e6, 1e6) as f32;
        let nabd = self.normal_abd(s);
        let mut n = [0.0f32; 3];
        n[self.ia] = nabd[0] as f32;
        n[self.ib] = nabd[1] as f32;
        n[self.id] = nabd[2] as f32;
        self.out.positions.push(p);
        self.out.normals.push(n);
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
        let (a, b) = self.ab(key);
        let v = self.push_vertex(a, b, &s);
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
        let (mut ga, mut gb) = self.ab(good);
        let (mut ba, mut bb) = self.ab(bad);
        for _ in 0..40 {
            let (ma, mb) = (0.5 * (ga + ba), 0.5 * (gb + bb));
            if self.eval_f(ma, mb).is_finite() {
                (ga, gb) = (ma, mb);
            } else {
                (ba, bb) = (ma, mb);
            }
        }
        let s = self.eval_at(ga, gb);
        let v = s.ok().then(|| self.push_vertex(ga, gb, &s));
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
                    // Split along the diagonal that better matches the centre value.
                    let f = |k: Key| self.samples.get(&k).map_or(0.0, |s| s.f);
                    let fc = f(centre);
                    let d02 = (0.5 * (f(boundary[0]) + f(boundary[2])) - fc).abs();
                    let d13 = (0.5 * (f(boundary[1]) + f(boundary[3])) - fc).abs();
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
        let axis = if family == 0 { self.ia } else { self.ib };
        (self.domain.ranges[axis][0] / spacing).ceil() as i64
    }

    /// Samples the curve `axis(family) = c` across the other independent axis and emits segments, breaking at
    /// undefined points and jumps.
    fn line(&mut self, family: usize, c: f64) {
        let (other, k) = if family == 0 {
            (self.ib, 1)
        } else {
            (self.ia, 0)
        };
        let [t0, t1] = self.domain.ranges[other];
        let point = |t: f64| if family == 0 { (c, t) } else { (t, c) };
        let n = (self.settings.base * 2) as usize;
        let mut prev: Option<(f64, Sample)> = None;
        for m in 0..=n {
            let t = t0 + (t1 - t0) * m as f64 / n as f64;
            let (a, b) = point(t);
            let s = self.eval_at(a, b);
            if let Some((tp, sp)) = prev {
                self.line_segment(family, c, k, (tp, sp), (t, s), 0);
            }
            prev = Some((t, s));
        }
    }

    fn line_segment(
        &mut self,
        family: usize,
        c: f64,
        k: usize,
        p: (f64, Sample),
        q: (f64, Sample),
        depth: u32,
    ) {
        let hd = self.domain.half(self.id);
        let point = |t: f64| if family == 0 { (c, t) } else { (t, c) };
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
                    let mid = 0.5 * (good + bad);
                    let (a, b) = point(mid);
                    if self.eval_f(a, b).is_finite() {
                        good = mid;
                    } else {
                        bad = mid;
                    }
                }
                let (a, b) = point(good);
                let se = self.eval_at(a, b);
                if se.ok() {
                    let (tg, sg) = if sp.ok() { (tp, sp) } else { (tq, sq) };
                    self.emit(family, c, (tg, sg.f), (good, se.f));
                }
                return;
            }
        } else {
            // Both defined: accept if straight enough.
            let tm = 0.5 * (tp + tq);
            let (a, b) = point(tm);
            let sm = self.eval_at(a, b);
            let err = (sm.f - 0.5 * (sp.f + sq.f)).abs();
            if sm.ok() && err <= 0.5 * self.settings.tol * hd {
                if !(sp.f > self.domain.ranges[self.id][1] && sq.f > self.domain.ranges[self.id][1])
                    && !(sp.f < self.domain.ranges[self.id][0]
                        && sq.f < self.domain.ranges[self.id][0])
                {
                    self.emit(family, c, (tp, sp.f), (tq, sq.f));
                }
                return;
            }
            if depth >= max_depth {
                // Still not straight at the finest level: a jump if the slope disagrees with the derivatives.
                let slope = (sq.f - sp.f) / (tq - tp);
                let (gp, gq) = (sp.g[k], sq.g[k]);
                let lo = gp.min(gq);
                let hi = gp.max(gq);
                let margin = 0.5 * (hi - lo) + 0.25 * gp.abs().max(gq.abs());
                let jump = gp.is_finite()
                    && gq.is_finite()
                    && (slope < lo - margin || slope > hi + margin);
                if !jump {
                    self.emit(family, c, (tp, sp.f), (tq, sq.f));
                }
                return;
            }
        }
        let tm = 0.5 * (tp + tq);
        let (a, b) = point(tm);
        let sm = self.eval_at(a, b);
        self.line_segment(family, c, k, p, (tm, sm), depth + 1);
        self.line_segment(family, c, k, (tm, sm), q, depth + 1);
    }

    /// Emits a mesh-line segment, clipped to slightly beyond the visible range of the dependent axis (lines that
    /// shoot far outside the box would pass behind the camera and break the screen-space line expansion).
    fn emit(&mut self, family: usize, c: f64, p: (f64, f64), q: (f64, f64)) {
        const LIMIT: f64 = 1.02;
        let dp = self.domain.normalize(self.id, p.1);
        let dq = self.domain.normalize(self.id, q.1);
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (bound, sign) in [(LIMIT, 1.0), (-LIMIT, -1.0)] {
            // Keep sign * d(t) <= sign * bound, with d(t) = dp + t (dq - dp).
            let (a, b) = (sign * dp - sign * bound, sign * (dq - dp));
            if b.abs() < 1e-300 {
                if a > 0.0 {
                    return;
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
        if t0 >= t1 {
            return;
        }
        let at = |t: f64| {
            let tt = p.0 + (q.0 - p.0) * t;
            let d = dp + (dq - dp) * t;
            let (a, b) = if family == 0 { (c, tt) } else { (tt, c) };
            let mut v = [0.0f32; 3];
            v[self.ia] = self.domain.normalize(self.ia, a) as f32;
            v[self.ib] = self.domain.normalize(self.ib, b) as f32;
            v[self.id] = d as f32;
            v
        };
        self.out.lines.push([at(t0), at(t1)]);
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
        self.samples = HashMap::new();
        self.vertex_of = HashMap::new();
        self.rim_of = HashMap::new();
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
    settings: ExplicitSettings,
) -> Result<SurfaceMesh, CompileError> {
    Ok(ExplicitJob::new(dep, expr, domain, settings)?.run())
}
