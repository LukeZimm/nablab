//! Intersections (REQ: D-71; details D-72): for every pair of visible plots, the curves where two surfaces meet and
//! the points where a space curve meets a surface or another curve, cached per pair until either plot, the view box
//! or (where a mesh is used) a mesh changes; drawn in the 3D views, hoverable, and pinnable like surface points.
//!
//! Typed lines meeting surfaces are not repeated here: their rows already list and mark those points (UI-4).
//!
//! A region (D-73) takes part through its boundary surfaces: each is intersected on its own, and the result kept
//! only where the region's other inequalities hold, so the curve runs along the solid's surface (D-77).

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::Color32;
use nablab_math::tape::Tape;
use nablab_math::{Expr, Plot};
use nablab_mesh::intersect::{
    Curve, P3, Param, Seg3, Surface, curve_curve, curve_surface, surface_surface,
};
use nablab_mesh::{SliceSettings, SurfaceMesh};

use crate::inspect::{Inspector, MARKER_ID_BIT, clip_line};
use crate::jobs::MeshJobs;
use crate::ranges::ViewBox;
use crate::render::SceneObject;
use crate::scene::{overlay, resolve_ranges};
use crate::state::Document;

/// Width of intersection curves and diameter of intersection points, in points.
pub const CURVE_WIDTH_PT: f32 = 3.0;
pub const POINT_PT: f32 = 9.0;
/// Scene-object ids of intersections: this bit, plus the pair's row ids.
const ID_BIT: u64 = 1 << 61;

/// Where two rows meet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meet {
    /// The two rows, in the order they appear in the list.
    pub rows: [u64; 2],
    pub segments: Vec<Seg3>,
    pub points: Vec<P3>,
}

/// One visible plot, prepared for intersecting.
enum Shape {
    Surface {
        level: Option<Expr>,
        param: Option<Param>,
        mesh: Option<(u64, Arc<SurfaceMesh>)>,
    },
    Curve {
        curve: Curve,
        /// Typed lines: their meetings with surfaces are already shown by the line row (UI-4).
        line: bool,
    },
    /// A region: its boundary surfaces (with their level `g ≤ 0` compiled) and the region's mesh.
    Region {
        bounds: Vec<RegionBound>,
        mesh: Option<(u64, Arc<SurfaceMesh>)>,
    },
}

struct RegionBound {
    level: Expr,
    param: Option<Param>,
    tape: Tape,
}

/// What two parts of shapes are intersected as: a surface or a curve, plus, for a region's boundary, the
/// conditions a result must meet.
struct Part<'a> {
    kind: PartKind<'a>,
    /// The region's other bounds: results are kept where all are ≤ 0.
    others: Vec<&'a Tape>,
    /// The boundary's own level: results found on the region's whole mesh must lie on it.
    own: Option<&'a Tape>,
}

enum PartKind<'a> {
    Surface(Surface<'a>),
    Curve(&'a Curve, bool),
}

impl Shape {
    fn of(plot: &Plot, view_box: &ViewBox, mesh: Option<(u64, Arc<SurfaceMesh>)>) -> Option<Self> {
        let ranges = view_box.as_array();
        Some(match plot {
            Plot::Explicit { dep, expr } => {
                let [a, b] = dep.others();
                let mut comps = [Expr::var("x"), Expr::var("y"), Expr::var("z")];
                comps[*dep as usize] = expr.clone();
                Shape::Surface {
                    level: Some(Expr::sub(Expr::var(dep.name()), expr.clone())),
                    param: Some(Param {
                        names: [a.name().into(), b.name().into()],
                        comps,
                        rect: [ranges[a as usize], ranges[b as usize]],
                    }),
                    mesh,
                }
            }
            Plot::Implicit { f } => Shape::Surface {
                level: Some(f.clone()),
                param: None,
                mesh,
            },
            Plot::ParametricSurface {
                params,
                comps,
                ranges: r,
            } => {
                let param = match (r[0], r[1]) {
                    ((Some(a), Some(b)), (Some(c), Some(d))) => Some(Param {
                        names: params.clone(),
                        comps: comps.clone(),
                        rect: [[a, b], [c, d]],
                    }),
                    _ => None,
                };
                Shape::Surface {
                    level: None,
                    param,
                    mesh,
                }
            }
            Plot::ParametricCurve {
                param,
                comps,
                range: (Some(a), Some(b)),
            } => Shape::Curve {
                curve: Curve {
                    param: param.clone(),
                    comps: comps.clone(),
                    range: [*a, *b],
                },
                line: false,
            },
            Plot::Line { point, dir } => Shape::Curve {
                curve: Curve::line(*point, *dir, clip_line(*point, *dir, view_box)?),
                line: true,
            },
            Plot::Region { bounds } => {
                let mut out = Vec::new();
                for b in bounds {
                    let param = match Shape::of(&b.surface, view_box, None)? {
                        Shape::Surface { param, .. } => param,
                        _ => None,
                    };
                    out.push(RegionBound {
                        level: b.level.clone(),
                        param,
                        tape: Tape::compile(&b.level, &["x", "y", "z"]).ok()?,
                    });
                }
                Shape::Region { bounds: out, mesh }
            }
            _ => return None,
        })
    }

    /// The pieces this shape is intersected as.
    fn parts(&self) -> Vec<Part<'_>> {
        match self {
            Shape::Surface { .. } => vec![Part {
                kind: PartKind::Surface(self.surface().unwrap_or_default()),
                others: Vec::new(),
                own: None,
            }],
            Shape::Curve { curve, line } => vec![Part {
                kind: PartKind::Curve(curve, *line),
                others: Vec::new(),
                own: None,
            }],
            Shape::Region { bounds, mesh } => (0..bounds.len())
                .map(|i| Part {
                    kind: PartKind::Surface(Surface {
                        level: Some(&bounds[i].level),
                        param: bounds[i].param.as_ref(),
                        mesh: mesh.as_ref().map(|(_, m)| m.as_ref()),
                    }),
                    others: (0..bounds.len())
                        .filter(|&j| j != i)
                        .map(|j| &bounds[j].tape)
                        .collect(),
                    own: Some(&bounds[i].tape),
                })
                .collect(),
        }
    }

    fn surface(&self) -> Option<Surface<'_>> {
        match self {
            Shape::Surface { level, param, mesh } => Some(Surface {
                level: level.as_ref(),
                param: param.as_ref(),
                mesh: mesh.as_ref().map(|(_, m)| m.as_ref()),
            }),
            Shape::Curve { .. } | Shape::Region { .. } => None,
        }
    }

    /// Generation of the mesh, when the answer for this pair depends on it.
    fn mesh_generation(&self) -> Option<u64> {
        match self {
            Shape::Surface { mesh, .. } | Shape::Region { mesh, .. } => {
                mesh.as_ref().map(|(g, _)| *g)
            }
            Shape::Curve { .. } => None,
        }
    }

    fn has_level(&self) -> bool {
        matches!(self, Shape::Surface { level: Some(_), .. })
    }

    fn has_param(&self) -> bool {
        matches!(self, Shape::Surface { param: Some(_), .. })
    }
}

/// Whether the intersection of `a` and `b` is computed from meshes (so it must be redone when they change).
fn uses_meshes(a: &Shape, b: &Shape) -> bool {
    match (a, b) {
        (Shape::Surface { .. }, Shape::Surface { .. }) => {
            !((a.has_param() && b.has_level()) || (b.has_param() && a.has_level()))
        }
        (Shape::Curve { .. }, s @ Shape::Surface { .. })
        | (s @ Shape::Surface { .. }, Shape::Curve { .. }) => !s.has_level(),
        (Shape::Region { .. }, _) | (_, Shape::Region { .. }) => true,
        _ => false,
    }
}

fn compute(a: &Shape, b: &Shape, rows: [u64; 2], ranges: &[[f64; 2]; 3]) -> Meet {
    let mut meet = Meet {
        rows,
        ..Meet::default()
    };
    let regions = matches!(a, Shape::Region { .. }) || matches!(b, Shape::Region { .. });
    for pa in a.parts() {
        for pb in b.parts() {
            let (segments, points) = compute_parts(&pa, &pb, ranges, regions);
            if pa.others.is_empty() && pb.others.is_empty() && pa.own.is_none() && pb.own.is_none()
            {
                meet.segments.extend(segments);
                meet.points.extend(points);
                continue;
            }
            let check = Check::new([&pa, &pb], ranges);
            meet.segments
                .extend(segments.into_iter().filter_map(|s| check.clip(s)));
            meet.points
                .extend(points.into_iter().filter(|p| check.keeps(*p)));
        }
    }
    meet
}

/// Where two parts meet. Typed lines skip surfaces (their row shows those points) but not regions.
fn compute_parts(
    a: &Part,
    b: &Part,
    ranges: &[[f64; 2]; 3],
    regions: bool,
) -> (Vec<Seg3>, Vec<P3>) {
    match (&a.kind, &b.kind) {
        (PartKind::Surface(sa), PartKind::Surface(sb)) => {
            let (mut sa, mut sb) = (*sa, *sb);
            // A region's mesh holds all its boundary pieces and caps: march another surface's own mesh first.
            if a.own.is_some() && sb.mesh.is_some() {
                sa.mesh = None;
            }
            if b.own.is_some() && sa.mesh.is_some() {
                sb.mesh = None;
            }
            (
                surface_surface(&sa, &sb, ranges, SliceSettings::default()),
                Vec::new(),
            )
        }
        (PartKind::Curve(c, line), PartKind::Surface(s))
        | (PartKind::Surface(s), PartKind::Curve(c, line)) => {
            if *line && !regions {
                return Default::default();
            }
            (Vec::new(), curve_surface(c, s, ranges))
        }
        (PartKind::Curve(ca, _), PartKind::Curve(cb, _)) => {
            (Vec::new(), curve_curve(ca, cb, ranges))
        }
    }
}

/// The conditions of two parts: inside the other bounds of each region, and on each region boundary.
struct Check<'a> {
    others: Vec<&'a Tape>,
    own: Vec<&'a Tape>,
    /// Distance tolerances: for the other bounds (tight) and for lying on a boundary (mesh-sized).
    inside_tol: f64,
    on_tol: f64,
    h: f64,
}

impl<'a> Check<'a> {
    fn new(parts: [&Part<'a>; 2], ranges: &[[f64; 2]; 3]) -> Self {
        let diag = ranges
            .iter()
            .map(|r| (r[1] - r[0]).powi(2))
            .sum::<f64>()
            .sqrt();
        Check {
            others: parts
                .iter()
                .flat_map(|p| p.others.iter().copied())
                .collect(),
            own: parts.iter().filter_map(|p| p.own).collect(),
            inside_tol: 1e-6 * diag,
            on_tol: 5e-3 * diag,
            h: 1e-7 * diag,
        }
    }

    /// `g(p) / |∇g(p)|`: about the signed distance from the surface `g = 0`.
    fn distance(&self, g: &Tape, p: P3) -> f64 {
        let mut regs = Vec::new();
        let v = g.eval_with(&p, &mut regs);
        let grad = [0, 1, 2].map(|k| {
            let (mut a, mut b) = (p, p);
            a[k] += self.h;
            b[k] -= self.h;
            (g.eval_with(&a, &mut regs) - g.eval_with(&b, &mut regs)) / (2.0 * self.h)
        });
        let n = grad.iter().map(|d| d * d).sum::<f64>().sqrt();
        if n.is_finite() && n > 0.0 { v / n } else { v }
    }

    /// How far outside the other bounds `p` is (≤ 0 inside).
    fn outside(&self, p: P3) -> f64 {
        self.others
            .iter()
            .map(|g| self.distance(g, p))
            .fold(f64::NEG_INFINITY, f64::max)
    }

    fn on(&self, p: P3) -> bool {
        self.own
            .iter()
            .all(|g| self.distance(g, p).abs() <= self.on_tol)
    }

    fn keeps(&self, p: P3) -> bool {
        self.outside(p) <= self.inside_tol && self.on(p)
    }

    /// The part of segment `s` inside the other bounds (cut where it leaves them), if it lies on the boundaries.
    fn clip(&self, [p, q]: Seg3) -> Option<Seg3> {
        if !(self.on(p) && self.on(q)) {
            return None;
        }
        let (gp, gq) = (self.outside(p), self.outside(q));
        let (ip, iq) = (gp <= self.inside_tol, gq <= self.inside_tol);
        match (ip, iq) {
            (true, true) => Some([p, q]),
            (false, false) => None,
            _ => {
                // Bisect for where it crosses out, keeping the inside end.
                let (inn, out) = if ip { (p, q) } else { (q, p) };
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..40 {
                    let m = 0.5 * (lo + hi);
                    let x = [0, 1, 2].map(|k| inn[k] + m * (out[k] - inn[k]));
                    if self.outside(x) > 0.0 {
                        hi = m;
                    } else {
                        lo = m;
                    }
                }
                let cut = [0, 1, 2].map(|k| inn[k] + lo * (out[k] - inn[k]));
                Some([inn, cut])
            }
        }
    }
}

#[derive(Default)]
pub struct Intersections {
    /// Per pair of rows (in list order): cache key and result.
    cache: HashMap<[u64; 2], (String, Arc<Meet>)>,
}

/// Distance from `p` to segment `ab`, and the closest point.
fn to_segment(p: P3, [a, b]: Seg3) -> (f64, P3) {
    let d = [0, 1, 2].map(|k| b[k] - a[k]);
    let len2: f64 = d.iter().map(|v| v * v).sum();
    let t = if len2 > 0.0 {
        ((0..3).map(|k| (p[k] - a[k]) * d[k]).sum::<f64>() / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let q = [0, 1, 2].map(|k| a[k] + t * d[k]);
    (dist(p, q), q)
}

fn dist(a: P3, b: P3) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

impl Meet {
    /// The point of this intersection nearest to `p`.
    pub fn nearest(&self, p: P3) -> Option<(f64, P3)> {
        self.segments
            .iter()
            .map(|s| to_segment(p, *s))
            .chain(self.points.iter().map(|q| (dist(p, *q), *q)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Whether the intersection is a curve between two surfaces (pinnable on either), else points.
    pub fn is_curve(&self) -> bool {
        !self.segments.is_empty()
    }
}

impl Intersections {
    /// Recomputes the pairs whose inputs changed, and keeps a point pinned on an intersection on it.
    pub fn update(&mut self, doc: &mut Document, jobs: &MeshJobs, inspector: &mut Inspector) {
        if !doc.display.show_intersections {
            self.cache.clear();
            if let Some(p) = &mut inspector.pinned {
                p.meets = None;
            }
            return;
        }
        let view_box = doc.view_box;
        let ranges = view_box.as_array();
        let mut shapes: Vec<(u64, String, Shape)> = Vec::new();
        for r in doc.rows.iter_mut().filter(|r| r.visible) {
            let id = r.id;
            let Some(plot) = r.analysis().plot().cloned() else {
                continue;
            };
            if !matches!(
                plot,
                Plot::Explicit { .. }
                    | Plot::Implicit { .. }
                    | Plot::ParametricSurface { .. }
                    | Plot::ParametricCurve { .. }
                    | Plot::Line { .. }
                    | Plot::Region { .. }
            ) {
                continue;
            }
            // The current plot (not the possibly older meshed one, so a slider moves intersections at once),
            // with its parameter ranges resolved as for meshing.
            let Ok(plot) = resolve_ranges(&plot, &r.bounds, &view_box) else {
                continue;
            };
            let ready = jobs.ready(id);
            let mesh = ready
                .filter(|r| !r.mesh.is_empty())
                .map(|r| (r.generation, r.mesh.clone()));
            if let Some(shape) = Shape::of(&plot, &view_box, mesh) {
                shapes.push((id, format!("{plot:?}"), shape));
            }
        }
        let mut live = Vec::new();
        for i in 0..shapes.len() {
            for j in i + 1..shapes.len() {
                let ((ia, ka, a), (ib, kb, b)) = (&shapes[i], &shapes[j]);
                let pair = [*ia, *ib];
                live.push(pair);
                let gens = uses_meshes(a, b).then(|| (a.mesh_generation(), b.mesh_generation()));
                let key = format!("{ranges:?}|{ka}|{kb}|{gens:?}");
                if self.cache.get(&pair).is_some_and(|(k, _)| *k == key) {
                    continue;
                }
                let meet = compute(a, b, pair, &ranges);
                self.cache.insert(pair, (key, Arc::new(meet)));
            }
        }
        self.cache.retain(|pair, _| live.contains(pair));
        self.follow(doc, jobs, inspector);
    }

    /// Keeps a point pinned on an intersection on it when either row changes: it moves to the nearest point of
    /// the new intersection (refined onto its surface), or is unpinned when they no longer meet. If the other row
    /// is hidden or deleted, the point stays as a plain surface point.
    fn follow(&self, doc: &mut Document, jobs: &MeshJobs, inspector: &mut Inspector) {
        let Some(p) = inspector.pinned.clone() else {
            return;
        };
        let Some(other) = p.meets else {
            return;
        };
        let Some(meet) = self.between(p.row, other) else {
            if let Some(q) = &mut inspector.pinned {
                q.meets = None;
            }
            return;
        };
        let tol = 1e-3
            * doc
                .view_box
                .ranges
                .iter()
                .map(|r| r.width())
                .fold(0.0, f64::max);
        let Some((gap, at)) = meet.nearest(p.world) else {
            inspector.pinned = None;
            return;
        };
        if gap <= tol {
            return;
        }
        inspector.pinned =
            inspector
                .probe_at(doc, jobs, p.row, at)
                .map(|q| crate::inspect::Probe {
                    meets: Some(other),
                    ..q
                });
    }

    /// The intersection of two rows, either way round.
    pub fn between(&self, a: u64, b: u64) -> Option<Arc<Meet>> {
        self.cache
            .get(&[a, b])
            .or_else(|| self.cache.get(&[b, a]))
            .map(|(_, m)| m.clone())
    }

    /// Every non-empty intersection.
    pub fn meets(&self) -> impl Iterator<Item = &Arc<Meet>> {
        self.cache
            .values()
            .map(|(_, m)| m)
            .filter(|m| !m.segments.is_empty() || !m.points.is_empty())
    }

    /// 3D objects: the curves and points, in `color`, faded where a surface hides them.
    pub fn objects(&self, view_box: &ViewBox, color: Color32) -> Vec<SceneObject> {
        let mut out = Vec::new();
        for m in self.meets() {
            let id = MARKER_ID_BIT | ID_BIT | (m.rows[0] << 24) | m.rows[1];
            if !m.segments.is_empty() {
                let mut o = overlay(id, &m.segments, color, CURVE_WIDTH_PT, view_box);
                o.x_ray = true;
                out.push(o);
            }
            if !m.points.is_empty() {
                let pts: Vec<Seg3> = m.points.iter().map(|p| [*p, *p]).collect();
                let mut o = overlay(id ^ (1 << 60), &pts, color, -POINT_PT, view_box);
                o.x_ray = true;
                out.push(o);
            }
        }
        out
    }

    /// The intersection point drawn nearest to the screen point `at` (within `reach` points): the intersection and
    /// the world point. `project` maps a world point to the screen, `None` when behind the camera.
    pub fn nearest_on_screen(
        &self,
        project: impl Fn(P3) -> Option<[f64; 2]>,
        at: [f64; 2],
        reach: f64,
    ) -> Option<(Arc<Meet>, P3)> {
        let mut best: Option<(f64, Arc<Meet>, P3)> = None;
        let mut consider = |d: f64, m: &Arc<Meet>, w: P3| {
            if d <= reach && best.as_ref().is_none_or(|b| d < b.0) {
                best = Some((d, m.clone(), w));
            }
        };
        for m in self.meets() {
            for p in &m.points {
                if let Some(s) = project(*p) {
                    consider((s[0] - at[0]).hypot(s[1] - at[1]), m, *p);
                }
            }
            for [a, b] in &m.segments {
                let (Some(sa), Some(sb)) = (project(*a), project(*b)) else {
                    continue;
                };
                let d = [sb[0] - sa[0], sb[1] - sa[1]];
                let len2 = d[0] * d[0] + d[1] * d[1];
                let t = if len2 > 0.0 {
                    (((at[0] - sa[0]) * d[0] + (at[1] - sa[1]) * d[1]) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let s = [sa[0] + t * d[0], sa[1] + t * d[1]];
                let w = [0, 1, 2].map(|k| a[k] + t * (b[k] - a[k]));
                consider((s[0] - at[0]).hypot(s[1] - at[1]), m, w);
            }
        }
        best.map(|(_, m, w)| (m, w))
    }
}

#[cfg(test)]
mod tests {
    // REQ: D-71, D-72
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

    fn update(doc: &mut Document, jobs: &MeshJobs, ins: &mut Inspector) -> Intersections {
        let mut x = Intersections::default();
        x.update(doc, jobs, ins);
        x
    }

    #[test]
    fn every_pair_of_surfaces_meets_automatically() {
        // REQ: D-71 — a paraboloid and two planes: each pair that meets inside the box is found, with exact points.
        let (mut doc, jobs) = meshed(&["z = x^2 + y^2", "z = 4", "z = 9 + x/100"]);
        let mut ins = Inspector::default();
        let x = update(&mut doc, &jobs, &mut ins);
        let ids: Vec<u64> = doc.rows.iter().map(|r| r.id).collect();
        let circle = x.between(ids[0], ids[1]).unwrap();
        assert_eq!(circle.rows, [ids[0], ids[1]]);
        assert!(circle.is_curve());
        for p in circle.segments.iter().flatten() {
            assert!((p[2] - 4.0).abs() < 1e-9 && (p[0].hypot(p[1]) - 2.0).abs() < 1e-6);
        }
        assert!(x.between(ids[0], ids[2]).unwrap().is_curve());
        // The two planes are parallel enough not to meet in the box.
        assert!(x.between(ids[1], ids[2]).unwrap().segments.is_empty());
        assert_eq!(x.meets().count(), 2);
        assert_eq!(x.objects(&doc.view_box, Color32::WHITE).len(), 2);
        assert!(
            x.objects(&doc.view_box, Color32::WHITE)
                .iter()
                .all(|o| o.x_ray)
        );
        // Hidden rows don't take part; turning the setting off clears everything.
        doc.rows[1].visible = false;
        let x = update(&mut doc, &jobs, &mut ins);
        assert!(x.between(ids[0], ids[1]).is_none());
        doc.display.show_intersections = false;
        let x = update(&mut doc, &jobs, &mut ins);
        assert_eq!(x.meets().count(), 0);
    }

    #[test]
    fn curves_meet_surfaces_and_each_other_at_points() {
        // REQ: D-71 — a helix meets the plane z = 0 at (1, 0, 0) and the line x = 1, y = 0 once per turn; the
        // line's own meeting with the plane is left to the line row (UI-4).
        let (mut doc, jobs) = meshed(&["(cos(t), sin(t), t/4)", "z = 0", "x = 1, y = 0"]);
        doc.rows[0].bounds[0] = ["-10".into(), "10".into()];
        let mut ins = Inspector::default();
        let x = update(&mut doc, &jobs, &mut ins);
        let ids: Vec<u64> = doc.rows.iter().map(|r| r.id).collect();
        let m = x.between(ids[0], ids[1]).unwrap();
        assert_eq!(m.points.len(), 1, "{m:?}");
        assert!((m.points[0][0] - 1.0).abs() < 1e-9 && m.points[0][2].abs() < 1e-9);
        let m = x.between(ids[0], ids[2]).unwrap();
        // t = 2πk for |t| ≤ 10: k = −1, 0, 1.
        assert_eq!(m.points.len(), 3, "{m:?}");
        assert!(x.between(ids[1], ids[2]).unwrap().points.is_empty());
    }

    #[test]
    fn a_point_pinned_on_an_intersection_stays_on_it() {
        // REQ: D-71, D-72 — pinned on paraboloid ∩ plane; a slider moving the plane moves the point onto the new
        // circle, and when they stop meeting it is unpinned.
        let (mut doc, jobs) = meshed(&["h = 4", "z = x^2 + y^2", "z = h"]);
        let mut ins = Inspector::default();
        let x = update(&mut doc, &jobs, &mut ins);
        let ids: Vec<u64> = doc.rows.iter().map(|r| r.id).collect();
        let circle = x.between(ids[1], ids[2]).unwrap();
        let (_, w) = circle.nearest([2.0, 0.1, 4.0]).unwrap();
        ins.pinned = ins
            .probe_at(&mut doc, &jobs, ids[1], w)
            .map(|p| crate::inspect::Probe {
                meets: Some(ids[2]),
                ..p
            });
        let p = ins.pinned.clone().expect("pinned");
        assert!((p.world[2] - 4.0).abs() < 1e-6, "{:?}", p.world);
        // Move the plane up: the point moves to the circle of radius 3 at height 9.
        doc.rows[0].text = "h = 9".into();
        doc.sync_env();
        ins.update(&mut doc, &jobs);
        let mut x = Intersections::default();
        x.update(&mut doc, &jobs, &mut ins);
        let p = ins.pinned.clone().expect("still pinned");
        assert_eq!(p.meets, Some(ids[2]));
        assert!((p.world[2] - 9.0).abs() < 1e-3, "{:?}", p.world);
        assert!(
            (p.world[0].hypot(p.world[1]) - 3.0).abs() < 1e-3,
            "{:?}",
            p.world
        );
        // Below the paraboloid's lowest point there is no intersection: unpinned.
        doc.rows[0].text = "h = -1".into();
        doc.sync_env();
        ins.update(&mut doc, &jobs);
        x.update(&mut doc, &jobs, &mut ins);
        assert!(ins.pinned.is_none());
    }

    #[test]
    fn regions_meet_along_their_boundary() {
        // REQ: D-73, D-77 — the solid 0 ≤ z ≤ 9 − x² − y² meets the plane x = 1 along its outline there: the arch
        // z = 8 − y² down to z = 0, and the floor z = 0 between |y| ≤ √8; nothing outside the solid.
        let (mut doc, jobs) = meshed(&["0 <= z <= 9 - x^2 - y^2", "x = 1"]);
        let mut ins = Inspector::default();
        let x = update(&mut doc, &jobs, &mut ins);
        let ids: Vec<u64> = doc.rows.iter().map(|r| r.id).collect();
        let m = x.between(ids[0], ids[1]).unwrap();
        assert!(m.is_curve());
        let (mut arch, mut floor) = (0, 0);
        for p in m.segments.iter().flatten() {
            assert!((p[0] - 1.0).abs() < 1e-6, "{p:?}");
            assert!(p[2] >= -1e-6 && p[2] <= 8.0 - p[1] * p[1] + 1e-6, "{p:?}");
            if p[2].abs() < 1e-6 {
                floor += 1;
                assert!(p[1].abs() <= 8f64.sqrt() + 1e-6, "{p:?}");
            } else {
                arch += 1;
                assert!((p[2] - (8.0 - p[1] * p[1])).abs() < 1e-6, "{p:?}");
            }
        }
        assert!(arch > 10 && floor > 2, "{arch} {floor}");
        // The arch reaches the floor: its ends are cut where it leaves the solid.
        let lowest = m
            .segments
            .iter()
            .flatten()
            .filter(|p| p[2].abs() >= 1e-6)
            .map(|p| p[2])
            .fold(f64::INFINITY, f64::min);
        assert!(lowest < 0.1, "{lowest}");
    }

    #[test]
    fn two_regions_and_a_curve_meet_a_ball() {
        // REQ: D-73, D-77 — two balls meet in a circle; a helix crosses the ball's surface twice.
        let (mut doc, jobs) = meshed(&[
            "x^2 + y^2 + z^2 <= 25",
            "(x - 6)^2 + y^2 + z^2 < 25",
            "(cos(t), sin(t), t)",
        ]);
        doc.rows[2].bounds[0] = ["-10".into(), "10".into()];
        let mut ins = Inspector::default();
        let x = update(&mut doc, &jobs, &mut ins);
        let ids: Vec<u64> = doc.rows.iter().map(|r| r.id).collect();
        let m = x.between(ids[0], ids[1]).unwrap();
        assert!(m.is_curve());
        for p in m.segments.iter().flatten() {
            // The circle x = 3, y² + z² = 16.
            assert!((p[0] - 3.0).abs() < 1e-3, "{p:?}");
            assert!((p[1].hypot(p[2]) - 4.0).abs() < 1e-3, "{p:?}");
        }
        let m = x.between(ids[0], ids[2]).unwrap();
        // cos² + sin² + t² = 25: t = ±√24.
        assert_eq!(m.points.len(), 2, "{m:?}");
        for p in &m.points {
            assert!((p[2].abs() - 24f64.sqrt()).abs() < 1e-9, "{p:?}");
        }
    }
}
