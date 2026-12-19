//! Intersections between plots (REQ: D-71; details D-72): the curves where two surfaces meet, and the points where
//! a space curve meets a surface or another curve. Everything is in world coordinates and kept inside the view box.
//!
//! - **Surface ∩ surface.** When one surface has a parametrisation `p(a, b)` (explicit: `(a, b, f(a, b))`;
//!   parametric: `(x, y, z)(u, v)`) and the other a level function `F` (explicit: `z − f(x, y)`; implicit), the
//!   curve is the zero set of `F(p(a, b))` over `p`'s rectangle: interval-pruned marching squares as for slices
//!   ([`crate::slice`]), mapped through `p`, so every point lies exactly on the first surface and within root
//!   tolerance of the second. Two implicit surfaces: marching triangles over the first one's mesh with the second's
//!   `F`, each crossing then projected onto both surfaces by Newton's method. Two parametric surfaces: triangle
//!   pairs of the two meshes cut each other (a BVH finds the pairs), then the end points are moved onto both
//!   surfaces by Newton's method in `(u, v, s, t)`.
//! - **Curve ∩ surface.** With a level function: the roots of `F(r(t))` (interval isolation, [`line_roots`]).
//!   Parametric surfaces: the curve's polyline against the mesh, then Newton in `(u, v, t)`.
//! - **Curve ∩ curve.** Polylines of both curves; segment pairs that come close (a grid finds them) start a
//!   Gauss–Newton search for `r₁(t) = r₂(s)`; only exact meetings count.

use std::collections::HashMap;

use nablab_math::{Dual, Expr, Interval, Tape};

use crate::mesh::SurfaceMesh;
use crate::query::{Bvh, line_roots};
use crate::slice::{Field, SliceSettings, contour};

pub type P3 = [f64; 3];
pub type Seg3 = [P3; 2];

/// At most this many curve segments per pair (two nearly coincident surfaces would otherwise give noise).
const MAX_SEGMENTS: usize = 200_000;
/// Samples along a curve for the mesh and curve–curve searches.
const CURVE_SAMPLES: usize = 2048;

/// A surface given as `(x, y, z)(a, b)` over a rectangle of `(a, b)`.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub names: [String; 2],
    pub comps: [Expr; 3],
    pub rect: [[f64; 2]; 2],
}

/// What is known about one surface: a level function `F(x, y, z)` (zero on the surface), a parametrisation, and
/// its current mesh (world coordinates via its domain). Explicit surfaces have both forms.
#[derive(Clone, Copy, Debug, Default)]
pub struct Surface<'a> {
    pub level: Option<&'a Expr>,
    pub param: Option<&'a Param>,
    pub mesh: Option<&'a SurfaceMesh>,
}

/// A space curve `(x, y, z)(t)` for `t` in `range` (typed lines too, clipped to the box).
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub param: String,
    pub comps: [Expr; 3],
    pub range: [f64; 2],
}

impl Curve {
    /// The line `p + t·d` for `t` in `range`.
    pub fn line(p: P3, d: P3, range: [f64; 2]) -> Self {
        let comps = [0, 1, 2]
            .map(|k| Expr::add(Expr::num(p[k]), Expr::mul(Expr::num(d[k]), Expr::var("t"))));
        Self {
            param: "t".into(),
            comps,
            range,
        }
    }
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}

fn lerp(a: P3, b: P3, s: f64) -> P3 {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * s)
}

fn finite(p: P3) -> bool {
    p.iter().all(|v| v.is_finite())
}

/// Length of the box diagonal (the scale for tolerances).
fn diagonal(ranges: &[[f64; 2]; 3]) -> f64 {
    norm([0, 1, 2].map(|k| ranges[k][1] - ranges[k][0]))
}

fn inside(ranges: &[[f64; 2]; 3], p: P3) -> bool {
    (0..3).all(|k| {
        let [lo, hi] = ranges[k];
        let pad = 1e-9 * (hi - lo);
        p[k] >= lo - pad && p[k] <= hi + pad
    })
}

/// Adds `p` unless a point within `tol` is already there.
fn push_unique(out: &mut Vec<P3>, p: P3, tol: f64) {
    if !out.iter().any(|q| norm(sub(*q, p)) <= tol) {
        out.push(p);
    }
}

/// `F(x, y, z)` with `x`, `y`, `z` replaced by the given components.
fn compose(level: &Expr, comps: &[Expr; 3]) -> Expr {
    level.substitute_all(&[("x", &comps[0]), ("y", &comps[1]), ("z", &comps[2])])
}

/// `(x, y, z)` as functions of one or two parameters, with derivatives.
struct Map<const N: usize> {
    tapes: [Tape; 3],
    regs: Vec<f64>,
}

impl<const N: usize> Map<N> {
    fn new(comps: &[Expr; 3], names: &[&str]) -> Option<Self> {
        Some(Self {
            tapes: [
                Tape::compile(&comps[0], names).ok()?,
                Tape::compile(&comps[1], names).ok()?,
                Tape::compile(&comps[2], names).ok()?,
            ],
            regs: Vec::new(),
        })
    }

    fn point(&mut self, at: [f64; N]) -> P3 {
        let regs = &mut self.regs;
        [0, 1, 2].map(|k| self.tapes[k].eval_with(&at, regs))
    }

    /// Point and its derivatives with respect to each parameter.
    fn jet(&self, at: [f64; N]) -> (P3, [P3; N]) {
        let vars: [Dual<N>; N] = std::array::from_fn(|i| Dual::var(at[i], i));
        let mut p = [0.0; 3];
        let mut d = [[0.0; 3]; N];
        for k in 0..3 {
            let v: Dual<N> = self.tapes[k].eval(&vars);
            p[k] = v.v;
            for (i, di) in d.iter_mut().enumerate() {
                di[k] = v.d[i];
            }
        }
        (p, d)
    }
}

fn param_map(p: &Param) -> Option<Map<2>> {
    Map::new(&p.comps, &[p.names[0].as_str(), p.names[1].as_str()])
}

fn curve_map(c: &Curve) -> Option<Map<1>> {
    Map::new(&c.comps, &[c.param.as_str()])
}

/// Value and gradient of `F(x, y, z)`.
fn level_jet(tape: &Tape, p: P3) -> (f64, P3) {
    let v: Dual<3> = tape.eval(&[Dual::var(p[0], 0), Dual::var(p[1], 1), Dual::var(p[2], 2)]);
    (v.v, v.d)
}

/// Solves the `n × n` system `a · x = b` (Gaussian elimination with partial pivoting); `None` if singular.
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for c in 0..N {
        let piv = (c..N).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[piv][c].abs().is_nan() || a[piv][c].abs() <= 1e-300 {
            return None;
        }
        a.swap(c, piv);
        b.swap(c, piv);
        for r in c + 1..N {
            let f = a[r][c] / a[c][c];
            for k in c..N {
                a[r][k] -= f * a[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = [0.0; N];
    for c in (0..N).rev() {
        let s: f64 = (c + 1..N).map(|k| a[c][k] * x[k]).sum();
        x[c] = (b[c] - s) / a[c][c];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// `G(a, b) = F(p(a, b))` as a field for the contourer; its plane coordinates are `(a, b)` themselves.
struct Composed<'a> {
    tape: &'a Tape,
    regs: Vec<f64>,
    iregs: Vec<Interval>,
}

impl Field for Composed<'_> {
    fn value(&mut self, a: f64, b: f64) -> f64 {
        self.tape.eval_with(&[a, b], &mut self.regs)
    }

    fn bound(&mut self, a: Interval, b: Interval) -> Interval {
        self.tape.eval_with(&[a, b], &mut self.iregs)
    }

    fn map(&mut self, a: f64, b: f64) -> Option<[f64; 2]> {
        Some([a, b])
    }
}

/// The curve where the parametrised surface `p` meets the zero set of `level`.
fn param_level(
    p: &Param,
    level: &Expr,
    ranges: &[[f64; 2]; 3],
    settings: SliceSettings,
) -> Option<Vec<Seg3>> {
    let g = compose(level, &p.comps);
    let tape = Tape::compile(&g, &[p.names[0].as_str(), p.names[1].as_str()]).ok()?;
    let mut map = param_map(p)?;
    let mut field = Composed {
        tape: &tape,
        regs: Vec::new(),
        iregs: Vec::new(),
    };
    let segs = contour(&mut field, p.rect, settings);
    Some(
        segs.into_iter()
            .take(MAX_SEGMENTS)
            .filter_map(|[a, b]| {
                let s = [map.point(a), map.point(b)];
                s.iter()
                    .all(|q| finite(*q) && inside(ranges, *q))
                    .then_some(s)
            })
            .collect(),
    )
}

/// Moves `p` onto both zero sets (`F_a = F_b = 0`) by Newton's method (minimum-norm steps); `None` if it does
/// not converge close by.
fn onto_both_levels(a: &Tape, b: &Tape, mut p: P3, reach: f64) -> Option<P3> {
    let start = p;
    for _ in 0..8 {
        let (fa, ga) = level_jet(a, p);
        let (fb, gb) = level_jet(b, p);
        let (na, nb) = (norm(ga), norm(gb));
        if !(na > 0.0 && nb > 0.0) {
            return None;
        }
        if (fa / na).abs() <= 1e-12 * reach && (fb / nb).abs() <= 1e-12 * reach {
            return Some(p);
        }
        // Step = Jᵀ (J Jᵀ)⁻¹ (−F) with J = [∇F_a; ∇F_b].
        let m = [[dot(ga, ga), dot(ga, gb)], [dot(gb, ga), dot(gb, gb)]];
        let [la, lb] = solve(m, [-fa, -fb])?;
        p = [0, 1, 2].map(|k| p[k] + la * ga[k] + lb * gb[k]);
        if !finite(p) || norm(sub(p, start)) > reach {
            return None;
        }
    }
    let (fa, ga) = level_jet(a, p);
    let (fb, gb) = level_jet(b, p);
    ((fa / norm(ga)).abs() <= 1e-9 * reach && (fb / norm(gb)).abs() <= 1e-9 * reach).then_some(p)
}

/// Marching triangles over `mesh` (on the zero set of `a`) for the zero set of `b`.
fn mesh_levels(mesh: &SurfaceMesh, a: &Tape, b: &Tape, ranges: &[[f64; 2]; 3]) -> Vec<Seg3> {
    let world: Vec<P3> = (0..mesh.positions.len())
        .map(|i| mesh.world_position(i))
        .collect();
    let mut regs = Vec::new();
    let vals: Vec<f64> = world.iter().map(|p| b.eval_with(p, &mut regs)).collect();
    let diag = diagonal(ranges);
    let mut crossings: HashMap<(u32, u32), Option<P3>> = HashMap::new();
    let mut out = Vec::new();
    for t in mesh.indices.as_chunks::<3>().0 {
        let mut pts: Vec<P3> = Vec::with_capacity(3);
        for k in 0..3 {
            let (i, j) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
            let (fi, fj) = (vals[i as usize], vals[j as usize]);
            if !(fi.is_finite() && fj.is_finite()) || (fi < 0.0) == (fj < 0.0) {
                continue;
            }
            let x = *crossings.entry((i, j)).or_insert_with(|| {
                let q = lerp(world[i as usize], world[j as usize], fi / (fi - fj));
                let edge = norm(sub(world[i as usize], world[j as usize]));
                Some(onto_both_levels(a, b, q, 2.0 * edge + 1e-9 * diag).unwrap_or(q))
            });
            if let Some(x) = x {
                pts.push(x);
            }
        }
        if let [p, q] = pts[..]
            && inside(ranges, p)
            && inside(ranges, q)
        {
            out.push([p, q]);
            if out.len() >= MAX_SEGMENTS {
                break;
            }
        }
    }
    out
}

/// The segment where triangle `t` crosses the plane `n · x = c`.
fn plane_cut(t: &[P3; 3], n: P3, c: f64) -> Option<[P3; 2]> {
    let d = t.map(|p| dot(n, p) - c);
    let mut pts = Vec::with_capacity(2);
    for k in 0..3 {
        let (a, b) = (d[k], d[(k + 1) % 3]);
        if (a < 0.0) != (b < 0.0) {
            pts.push(lerp(t[k], t[(k + 1) % 3], a / (a - b)));
        }
    }
    match pts[..] {
        [p, q] => Some([p, q]),
        _ => None,
    }
}

/// The segment two triangles share (none if they miss each other or are coplanar).
fn triangle_pair(t1: &[P3; 3], t2: &[P3; 3]) -> Option<[P3; 2]> {
    let n1 = cross(sub(t1[1], t1[0]), sub(t1[2], t1[0]));
    let n2 = cross(sub(t2[1], t2[0]), sub(t2[2], t2[0]));
    let dir = cross(n1, n2);
    let tiny = 1e-12 * norm(n1) * norm(n2);
    if norm(dir).is_nan() || norm(dir) <= tiny {
        return None;
    }
    let s1 = plane_cut(t1, n2, dot(n2, t2[0]))?;
    let s2 = plane_cut(t2, n1, dot(n1, t1[0]))?;
    let along = |s: &[P3; 2]| [dot(dir, s[0]), dot(dir, s[1])];
    let (a, b) = (along(&s1), along(&s2));
    let lo = a[0].min(a[1]).max(b[0].min(b[1]));
    let hi = a[0].max(a[1]).min(b[0].max(b[1]));
    if lo.is_nan() || hi.is_nan() || lo >= hi || a[0] == a[1] {
        return None;
    }
    let at = |v: f64| lerp(s1[0], s1[1], (v - a[0]) / (a[1] - a[0]));
    Some([at(lo), at(hi)])
}

/// Barycentric weights of `p` (in or near the triangle's plane).
fn barycentric(t: &[P3; 3], p: P3) -> [f64; 3] {
    let (e1, e2, e) = (sub(t[1], t[0]), sub(t[2], t[0]), sub(p, t[0]));
    let (d11, d12, d22) = (dot(e1, e1), dot(e1, e2), dot(e2, e2));
    let (d1, d2) = (dot(e, e1), dot(e, e2));
    let den = d11 * d22 - d12 * d12;
    if den.is_nan() || den == 0.0 {
        return [1.0 / 3.0; 3];
    }
    let v = (d22 * d1 - d12 * d2) / den;
    let w = (d11 * d2 - d12 * d1) / den;
    [1.0 - v - w, v, w]
}

fn uv_at(mesh: &SurfaceMesh, tri: usize, bary: [f64; 3]) -> Option<[f64; 2]> {
    let mut uv = [0.0; 2];
    for k in 0..3 {
        let v = mesh.uv.get(mesh.indices[3 * tri + k] as usize)?;
        uv[0] += bary[k] * v[0];
        uv[1] += bary[k] * v[1];
    }
    Some(uv)
}

/// Newton's method (minimum-norm steps) on `p(u, v) − q(s, t) = 0`; the meeting point.
fn onto_both_params(pa: &Map<2>, pb: &Map<2>, mut x: [f64; 4], reach: f64) -> Option<P3> {
    let (start, _) = pa.jet([x[0], x[1]]);
    for _ in 0..10 {
        let (p, [pu, pv]) = pa.jet([x[0], x[1]]);
        let (q, [qs, qt]) = pb.jet([x[2], x[3]]);
        let r = sub(p, q);
        if norm(r) <= 1e-12 * reach {
            return Some(p);
        }
        // J = [p_u p_v −q_s −q_t] (3 × 4); step = Jᵀ (J Jᵀ)⁻¹ (−r).
        let cols = [pu, pv, qs.map(|v| -v), qt.map(|v| -v)];
        let mut m = [[0.0; 3]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, e) in row.iter_mut().enumerate() {
                *e = cols.iter().map(|c| c[i] * c[j]).sum();
            }
        }
        let l = solve(m, r.map(|v| -v))?;
        for (i, c) in cols.iter().enumerate() {
            x[i] += dot(*c, l);
        }
        if !x.iter().all(|v| v.is_finite()) || norm(sub(pa.jet([x[0], x[1]]).0, start)) > reach {
            return None;
        }
    }
    let (p, _) = pa.jet([x[0], x[1]]);
    let (q, _) = pb.jet([x[2], x[3]]);
    (norm(sub(p, q)) <= 1e-9 * reach).then_some(p)
}

fn triangle(mesh: &SurfaceMesh, tri: usize) -> [P3; 3] {
    [0, 1, 2].map(|k| mesh.world_position(mesh.indices[3 * tri + k] as usize))
}

/// Two meshed parametric surfaces: triangle pairs cut each other; end points refined onto both surfaces.
fn mesh_pairs(
    ma: &SurfaceMesh,
    mb: &SurfaceMesh,
    pa: Option<&Param>,
    pb: Option<&Param>,
    ranges: &[[f64; 2]; 3],
) -> Vec<Seg3> {
    let Some(db) = mb.domain else {
        return Vec::new();
    };
    let bvh = Bvh::build(mb);
    let maps = pa.and_then(param_map).zip(pb.and_then(param_map));
    let mut out = Vec::new();
    let refine = |p: P3, ta: usize, ta_w: &[P3; 3], tb: usize, tb_w: &[P3; 3]| -> P3 {
        let Some((ma_, mb_)) = &maps else {
            return p;
        };
        let (Some(a), Some(b)) = (
            uv_at(ma, ta, barycentric(ta_w, p)),
            uv_at(mb, tb, barycentric(tb_w, p)),
        ) else {
            return p;
        };
        let reach = 2.0 * norm(sub(ta_w[1], ta_w[0])).max(norm(sub(ta_w[2], ta_w[0])));
        onto_both_params(ma_, mb_, [a[0], a[1], b[0], b[1]], reach).unwrap_or(p)
    };
    for ta in 0..ma.triangle_count() {
        let t1 = triangle(ma, ta);
        let lo = [0, 1, 2]
            .map(|k| db.normalize(k, t1.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)));
        let hi = [0, 1, 2]
            .map(|k| db.normalize(k, t1.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max)));
        let mut cands = Vec::new();
        bvh.overlapping(lo, hi, &mut |t| cands.push(t as usize));
        for tb in cands {
            let t2 = triangle(mb, tb);
            if let Some([p, q]) = triangle_pair(&t1, &t2) {
                let s = [refine(p, ta, &t1, tb, &t2), refine(q, ta, &t1, tb, &t2)];
                if s.iter().all(|x| inside(ranges, *x)) {
                    out.push(s);
                }
            }
        }
        if out.len() >= MAX_SEGMENTS {
            break;
        }
    }
    out
}

/// The curves where two surfaces meet, as segments inside the box.
pub fn surface_surface(
    a: &Surface,
    b: &Surface,
    ranges: &[[f64; 2]; 3],
    settings: SliceSettings,
) -> Vec<Seg3> {
    if let (Some(p), Some(f)) = (a.param, b.level)
        && let Some(s) = param_level(p, f, ranges, settings)
    {
        return s;
    }
    if let (Some(p), Some(f)) = (b.param, a.level)
        && let Some(s) = param_level(p, f, ranges, settings)
    {
        return s;
    }
    if let (Some(fa), Some(fb)) = (a.level, b.level) {
        let names = ["x", "y", "z"];
        let (Ok(ta), Ok(tb)) = (Tape::compile(fa, &names), Tape::compile(fb, &names)) else {
            return Vec::new();
        };
        return match (a.mesh, b.mesh) {
            (Some(m), _) => mesh_levels(m, &ta, &tb, ranges),
            (None, Some(m)) => mesh_levels(m, &tb, &ta, ranges),
            _ => Vec::new(),
        };
    }
    match (a.mesh, b.mesh) {
        (Some(ma), Some(mb)) => mesh_pairs(ma, mb, a.param, b.param, ranges),
        _ => Vec::new(),
    }
}

/// Samples of a curve: parameter and point.
fn samples(map: &mut Map<1>, range: [f64; 2]) -> Vec<(f64, P3)> {
    (0..=CURVE_SAMPLES)
        .map(|i| {
            let t = range[0] + (range[1] - range[0]) * i as f64 / CURVE_SAMPLES as f64;
            (t, map.point([t]))
        })
        .collect()
}

/// Newton's method on `p(u, v) − r(t) = 0`.
fn curve_onto_param(pm: &Map<2>, cm: &Map<1>, mut x: [f64; 3], reach: f64) -> Option<(P3, f64)> {
    let start = cm.jet([x[2]]).0;
    for _ in 0..12 {
        let (p, [pu, pv]) = pm.jet([x[0], x[1]]);
        let (r, [rt]) = cm.jet([x[2]]);
        let res = sub(p, r);
        if norm(res) <= 1e-12 * reach {
            return Some((p, x[2]));
        }
        let cols = [pu, pv, rt.map(|v| -v)];
        let a = [0, 1, 2].map(|i| [cols[0][i], cols[1][i], cols[2][i]]);
        let dx = solve(a, res.map(|v| -v))?;
        for k in 0..3 {
            x[k] += dx[k];
        }
        if !x.iter().all(|v| v.is_finite()) || norm(sub(cm.jet([x[2]]).0, start)) > reach {
            return None;
        }
    }
    None
}

/// The points where a curve meets a surface, inside the box.
pub fn curve_surface(c: &Curve, s: &Surface, ranges: &[[f64; 2]; 3]) -> Vec<P3> {
    let Some(mut cm) = curve_map(c) else {
        return Vec::new();
    };
    let diag = diagonal(ranges);
    let mut out = Vec::new();
    if let Some(level) = s.level {
        let g = compose(level, &c.comps);
        // `line_roots` walks a line in (x, y, z): put t on the first coordinate.
        let Ok(tape) = Tape::compile(&g, &[c.param.as_str(), "\u{0}b", "\u{0}c"]) else {
            return out;
        };
        for t in line_roots(&tape, [0.0; 3], [1.0, 0.0, 0.0], c.range) {
            let p = cm.point([t]);
            if finite(p) && inside(ranges, p) {
                push_unique(&mut out, p, 1e-9 * diag);
            }
        }
        return out;
    }
    let (Some(param), Some(mesh)) = (s.param, s.mesh) else {
        return out;
    };
    let (Some(pm), Some(dom)) = (param_map(param), mesh.domain) else {
        return out;
    };
    let bvh = Bvh::build(mesh);
    let pts = samples(&mut cm, c.range);
    for w in pts.windows(2) {
        let ((t0, a), (t1, b)) = (w[0], w[1]);
        if !(finite(a) && finite(b)) {
            continue;
        }
        let o = [0, 1, 2].map(|k| dom.normalize(k, a[k]));
        let d = [0, 1, 2].map(|k| dom.normalize(k, b[k]) - o[k]);
        for h in bvh.line(mesh, o, d) {
            if !(0.0..=1.0).contains(&h.t) {
                continue;
            }
            let Some(uv) = uv_at(mesh, h.tri as usize, h.bary) else {
                continue;
            };
            let t = t0 + (t1 - t0) * h.t;
            let reach = 2.0 * norm(sub(b, a)) + 1e-6 * diag;
            if let Some((p, _)) = curve_onto_param(&pm, &cm, [uv[0], uv[1], t], reach)
                && inside(ranges, p)
            {
                push_unique(&mut out, p, 1e-9 * diag);
            }
        }
    }
    out
}

/// Gauss–Newton on `r₁(t) − r₂(s) = 0` from `(t, s)`; the meeting point if the curves really meet there.
fn curves_meet(a: &Map<1>, b: &Map<1>, mut x: [f64; 2], reach: f64) -> Option<P3> {
    let start = a.jet([x[0]]).0;
    for _ in 0..20 {
        let (p, [pt]) = a.jet([x[0]]);
        let (q, [qs]) = b.jet([x[1]]);
        let r = sub(p, q);
        if norm(r) <= 1e-12 * reach {
            return Some(p);
        }
        let qs = qs.map(|v| -v);
        // Normal equations of J = [p_t, −q_s].
        let m = [[dot(pt, pt), dot(pt, qs)], [dot(qs, pt), dot(qs, qs)]];
        let dx = solve(m, [-dot(pt, r), -dot(qs, r)])?;
        x = [x[0] + dx[0], x[1] + dx[1]];
        if !x.iter().all(|v| v.is_finite()) || norm(sub(a.jet([x[0]]).0, start)) > reach {
            return None;
        }
    }
    let (p, _) = a.jet([x[0]]);
    let (q, _) = b.jet([x[1]]);
    (norm(sub(p, q)) <= 1e-9 * reach).then_some(p)
}

/// Closest points of segments `p0p1` and `q0q1`: parameters in `[0, 1]` and distance.
fn segment_gap(p0: P3, p1: P3, q0: P3, q1: P3) -> (f64, f64, f64) {
    let (d1, d2, r) = (sub(p1, p0), sub(q1, q0), sub(p0, q0));
    let (a, e, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    let (c, b) = (dot(d1, r), dot(d1, d2));
    let den = a * e - b * b;
    let mut s = if den > 1e-300 {
        ((b * f - c * e) / den).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut t = if e > 0.0 { (b * s + f) / e } else { 0.0 };
    if t < 0.0 {
        t = 0.0;
        s = if a > 0.0 {
            (-c / a).clamp(0.0, 1.0)
        } else {
            0.0
        };
    } else if t > 1.0 {
        t = 1.0;
        s = if a > 0.0 {
            ((b - c) / a).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
    let gap = norm(sub(lerp(p0, p1, s), lerp(q0, q1, t)));
    (s, t, gap)
}

/// The points where two curves meet, inside the box.
pub fn curve_curve(a: &Curve, b: &Curve, ranges: &[[f64; 2]; 3]) -> Vec<P3> {
    let (Some(mut ma), Some(mut mb)) = (curve_map(a), curve_map(b)) else {
        return Vec::new();
    };
    let diag = diagonal(ranges);
    let (sa, sb) = (samples(&mut ma, a.range), samples(&mut mb, b.range));
    // Grid of b's segments over the box.
    const CELLS: usize = 32;
    let cell = |p: P3| -> [i64; 3] {
        [0, 1, 2].map(|k| {
            let [lo, hi] = ranges[k];
            (((p[k] - lo) / (hi - lo) * CELLS as f64).floor() as i64).clamp(-1, CELLS as i64)
        })
    };
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut longest = 0.0f64;
    for (i, w) in sb.windows(2).enumerate() {
        let (p, q) = (w[0].1, w[1].1);
        if !(finite(p) && finite(q)) {
            continue;
        }
        longest = longest.max(norm(sub(p, q)));
        let (c0, c1) = (cell(p), cell(q));
        for x in c0[0].min(c1[0])..=c0[0].max(c1[0]) {
            for y in c0[1].min(c1[1])..=c0[1].max(c1[1]) {
                for z in c0[2].min(c1[2])..=c0[2].max(c1[2]) {
                    grid.entry([x, y, z]).or_default().push(i);
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for w in sa.windows(2) {
        let ((t0, p0), (t1, p1)) = (w[0], w[1]);
        if !(finite(p0) && finite(p1)) {
            continue;
        }
        let (c0, c1) = (cell(p0), cell(p1));
        seen.clear();
        for x in c0[0].min(c1[0]) - 1..=c0[0].max(c1[0]) + 1 {
            for y in c0[1].min(c1[1]) - 1..=c0[1].max(c1[1]) + 1 {
                for z in c0[2].min(c1[2]) - 1..=c0[2].max(c1[2]) + 1 {
                    if let Some(v) = grid.get(&[x, y, z]) {
                        seen.extend_from_slice(v);
                    }
                }
            }
        }
        seen.sort_unstable();
        seen.dedup();
        let near = norm(sub(p1, p0)).max(longest);
        for &j in &seen {
            let ((s0, q0), (s1, q1)) = (sb[j], sb[j + 1]);
            let (u, v, gap) = segment_gap(p0, p1, q0, q1);
            if gap > near {
                continue;
            }
            let x = [t0 + (t1 - t0) * u, s0 + (s1 - s0) * v];
            if let Some(p) = curves_meet(&ma, &mb, x, 4.0 * near + 1e-6 * diag)
                && inside(ranges, p)
            {
                push_unique(&mut out, p, 1e-7 * diag);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    // REQ: D-71
    use super::*;
    use nablab_math::parse_expr;

    fn e(s: &str) -> Expr {
        parse_expr(s).unwrap()
    }

    const BOX: [[f64; 2]; 3] = [[-3.0, 3.0]; 3];

    #[test]
    fn solve_small_systems() {
        let x = solve([[2.0, 1.0], [1.0, 3.0]], [3.0, 5.0]).unwrap();
        assert!((x[0] - 0.8).abs() < 1e-12 && (x[1] - 1.4).abs() < 1e-12);
        assert!(solve([[1.0, 2.0], [2.0, 4.0]], [1.0, 2.0]).is_none());
    }

    #[test]
    fn triangles_cut_each_other_along_a_segment() {
        let t1 = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
        let t2 = [[0.0, -2.0, -1.0], [0.0, 2.0, -1.0], [0.0, 0.0, 1.0]];
        let [p, q] = triangle_pair(&t1, &t2).unwrap();
        for x in [p, q] {
            assert!(x[0].abs() < 1e-12 && x[2].abs() < 1e-12);
        }
        assert!((p[1] - q[1]).abs() > 0.5);
        let far = t2.map(|v| [v[0] + 5.0, v[1], v[2]]);
        assert!(triangle_pair(&t1, &far).is_none());
    }

    #[test]
    fn curves_meet_only_where_they_really_cross() {
        let a = Curve::line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [-3.0, 3.0]);
        let b = Curve {
            param: "t".into(),
            comps: [e("cos(t)"), e("sin(t)"), e("0")],
            range: [0.0, 6.3],
        };
        let mut pts = curve_curve(&a, &b, &BOX);
        pts.sort_by(|p, q| p[0].total_cmp(&q[0]));
        assert_eq!(pts.len(), 2, "{pts:?}");
        assert!((pts[0][0] + 1.0).abs() < 1e-9 && (pts[1][0] - 1.0).abs() < 1e-9);
        // Skew lines don't meet.
        let c = Curve::line([0.0, 0.0, 0.5], [0.0, 1.0, 0.0], [-3.0, 3.0]);
        assert!(curve_curve(&a, &c, &BOX).is_empty());
    }
}
