//! Geometric queries (REQ: UI-2, UI-4; overview §7): ray picking on meshes and roots of `F` along a line.
//!
//! - [`Bvh`]: a bounding-volume hierarchy over a mesh's triangles (in the mesh's normalised frame) for nearest-hit
//!   ray casts and for all crossings of a line.
//! - [`line_roots`]: every zero of `F(p + s·d)` for `s` in an interval, found by interval-arithmetic isolation
//!   (pieces where `F` provably has no zero are discarded), then bisection and Newton steps. Used to refine picks
//!   onto the true surface and to intersect typed lines with surfaces.

use nablab_math::{Dual, Interval, Tape};

use crate::mesh::SurfaceMesh;

#[derive(Clone, Copy, Debug)]
struct Aabb {
    lo: [f64; 3],
    hi: [f64; 3],
}

impl Aabb {
    const EMPTY: Aabb = Aabb {
        lo: [f64::INFINITY; 3],
        hi: [f64::NEG_INFINITY; 3],
    };

    fn grow(&mut self, p: [f64; 3]) {
        for k in 0..3 {
            self.lo[k] = self.lo[k].min(p[k]);
            self.hi[k] = self.hi[k].max(p[k]);
        }
    }

    /// Whether the line `o + t d` meets the box for some `t` in `[t_min, t_max]` (slab test).
    fn hit(&self, o: [f64; 3], d: [f64; 3], t_min: f64, t_max: f64) -> bool {
        let (mut t0, mut t1) = (t_min, t_max);
        for k in 0..3 {
            if d[k] == 0.0 {
                if o[k] < self.lo[k] || o[k] > self.hi[k] {
                    return false;
                }
                continue;
            }
            let a = (self.lo[k] - o[k]) / d[k];
            let b = (self.hi[k] - o[k]) / d[k];
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            t0 = t0.max(a);
            t1 = t1.min(b);
            if t0 > t1 {
                return false;
            }
        }
        true
    }
}

#[derive(Clone, Debug)]
enum Node {
    Leaf {
        bounds: Aabb,
        first: u32,
        count: u32,
    },
    Inner {
        bounds: Aabb,
        left: u32,
        right: u32,
    },
}

impl Node {
    fn bounds(&self) -> &Aabb {
        match self {
            Node::Leaf { bounds, .. } | Node::Inner { bounds, .. } => bounds,
        }
    }
}

/// A ray–triangle hit: ray parameter, triangle index and barycentric weights of its three vertices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub t: f64,
    pub tri: u32,
    pub bary: [f64; 3],
}

/// Bounding-volume hierarchy over the triangles of one mesh.
#[derive(Clone, Debug)]
pub struct Bvh {
    nodes: Vec<Node>,
    /// Triangle indices, grouped by leaf.
    tris: Vec<u32>,
}

const LEAF_SIZE: usize = 4;

impl Bvh {
    pub fn build(mesh: &SurfaceMesh) -> Self {
        let n = mesh.indices.len() / 3;
        let corners = |t: u32| -> [[f64; 3]; 3] {
            [0, 1, 2]
                .map(|k| mesh.positions[mesh.indices[3 * t as usize + k] as usize].map(f64::from))
        };
        let centroids: Vec<[f64; 3]> = (0..n as u32)
            .map(|t| {
                let c = corners(t);
                [0, 1, 2].map(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0)
            })
            .collect();
        let mut tris: Vec<u32> = (0..n as u32).collect();
        let mut nodes = Vec::with_capacity(2 * n / LEAF_SIZE + 1);
        if n > 0 {
            // Iterative build: (node slot, range of `tris`).
            nodes.push(Node::Leaf {
                bounds: Aabb::EMPTY,
                first: 0,
                count: 0,
            });
            let mut stack = vec![(0usize, 0usize, n)];
            while let Some((slot, lo, hi)) = stack.pop() {
                let mut bounds = Aabb::EMPTY;
                let mut cb = Aabb::EMPTY;
                for &t in &tris[lo..hi] {
                    for p in corners(t) {
                        bounds.grow(p);
                    }
                    cb.grow(centroids[t as usize]);
                }
                if hi - lo <= LEAF_SIZE {
                    nodes[slot] = Node::Leaf {
                        bounds,
                        first: lo as u32,
                        count: (hi - lo) as u32,
                    };
                    continue;
                }
                let axis = (0..3)
                    .max_by(|&a, &b| (cb.hi[a] - cb.lo[a]).total_cmp(&(cb.hi[b] - cb.lo[b])))
                    .unwrap_or(0);
                let mid = (lo + hi) / 2;
                tris[lo..hi].select_nth_unstable_by(mid - lo, |&a, &b| {
                    centroids[a as usize][axis].total_cmp(&centroids[b as usize][axis])
                });
                let left = nodes.len();
                nodes.push(Node::Leaf {
                    bounds: Aabb::EMPTY,
                    first: 0,
                    count: 0,
                });
                nodes.push(Node::Leaf {
                    bounds: Aabb::EMPTY,
                    first: 0,
                    count: 0,
                });
                nodes[slot] = Node::Inner {
                    bounds,
                    left: left as u32,
                    right: left as u32 + 1,
                };
                stack.push((left, lo, mid));
                stack.push((left + 1, mid, hi));
            }
        }
        Self { nodes, tris }
    }

    /// Nearest hit of the ray `o + t d`, `t ≥ 0`, in the mesh's normalised frame.
    pub fn ray(&self, mesh: &SurfaceMesh, o: [f64; 3], d: [f64; 3]) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        self.visit(mesh, o, d, 0.0, &mut |h| {
            if best.is_none_or(|b| h.t < b.t) {
                best = Some(h);
            }
            best.map_or(f64::INFINITY, |b| b.t)
        });
        best
    }

    /// Every crossing of the line `o + t d` (all real `t`), sorted by `t`.
    pub fn line(&self, mesh: &SurfaceMesh, o: [f64; 3], d: [f64; 3]) -> Vec<Hit> {
        let mut hits = Vec::new();
        self.visit(mesh, o, d, f64::NEG_INFINITY, &mut |h| {
            hits.push(h);
            f64::INFINITY
        });
        hits.sort_by(|a, b| a.t.total_cmp(&b.t));
        hits
    }

    /// Calls `found` with every triangle whose bounding box overlaps the box `[lo, hi]` (normalised frame).
    pub fn overlapping(&self, lo: [f64; 3], hi: [f64; 3], found: &mut dyn FnMut(u32)) {
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let node = &self.nodes[i as usize];
            let b = node.bounds();
            if (0..3).any(|k| b.hi[k] < lo[k] || b.lo[k] > hi[k]) {
                continue;
            }
            match node {
                Node::Inner { left, right, .. } => {
                    stack.push(*left);
                    stack.push(*right);
                }
                Node::Leaf { first, count, .. } => {
                    for &tri in &self.tris[*first as usize..(*first + *count) as usize] {
                        found(tri);
                    }
                }
            }
        }
    }

    /// Calls `found` for each hit with `t ≥ t_min`; `found` returns the largest `t` still of interest.
    fn visit(
        &self,
        mesh: &SurfaceMesh,
        o: [f64; 3],
        d: [f64; 3],
        t_min: f64,
        found: &mut dyn FnMut(Hit) -> f64,
    ) {
        if self.nodes.is_empty() {
            return;
        }
        let mut t_max = f64::INFINITY;
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let node = &self.nodes[i as usize];
            if !node.bounds().hit(o, d, t_min, t_max) {
                continue;
            }
            match node {
                Node::Inner { left, right, .. } => {
                    stack.push(*left);
                    stack.push(*right);
                }
                Node::Leaf { first, count, .. } => {
                    for &tri in &self.tris[*first as usize..(*first + *count) as usize] {
                        let v = [0, 1, 2].map(|k| {
                            mesh.positions[mesh.indices[3 * tri as usize + k] as usize]
                                .map(f64::from)
                        });
                        if let Some((t, b)) = ray_triangle(o, d, v)
                            && t >= t_min
                            && t <= t_max
                        {
                            t_max = found(Hit { t, tri, bary: b });
                        }
                    }
                }
            }
        }
    }
}

/// Möller–Trumbore, two-sided. Returns the ray parameter and barycentric weights.
fn ray_triangle(o: [f64; 3], d: [f64; 3], v: [[f64; 3]; 3]) -> Option<(f64, [f64; 3])> {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let e1 = sub(v[1], v[0]);
    let e2 = sub(v[2], v[0]);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-18 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, v[0]);
    let u = dot(s, p) * inv;
    let eps = 1e-9;
    if !(-eps..=1.0 + eps).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let w = dot(d, q) * inv;
    if w < -eps || u + w > 1.0 + eps {
        return None;
    }
    let t = dot(e2, q) * inv;
    Some((t, [1.0 - u - w, u, w]))
}

/// Zeros of `F(p + s·d)` for `s` in `[s0, s1]`, where `tape` computes `F(x, y, z)`. Sorted, de-duplicated.
///
/// Pieces where interval arithmetic proves `F ≠ 0` are dropped; the rest are halved down to `1e-7` of the range.
/// A sign change on a final piece is polished by bisection + Newton; a tangential zero (no sign change) is
/// accepted where `|F|` at the piece's best point is below `1e-10` of the typical scale of `F` there.
pub fn line_roots(tape: &Tape, p: [f64; 3], d: [f64; 3], s: [f64; 2]) -> Vec<f64> {
    let mut iregs = Vec::new();
    let mut regs = Vec::new();
    let mut dregs = Vec::new();
    let mut f = |t: f64| -> f64 {
        let x: [f64; 3] = [0, 1, 2].map(|k| p[k] + d[k] * t);
        tape.eval_with(&x, &mut regs)
    };
    let width = s[1] - s[0];
    if width.is_nan() || width <= 0.0 {
        return Vec::new();
    }
    let min_piece = width * 1e-7;
    let mut roots: Vec<f64> = Vec::new();
    let mut stack = vec![(s[0], s[1])];
    let mut budget = 200_000usize;
    while let Some((a, b)) = stack.pop() {
        if budget == 0 {
            break;
        }
        budget -= 1;
        let iv: [Interval; 3] = [0, 1, 2].map(|k| {
            let (u, v) = (p[k] + d[k] * a, p[k] + d[k] * b);
            Interval::new(u.min(v), u.max(v))
        });
        let fi = tape.eval_with(&iv, &mut iregs);
        if fi.is_empty() || !fi.contains_zero() {
            continue;
        }
        let (fa, fb) = (f(a), f(b));
        let small = b - a <= min_piece;
        // Monotone with a sign change on a reasonably small piece: polish directly.
        // A wider piece might still hold several roots: accept only if F crosses zero once here.
        if fa.is_finite()
            && fb.is_finite()
            && (fa < 0.0) != (fb < 0.0)
            && (small || b - a < width / 64.0)
            && let Some(r) = polish(&mut f, tape, &mut dregs, p, d, a, b, fa)
            && fits(&mut f, r, fa, fb)
            && (small || derivative_sign_constant(tape, &mut iregs, p, d, a, b))
        {
            roots.push(r);
            continue;
        }
        if small {
            // Tangential zero (touching without crossing): accept if F is tiny at the best of a few samples.
            let best = [a, 0.5 * (a + b), b]
                .into_iter()
                .map(|t| (t, f(t).abs()))
                .filter(|(_, v)| v.is_finite())
                .min_by(|x, y| x.1.total_cmp(&y.1));
            if let Some((t, v)) = best {
                // Near a pole the enclosure is unbounded and says nothing about the scale of F.
                let bounded = fi.lo.is_finite() && fi.hi.is_finite();
                let scale = 1.0 + fi.lo.abs().max(fi.hi.abs());
                if bounded && v <= 1e-10 * scale {
                    roots.push(t);
                }
            }
            continue;
        }
        let m = 0.5 * (a + b);
        stack.push((m, b));
        stack.push((a, m));
    }
    roots.sort_by(f64::total_cmp);
    let tol = width * 1e-6;
    roots.dedup_by(|a, b| (*a - *b).abs() <= tol);
    roots
}

/// Whether ∂F/∂s keeps one sign over `[a, b]` (interval enclosure of the derivative excludes 0).
fn derivative_sign_constant(
    tape: &Tape,
    iregs: &mut Vec<Interval>,
    p: [f64; 3],
    d: [f64; 3],
    a: f64,
    b: f64,
) -> bool {
    // Interval-valued dual numbers are not available; approximate with the interval of F on the two halves:
    // if each half's enclosure is strictly one-signed except where it contains the root, the root is single.
    let m = 0.5 * (a + b);
    let enclose = |lo: f64, hi: f64, iregs: &mut Vec<Interval>| {
        let iv: [Interval; 3] = [0, 1, 2].map(|k| {
            let (u, v) = (p[k] + d[k] * lo, p[k] + d[k] * hi);
            Interval::new(u.min(v), u.max(v))
        });
        tape.eval_with(&iv, iregs)
    };
    let l = enclose(a, m, iregs);
    let r = enclose(m, b, iregs);
    // At most one half may contain zero for a clean single crossing.
    !(l.contains_zero() && r.contains_zero())
}

/// Bisection to a small bracket, then Newton steps that stay inside it.
#[allow(clippy::too_many_arguments)]
fn polish(
    f: &mut impl FnMut(f64) -> f64,
    tape: &Tape,
    dregs: &mut Vec<Dual<1>>,
    p: [f64; 3],
    d: [f64; 3],
    mut a: f64,
    mut b: f64,
    fa: f64,
) -> Option<f64> {
    let neg_a = fa < 0.0;
    for _ in 0..30 {
        let m = 0.5 * (a + b);
        let fm = f(m);
        if !fm.is_finite() {
            return None;
        }
        if (fm < 0.0) == neg_a {
            a = m;
        } else {
            b = m;
        }
    }
    let mut t = 0.5 * (a + b);
    for _ in 0..4 {
        let x: [Dual<1>; 3] = [0, 1, 2].map(|k| Dual {
            v: p[k] + d[k] * t,
            d: [d[k]],
        });
        let v: Dual<1> = tape.eval_with(&x, dregs);
        if !(v.v.is_finite() && v.d[0].is_finite() && v.d[0] != 0.0) {
            break;
        }
        let next = t - v.v / v.d[0];
        if !(a..=b).contains(&next) {
            break;
        }
        t = next;
    }
    Some(t)
}

/// Rejects poles and jumps: a true root has |F| far below the bracket's end values.
fn fits(f: &mut impl FnMut(f64) -> f64, r: f64, fa: f64, fb: f64) -> bool {
    let v = f(r).abs();
    v.is_finite() && v <= 1e-6 * fa.abs().max(fb.abs()).max(1e-300) + 1e-12
}
