//! Implicit surfaces `F(x, y, z) = 0` (REQ: IN-3, IN-4, IN-5, IN-8, UI-8; D-06 stage 1; overview §6.3, Appendix B).
//!
//! 1. **Interval octree.** The view box is split into an 8³ grid of cells; a cell is discarded when interval
//!    arithmetic proves `F ≠ 0` (or `F` undefined) everywhere in it, otherwise it is split. Every surviving cell is
//!    split down to `min_depth`, then further while the gradients at its corners disagree (curvature) or the
//!    surface enters it without crossing its edges, up to `max_depth`.
//! 2. **Minimal edges.** An edge of a leaf is *minimal* when none of the four leaves around it is smaller. Each minimal
//!    edge whose end points have opposite signs is crossed by the surface; the crossing is found by bisection, and
//!    rejected when `F` does not shrink towards it (a pole or a jump such as `1/x = y` or `floor`, not a root).
//! 3. **Surface nets.** Each leaf touched by crossings gets one vertex: the mean of its crossings, then Newton-snapped
//!    onto `F = 0` along `∇F` (kept inside the leaf). Normals are the exact `∇F` (dual numbers).
//! 4. **Connect.** Every crossed minimal edge becomes a quad (or a triangle at a size change) joining the vertices of
//!    the leaves around it. Leaves of different sizes connect without cracks.
//! 5. **Mesh lines.** Contours of constant x, y and z at the given spacing, cut from the triangles.
//!
//! The whole-space interval test (`F` over ℝ³) proves impossible equations such as `x² + y² + z² = −1` are never true.
//! The work is incremental ([`ImplicitJob::step`]) like the explicit mesher (D-07).

use std::collections::VecDeque;

use crate::fxhash::{FxHashMap as HashMap, FxHashSet as HashSet};

use nablab_math::{CompileError, Dual, Expr, Interval, Tape};

use crate::mesh::{Domain, EmptyReason, Step, SurfaceMesh};

/// Tuning knobs. Defaults suit a view a few hundred pixels across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImplicitSettings {
    /// Cells per side of the initial grid.
    pub base: u32,
    /// Every cell that may contain the surface is split at least this many times.
    pub min_depth: u32,
    /// Maximum number of halvings below the base grid.
    pub max_depth: u32,
    /// Refine while the angle between corner gradients exceeds this (radians).
    pub max_normal_angle: f64,
    /// Stop refining (keep coarser cells) beyond this many cells.
    pub max_cells: usize,
    /// Spacing of the x, y and z contour lines in world units (`<= 0` = none).
    pub line_spacing: [f64; 3],
}

impl Default for ImplicitSettings {
    fn default() -> Self {
        Self {
            base: 8,
            min_depth: 3,
            max_depth: 5,
            max_normal_angle: 0.5,
            max_cells: 400_000,
            line_spacing: [0.0; 3],
        }
    }
}

type P3 = [u32; 3];

/// Padding of the meshed box beyond the view box, as a fraction of each range.
pub const PAD: f64 = 1.0 / 64.0;

#[derive(Clone, Copy, Debug)]
struct Cell {
    /// Lowest corner in lattice units.
    o: P3,
    depth: u32,
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    /// NaN where undefined or infinite.
    f: f64,
    g: [f64; 3],
}

#[derive(Default, Clone, Copy)]
struct Acc {
    sum: [f64; 3],
    n: u32,
}

enum Phase {
    Refine,
    Edges { leaf: usize },
    Vertices { leaf: usize },
    Lines { family: usize, tri: usize },
    Done,
}

/// An in-progress implicit-surface mesh.
pub struct ImplicitJob {
    tape: Tape,
    /// The view box: output positions are normalised to it.
    domain: Domain,
    /// The box actually meshed: the view box padded by [`PAD`] of each range, so the surface reaches the box faces
    /// and is clipped there exactly by the renderer (surface-net vertices otherwise stop half a cell short).
    grid: Domain,
    settings: ImplicitSettings,
    /// Lattice points per axis (cell corners have even coordinates in `0..=lattice`).
    lattice: u32,
    phase: Phase,
    /// Cells to examine, breadth first, so a budget cut leaves the mesh evenly coarse rather than fine in one
    /// corner and coarse elsewhere.
    stack: VecDeque<Cell>,
    leaves: Vec<Cell>,
    leaf_at: HashMap<(P3, u32), u32>,
    samples: HashMap<P3, Sample>,
    evals: usize,
    cells_seen: usize,
    survived: usize,
    pruned_undefined: usize,
    never: bool,
    seen_edges: HashSet<(P3, u8, u32)>,
    acc: Vec<Acc>,
    quads: Vec<[u32; 4]>,
    vertex_of: Vec<u32>,
    world: Vec<[f64; 3]>,
    regs: Vec<f64>,
    dregs: Vec<Dual<3>>,
    iregs: Vec<Interval>,
    out: SurfaceMesh,
}

impl ImplicitJob {
    /// Zero set of `f(x, y, z)` over `domain`. Fails if `f` uses other variables (classification guarantees not).
    pub fn new(f: &Expr, domain: Domain, settings: ImplicitSettings) -> Result<Self, CompileError> {
        let tape = Tape::compile(f, &["x", "y", "z"])?;
        let base = settings.base.max(1);
        let max_depth = settings.max_depth.min(10);
        let settings = ImplicitSettings {
            base,
            max_depth,
            min_depth: settings.min_depth.min(max_depth),
            ..settings
        };
        let lattice = base * (1 << max_depth) * 2;
        let mut iregs = Vec::new();
        let whole = tape.eval_with(&[Interval::ENTIRE; 3], &mut iregs);
        let never = whole.is_empty() || !whole.contains_zero();
        let size = lattice / base;
        let mut stack = VecDeque::new();
        if !never {
            for k in 0..base {
                for j in 0..base {
                    for i in 0..base {
                        stack.push_back(Cell {
                            o: [i * size, j * size, k * size],
                            depth: 0,
                        });
                    }
                }
            }
        }
        Ok(Self {
            tape,
            domain,
            grid: Domain::new(domain.ranges.map(|[lo, hi]| {
                let pad = PAD * (hi - lo);
                [lo - pad, hi + pad]
            })),
            settings,
            lattice,
            phase: Phase::Refine,
            stack,
            leaves: Vec::new(),
            leaf_at: HashMap::default(),
            samples: HashMap::default(),
            evals: 0,
            cells_seen: 0,
            survived: 0,
            pruned_undefined: 0,
            never,
            seen_edges: HashSet::default(),
            acc: Vec::new(),
            quads: Vec::new(),
            vertex_of: Vec::new(),
            world: Vec::new(),
            regs: Vec::new(),
            dregs: Vec::new(),
            iregs,
            out: SurfaceMesh {
                domain: Some(domain),
                ..SurfaceMesh::default()
            },
        })
    }

    /// Runs to completion.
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
                Phase::Refine => match self.stack.pop_front() {
                    Some(c) => self.refine(c),
                    None => {
                        self.acc = vec![Acc::default(); self.leaves.len()];
                        self.phase = Phase::Edges { leaf: 0 };
                    }
                },
                Phase::Edges { leaf } => {
                    if leaf >= self.leaves.len() {
                        self.seen_edges = HashSet::default();
                        self.vertex_of = vec![u32::MAX; self.leaves.len()];
                        self.phase = Phase::Vertices { leaf: 0 };
                    } else {
                        self.leaf_edges(leaf);
                        self.phase = Phase::Edges { leaf: leaf + 1 };
                    }
                }
                Phase::Vertices { leaf } => {
                    if leaf >= self.leaves.len() {
                        self.triangles();
                        self.phase = Phase::Lines { family: 0, tri: 0 };
                    } else {
                        let end = (leaf + 256).min(self.leaves.len());
                        for i in leaf..end {
                            self.vertex(i);
                        }
                        self.evals += 1;
                        self.phase = Phase::Vertices { leaf: end };
                    }
                }
                Phase::Lines { family, tri } => {
                    let tris = self.out.indices.len() / 3;
                    let spacing = self.settings.line_spacing.get(family).copied();
                    match spacing {
                        None => self.phase = Phase::Done,
                        Some(s) if s <= 0.0 || !s.is_finite() || tri >= tris => {
                            self.phase = Phase::Lines {
                                family: family + 1,
                                tri: 0,
                            }
                        }
                        Some(s) => {
                            let end = (tri + 2048).min(tris);
                            for t in tri..end {
                                self.contour(family, s, t);
                            }
                            // Cheap geometry: count it as a little work so steps stay short.
                            self.evals += (end - tri) / 8 + 1;
                            self.phase = Phase::Lines { family, tri: end };
                        }
                    }
                }
                Phase::Done => {
                    self.finish();
                    return Step::Done(Box::new(std::mem::take(&mut self.out)));
                }
            }
        }
    }

    // ------------------------------------------------------------------ evaluation

    fn size(&self, depth: u32) -> u32 {
        (self.lattice / self.settings.base) >> depth
    }

    fn world(&self, p: P3) -> [f64; 3] {
        let l = f64::from(self.lattice);
        [0, 1, 2].map(|k| {
            let [lo, hi] = self.grid.ranges[k];
            lo + (hi - lo) * f64::from(p[k]) / l
        })
    }

    fn eval_f(&mut self, p: [f64; 3]) -> f64 {
        self.evals += 1;
        let v: f64 = self.tape.eval_with(&p, &mut self.regs);
        if v.is_finite() { v } else { f64::NAN }
    }

    fn eval_d(&mut self, p: [f64; 3]) -> Sample {
        self.evals += 1;
        let d: Dual<3> = self.tape.eval_with(
            &[Dual::var(p[0], 0), Dual::var(p[1], 1), Dual::var(p[2], 2)],
            &mut self.dregs,
        );
        if d.v.is_finite() {
            Sample { f: d.v, g: d.d }
        } else {
            Sample {
                f: f64::NAN,
                g: [f64::NAN; 3],
            }
        }
    }

    fn sample(&mut self, p: P3) -> Sample {
        if let Some(s) = self.samples.get(&p) {
            return *s;
        }
        let s = self.eval_d(self.world(p));
        self.samples.insert(p, s);
        s
    }

    fn cell_interval(&mut self, c: &Cell) -> Interval {
        self.evals += 1;
        let s = self.size(c.depth);
        let lo = self.world(c.o);
        let hi = self.world(c.o.map(|v| v + s));
        let iv = [0, 1, 2].map(|k| Interval::new(lo[k], hi[k]));
        self.tape.eval_with(&iv, &mut self.iregs)
    }

    /// Gradient direction in the normalised frame (unit length), if defined.
    fn frame_normal(&self, g: [f64; 3]) -> Option<[f64; 3]> {
        let n = [0, 1, 2].map(|k| g[k] * self.domain.half(k));
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        (len.is_finite() && len > 0.0).then(|| n.map(|v| v / len))
    }

    // ------------------------------------------------------------------ refinement

    fn refine(&mut self, c: Cell) {
        self.cells_seen += 1;
        let iv = self.cell_interval(&c);
        if iv.is_empty() {
            self.pruned_undefined += 1;
            return;
        }
        if !iv.contains_zero() {
            return;
        }
        self.survived += 1;
        let budget_hit = self.cells_seen + self.stack.len() + 8 >= self.settings.max_cells;
        let wants = if c.depth < self.settings.min_depth {
            true
        } else {
            c.depth < self.settings.max_depth && self.wants_split(&c)
        };
        if wants && budget_hit {
            self.out.stats.budget_hit = true;
        }
        let split = wants && !budget_hit;
        if split {
            let h = self.size(c.depth + 1);
            for dz in [0, h] {
                for dy in [0, h] {
                    for dx in [0, h] {
                        self.stack.push_back(Cell {
                            o: [c.o[0] + dx, c.o[1] + dy, c.o[2] + dz],
                            depth: c.depth + 1,
                        });
                    }
                }
            }
        } else {
            self.leaf_at
                .insert((c.o, c.depth), self.leaves.len() as u32);
            self.leaves.push(c);
        }
    }

    /// Whether a cell at or below `min_depth` should be split further: the gradients at its corners disagree
    /// (curvature), the domain of `F` ends inside it, or the surface enters it without crossing its edges.
    fn wants_split(&mut self, c: &Cell) -> bool {
        let s = self.size(c.depth);
        let mut pos = 0;
        let mut neg = 0;
        let mut normals = Vec::with_capacity(8);
        let mut undefined = 0;
        for k in 0..8u32 {
            let p = [0, 1, 2].map(|a| c.o[a] + if k >> a & 1 == 1 { s } else { 0 });
            let smp = self.sample(p);
            if !smp.f.is_finite() {
                undefined += 1;
                continue;
            }
            if smp.f >= 0.0 {
                pos += 1;
            } else {
                neg += 1;
            }
            if let Some(n) = self.frame_normal(smp.g) {
                normals.push(n);
            }
        }
        if undefined > 0 && undefined < 8 {
            return true;
        }
        if pos == 0 || neg == 0 {
            // No crossing on the corners: look at the centre for a small feature inside.
            let centre = c.o.map(|v| v + s / 2);
            let f = self.sample(centre).f;
            return f.is_finite() && ((f >= 0.0) != (pos > 0));
        }
        let cos_max = self.settings.max_normal_angle.cos();
        for (i, a) in normals.iter().enumerate() {
            for b in &normals[i + 1..] {
                // Opposite gradients across a thin sheet count as disagreement too.
                if a[0] * b[0] + a[1] * b[1] + a[2] * b[2] < cos_max {
                    return true;
                }
            }
        }
        false
    }

    // ------------------------------------------------------------------ edges & crossings

    /// The leaf containing lattice point `p` (which must not lie on a cell face of the finest size).
    fn locate(&self, p: [i64; 3]) -> Option<u32> {
        let l = i64::from(self.lattice);
        if p.iter().any(|&v| v < 0 || v >= l) {
            return None;
        }
        let p = p.map(|v| v as u32);
        (0..=self.settings.max_depth).rev().find_map(|d| {
            let s = self.size(d);
            self.leaf_at.get(&(p.map(|v| v - v % s), d)).copied()
        })
    }

    fn leaf_edges(&mut self, leaf: usize) {
        let c = self.leaves[leaf];
        let s = self.size(c.depth);
        self.evals += 1;
        for axis in 0..3usize {
            let (u, w) = ((axis + 1) % 3, (axis + 2) % 3);
            for (du, dw) in [(0, 0), (s, 0), (0, s), (s, s)] {
                let mut start = c.o;
                start[u] += du;
                start[w] += dw;
                if self.seen_edges.insert((start, axis as u8, s)) {
                    self.edge(start, axis, s, c.depth);
                }
            }
        }
    }

    fn edge(&mut self, start: P3, axis: usize, len: u32, depth: u32) {
        let (u, w) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut mid = start.map(i64::from);
        mid[axis] += i64::from(len / 2);
        // Leaves around the edge; `None` outside the grid (no quad there, but the crossing still positions the
        // vertices of the leaves that exist, so the surface reaches the grid boundary).
        let mut around = [None; 4];
        for (slot, (su, sw)) in [(-1, -1), (1, -1), (1, 1), (-1, 1)].into_iter().enumerate() {
            let mut q = mid;
            q[u] += su;
            q[w] += sw;
            let l = self.locate(q);
            // A smaller neighbour means this edge is subdivided there: its pieces are handled by that leaf.
            if l.is_some_and(|l| self.leaves[l as usize].depth > depth) {
                return;
            }
            around[slot] = l;
        }
        let mut end = start;
        end[axis] += len;
        let (fa, fb) = (self.sample(start).f, self.sample(end).f);
        if !fa.is_finite() || !fb.is_finite() || (fa >= 0.0) == (fb >= 0.0) {
            return;
        }
        let Some(p) = self.crossing(self.world(start), self.world(end), fa, fb) else {
            self.out.stats.discontinuities += 1;
            return;
        };
        let mut distinct: Vec<u32> = Vec::with_capacity(4);
        for l in around.into_iter().flatten() {
            if !distinct.contains(&l) {
                distinct.push(l);
                let a = &mut self.acc[l as usize];
                for k in 0..3 {
                    a.sum[k] += p[k];
                }
                a.n += 1;
            }
        }
        let Some(mut quad) = around.into_iter().collect::<Option<Vec<u32>>>() else {
            return;
        };
        // Orientation: the quad faces from negative to positive F.
        if fa < 0.0 {
            quad.reverse();
        }
        self.quads.push([quad[0], quad[1], quad[2], quad[3]]);
    }

    /// Root of F on the segment by bisection; `None` when F does not shrink towards the sign change (pole/jump).
    fn crossing(&mut self, a: [f64; 3], b: [f64; 3], fa: f64, fb: f64) -> Option<[f64; 3]> {
        let lerp = |t: f64| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
        let (mut t0, mut t1, mut f0) = (0.0f64, 1.0f64, fa);
        let mut f1 = fb;
        for _ in 0..12 {
            let tm = 0.5 * (t0 + t1);
            let fm = self.eval_f(lerp(tm));
            if !fm.is_finite() {
                return None;
            }
            if (fm >= 0.0) == (f0 >= 0.0) {
                t0 = tm;
                f0 = fm;
            } else {
                t1 = tm;
                f1 = fm;
            }
        }
        if f0.abs().max(f1.abs()) > 0.05 * fa.abs().max(fb.abs()) {
            return None;
        }
        let t = if f1 != f0 {
            t0 + (t1 - t0) * f0 / (f0 - f1)
        } else {
            0.5 * (t0 + t1)
        };
        Some(lerp(t.clamp(t0, t1)))
    }

    // ------------------------------------------------------------------ vertices & triangles

    fn vertex(&mut self, i: usize) {
        {
            let a = self.acc[i];
            if a.n == 0 {
                return;
            }
            let c = self.leaves[i];
            let s = self.size(c.depth);
            let lo = self.world(c.o);
            let hi = self.world(c.o.map(|v| v + s));
            let mut p = a.sum.map(|v| v / f64::from(a.n));
            let mut smp = self.eval_d(p);
            // Newton snap onto F = 0 along the gradient, staying inside the leaf.
            for _ in 0..4 {
                if !smp.f.is_finite() {
                    break;
                }
                let g2: f64 = smp.g.iter().map(|v| v * v).sum();
                if !(g2.is_finite() && g2 > 0.0) || smp.f == 0.0 {
                    break;
                }
                let q = [0, 1, 2].map(|k| (p[k] - smp.f * smp.g[k] / g2).clamp(lo[k], hi[k]));
                let sq = self.eval_d(q);
                if !sq.f.is_finite() || sq.f.abs() > smp.f.abs() {
                    break;
                }
                p = q;
                smp = sq;
            }
            // A vertex Newton cannot bring onto the surface inside its leaf sits on a jump between two pieces
            // (e.g. the steps of `floor`): leave it out rather than draw a wall.
            let diag = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt();
            let g = smp.g.iter().map(|v| v * v).sum::<f64>().sqrt();
            let on_surface = smp.f.abs() <= 0.25 * diag * g;
            if !smp.f.is_finite() || !on_surface {
                self.out.stats.discontinuities += 1;
                return;
            }
            let n = self.frame_normal(smp.g).unwrap_or([0.0, 0.0, 1.0]);
            self.vertex_of[i] = self.out.positions.len() as u32;
            self.out
                .positions
                .push([0, 1, 2].map(|k| self.domain.normalize(k, p[k]) as f32));
            self.out.normals.push(n.map(|v| v as f32));
            self.world.push(p);
        }
    }

    fn triangles(&mut self) {
        let quads = std::mem::take(&mut self.quads);
        for q in quads {
            let mut v: Vec<u32> = Vec::with_capacity(4);
            if q.iter().any(|&l| self.vertex_of[l as usize] == u32::MAX) {
                continue;
            }
            for l in q {
                let id = self.vertex_of[l as usize];
                if v.last() != Some(&id) {
                    v.push(id);
                }
            }
            if v.len() > 1 && v.first() == v.last() {
                v.pop();
            }
            match v.len() {
                3 => self.out.indices.extend_from_slice(&[v[0], v[1], v[2]]),
                4 => {
                    // Split along the shorter diagonal.
                    let d = |a: u32, b: u32| {
                        let (p, q) = (self.world[a as usize], self.world[b as usize]);
                        (0..3)
                            .map(|k| ((p[k] - q[k]) / self.domain.half(k)).powi(2))
                            .sum::<f64>()
                    };
                    if d(v[0], v[2]) <= d(v[1], v[3]) {
                        self.out
                            .indices
                            .extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
                    } else {
                        self.out
                            .indices
                            .extend_from_slice(&[v[0], v[1], v[3], v[1], v[2], v[3]]);
                    }
                }
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------------ mesh lines

    /// Cuts triangle `t` with the planes `axis = m · spacing`.
    fn contour(&mut self, axis: usize, spacing: f64, t: usize) {
        let ids = [0, 1, 2].map(|k| self.out.indices[3 * t + k] as usize);
        let p = ids.map(|i| self.world[i]);
        let lo = p.iter().map(|v| v[axis]).fold(f64::INFINITY, f64::min);
        let hi = p.iter().map(|v| v[axis]).fold(f64::NEG_INFINITY, f64::max);
        let first = (lo / spacing).ceil() as i64;
        let last = (hi / spacing).floor() as i64;
        for m in first..=last.min(first + 1000) {
            let c = m as f64 * spacing;
            let mut pts: Vec<[f64; 3]> = Vec::with_capacity(2);
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (da, db) = (p[a][axis] - c, p[b][axis] - c);
                if (da >= 0.0) != (db >= 0.0) {
                    let s = da / (da - db);
                    pts.push([0, 1, 2].map(|k| p[a][k] + (p[b][k] - p[a][k]) * s));
                }
            }
            if let [a, b] = pts[..] {
                let n = |q: [f64; 3]| [0, 1, 2].map(|k| self.domain.normalize(k, q[k]) as f32);
                self.out.lines.push([n(a), n(b)]);
            }
        }
    }

    fn finish(&mut self) {
        self.out.stats.evaluations = self.evals;
        self.out.stats.leaves = self.leaves.len();
        if self.out.indices.is_empty() {
            self.out.empty = Some(if self.never {
                EmptyReason::NoSolutions
            } else if self.survived == 0 {
                if self.pruned_undefined == self.cells_seen && self.cells_seen > 0 {
                    EmptyReason::NoRealValues
                } else {
                    EmptyReason::OutsideView
                }
            } else {
                EmptyReason::NoSurface
            });
        }
    }
}

/// Meshes `f(x, y, z) = 0` over `domain` in one go.
pub fn mesh_implicit(
    f: &Expr,
    domain: Domain,
    settings: ImplicitSettings,
) -> Result<SurfaceMesh, CompileError> {
    Ok(ImplicitJob::new(f, domain, settings)?.run())
}
