//! Plane slices and projections (REQ: UI-6; D-10, D-19; overview §7).
//!
//! A plane `n · p = c` gets an orthonormal basis `(s, t)` — the real axes when the plane is axis-aligned (`z = c` →
//! x, y; `x = c` → y, z; `y = c` → x, z), otherwise `t` is the steepest "up" direction in the plane. Curves on the
//! plane are produced in plane coordinates `(s, t)`:
//! - **slices** of zero sets `F(x, y, z) = 0` (explicit surfaces as `dep − f`): `G(s, t) = F(o + s·ŝ + t·t̂)` is
//!   contoured on a 2D lattice whose cells are first pruned with interval arithmetic, then marching squares with
//!   bisected crossings (poles and jumps rejected);
//! - slices of **parametric surfaces**: the same contouring of `g(u, v) = n · p(u, v) − c` in parameter space, each
//!   crossing mapped to the plane;
//! - **curve crossings**: points where a parametric curve passes through the plane;
//! - **contour stacks**: slices at several offsets, all drawn on the plane;
//! - **shadows** (orthogonal projections): curves' segments and surfaces' triangles projected onto the plane, with the
//!   surface **silhouette** (where the normal is perpendicular to the plane's normal) as its outline.

use nablab_math::{Interval, Num, Tape};

use crate::fxhash::FxHashMap as HashMap;
use crate::mesh::SurfaceMesh;

type P3 = [f64; 3];
type P2 = [f64; 2];
/// A lattice edge, as its two end nodes.
type Edge = ((u32, u32), (u32, u32));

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

fn unit(v: P3) -> Option<P3> {
    let l = dot(v, v).sqrt();
    (l.is_finite() && l > 0.0).then(|| v.map(|x| x / l))
}

/// The plane `normal · p = offset` with a unit normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub normal: P3,
    pub offset: f64,
}

/// Orthonormal frame of a plane: `p = origin + s·ŝ + t·t̂`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Basis {
    pub origin: P3,
    pub s: P3,
    pub t: P3,
    /// World axis names of `s` and `t` when the plane is axis-aligned.
    pub names: Option<[&'static str; 2]>,
}

impl Plane {
    /// `None` for a zero or non-finite normal.
    pub fn new(normal: P3, offset: f64) -> Option<Self> {
        let l = dot(normal, normal).sqrt();
        (l.is_finite() && l > 0.0 && offset.is_finite()).then(|| Self {
            normal: normal.map(|v| v / l),
            offset: offset / l,
        })
    }

    /// Signed distance of `p` from the plane.
    pub fn distance(&self, p: P3) -> f64 {
        dot(self.normal, p) - self.offset
    }

    /// The same plane moved by `delta` along its normal.
    pub fn shifted(&self, delta: f64) -> Self {
        Self {
            offset: self.offset + delta,
            ..*self
        }
    }

    pub fn basis(&self) -> Basis {
        let n = self.normal;
        let origin = n.map(|v| v * self.offset);
        let axis = |k: usize| {
            let mut e = [0.0; 3];
            e[k] = 1.0;
            e
        };
        let aligned = |k: usize| n[k].abs() > 1.0 - 1e-12;
        let (s, t, names) = if aligned(2) {
            (axis(0), axis(1), Some(["x", "y"]))
        } else if aligned(0) {
            (axis(1), axis(2), Some(["y", "z"]))
        } else if aligned(1) {
            (axis(0), axis(2), Some(["x", "z"]))
        } else {
            // t̂: the in-plane direction closest to +z; ŝ = t̂ × n̂ so that ŝ × t̂ = n̂.
            let up = [0.0, 0.0, 1.0];
            let t = unit([0, 1, 2].map(|k| up[k] - n[k] * n[2])).unwrap_or([1.0, 0.0, 0.0]);
            let s = cross(t, n);
            (s, t, None)
        };
        Basis {
            origin,
            s,
            t,
            names,
        }
    }
}

impl Basis {
    pub fn to_plane(&self, p: P3) -> P2 {
        let d = [0, 1, 2].map(|k| p[k] - self.origin[k]);
        [dot(d, self.s), dot(d, self.t)]
    }

    pub fn from_plane(&self, q: P2) -> P3 {
        [0, 1, 2].map(|k| self.origin[k] + q[0] * self.s[k] + q[1] * self.t[k])
    }

    /// The plane-coordinate rectangle covering the plane's intersection with a world box (`None` if they miss).
    pub fn rect_in_box(&self, plane: &Plane, ranges: &[[f64; 2]; 3]) -> Option<[[f64; 2]; 2]> {
        // Intersect the plane with the 12 box edges.
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        let corner = |m: usize| [0, 1, 2].map(|k| ranges[k][(m >> k) & 1]);
        for a in 0..8usize {
            for k in 0..3 {
                if a >> k & 1 == 1 {
                    continue;
                }
                let (p, q) = (corner(a), corner(a | 1 << k));
                let (dp, dq) = (plane.distance(p), plane.distance(q));
                if (dp <= 0.0) != (dq <= 0.0) || dp == 0.0 {
                    let f = if dq == dp { 0.0 } else { dp / (dp - dq) };
                    let x = self.to_plane([0, 1, 2].map(|i| p[i] + (q[i] - p[i]) * f));
                    for i in 0..2 {
                        lo[i] = lo[i].min(x[i]);
                        hi[i] = hi[i].max(x[i]);
                    }
                }
            }
        }
        (lo[0] < hi[0] && lo[1] < hi[1]).then_some([[lo[0], hi[0]], [lo[1], hi[1]]])
    }
}

/// Contouring resolution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliceSettings {
    /// Cells per side of the initial grid.
    pub base: u32,
    /// Halvings below it (the finest cells are contoured).
    pub depth: u32,
}

impl Default for SliceSettings {
    fn default() -> Self {
        Self { base: 64, depth: 3 }
    }
}

/// A scalar field on a 2D domain, with an interval enclosure and a map of the domain to plane coordinates.
pub(crate) trait Field {
    fn value(&mut self, a: f64, b: f64) -> f64;
    fn bound(&mut self, a: Interval, b: Interval) -> Interval;
    fn map(&mut self, a: f64, b: f64) -> Option<P2>;
}

/// `G(s, t) = F(o + s·ŝ + t·t̂)` for a zero set.
struct PlaneField<'a> {
    tape: &'a Tape,
    basis: Basis,
    regs: Vec<f64>,
    iregs: Vec<Interval>,
}

impl Field for PlaneField<'_> {
    fn value(&mut self, a: f64, b: f64) -> f64 {
        let p = self.basis.from_plane([a, b]);
        self.tape.eval_with(&p, &mut self.regs)
    }

    fn bound(&mut self, a: Interval, b: Interval) -> Interval {
        let bs = self.basis;
        let p = [0, 1, 2].map(|k| {
            Interval::cst(bs.origin[k])
                .add(a.mul(Interval::cst(bs.s[k])))
                .add(b.mul(Interval::cst(bs.t[k])))
        });
        self.tape.eval_with(&p, &mut self.iregs)
    }

    fn map(&mut self, a: f64, b: f64) -> Option<P2> {
        Some([a, b])
    }
}

/// `g(u, v) = n · p(u, v) − c` for a parametric surface.
struct ParamField<'a> {
    tapes: &'a [Tape; 3],
    plane: Plane,
    basis: Basis,
    regs: Vec<f64>,
    iregs: Vec<Interval>,
}

impl ParamField<'_> {
    fn point(&mut self, u: f64, v: f64) -> P3 {
        [0, 1, 2].map(|k| self.tapes[k].eval_with(&[u, v], &mut self.regs))
    }
}

impl Field for ParamField<'_> {
    fn value(&mut self, a: f64, b: f64) -> f64 {
        let p = self.point(a, b);
        self.plane.distance(p)
    }

    fn bound(&mut self, a: Interval, b: Interval) -> Interval {
        let n = self.plane.normal;
        let mut acc = Interval::cst(-self.plane.offset);
        for k in 0..3 {
            let c = self.tapes[k].eval_with(&[a, b], &mut self.iregs);
            acc = acc.add(c.mul(Interval::cst(n[k])));
        }
        acc
    }

    fn map(&mut self, a: f64, b: f64) -> Option<P2> {
        let p = self.point(a, b);
        p.iter()
            .all(|v| v.is_finite())
            .then(|| self.basis.to_plane(p))
    }
}

/// Marching squares on the finest cells of an interval-pruned grid over `rect`.
pub(crate) fn contour(
    field: &mut dyn Field,
    rect: [[f64; 2]; 2],
    settings: SliceSettings,
) -> Vec<[P2; 2]> {
    let base = settings.base.max(1);
    let depth = settings.depth.min(10);
    let n = base << depth;
    let coord = |axis: usize, k: u32| {
        let [lo, hi] = rect[axis];
        lo + (hi - lo) * f64::from(k) / f64::from(n)
    };
    let mut values: HashMap<(u32, u32), f64> = HashMap::default();
    let mut crossings: HashMap<Edge, Option<P2>> = HashMap::default();
    let mut out = Vec::new();
    let size0 = 1u32 << depth;
    let mut stack: Vec<(u32, u32, u32)> = Vec::new();
    for j in 0..base {
        for i in 0..base {
            stack.push((i * size0, j * size0, size0));
        }
    }
    while let Some((i, j, size)) = stack.pop() {
        let a = Interval::new(coord(0, i), coord(0, i + size));
        let b = Interval::new(coord(1, j), coord(1, j + size));
        let iv = field.bound(a, b);
        if iv.is_empty() || !iv.contains_zero() {
            continue;
        }
        if size > 1 {
            let h = size / 2;
            for (di, dj) in [(0, 0), (h, 0), (0, h), (h, h)] {
                stack.push((i + di, j + dj, h));
            }
            continue;
        }
        // Finest cell: corners ccw from (i, j).
        let keys = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
        let mut v = [0.0; 4];
        for (m, k) in keys.iter().enumerate() {
            v[m] = *values
                .entry(*k)
                .or_insert_with(|| field.value(coord(0, k.0), coord(1, k.1)));
        }
        let mut pts: Vec<(usize, P2)> = Vec::with_capacity(4);
        for e in 0..4 {
            let (p, q) = (keys[e], keys[(e + 1) % 4]);
            let (fp, fq) = (v[e], v[(e + 1) % 4]);
            if !fp.is_finite() || !fq.is_finite() || (fp < 0.0) == (fq < 0.0) {
                continue;
            }
            let key = if p < q { (p, q) } else { (q, p) };
            let x = *crossings.entry(key).or_insert_with(|| {
                let (a0, b0) = (coord(0, key.0.0), coord(1, key.0.1));
                let (a1, b1) = (coord(0, key.1.0), coord(1, key.1.1));
                let f0 = if key.0 == p { fp } else { fq };
                let f1 = if key.0 == p { fq } else { fp };
                crossing(field, [a0, b0], [a1, b1], f0, f1)
            });
            if let Some(x) = x {
                pts.push((e, x));
            }
        }
        match pts.len() {
            2 => out.push([pts[0].1, pts[1].1]),
            4 => {
                // Saddle: pair the crossings so that the centre's sign is respected.
                let c = field.value(coord(0, i) + 0.5 * (coord(0, i + 1) - coord(0, i)), {
                    coord(1, j) + 0.5 * (coord(1, j + 1) - coord(1, j))
                });
                if (c < 0.0) == (v[0] < 0.0) {
                    out.push([pts[0].1, pts[1].1]);
                    out.push([pts[2].1, pts[3].1]);
                } else {
                    out.push([pts[0].1, pts[3].1]);
                    out.push([pts[1].1, pts[2].1]);
                }
            }
            _ => {}
        }
    }
    out
}

/// Root of the field on a cell edge by bisection, mapped to the plane; `None` at a pole or jump.
fn crossing(field: &mut dyn Field, p: P2, q: P2, fp: f64, fq: f64) -> Option<P2> {
    let at = |s: f64| [p[0] + (q[0] - p[0]) * s, p[1] + (q[1] - p[1]) * s];
    let (mut s0, mut s1, mut f0, mut f1) = (0.0f64, 1.0f64, fp, fq);
    for _ in 0..24 {
        let sm = 0.5 * (s0 + s1);
        let m = at(sm);
        let fm = field.value(m[0], m[1]);
        if !fm.is_finite() {
            return None;
        }
        if (fm < 0.0) == (f0 < 0.0) {
            s0 = sm;
            f0 = fm;
        } else {
            s1 = sm;
            f1 = fm;
        }
    }
    if f0.abs().max(f1.abs()) > 0.05 * fp.abs().max(fq.abs()) {
        return None;
    }
    let s = if f1 != f0 {
        s0 + (s1 - s0) * f0 / (f0 - f1)
    } else {
        0.5 * (s0 + s1)
    };
    let x = at(s.clamp(s0, s1));
    field.map(x[0], x[1])
}

/// Slice of the zero set `F = 0` (`tape` computes `F(x, y, z)`) by the plane, over `rect` in plane coordinates.
pub fn slice_zero_set(
    tape: &Tape,
    plane: &Plane,
    rect: [[f64; 2]; 2],
    settings: SliceSettings,
) -> Vec<[P2; 2]> {
    let mut field = PlaneField {
        tape,
        basis: plane.basis(),
        regs: Vec::new(),
        iregs: Vec::new(),
    };
    contour(&mut field, rect, settings)
}

/// Slice of the parametric surface `p(u, v)` (`tapes` compute x, y, z from (u, v)) over the parameter rectangle.
pub fn slice_parametric(
    tapes: &[Tape; 3],
    uv: [[f64; 2]; 2],
    plane: &Plane,
    settings: SliceSettings,
) -> Vec<[P2; 2]> {
    let mut field = ParamField {
        tapes,
        plane: *plane,
        basis: plane.basis(),
        regs: Vec::new(),
        iregs: Vec::new(),
    };
    contour(&mut field, uv, settings)
}

/// Points where the curve `r(t)` (`tapes` compute x, y, z from t) crosses the plane, in plane coordinates.
pub fn curve_crossings(tapes: &[Tape; 3], range: [f64; 2], plane: &Plane) -> Vec<P2> {
    let mut regs = Vec::new();
    let mut point = |t: f64| [0, 1, 2].map(|k| tapes[k].eval_with(&[t], &mut regs));
    let basis = plane.basis();
    let n = 4096;
    let mut out: Vec<P2> = Vec::new();
    let mut prev: Option<(f64, f64)> = None;
    for k in 0..=n {
        let t = range[0] + (range[1] - range[0]) * f64::from(k) / f64::from(n);
        let h = plane.distance(point(t));
        if let Some((tp, hp)) = prev
            && hp.is_finite()
            && h.is_finite()
            && ((hp < 0.0) != (h < 0.0) || h == 0.0)
        {
            let (mut a, mut b, mut fa) = (tp, t, hp);
            for _ in 0..50 {
                let m = 0.5 * (a + b);
                let fm = plane.distance(point(m));
                if (fm < 0.0) == (fa < 0.0) {
                    a = m;
                    fa = fm;
                } else {
                    b = m;
                }
            }
            let r = 0.5 * (a + b);
            let p = point(r);
            if plane.distance(p).abs() <= 1e-6 * (1.0 + hp.abs().max(h.abs())) {
                let q = basis.to_plane(p);
                if !out
                    .iter()
                    .any(|o| (o[0] - q[0]).abs() + (o[1] - q[1]).abs() < 1e-9)
                {
                    out.push(q);
                }
            }
        }
        prev = Some((t, h));
    }
    out
}

/// A mesh vertex in world coordinates.
fn world(mesh: &SurfaceMesh, i: usize) -> P3 {
    mesh.world_position(i)
}

/// Mesh-line segments (e.g. a curve) projected onto the plane.
pub fn project_lines(mesh: &SurfaceMesh, plane: &Plane) -> Vec<[P2; 2]> {
    let basis = plane.basis();
    let d = mesh.domain;
    mesh.lines
        .iter()
        .map(|seg| {
            seg.map(|p| {
                let w: P3 = match &d {
                    Some(d) => [0, 1, 2].map(|k| d.denormalize(k, f64::from(p[k]))),
                    None => p.map(f64::from),
                };
                basis.to_plane(w)
            })
        })
        .collect()
}

/// A surface mesh's triangles projected onto the plane (the shadow region when filled).
pub fn project_triangles(mesh: &SurfaceMesh, plane: &Plane) -> Vec<[P2; 3]> {
    let basis = plane.basis();
    mesh.indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| t.map(|i| basis.to_plane(world(mesh, i as usize))))
        .collect()
}

/// The silhouette of a surface seen along the plane's normal (where the surface normal is perpendicular to it),
/// projected onto the plane: the outline of the shadow region.
pub fn silhouette(mesh: &SurfaceMesh, plane: &Plane) -> Vec<[P2; 2]> {
    let basis = plane.basis();
    let Some(d) = mesh.domain else {
        return Vec::new();
    };
    // World normal ∝ frame normal / half-range per axis.
    let h: Vec<f64> = mesh
        .normals
        .iter()
        .map(|n| {
            (0..3)
                .map(|k| plane.normal[k] * f64::from(n[k]) / d.half(k))
                .sum()
        })
        .collect();
    let mut out = Vec::new();
    for t in mesh.indices.as_chunks::<3>().0 {
        let mut pts: Vec<P2> = Vec::with_capacity(2);
        for e in 0..3 {
            let (a, b) = (t[e] as usize, t[(e + 1) % 3] as usize);
            let (ha, hb) = (h[a], h[b]);
            if (ha < 0.0) != (hb < 0.0) {
                let f = ha / (ha - hb);
                let (pa, pb) = (world(mesh, a), world(mesh, b));
                pts.push(basis.to_plane([0, 1, 2].map(|k| pa[k] + (pb[k] - pa[k]) * f)));
            }
        }
        if let [p, q] = pts[..] {
            out.push([p, q]);
        }
    }
    out
}
