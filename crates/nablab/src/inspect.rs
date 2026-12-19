//! Inspection (REQ: UI-2, UI-3, UI-4; overview §7): picking a surface point under the cursor (refined onto the
//! exact surface), typed points' membership of each surface, and typed lines' intersections with each surface.
//!
//! Picking casts the camera ray against each visible surface's mesh (BVH, built once per mesh) and refines the
//! nearest hit: along the ray with interval root isolation for explicit/implicit surfaces, or by Newton's method
//! in (u, v, t) for parametric ones. Point and line results are cached per row and recomputed only when their inputs
//! change.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::Color32;
use nablab_math::{Axis, Dual, Expr, Plot, Tape};
use nablab_mesh::{Bvh, SurfaceMesh, line_roots};

use crate::jobs::MeshJobs;
use crate::ranges::ViewBox;
use crate::render::SceneObject;
use crate::state::Document;

/// Diameter of intersection markers and the pinned-probe marker, in points.
pub const MARKER_PT: f32 = 8.0;
/// Bit set in the scene-object id of a row's markers (the row's own object uses the plain id).
pub const MARKER_ID_BIT: u64 = 1 << 62;
const PINNED_ID: u64 = u64::MAX;

/// What is known about a picked surface point.
#[derive(Clone, Debug, PartialEq)]
pub enum Detail {
    /// `dep = f(a, b)`: the partial derivatives ∂dep/∂a, ∂dep/∂b.
    Explicit { dep: Axis, partials: [f64; 2] },
    /// `F = 0`: the value of F (≈ 0) and ∇F.
    Implicit { f: f64, grad: [f64; 3] },
    /// `(x, y, z)(u, v)`: the parameters.
    Parametric { params: [String; 2], uv: [f64; 2] },
}

/// A point on a surface, found by picking.
#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    pub row: u64,
    /// Row text when picked (the probe is dropped if the row is edited).
    pub text: String,
    /// What the row drew when the point was last placed: when a slider changes it, the point follows the
    /// surface ([`Inspector::follow`]).
    pub plot: Plot,
    pub world: [f64; 3],
    /// Unit normal, if defined.
    pub normal: Option<[f64; 3]>,
    pub detail: Detail,
    /// A point on an intersection (D-71): the other row it lies on. The point follows the intersection when
    /// either row changes ([`crate::intersections::Intersections::update`]).
    pub meets: Option<u64>,
}

/// A mesh hit: ray parameter, row, hit, the row's mesh and plot, and the row's text.
type Candidate = (f64, u64, nablab_mesh::Hit, Arc<SurfaceMesh>, Plot, String);

/// Intersections of one typed line with one surface row.
#[derive(Clone, Debug, PartialEq)]
pub struct Meeting {
    pub surface: u64,
    pub points: Vec<[f64; 3]>,
}

#[derive(Default)]
pub struct Inspector {
    /// Per row: the mesh a BVH was built for (compared by identity) and the BVH.
    bvhs: HashMap<u64, (Arc<SurfaceMesh>, Arc<Bvh>)>,
    pub pinned: Option<Probe>,
    pub hover: Option<Probe>,
    /// Per line row: cache key and the intersections with each surface row.
    lines: HashMap<u64, (String, Vec<Meeting>)>,
    /// Notes shown under point and line rows (row id → text).
    pub notes: HashMap<u64, String>,
}

/// Formats a coordinate compactly (4 decimals, trimmed; scientific for very large/small values).
pub fn short(v: f64) -> String {
    if !v.is_finite() {
        return crate::state::format_value(v);
    }
    let s = if v != 0.0 && (v.abs() >= 1e6 || v.abs() < 1e-4) {
        format!("{v:.3e}")
    } else {
        let s = format!("{v:.4}");
        let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
        if s == "-0" { "0".into() } else { s }
    };
    s.replace('-', "−")
}

pub fn short3(p: [f64; 3]) -> String {
    format!("({}, {}, {})", short(p[0]), short(p[1]), short(p[2]))
}

/// The world-space ray `(origin, direction)` for a box-space ray.
pub fn world_ray(view_box: &ViewBox, o: [f64; 3], d: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let (scale, _) = view_box.world_to_box_affine();
    (view_box.from_box(o), [0, 1, 2].map(|k| d[k] / scale[k]))
}

/// `F(x, y, z)` whose zero set is the row's surface, for explicit and implicit rows.
fn zero_set(plot: &Plot) -> Option<Expr> {
    match plot {
        Plot::Explicit { dep, expr } => Some(Expr::bin(
            nablab_math::BinOp::Sub,
            Expr::var(dep.name()),
            expr.clone(),
        )),
        Plot::Implicit { f } => Some(f.clone()),
        _ => None,
    }
}

fn eval_grad(tape: &Tape, p: [f64; 3]) -> (f64, [f64; 3]) {
    let d: Dual<3> = tape.eval(&[Dual::var(p[0], 0), Dual::var(p[1], 1), Dual::var(p[2], 2)]);
    (d.v, d.d)
}

/// The bound of a region whose boundary `p` lies on (within `tol` of it, measured as |g| / |∇g|): the plot to describe
/// the point with (the bound's explicit or implicit surface, else its level as an implicit surface) and its tape.
fn region_bound(bounds: &[nablab_math::Bound], p: [f64; 3], tol: f64) -> Option<(Plot, Tape)> {
    let mut best: Option<(f64, Plot, Tape)> = None;
    for b in bounds {
        let plot = match &b.surface {
            s @ (Plot::Explicit { .. } | Plot::Implicit { .. }) => s.clone(),
            _ => Plot::Implicit { f: b.level.clone() },
        };
        let Some(tape) = zero_set(&plot).and_then(|f| Tape::compile(&f, &["x", "y", "z"]).ok())
        else {
            continue;
        };
        let (g, grad) = eval_grad(&tape, p);
        let d = g.abs() / grad.iter().map(|v| v * v).sum::<f64>().sqrt();
        if d.is_finite() && d <= tol && best.as_ref().is_none_or(|b| d < b.0) {
            best = Some((d, plot, tape));
        }
    }
    best.map(|(_, p, t)| (p, t))
}

/// Normal and details of a point on an explicit or implicit surface (`tape` = its zero set in x, y, z).
fn level_detail(plot: &Plot, tape: &Tape, p: [f64; 3]) -> (Option<[f64; 3]>, Detail) {
    let (f, grad) = eval_grad(tape, p);
    let detail = match plot {
        Plot::Explicit { dep, .. } => {
            let [a, b] = dep.others();
            // F = dep − f, so ∂f/∂a = −∂F/∂a.
            Detail::Explicit {
                dep: *dep,
                partials: [-grad[a as usize], -grad[b as usize]],
            }
        }
        _ => Detail::Implicit { f, grad },
    };
    (unit(grad), detail)
}

/// The pinned point `p` moved onto the changed surface `plot` (see [`Inspector::follow`]).
fn refollow(p: &Probe, plot: Plot, view_box: &ViewBox) -> Option<Probe> {
    let (world, normal, detail) = match &plot {
        // A region's point stays while it is still on the boundary.
        Plot::Region { bounds } => {
            let w = view_box
                .ranges
                .iter()
                .map(|r| r.width())
                .fold(0.0, f64::max);
            let (surface, tape) = region_bound(bounds, p.world, 1e-9 * w)?;
            let (normal, detail) = level_detail(&surface, &tape, p.world);
            (p.world, normal, detail)
        }
        Plot::Explicit { .. } | Plot::Implicit { .. } => {
            let axis = match &plot {
                Plot::Explicit { dep, .. } => *dep as usize,
                _ => 2,
            };
            let tape = Tape::compile(&zero_set(&plot)?, &["x", "y", "z"]).ok()?;
            let mut d = [0.0; 3];
            d[axis] = 1.0;
            let o = p.world;
            let [lo, hi] = view_box.as_array()[axis];
            let span = [lo - o[axis], hi - o[axis]];
            let t = line_roots(&tape, o, d, span)
                .into_iter()
                .min_by(|a, b| a.abs().total_cmp(&b.abs()))?;
            let mut w = o;
            w[axis] += t;
            let (normal, detail) = level_detail(&plot, &tape, w);
            (w, normal, detail)
        }
        Plot::ParametricSurface { params, comps, .. } => {
            let Detail::Parametric { uv, .. } = &p.detail else {
                return None;
            };
            let (w, du, dv) = ParamMap::new(comps, params)?.eval(*uv);
            if !w.iter().all(|v| v.is_finite()) {
                return None;
            }
            let n = [
                du[1] * dv[2] - du[2] * dv[1],
                du[2] * dv[0] - du[0] * dv[2],
                du[0] * dv[1] - du[1] * dv[0],
            ];
            (
                w,
                unit(n),
                Detail::Parametric {
                    params: params.clone(),
                    uv: *uv,
                },
            )
        }
        _ => return None,
    };
    Some(Probe {
        row: p.row,
        text: p.text.clone(),
        plot,
        world,
        normal,
        detail,
        meets: p.meets,
    })
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (l.is_finite() && l > 0.0).then(|| v.map(|x| x / l))
}

/// Parametric map `(x, y, z)(u, v)` with ∂/∂u and ∂/∂v.
struct ParamMap {
    tapes: [Tape; 3],
}

impl ParamMap {
    fn new(comps: &[Expr; 3], params: &[String; 2]) -> Option<Self> {
        let names = [params[0].as_str(), params[1].as_str()];
        Some(Self {
            tapes: [
                Tape::compile(&comps[0], &names).ok()?,
                Tape::compile(&comps[1], &names).ok()?,
                Tape::compile(&comps[2], &names).ok()?,
            ],
        })
    }

    fn eval(&self, uv: [f64; 2]) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let mut p = [0.0; 3];
        let mut du = [0.0; 3];
        let mut dv = [0.0; 3];
        for k in 0..3 {
            let d: Dual<2> = self.tapes[k].eval(&[Dual::var(uv[0], 0), Dual::var(uv[1], 1)]);
            p[k] = d.v;
            du[k] = d.d[0];
            dv[k] = d.d[1];
        }
        (p, du, dv)
    }

    /// Newton's method on `p(u, v) − (o + t d) = 0` from a starting guess; `None` if it does not converge.
    fn meet_line(
        &self,
        mut uv: [f64; 2],
        mut t: f64,
        o: [f64; 3],
        d: [f64; 3],
    ) -> Option<([f64; 2], f64)> {
        for _ in 0..12 {
            let (p, du, dv) = self.eval(uv);
            let r = [0, 1, 2].map(|k| p[k] - (o[k] + t * d[k]));
            let scale = 1.0 + p.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            if r.iter().all(|v| v.abs() <= 1e-12 * scale) {
                return Some((uv, t));
            }
            // Solve [du dv −d] · (Δu, Δv, Δt) = −r (Cramer's rule).
            let cols = [du, dv, d.map(|v| -v)];
            let det3 = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
                a[0] * (b[1] * c[2] - b[2] * c[1]) - b[0] * (a[1] * c[2] - a[2] * c[1])
                    + c[0] * (a[1] * b[2] - a[2] * b[1])
            };
            let det = det3(cols[0], cols[1], cols[2]);
            if !(det.is_finite() && det.abs() > 1e-300) {
                return None;
            }
            let rhs = r.map(|v| -v);
            let x = [
                det3(rhs, cols[1], cols[2]) / det,
                det3(cols[0], rhs, cols[2]) / det,
                det3(cols[0], cols[1], rhs) / det,
            ];
            if !x.iter().all(|v| v.is_finite()) {
                return None;
            }
            uv = [uv[0] + x[0], uv[1] + x[1]];
            t += x[2];
        }
        None
    }
}

impl Inspector {
    fn bvh(&mut self, id: u64, mesh: &Arc<SurfaceMesh>) -> Arc<Bvh> {
        match self.bvhs.get(&id) {
            Some((m, b)) if Arc::ptr_eq(m, mesh) => b.clone(),
            _ => {
                let b = Arc::new(Bvh::build(mesh));
                self.bvhs.insert(id, (mesh.clone(), b.clone()));
                b
            }
        }
    }

    /// The surface point under a world-space ray (`d` need not be unit length), on the nearest visible surface.
    pub fn pick(
        &mut self,
        doc: &mut Document,
        jobs: &MeshJobs,
        o: [f64; 3],
        d: [f64; 3],
    ) -> Option<Probe> {
        let mut best: Option<Candidate> = None;
        let ids: Vec<u64> = doc
            .rows
            .iter()
            .filter(|r| r.visible)
            .map(|r| r.id)
            .collect();
        for id in ids {
            if let Some(c) = self.row_hit(doc, jobs, id, o, d, |t| t)
                && best.as_ref().is_none_or(|b| c.0 < b.0)
            {
                best = Some(c);
            }
        }
        self.refine(doc, o, d, best?)
    }

    /// The point of row `row`'s surface on the line `at + t·dir` nearest to `at`, within `reach` of it (in units of
    /// `dir`): picking on a slice curve in a 2D view, with `dir` across the curve in the plane.
    pub fn pick_near(
        &mut self,
        doc: &mut Document,
        jobs: &MeshJobs,
        row: u64,
        at: [f64; 3],
        dir: [f64; 3],
        reach: f64,
    ) -> Option<Probe> {
        let o = [0, 1, 2].map(|k| at[k] - reach * dir[k]);
        let c = self.row_hit(doc, jobs, row, o, dir, |t| (t - reach).abs())?;
        if (c.0 - reach).abs() > reach {
            return None;
        }
        self.refine(doc, o, dir, c)
    }

    /// The point of row `row`'s surface nearest to `at` (a point on or very near it), found by short line casts
    /// through `at` along each axis; `None` if the row has no surface there.
    pub fn probe_at(
        &mut self,
        doc: &mut Document,
        jobs: &MeshJobs,
        row: u64,
        at: [f64; 3],
    ) -> Option<Probe> {
        let reach = 0.02
            * doc
                .view_box
                .ranges
                .iter()
                .map(|r| r.width())
                .fold(0.0, f64::max);
        let mut best: Option<(f64, Probe)> = None;
        for k in 0..3 {
            let mut d = [0.0; 3];
            d[k] = 1.0;
            if let Some(p) = self.pick_near(doc, jobs, row, at, d, reach) {
                let gap = dist(p.world, at);
                if best.as_ref().is_none_or(|b| gap < b.0) {
                    best = Some((gap, p));
                }
            }
        }
        best.map(|(_, p)| p)
    }

    /// The hit of a row's mesh by the ray `o + t·d` (t ≥ 0, inside the view box) that minimises `score(t)`.
    fn row_hit(
        &mut self,
        doc: &mut Document,
        jobs: &MeshJobs,
        row: u64,
        o: [f64; 3],
        d: [f64; 3],
        score: impl Fn(f64) -> f64,
    ) -> Option<Candidate> {
        let view_box = doc.view_box;
        let r = doc.row_mut(row)?;
        let ready = jobs.ready(row)?;
        if ready.mesh.is_empty() {
            return None;
        }
        let dom = ready.mesh.domain?;
        let bvh = self.bvh(row, &ready.mesh);
        let of = [0, 1, 2].map(|k| dom.normalize(k, o[k]));
        let df = [0, 1, 2].map(|k| d[k] / dom.half(k));
        // Only hits inside the view box count (the fill is clipped there).
        let inside = |h: &nablab_mesh::Hit| {
            let w = [0, 1, 2].map(|k| o[k] + d[k] * h.t);
            h.t >= 0.0 && (0..3).all(|k| view_box.ranges[k].contains(w[k]))
        };
        let h = bvh
            .line(&ready.mesh, of, df)
            .into_iter()
            .filter(inside)
            .min_by(|a, b| score(a.t).total_cmp(&score(b.t)))?;
        Some((
            h.t,
            row,
            h,
            ready.mesh.clone(),
            ready.key.plot.clone(),
            r.text.clone(),
        ))
    }

    /// The exact surface point near a mesh hit.
    fn refine(&self, doc: &Document, o: [f64; 3], d: [f64; 3], c: Candidate) -> Option<Probe> {
        let (t, row, hit, mesh, plot, text) = c;
        let at = |t: f64| [0, 1, 2].map(|k| o[k] + d[k] * t);
        let (world, normal, detail) = match &plot {
            Plot::Explicit { .. } | Plot::Implicit { .. } => {
                let tape = Tape::compile(&zero_set(&plot)?, &["x", "y", "z"]).ok()?;
                // Refine along the ray within a few percent of the view around the mesh hit.
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let w = 0.03
                    * doc
                        .view_box
                        .ranges
                        .iter()
                        .map(|r| r.width())
                        .fold(0.0, f64::max)
                    / len;
                let t = line_roots(&tape, o, d, [t - w, t + w])
                    .into_iter()
                    .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
                    .unwrap_or(t);
                let p = at(t);
                let (normal, detail) = level_detail(&plot, &tape, p);
                (p, normal, detail)
            }
            // A region (D-75): a point on the boundary piece that was hit; the caps on the box faces aren't
            // pickable.
            Plot::Region { bounds } => {
                let w = doc
                    .view_box
                    .ranges
                    .iter()
                    .map(|r| r.width())
                    .fold(0.0, f64::max);
                let (surface, tape) = region_bound(bounds, at(t), 0.01 * w)?;
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let reach = 0.03 * w / len;
                let t = line_roots(&tape, o, d, [t - reach, t + reach])
                    .into_iter()
                    .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
                    .unwrap_or(t);
                let p = at(t);
                let (normal, detail) = level_detail(&surface, &tape, p);
                (p, normal, detail)
            }
            Plot::ParametricSurface { params, comps, .. } => {
                let map = ParamMap::new(comps, params)?;
                let tri = hit.tri as usize;
                let uv0 = (0..3).fold([0.0; 2], |acc, k| {
                    let v = mesh.uv[mesh.indices[3 * tri + k] as usize];
                    [acc[0] + hit.bary[k] * v[0], acc[1] + hit.bary[k] * v[1]]
                });
                let uv = map.meet_line(uv0, t, o, d).map_or(uv0, |(uv, _)| uv);
                let (p, du, dv) = map.eval(uv);
                let n = [
                    du[1] * dv[2] - du[2] * dv[1],
                    du[2] * dv[0] - du[0] * dv[2],
                    du[0] * dv[1] - du[1] * dv[0],
                ];
                (
                    p,
                    unit(n),
                    Detail::Parametric {
                        params: params.clone(),
                        uv,
                    },
                )
            }
            _ => return None,
        };
        Some(Probe {
            row,
            text,
            plot,
            world,
            normal,
            detail,
            meets: None,
        })
    }

    /// Keeps the pinned point on its surface when the surface changes without its row being edited (a slider
    /// moved): `dep = f(a, b)` keeps a and b, `F(x, y, z) = 0` keeps x and y and moves to the nearest solution in z,
    /// a parametric surface keeps (u, v). The pin is dropped when there is no surface there any more.
    pub fn follow(&mut self, doc: &mut Document) {
        let Some(p) = &self.pinned else {
            return;
        };
        let Some(plot) = doc
            .row_mut(p.row)
            .and_then(|r| r.analysis().plot().cloned())
        else {
            return;
        };
        if plot == p.plot {
            return;
        }
        self.pinned = refollow(p, plot, &doc.view_box);
    }

    /// Drops a pinned probe whose row was deleted, hidden or edited.
    pub fn validate(&mut self, doc: &Document) {
        if let Some(p) = &self.pinned
            && !doc
                .rows
                .iter()
                .any(|r| r.id == p.row && r.visible && r.text == p.text)
        {
            self.pinned = None;
        }
    }

    /// Recomputes the notes and intersections of point and line rows whose inputs changed.
    pub fn update(&mut self, doc: &mut Document, jobs: &MeshJobs) {
        self.validate(doc);
        self.follow(doc);
        // Surfaces that points and lines are tested against: visible explicit, implicit and parametric rows.
        let mut surfaces: Vec<(u64, usize, Plot, u64)> = Vec::new();
        for (i, r) in doc.rows.iter_mut().enumerate() {
            if !r.visible {
                continue;
            }
            let id = r.id;
            if let Some(p) = r.analysis().plot()
                && matches!(
                    p,
                    Plot::Explicit { .. } | Plot::Implicit { .. } | Plot::ParametricSurface { .. }
                )
            {
                // Parametric surfaces are intersected through their mesh: include its generation in the key.
                let generation = jobs.ready(id).map_or(0, |r| r.generation);
                let plot = jobs
                    .ready(id)
                    .map_or_else(|| p.clone(), |r| r.key.plot.clone());
                surfaces.push((id, i + 1, plot, generation));
            }
        }
        let number = |id: u64| surfaces.iter().find(|s| s.0 == id).map_or(0, |s| s.1);
        let view_box = doc.view_box;
        let mut notes = HashMap::new();
        let mut live_lines = Vec::new();
        for r in doc.rows.iter_mut() {
            let id = r.id;
            match r.analysis().plot() {
                Some(Plot::Point(p)) => {
                    let p = *p;
                    let parts: Vec<String> = surfaces
                        .iter()
                        .filter(|s| s.0 != id)
                        .filter_map(|(_, n, plot, _)| {
                            let tape = Tape::compile(&zero_set(plot)?, &["x", "y", "z"]).ok()?;
                            let (f, g) = eval_grad(&tape, p);
                            let gn = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
                            let size = 1.0 + p.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                            let on = f.is_finite() && f.abs() <= 1e-9 * (1.0 + gn.min(1e12) * size);
                            Some(if on {
                                format!("on {n}")
                            } else if matches!(plot, Plot::Implicit { .. }) && f.is_finite() {
                                format!("off {n} (F = {})", short(f))
                            } else {
                                format!("off {n}")
                            })
                        })
                        .collect();
                    if !parts.is_empty() {
                        notes.insert(id, parts.join(", "));
                    }
                }
                Some(Plot::Line { point, dir }) => {
                    let (point, dir) = (*point, *dir);
                    live_lines.push(id);
                    let key = format!(
                        "{point:?}{dir:?}{:?}{:?}",
                        view_box.as_array(),
                        surfaces
                            .iter()
                            .map(|s| (s.0, format!("{:?}", s.2), s.3))
                            .collect::<Vec<_>>()
                    );
                    if self.lines.get(&id).is_none_or(|(k, _)| *k != key) {
                        let meetings = self.intersect_line(&surfaces, point, dir, &view_box, jobs);
                        self.lines.insert(id, (key, meetings));
                    }
                    let meetings = &self.lines[&id].1;
                    let parts: Vec<String> = meetings
                        .iter()
                        .filter(|m| !m.points.is_empty())
                        .map(|m| {
                            let n = number(m.surface);
                            if m.points.len() <= 3 {
                                let pts: Vec<String> =
                                    m.points.iter().map(|p| short3(*p)).collect();
                                format!("meets {n} at {}", pts.join(", "))
                            } else {
                                format!("meets {n} at {} points", m.points.len())
                            }
                        })
                        .collect();
                    notes.insert(
                        id,
                        if parts.is_empty() {
                            "no intersections in view".to_owned()
                        } else {
                            parts.join("; ")
                        },
                    );
                }
                _ => {}
            }
        }
        self.lines.retain(|id, _| live_lines.contains(id));
        self.bvhs
            .retain(|id, (m, _)| jobs.ready(*id).is_some_and(|r| Arc::ptr_eq(&r.mesh, m)));
        self.notes = notes;
    }

    fn intersect_line(
        &mut self,
        surfaces: &[(u64, usize, Plot, u64)],
        point: [f64; 3],
        dir: [f64; 3],
        view_box: &ViewBox,
        jobs: &MeshJobs,
    ) -> Vec<Meeting> {
        let Some(s_range) = clip_line(point, dir, view_box) else {
            return surfaces
                .iter()
                .map(|s| Meeting {
                    surface: s.0,
                    points: Vec::new(),
                })
                .collect();
        };
        let at = |s: f64| [0, 1, 2].map(|k| point[k] + dir[k] * s);
        surfaces
            .iter()
            .map(|(id, _, plot, _)| {
                let points = match plot {
                    Plot::ParametricSurface { params, comps, .. } => {
                        let mut out: Vec<[f64; 3]> = Vec::new();
                        if let (Some(ready), Some(map)) =
                            (jobs.ready(*id), ParamMap::new(comps, params))
                            && let Some(dom) = ready.mesh.domain
                        {
                            let bvh = self.bvh(*id, &ready.mesh);
                            let of = [0, 1, 2].map(|k| dom.normalize(k, point[k]));
                            let df = [0, 1, 2].map(|k| dir[k] / dom.half(k));
                            for h in bvh.line(&ready.mesh, of, df) {
                                let tri = h.tri as usize;
                                let uv0 = (0..3).fold([0.0; 2], |acc, k| {
                                    let v = ready.mesh.uv[ready.mesh.indices[3 * tri + k] as usize];
                                    [acc[0] + h.bary[k] * v[0], acc[1] + h.bary[k] * v[1]]
                                });
                                let s = map.meet_line(uv0, h.t, point, dir).map_or(h.t, |(_, s)| s);
                                if s >= s_range[0] - 1e-9
                                    && s <= s_range[1] + 1e-9
                                    && !out
                                        .iter()
                                        .any(|q| dist(*q, at(s)) < 1e-7 * (1.0 + norm(at(s))))
                                {
                                    out.push(at(s));
                                }
                            }
                        }
                        out
                    }
                    _ => zero_set(plot)
                        .and_then(|f| Tape::compile(&f, &["x", "y", "z"]).ok())
                        .map(|tape| {
                            line_roots(&tape, point, dir, s_range)
                                .into_iter()
                                .map(at)
                                .collect()
                        })
                        .unwrap_or_default(),
                };
                Meeting {
                    surface: *id,
                    points,
                }
            })
            .collect()
    }

    /// Intersections of a line row (empty if none or not a line).
    pub fn meetings(&self, line_row: u64) -> &[Meeting] {
        self.lines.get(&line_row).map_or(&[], |(_, m)| m.as_slice())
    }

    /// Marker dots: line intersections (in the line's colour) and the pinned probe.
    pub fn markers(&self, doc: &Document) -> Vec<SceneObject> {
        let mut out = Vec::new();
        for r in doc.rows.iter().filter(|r| r.visible) {
            let pts: Vec<[f64; 3]> = self
                .meetings(r.id)
                .iter()
                .flat_map(|m| m.points.clone())
                .collect();
            if !pts.is_empty() {
                out.push(dots(r.id | MARKER_ID_BIT, &pts, r.color, &doc.view_box));
            }
        }
        if let Some(p) = &self.pinned {
            out.push(dots(
                PINNED_ID,
                &[p.world],
                Color32::from_gray(30),
                &doc.view_box,
            ));
        }
        out
    }
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn norm(a: [f64; 3]) -> f64 {
    dist(a, [0.0; 3])
}

/// Parameter range of the line `p + s d` inside the view box, if it passes through it.
pub fn clip_line(p: [f64; 3], d: [f64; 3], view_box: &ViewBox) -> Option<[f64; 2]> {
    let (mut s0, mut s1) = (f64::NEG_INFINITY, f64::INFINITY);
    for k in 0..3 {
        let (lo, hi) = (view_box.ranges[k].min(), view_box.ranges[k].max());
        if d[k] == 0.0 {
            if p[k] < lo || p[k] > hi {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo - p[k]) / d[k], (hi - p[k]) / d[k]);
        s0 = s0.max(a.min(b));
        s1 = s1.min(a.max(b));
    }
    (s0 < s1).then_some([s0, s1])
}

/// Round dots at world points, as a scene object in the frame of the current view.
pub fn dots(id: u64, pts: &[[f64; 3]], color: Color32, view_box: &ViewBox) -> SceneObject {
    let segs: Vec<[[f64; 3]; 2]> = pts.iter().map(|p| [*p, *p]).collect();
    crate::scene::overlay(id, &segs, color, -MARKER_PT, view_box)
}

#[cfg(test)]
mod tests {
    // REQ: UI-2, UI-3, UI-4
    use super::*;

    fn meshed(rows: &[&str]) -> (Document, MeshJobs) {
        let mut doc = Document::default();
        doc.rows[0].text = rows[0].into();
        for r in &rows[1..] {
            doc.push_row(r);
        }
        doc.sync_env();
        let mut jobs = MeshJobs::default();
        let w = crate::scene::wanted(&mut doc);
        jobs.update(&w, &|| {});
        jobs.wait_all(&|| {});
        (doc, jobs)
    }

    #[test]
    fn picking_a_region_lands_on_its_boundary() {
        // REQ: IN-10, UI-2, D-76 — a ray down onto 0 ≤ z ≤ 4 − x² − y² hits the paraboloid exactly (explicit
        // details); the caps on the box faces aren't picked.
        let (mut doc, jobs) = meshed(&["0 <= z <= 4 - x^2 - y^2"]);
        let mut ins = Inspector::default();
        let p = ins
            .pick(&mut doc, &jobs, [0.5, 0.5, 9.5], [0.0, 0.0, -1.0])
            .expect("hit");
        assert!((p.world[2] - 3.5).abs() < 1e-9, "{:?}", p.world);
        assert!(matches!(p.detail, Detail::Explicit { dep: Axis::Z, .. }));
        // From below: the flat base z = 0.
        let p = ins
            .pick(&mut doc, &jobs, [0.5, 0.5, -9.5], [0.0, 0.0, 1.0])
            .expect("hit");
        assert!(p.world[2].abs() < 1e-9, "{:?}", p.world);
        // z ≤ −5 is closed by caps on the box's sides; looking at a side face picks nothing.
        let (mut doc, jobs) = meshed(&["z <= -5"]);
        assert!(
            ins.pick(&mut doc, &jobs, [20.0, 0.0, -8.0], [-1.0, 0.0, 0.0])
                .is_none()
        );
        // Its top is a boundary.
        let p = ins
            .pick(&mut doc, &jobs, [1.0, 2.0, 9.0], [0.0, 0.0, -1.0])
            .expect("hit");
        assert!((p.world[2] + 5.0).abs() < 1e-9);
        // A pinned point on the boundary stays pinned (the row's plot is unchanged).
        ins.pinned = Some(p);
        ins.update(&mut doc, &jobs);
        assert!(ins.pinned.is_some());
    }

    #[test]
    fn picking_lands_exactly_on_each_kind_of_surface() {
        // REQ: UI-2 — ray pick hits the expected point; refined on the true surface.
        let (mut doc, jobs) = meshed(&["x^2 + y^2 + z^2 = 25"]);
        let mut ins = Inspector::default();
        let p = ins
            .pick(&mut doc, &jobs, [0.3, 0.4, 20.0], [0.0, 0.0, -1.0])
            .expect("hit");
        let exact = (25.0f64 - 0.09 - 0.16).sqrt();
        assert!((p.world[2] - exact).abs() < 1e-9, "{:?}", p.world);
        let Detail::Implicit { f, grad } = p.detail else {
            panic!()
        };
        assert!(f.abs() < 1e-9);
        assert!((grad[2] - 2.0 * exact).abs() < 1e-6);
        let n = p.normal.unwrap();
        assert!((n[2] - exact / 5.0).abs() < 1e-9);
        // Missing the sphere hits nothing.
        assert!(
            ins.pick(&mut doc, &jobs, [9.0, 9.0, 20.0], [0.0, 0.0, -1.0])
                .is_none()
        );

        // Explicit: z = x y / 10 seen from above at (2, 3): z = 0.6, ∂z/∂x = y/10, ∂z/∂y = x/10.
        let (mut doc, jobs) = meshed(&["z = x y / 10"]);
        let p = ins
            .pick(&mut doc, &jobs, [2.0, 3.0, 20.0], [0.0, 0.0, -1.0])
            .unwrap();
        assert!((p.world[2] - 0.6).abs() < 1e-9);
        assert_eq!(
            p.detail,
            Detail::Explicit {
                dep: Axis::Z,
                partials: [0.30000000000000004, 0.2]
            }
        );

        // Parametric: ρ = 4 refined by Newton in (θ, φ, t), slanted ray.
        let (mut doc, jobs) = meshed(&["rho = 4"]);
        let p = ins
            .pick(&mut doc, &jobs, [1.0, 20.0, 1.5], [0.0, -1.0, 0.1])
            .unwrap();
        let r = (p.world[0].powi(2) + p.world[1].powi(2) + p.world[2].powi(2)).sqrt();
        assert!((r - 4.0).abs() < 1e-9, "{r}");
        let Detail::Parametric { uv, .. } = p.detail else {
            panic!()
        };
        assert!(
            (uv[1] - (p.world[2] / 4.0).acos()).abs() < 1e-9,
            "φ matches the point"
        );
    }

    #[test]
    fn a_pinned_point_follows_its_surface_when_a_slider_moves() {
        // REQ: UI-2, IN-9 — owner review: keep x and y, follow the surface in z.
        let (mut doc, jobs) = meshed(&[
            "a = 1",
            "z = a x y / 10",
            "x^2 + y^2 + z^2 = a + 24",
            "(a u, v, 1)",
        ]);
        doc.sync_env();
        let mut ins = Inspector::default();
        let only = |doc: &mut Document, row: usize| {
            for (i, r) in doc.rows.iter_mut().enumerate() {
                r.visible = i == 0 || i == row;
            }
        };
        only(&mut doc, 1);
        ins.pinned = ins.pick(&mut doc, &jobs, [2.0, 3.0, 20.0], [0.0, 0.0, -1.0]);
        let set_a = |doc: &mut Document, v: &str| {
            doc.rows[0].text = format!("a = {v}");
            doc.sync_env();
        };
        set_a(&mut doc, "2");
        ins.update(&mut doc, &jobs);
        let p = ins.pinned.clone().expect("still pinned");
        assert_eq!(p.world[..2], [2.0, 3.0]);
        assert!((p.world[2] - 1.2).abs() < 1e-9, "{:?}", p.world);
        assert_eq!(
            p.detail,
            Detail::Explicit {
                dep: Axis::Z,
                partials: [0.6000000000000001, 0.4]
            }
        );
        // Editing the row's text still unpins.
        doc.rows[1].text = "z = x y".into();
        ins.update(&mut doc, &jobs);
        assert!(ins.pinned.is_none());

        // Implicit: the nearest solution in z with the same x and y (here the top of the sphere).
        only(&mut doc, 2);
        ins.pinned = ins.pick(&mut doc, &jobs, [0.3, 0.4, 20.0], [0.0, 0.0, -1.0]);
        assert_eq!(ins.pinned.as_ref().unwrap().row, doc.rows[2].id);
        set_a(&mut doc, "11");
        ins.update(&mut doc, &jobs);
        let p = ins.pinned.clone().expect("still pinned");
        assert!(
            (p.world[2] - (35.0f64 - 0.25).sqrt()).abs() < 1e-9,
            "{:?}",
            p.world
        );
        // No surface left above (0.3, 0.4): unpinned.
        set_a(&mut doc, "-24.9");
        ins.update(&mut doc, &jobs);
        assert!(ins.pinned.is_none());

        // Parametric: the same (u, v).
        set_a(&mut doc, "1");
        only(&mut doc, 3);
        ins.pinned = ins.pick(&mut doc, &jobs, [0.5, 0.5, 20.0], [0.0, 0.0, -1.0]);
        let Some(Detail::Parametric { uv, .. }) = ins.pinned.as_ref().map(|p| p.detail.clone())
        else {
            panic!("{:?}", ins.pinned)
        };
        set_a(&mut doc, "0.5");
        ins.update(&mut doc, &jobs);
        let p = ins.pinned.clone().expect("still pinned");
        assert!((p.world[0] - 0.5 * uv[0]).abs() < 1e-9 && p.world[2] == 1.0);
    }

    #[test]
    fn nearest_surface_wins_and_hidden_rows_are_ignored() {
        let (mut doc, jobs) = meshed(&["z = 2", "z = -3"]);
        let mut ins = Inspector::default();
        let p = ins
            .pick(&mut doc, &jobs, [0.0, 0.0, 20.0], [0.0, 0.0, -1.0])
            .unwrap();
        assert_eq!(p.row, doc.rows[0].id);
        doc.rows[0].visible = false;
        let p = ins
            .pick(&mut doc, &jobs, [0.0, 0.0, 20.0], [0.0, 0.0, -1.0])
            .unwrap();
        assert_eq!(p.row, doc.rows[1].id);
    }

    #[test]
    fn points_report_membership_and_lines_their_intersections() {
        // REQ: UI-3, UI-4 — sphere ∩ (x = 0, y = 0) ⇒ z = ±1.
        let (mut doc, jobs) = meshed(&[
            "x^2 + y^2 + z^2 = 1",
            "z = x + y",
            "(0, 0, 1)",
            "x = 0, y = 0",
            "(5, 5, 5)",
        ]);
        let mut ins = Inspector::default();
        ins.update(&mut doc, &jobs);
        let note = |i: usize| ins.notes.get(&doc.rows[i].id).cloned().unwrap_or_default();
        assert_eq!(note(2), "on 1, off 2");
        assert_eq!(
            note(3),
            "meets 1 at (0, 0, −1), (0, 0, 1); meets 2 at (0, 0, 0)"
        );
        assert_eq!(note(4), "off 1 (F = 74), off 2");
        let markers = ins.markers(&doc);
        assert_eq!(markers.len(), 1);
        assert_eq!(markers[0].mesh.lines.len(), 3);
        // Cached until something changes; a line outside the view meets nothing.
        doc.rows[3].text = "x = 50, y = 0".into();
        ins.update(&mut doc, &jobs);
        assert_eq!(ins.notes[&doc.rows[3].id], "no intersections in view");
    }

    #[test]
    fn pinned_probe_is_dropped_when_its_row_changes() {
        let (mut doc, jobs) = meshed(&["z = 1"]);
        let mut ins = Inspector::default();
        ins.pinned = ins.pick(&mut doc, &jobs, [0.0, 0.0, 9.0], [0.0, 0.0, -1.0]);
        assert!(ins.pinned.is_some());
        ins.validate(&doc);
        assert!(ins.pinned.is_some());
        doc.rows[0].text = "z = 2".into();
        ins.validate(&doc);
        assert!(ins.pinned.is_none());
    }

    #[test]
    fn short_numbers() {
        assert_eq!(short(0.0), "0");
        assert_eq!(short(-1.5), "−1.5");
        assert_eq!(short(1.0 / 3.0), "0.3333");
        assert_eq!(short(1e-9), "1.000e−9");
        assert_eq!(short3([1.0, -2.0, 0.25]), "(1, −2, 0.25)");
    }
}
