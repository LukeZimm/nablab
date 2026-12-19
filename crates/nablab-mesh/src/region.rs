//! Inequality regions (REQ: IN-10; D-75, details D-76): a region `{p : levelᵢ(p) ≤ 0 for every bound i}` is drawn as
//! a shell — each bound's boundary surface, cut to where the other bounds hold — plus flat caps where the view box
//! cuts the region. The caps (and filled cross-sections in 2D slice views) come from [`fill_region`]: an
//! interval-pruned quadtree over a rectangle of a plane, whole cells where every condition provably holds, and cells
//! on the edge clipped against each condition (crossings found by bisection).
//!
//! The boundary pieces reuse the explicit, implicit and parametric meshers: "the other bounds hold" is a restriction
//! factor `{level ≤ 0}` (not a number outside), which the meshers already trim cleanly.

use nablab_math::{BinOp, Bound, Chain, CompileError, Expr, Interval, Num, Plot, Rel, Tape};

use crate::implicit::{ImplicitJob, ImplicitSettings};
use crate::mesh::{Domain, EmptyReason, Step, SurfaceMesh};
use crate::quadtree::{SurfaceJob, SurfaceSettings};

type P2 = [f64; 2];
type P3 = [f64; 3];

/// Settings for meshing a region.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegionSettings {
    pub surface: SurfaceSettings,
    pub implicit: ImplicitSettings,
    /// Mesh-line spacing along x, y, z in world units (`<= 0` = none), for the boundary pieces.
    pub line_spacing: [f64; 3],
    /// Cap resolution: cells per side of the base grid, and halvings below it at the region's edge.
    pub cap: FillSettings,
}

impl Default for RegionSettings {
    fn default() -> Self {
        Self {
            surface: SurfaceSettings::default(),
            implicit: ImplicitSettings::default(),
            line_spacing: [0.0; 3],
            cap: FillSettings::default(),
        }
    }
}

/// Resolution of [`fill_region`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FillSettings {
    pub base: u32,
    pub depth: u32,
}

impl Default for FillSettings {
    fn default() -> Self {
        Self { base: 32, depth: 4 }
    }
}

/// `{level ≤ 0}`: 1 where it holds, not a number elsewhere.
fn holds(level: Expr) -> Expr {
    Expr::Piecewise {
        cases: vec![(
            Chain::relation(level, Rel::Le, Expr::num(0.0)),
            Expr::num(1.0),
        )],
        otherwise: None,
    }
}

fn restrict(e: Expr, conds: &[Expr]) -> Expr {
    conds
        .iter()
        .fold(e, |acc, c| Expr::bin(BinOp::Mul, acc, holds(c.clone())))
}

/// The boundary surface of bound `i`, cut to where every other bound holds.
pub fn boundary_piece(bounds: &[Bound], i: usize) -> Plot {
    let others: Vec<&Expr> = bounds
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != i)
        .map(|(_, b)| &b.level)
        .collect();
    match &bounds[i].surface {
        Plot::Explicit { dep, expr } => {
            let conds: Vec<Expr> = others
                .iter()
                .map(|g| g.substitute(dep.name(), expr))
                .collect();
            Plot::Explicit {
                dep: *dep,
                expr: restrict(expr.clone(), &conds),
            }
        }
        Plot::Implicit { f } => {
            let conds: Vec<Expr> = others.iter().map(|g| (*g).clone()).collect();
            Plot::Implicit {
                f: restrict(f.clone(), &conds),
            }
        }
        Plot::ParametricSurface {
            params,
            comps,
            ranges,
        } => {
            let conds: Vec<Expr> = others
                .iter()
                .map(|g| g.substitute_all(&[("x", &comps[0]), ("y", &comps[1]), ("z", &comps[2])]))
                .collect();
            Plot::ParametricSurface {
                params: params.clone(),
                comps: comps.clone().map(|c| restrict(c, &conds)),
                ranges: *ranges,
            }
        }
        other => other.clone(),
    }
}

/// Conditions `gᵢ ≤ 0` on a plane `origin + a·s + b·t` (an evaluator for [`fill_region`]).
pub struct PlaneConditions {
    tapes: Vec<Tape>,
    origin: P3,
    s: P3,
    t: P3,
    regs: Vec<f64>,
    iregs: Vec<Interval>,
}

impl PlaneConditions {
    /// `levels` are functions of x, y, z.
    pub fn new(levels: &[Expr], origin: P3, s: P3, t: P3) -> Result<Self, CompileError> {
        Ok(Self {
            tapes: levels
                .iter()
                .map(|l| Tape::compile(l, &["x", "y", "z"]))
                .collect::<Result<_, _>>()?,
            origin,
            s,
            t,
            regs: Vec::new(),
            iregs: Vec::new(),
        })
    }

    pub fn point(&self, a: f64, b: f64) -> P3 {
        [0, 1, 2].map(|k| self.origin[k] + a * self.s[k] + b * self.t[k])
    }

    fn value(&mut self, i: usize, a: f64, b: f64) -> f64 {
        let p = self.point(a, b);
        self.tapes[i].eval_with(&p, &mut self.regs)
    }

    fn bound(&mut self, i: usize, a: Interval, b: Interval) -> Interval {
        let p = [0, 1, 2].map(|k| {
            Interval::cst(self.origin[k])
                .add(a.mul(Interval::cst(self.s[k])))
                .add(b.mul(Interval::cst(self.t[k])))
        });
        self.tapes[i].eval_with(&p, &mut self.iregs)
    }
}

/// Whether condition `i` holds at `(a, b)`: `g ≤ 0` (not a number counts as outside).
fn inside(c: &mut PlaneConditions, i: usize, p: P2) -> bool {
    c.value(i, p[0], p[1]) <= 0.0
}

/// The point between `p` (inside) and `q` (outside) where condition `i` stops holding.
fn edge(c: &mut PlaneConditions, i: usize, p: P2, q: P2) -> P2 {
    let (mut a, mut b) = (p, q);
    for _ in 0..20 {
        let m = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
        if inside(c, i, m) {
            a = m;
        } else {
            b = m;
        }
    }
    // Linear interpolation between the last two samples when both values are numbers.
    let (fa, fb) = (c.value(i, a[0], a[1]), c.value(i, b[0], b[1]));
    if fa.is_finite() && fb.is_finite() && fa != fb {
        let s = (fa / (fa - fb)).clamp(0.0, 1.0);
        [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s]
    } else {
        a
    }
}

/// Sutherland–Hodgman: the part of `poly` where condition `i` holds.
fn clip(c: &mut PlaneConditions, i: usize, poly: &[P2]) -> Vec<P2> {
    let n = poly.len();
    let ins: Vec<bool> = poly.iter().map(|p| inside(c, i, *p)).collect();
    let mut out = Vec::with_capacity(n + 2);
    for k in 0..n {
        let (p, q) = (poly[k], poly[(k + 1) % n]);
        let (ip, iq) = (ins[k], ins[(k + 1) % n]);
        if ip {
            out.push(p);
        }
        if ip != iq {
            out.push(if ip {
                edge(c, i, p, q)
            } else {
                edge(c, i, q, p)
            });
        }
    }
    out
}

/// Triangles covering the part of `rect` (in `(a, b)`) where every condition holds.
pub fn fill_region(
    c: &mut PlaneConditions,
    rect: [[f64; 2]; 2],
    settings: FillSettings,
) -> Vec<[P2; 3]> {
    let base = settings.base.max(1);
    let depth = settings.depth.min(10);
    let n = base << depth;
    let coord = |axis: usize, k: u32| {
        let [lo, hi] = rect[axis];
        lo + (hi - lo) * f64::from(k) / f64::from(n)
    };
    let conds = c.tapes.len();
    let mut out = Vec::new();
    let size0 = 1u32 << depth;
    let mut stack: Vec<(u32, u32, u32)> = Vec::new();
    for j in 0..base {
        for i in 0..base {
            stack.push((i * size0, j * size0, size0));
        }
    }
    while let Some((i, j, size)) = stack.pop() {
        let (a0, a1, b0, b1) = (
            coord(0, i),
            coord(0, i + size),
            coord(1, j),
            coord(1, j + size),
        );
        let (ia, ib) = (Interval::new(a0, a1), Interval::new(b0, b1));
        let mut all_inside = true;
        let mut outside = false;
        for k in 0..conds {
            let iv = c.bound(k, ia, ib);
            if iv.is_empty() || iv.lo > 0.0 {
                outside = true;
                break;
            }
            if !(iv.hi <= 0.0 && iv.lo.is_finite()) {
                all_inside = false;
            }
        }
        if outside {
            continue;
        }
        let square = [[a0, b0], [a1, b0], [a1, b1], [a0, b1]];
        // Interval bounds of a restriction `{…}` ignore where it is not a number: check the corners too.
        if all_inside {
            all_inside = (0..conds).all(|k| square.iter().all(|p| inside(c, k, *p)));
        }
        if all_inside {
            out.push([square[0], square[1], square[2]]);
            out.push([square[0], square[2], square[3]]);
            continue;
        }
        if size > 1 {
            let h = size / 2;
            for (di, dj) in [(0, 0), (h, 0), (0, h), (h, h)] {
                stack.push((i + di, j + dj, h));
            }
            continue;
        }
        let mut poly = square.to_vec();
        for k in 0..conds {
            poly = clip(c, k, &poly);
            if poly.len() < 3 {
                break;
            }
        }
        for k in 1..poly.len().saturating_sub(1) {
            out.push([poly[0], poly[k], poly[k + 1]]);
        }
    }
    out
}

/// The caps: the region on each of the six faces of `domain`, as one mesh in its normalised frame.
pub fn caps(
    levels: &[Expr],
    domain: Domain,
    settings: FillSettings,
) -> Result<SurfaceMesh, CompileError> {
    let mut mesh = SurfaceMesh {
        domain: Some(domain),
        ..SurfaceMesh::default()
    };
    for axis in 0..3 {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        for side in 0..2 {
            let mut origin = [0.0; 3];
            origin[axis] = domain.ranges[axis][side];
            let (mut s, mut t) = ([0.0; 3], [0.0; 3]);
            s[a] = 1.0;
            t[b] = 1.0;
            let mut c = PlaneConditions::new(levels, origin, s, t)?;
            let rect = [domain.ranges[a], domain.ranges[b]];
            let mut normal = [0.0f32; 3];
            normal[axis] = if side == 0 { -1.0 } else { 1.0 };
            for tri in fill_region(&mut c, rect, settings) {
                for q in tri {
                    let w = c.point(q[0], q[1]);
                    mesh.indices.push(mesh.positions.len() as u32);
                    mesh.positions
                        .push([0, 1, 2].map(|k| domain.normalize(k, w[k]) as f32));
                    mesh.normals.push(normal);
                }
            }
        }
    }
    Ok(mesh)
}

/// Appends `m` to `into` (same domain); mesh lines only if `lines`.
fn append(into: &mut SurfaceMesh, m: SurfaceMesh, lines: bool) {
    let offset = into.positions.len() as u32;
    into.positions.extend(m.positions);
    into.normals.extend(m.normals);
    into.indices
        .extend(m.indices.into_iter().map(|i| i + offset));
    if lines {
        into.lines.extend(m.lines);
    }
    into.stats.evaluations += m.stats.evaluations;
    into.stats.leaves += m.stats.leaves;
    into.stats.discontinuities += m.stats.discontinuities;
    into.stats.budget_hit |= m.stats.budget_hit;
}

enum Piece {
    Surface(SurfaceJob),
    Implicit(ImplicitJob),
}

impl Piece {
    fn step(&mut self, budget: usize) -> Step {
        match self {
            Piece::Surface(j) => j.step(budget),
            Piece::Implicit(j) => j.step(budget),
        }
    }
}

/// Incremental mesher for a region: each boundary piece in turn, then the caps.
pub struct RegionJob {
    /// Pieces still to mesh, with whether their mesh lines are drawn (not for strict bounds).
    pieces: Vec<(Piece, bool)>,
    levels: Vec<Expr>,
    domain: Domain,
    cap: FillSettings,
    mesh: SurfaceMesh,
}

impl RegionJob {
    /// Parametric boundary ranges must already be finite.
    pub fn new(
        bounds: &[Bound],
        domain: Domain,
        settings: RegionSettings,
    ) -> Result<Self, CompileError> {
        let mut pieces = Vec::new();
        for i in 0..bounds.len() {
            let lines = !bounds[i].strict;
            let job = match boundary_piece(bounds, i) {
                Plot::Explicit { dep, expr } => {
                    let [a, b] = dep.others();
                    let mut s = settings.surface;
                    s.line_spacing = [
                        settings.line_spacing[a as usize],
                        settings.line_spacing[b as usize],
                    ];
                    Piece::Surface(SurfaceJob::explicit(dep, &expr, domain, s)?)
                }
                Plot::Implicit { f } => {
                    let mut s = settings.implicit;
                    s.line_spacing = settings.line_spacing;
                    Piece::Implicit(ImplicitJob::new(&f, domain, s)?)
                }
                Plot::ParametricSurface {
                    params,
                    comps,
                    ranges,
                } => {
                    let r =
                        |(a, b): (Option<f64>, Option<f64>)| [a.unwrap_or(0.0), b.unwrap_or(1.0)];
                    let uv = [r(ranges[0]), r(ranges[1])];
                    let mut s = settings.surface;
                    s.line_spacing = uv.map(|[a, b]| (b - a) / 12.0);
                    Piece::Surface(SurfaceJob::parametric(
                        &comps,
                        [&params[0], &params[1]],
                        uv,
                        domain,
                        s,
                    )?)
                }
                _ => continue,
            };
            pieces.push((job, lines));
        }
        // Meshed front to back: reverse so `pop` takes the first.
        pieces.reverse();
        Ok(Self {
            pieces,
            levels: bounds.iter().map(|b| b.level.clone()).collect(),
            domain,
            cap: settings.cap,
            mesh: SurfaceMesh {
                domain: Some(domain),
                ..SurfaceMesh::default()
            },
        })
    }

    pub fn step(&mut self, budget: usize) -> Step {
        if let Some((piece, lines)) = self.pieces.last_mut() {
            if let Step::Done(m) = piece.step(budget) {
                let lines = *lines;
                self.pieces.pop();
                append(&mut self.mesh, *m, lines);
            }
            return Step::Working;
        }
        if let Ok(c) = caps(&self.levels, self.domain, self.cap) {
            append(&mut self.mesh, c, false);
        }
        let mut mesh = std::mem::take(&mut self.mesh);
        if mesh.is_empty() {
            mesh.empty = Some(EmptyReason::OutsideView);
        }
        Step::Done(Box::new(mesh))
    }

    pub fn run(mut self) -> SurfaceMesh {
        loop {
            if let Step::Done(m) = self.step(usize::MAX) {
                return *m;
            }
        }
    }
}

/// Meshes a region in one go.
pub fn mesh_region(
    bounds: &[Bound],
    domain: Domain,
    settings: RegionSettings,
) -> Result<SurfaceMesh, CompileError> {
    Ok(RegionJob::new(bounds, domain, settings)?.run())
}
