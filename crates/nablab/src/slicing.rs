//! Slice rows (REQ: UI-6; D-10, D-19): for each `slice <plane>` row, the slices of every visible surface and curve
//! by its plane (plus shadows or a contour stack when chosen), cached until the inputs change, and the 3D overlay —
//! the plane as a translucent polygon clipped to the box and the slice curves on the surfaces.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::Color32;
use nablab_math::{Expr, Plot, Tape};
use nablab_mesh::region::{PlaneConditions, fill_region};
use nablab_mesh::slice::{
    curve_crossings, project_lines, project_triangles, silhouette, slice_parametric, slice_zero_set,
};
use nablab_mesh::{Domain, FillSettings, Plane, SliceSettings, SurfaceMesh};

use crate::inspect::MARKER_ID_BIT;
use crate::jobs::MeshJobs;
use crate::ranges::{ViewBox, nice_step};
use crate::render::SceneObject;
use crate::scene::overlay;
use crate::state::{Document, ProjectionMode};

/// A sliceable row: its id, colour, (range-resolved) plot and current mesh with its generation.
type Source = (u64, Color32, Plot, Option<(u64, Arc<SurfaceMesh>)>);

pub type Seg = [[f64; 2]; 2];

/// Shadow regions are filled only up to this many triangles (the outline is always drawn).
const MAX_SHADOW_TRIANGLES: usize = 150_000;
/// Width of slice curves in the 3D view, in points.
pub const SLICE_WIDTH_PT: f32 = 2.5;
/// Approximate number of contour levels across the box.
const CONTOUR_LEVELS: usize = 10;

/// One surface's or curve's contribution to a slice view.
#[derive(Clone, Debug, Default)]
pub struct Layer {
    pub row: u64,
    pub color: Color32,
    /// Slice curves (plane coordinates).
    pub segments: Vec<Seg>,
    /// Points where curves pass through the plane.
    pub points: Vec<[f64; 2]>,
    /// A region's cross-section, filled (D-75).
    pub fill: Vec<[[f64; 2]; 3]>,
    /// Shadow mode: projected triangles (filled) and the outline / projected curve.
    pub shadow: Vec<[[f64; 2]; 3]>,
    pub outline: Vec<Seg>,
    /// Contour mode: (level offset relative to the plane, curves).
    pub contours: Vec<(f64, Vec<Seg>)>,
}

/// Everything a slice row shows.
#[derive(Clone, Debug)]
pub struct SliceView {
    pub plane: Plane,
    pub basis: nablab_mesh::Basis,
    /// The plane's footprint in the view box, in plane coordinates (`None` if the plane misses the box).
    pub rect: Option<[[f64; 2]; 2]>,
    pub mode: ProjectionMode,
    pub layers: Vec<Layer>,
}

impl SliceView {
    /// Names of the 2D axes: the world axes for axis-aligned planes, else `s` and `t`.
    pub fn axis_names(&self) -> [&'static str; 2] {
        self.basis.names.unwrap_or(["s", "t"])
    }

    /// The slice-curve point nearest to `q` (plane coordinates) within `reach`: its row, the point, and the unit
    /// direction of the curve there (for picking in the 2D view).
    pub fn nearest(&self, q: [f64; 2], reach: f64) -> Option<(u64, [f64; 2], [f64; 2])> {
        let mut best: Option<(f64, u64, [f64; 2], [f64; 2])> = None;
        for layer in &self.layers {
            for [a, b] in &layer.segments {
                let d = [b[0] - a[0], b[1] - a[1]];
                let len2 = d[0] * d[0] + d[1] * d[1];
                if len2 <= 0.0 || !len2.is_finite() {
                    continue;
                }
                let t = (((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0);
                let p = [a[0] + t * d[0], a[1] + t * d[1]];
                let dist = (p[0] - q[0]).hypot(p[1] - q[1]);
                if dist <= reach && best.is_none_or(|b| dist < b.0) {
                    let len = len2.sqrt();
                    best = Some((dist, layer.row, p, [d[0] / len, d[1] / len]));
                }
            }
        }
        best.map(|(_, row, p, dir)| (row, p, dir))
    }

    /// The world direction across the curve at a [`SliceView::nearest`] point, in the plane.
    pub fn across(&self, dir: [f64; 2]) -> [f64; 3] {
        let (s, t) = (self.basis.s, self.basis.t);
        // Turn the curve's direction a quarter turn within the plane.
        [0, 1, 2].map(|k| -dir[1] * s[k] + dir[0] * t[k])
    }
}

#[derive(Default)]
pub struct Slicer {
    cache: HashMap<u64, (String, Arc<SliceView>)>,
}

/// The plane of a slice row, after the offset slider.
pub fn row_plane(normal: [f64; 3], offset: f64, shift: f64) -> Option<Plane> {
    Plane::new(normal, offset).map(|p| p.shifted(shift))
}

/// Range of the plane's offset that keeps it inside the box (for the slider).
pub fn offset_range(normal: [f64; 3], view_box: &ViewBox) -> Option<[f64; 2]> {
    let p = Plane::new(normal, 0.0)?;
    let r = view_box.as_array();
    let ds: Vec<f64> = (0..8usize)
        .map(|m| {
            let c = [0, 1, 2].map(|k| r[k][(m >> k) & 1]);
            p.distance(c)
        })
        .collect();
    Some([
        ds.iter().copied().fold(f64::INFINITY, f64::min),
        ds.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    ])
}

/// The offset slider's range: the box's extent along the normal, rounded to the nearest coarse "nice" step so a
/// panned box (z from −9.27 to 10.73) still gives a slider from −10 to 10 (D-77).
pub fn slider_range(normal: [f64; 3], view_box: &ViewBox) -> Option<[f64; 2]> {
    let [lo, hi] = offset_range(normal, view_box)?;
    let step = crate::ranges::nice_step(hi - lo, 4);
    if !(step.is_finite() && step > 0.0) {
        return Some([lo, hi]);
    }
    let (a, b) = ((lo / step).round() * step, (hi / step).round() * step);
    Some(if b > a { [a, b] } else { [lo, hi] })
}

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

fn tapes(comps: &[Expr; 3], names: &[&str]) -> Option<[Tape; 3]> {
    Some([
        Tape::compile(&comps[0], names).ok()?,
        Tape::compile(&comps[1], names).ok()?,
        Tape::compile(&comps[2], names).ok()?,
    ])
}

/// Slices of one plot by `plane` over the plane rectangle `rect`.
fn slice_plot(
    plot: &Plot,
    plane: &Plane,
    rect: [[f64; 2]; 2],
    settings: SliceSettings,
) -> (Vec<Seg>, Vec<[f64; 2]>) {
    match plot {
        Plot::Explicit { .. } | Plot::Implicit { .. } => {
            let segs = zero_set(plot)
                .and_then(|f| Tape::compile(&f, &["x", "y", "z"]).ok())
                .map(|t| slice_zero_set(&t, plane, rect, settings))
                .unwrap_or_default();
            (segs, Vec::new())
        }
        Plot::ParametricSurface {
            params,
            comps,
            ranges,
        } => {
            let uv = match (ranges[0], ranges[1]) {
                ((Some(a), Some(b)), (Some(c), Some(d))) => [[a, b], [c, d]],
                _ => return (Vec::new(), Vec::new()),
            };
            let segs = tapes(comps, &[params[0].as_str(), params[1].as_str()])
                .map(|t| slice_parametric(&t, uv, plane, settings))
                .unwrap_or_default();
            (segs, Vec::new())
        }
        Plot::ParametricCurve {
            param,
            comps,
            range,
        } => {
            let (Some(a), Some(b)) = *range else {
                return (Vec::new(), Vec::new());
            };
            let pts = tapes(comps, &[param.as_str()])
                .map(|t| curve_crossings(&t, [a, b], plane))
                .unwrap_or_default();
            (Vec::new(), pts)
        }
        // A region (D-75): each bound's slice where the other bounds hold.
        Plot::Region { bounds } => {
            let tapes: Vec<Tape> = bounds
                .iter()
                .filter_map(|b| Tape::compile(&b.level, &["x", "y", "z"]).ok())
                .collect();
            let basis = plane.basis();
            let mut regs = Vec::new();
            let mut segs = Vec::new();
            for (i, t) in tapes.iter().enumerate() {
                for seg in slice_zero_set(t, plane, rect, settings) {
                    let mid = basis
                        .from_plane([0.5 * (seg[0][0] + seg[1][0]), 0.5 * (seg[0][1] + seg[1][1])]);
                    let scale = 1e-9 * (1.0 + mid.iter().map(|v| v.abs()).sum::<f64>());
                    if tapes
                        .iter()
                        .enumerate()
                        .all(|(j, tj)| j == i || tj.eval_with(&mid, &mut regs) <= scale)
                    {
                        segs.push(seg);
                    }
                }
            }
            (segs, Vec::new())
        }
        _ => (Vec::new(), Vec::new()),
    }
}

/// The cross-section of a region by `plane`, clipped to the box, as triangles in plane coordinates.
fn region_fill(
    bounds: &[nablab_math::Bound],
    plane: &Plane,
    rect: [[f64; 2]; 2],
    view_box: &ViewBox,
) -> Vec<[[f64; 2]; 3]> {
    let basis = plane.basis();
    let mut levels: Vec<Expr> = bounds.iter().map(|b| b.level.clone()).collect();
    // The box as two more conditions per axis (lo − x ≤ 0, x − hi ≤ 0).
    for (k, name) in ["x", "y", "z"].iter().enumerate() {
        let r = view_box.ranges[k];
        levels.push(Expr::sub(Expr::num(r.min()), Expr::var(name)));
        levels.push(Expr::sub(Expr::var(name), Expr::num(r.max())));
    }
    let Ok(mut c) = PlaneConditions::new(&levels, basis.origin, basis.s, basis.t) else {
        return Vec::new();
    };
    fill_region(&mut c, rect, FillSettings::default())
}

impl Slicer {
    /// Recomputes the slice views whose inputs changed; drops those of removed rows.
    pub fn update(&mut self, doc: &mut Document, jobs: &MeshJobs) {
        let view_box = doc.view_box;
        // Sources: visible rows with a (resolved) plot that can be sliced, with their current meshes.
        let mut sources: Vec<Source> = Vec::new();
        for r in doc.rows.iter_mut().filter(|r| r.visible) {
            let (id, color) = (r.id, r.color);
            let Some(plot) = r.analysis().plot() else {
                continue;
            };
            if !matches!(
                plot,
                Plot::Explicit { .. }
                    | Plot::Implicit { .. }
                    | Plot::ParametricSurface { .. }
                    | Plot::ParametricCurve { .. }
                    | Plot::Region { .. }
            ) {
                continue;
            }
            // Use the meshed (range-resolved) plot when there is one.
            let ready = jobs.ready(id);
            let plot = ready.map_or_else(|| plot.clone(), |r| r.key.plot.clone());
            sources.push((
                id,
                color,
                plot,
                ready.map(|r| (r.generation, r.mesh.clone())),
            ));
        }
        let mut live = Vec::new();
        for r in doc.rows.iter_mut() {
            let id = r.id;
            let (shift, mode) = (r.slice_shift, r.projection);
            let Some(Plot::Slice { normal, offset }) = r.analysis().plot() else {
                continue;
            };
            let Some(plane) = row_plane(*normal, *offset, shift) else {
                continue;
            };
            live.push(id);
            let key = format!(
                "{plane:?}{mode:?}{:?}{:?}",
                view_box.as_array(),
                sources
                    .iter()
                    .filter(|s| s.0 != id)
                    .map(|s| (s.0, s.1, format!("{:?}", s.2), s.3.as_ref().map(|m| m.0)))
                    .collect::<Vec<_>>()
            );
            if self.cache.get(&id).is_some_and(|(k, _)| *k == key) {
                continue;
            }
            let view = compute(
                &plane,
                mode,
                &view_box,
                sources.iter().filter(|s| s.0 != id),
            );
            self.cache.insert(id, (key, Arc::new(view)));
        }
        self.cache.retain(|id, _| live.contains(id));
    }

    pub fn view(&self, row: u64) -> Option<Arc<SliceView>> {
        self.cache.get(&row).map(|(_, v)| v.clone())
    }

    /// 3D overlay: each visible slice row's plane polygon and the slice curves on the surfaces.
    pub fn objects(&self, doc: &Document) -> Vec<SceneObject> {
        let mut out = Vec::new();
        for r in doc.rows.iter().filter(|r| r.visible) {
            let Some(view) = self.view(r.id) else {
                continue;
            };
            if let Some(o) = plane_object(r.id, &view.plane, r.color, &doc.view_box) {
                out.push(o);
            }
            for (k, layer) in view.layers.iter().enumerate() {
                let segs: Vec<[[f64; 3]; 2]> = layer
                    .segments
                    .iter()
                    .map(|s| s.map(|p| view.basis.from_plane(p)))
                    .collect();
                let pts: Vec<[[f64; 3]; 2]> = layer
                    .points
                    .iter()
                    .map(|p| {
                        let w = view.basis.from_plane(*p);
                        [w, w]
                    })
                    .collect();
                let id = (r.id | MARKER_ID_BIT) ^ ((k as u64 + 1) << 40);
                if !segs.is_empty() {
                    out.push(overlay(
                        id,
                        &segs,
                        darker(layer.color),
                        SLICE_WIDTH_PT,
                        &doc.view_box,
                    ));
                }
                if !pts.is_empty() {
                    out.push(overlay(
                        id ^ (1 << 39),
                        &pts,
                        darker(layer.color),
                        -8.0,
                        &doc.view_box,
                    ));
                }
            }
        }
        out
    }
}

/// Slice curves are drawn a little darker than the surface they lie on, so they stand out.
pub fn darker(c: Color32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    let f = |v: u8| (f32::from(v) * 0.7) as u8;
    Color32::from_rgb(f(r), f(g), f(b))
}

fn compute<'a>(
    plane: &Plane,
    mode: ProjectionMode,
    view_box: &ViewBox,
    sources: impl Iterator<Item = &'a (u64, Color32, Plot, Option<(u64, Arc<SurfaceMesh>)>)>,
) -> SliceView {
    let basis = plane.basis();
    let ranges = view_box.as_array();
    let rect = basis.rect_in_box(plane, &ranges);
    let settings = SliceSettings::default();
    // Contour levels: evenly spaced parallel planes inside the box (the plane itself excluded: it is the slice).
    let levels: Vec<f64> = match (mode, offset_range(plane.normal, view_box)) {
        (ProjectionMode::Contours, Some([lo, hi])) => {
            let step = nice_step(hi - lo, CONTOUR_LEVELS);
            let first = ((lo - plane.offset) / step).ceil() as i64;
            let last = ((hi - plane.offset) / step).floor() as i64;
            (first..=last)
                .filter(|k| *k != 0)
                .map(|k| k as f64 * step)
                .collect()
        }
        _ => Vec::new(),
    };
    let layers = sources
        .map(|(id, color, plot, mesh)| {
            let mut layer = Layer {
                row: *id,
                color: *color,
                ..Layer::default()
            };
            if let Some(rect) = rect {
                let (segs, pts) = slice_plot(plot, plane, rect, settings);
                // Keep only what lies inside the box (the rectangle covers more than the plane's footprint).
                layer.segments = segs
                    .into_iter()
                    .filter(|s| s.iter().all(|p| inside(view_box, basis.from_plane(*p))))
                    .collect();
                layer.points = pts
                    .into_iter()
                    .filter(|p| inside(view_box, basis.from_plane(*p)))
                    .collect();
                if let Plot::Region { bounds } = plot {
                    layer.fill = region_fill(bounds, plane, rect, view_box);
                }
            }
            match mode {
                ProjectionMode::None => {}
                ProjectionMode::Shadow => {
                    if let Some((_, m)) = mesh {
                        if matches!(plot, Plot::ParametricCurve { .. }) {
                            layer.outline = project_lines(m, plane);
                        } else {
                            layer.outline = silhouette(m, plane);
                            if m.triangle_count() <= MAX_SHADOW_TRIANGLES {
                                layer.shadow = project_triangles(m, plane);
                            }
                        }
                    }
                }
                ProjectionMode::Contours => {
                    let coarse = SliceSettings {
                        depth: settings.depth.saturating_sub(1),
                        ..settings
                    };
                    for &dl in &levels {
                        let p = plane.shifted(dl);
                        let Some(r) = p.basis().rect_in_box(&p, &ranges) else {
                            continue;
                        };
                        let (segs, _) = slice_plot(plot, &p, r, coarse);
                        let pb = p.basis();
                        let segs: Vec<Seg> = segs
                            .into_iter()
                            .filter(|s| s.iter().all(|q| inside(view_box, pb.from_plane(*q))))
                            .collect();
                        if !segs.is_empty() {
                            // Same (s, t) axes on every parallel plane: the curves are already "projected".
                            layer.contours.push((dl, segs));
                        }
                    }
                }
            }
            layer
        })
        .collect();
    SliceView {
        plane: *plane,
        basis,
        rect,
        mode,
        layers,
    }
}

fn inside(view_box: &ViewBox, p: [f64; 3]) -> bool {
    (0..3).all(|k| {
        let r = view_box.ranges[k];
        let pad = 1e-9 * r.width();
        p[k] >= r.min() - pad && p[k] <= r.max() + pad
    })
}

/// The plane clipped to the box as a translucent polygon with an outline.
fn plane_object(id: u64, plane: &Plane, color: Color32, view_box: &ViewBox) -> Option<SceneObject> {
    let ranges = view_box.as_array();
    let basis = plane.basis();
    // Plane ∩ box edges, sorted around their centre.
    let mut pts: Vec<[f64; 2]> = Vec::new();
    let corner = |m: usize| [0, 1, 2].map(|k| ranges[k][(m >> k) & 1]);
    for a in 0..8usize {
        for k in 0..3 {
            if a >> k & 1 == 1 {
                continue;
            }
            let (p, q) = (corner(a), corner(a | 1 << k));
            let (dp, dq) = (plane.distance(p), plane.distance(q));
            if (dp <= 0.0) != (dq <= 0.0) {
                let f = dp / (dp - dq);
                pts.push(basis.to_plane([0, 1, 2].map(|i| p[i] + (q[i] - p[i]) * f)));
            }
        }
    }
    if pts.len() < 3 {
        return None;
    }
    let c = pts
        .iter()
        .fold([0.0; 2], |a, p| [a[0] + p[0], a[1] + p[1]])
        .map(|v| v / pts.len() as f64);
    pts.sort_by(|a, b| {
        (a[1] - c[1])
            .atan2(a[0] - c[0])
            .total_cmp(&(b[1] - c[1]).atan2(b[0] - c[0]))
    });
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-12);
    let domain = Domain::new(ranges);
    let world: Vec<[f64; 3]> = pts.iter().map(|p| basis.from_plane(*p)).collect();
    let mut o = overlay(
        id,
        &(0..world.len())
            .map(|i| [world[i], world[(i + 1) % world.len()]])
            .collect::<Vec<_>>(),
        color,
        1.5,
        view_box,
    );
    let n_frame = [0, 1, 2].map(|k| (plane.normal[k] * domain.half(k)) as f32);
    let mut mesh = (*o.mesh).clone();
    mesh.positions = world
        .iter()
        .map(|w| [0, 1, 2].map(|k| domain.normalize(k, w[k]) as f32))
        .collect();
    mesh.normals = vec![n_frame; world.len()];
    mesh.indices = (1..world.len() as u32 - 1)
        .flat_map(|i| [0, i, i + 1])
        .collect();
    o.mesh = Arc::new(mesh);
    o.fill[3] = 0.16;
    Some(o)
}

#[cfg(test)]
mod tests {
    // REQ: UI-6
    use super::*;

    fn doc_with(rows: &[&str]) -> (Document, MeshJobs) {
        let mut doc = Document::default();
        doc.rows[0].text = rows[0].into();
        for r in &rows[1..] {
            doc.push_row(r);
        }
        let mut jobs = MeshJobs::default();
        let w = crate::scene::wanted(&mut doc);
        jobs.update(&w, &|| {});
        jobs.wait_all(&|| {});
        (doc, jobs)
    }

    #[test]
    fn slice_rows_slice_every_visible_surface_and_curve() {
        let (mut doc, jobs) = doc_with(&[
            "x^2 + y^2 + z^2 = 25",
            "(5 cos(t), 5 sin(t), 10 t - 5)",
            "slice z = 0",
        ]);
        let mut s = Slicer::default();
        s.update(&mut doc, &jobs);
        let v = s.view(doc.rows[2].id).unwrap();
        assert_eq!(v.axis_names(), ["x", "y"]);
        assert_eq!(v.layers.len(), 2);
        for p in v.layers[0].segments.iter().flatten() {
            assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - 5.0).abs() < 1e-8);
        }
        // The curve crosses z = 0 at t = 0.5: (5 cos 0.5, 5 sin 0.5).
        assert_eq!(v.layers[1].points.len(), 1);
        assert!((v.layers[1].points[0][0] - 5.0 * 0.5f64.cos()).abs() < 1e-8);
        // 3D overlay: plane polygon (4 corners of the box section) + slice curves + the curve's crossing point.
        let objs = s.objects(&doc);
        assert_eq!(objs.len(), 3);
        assert_eq!(objs[0].mesh.positions.len(), 4);
        assert!(objs[0].fill[3] < 0.5);
    }

    #[test]
    fn offset_slider_and_projection_modes() {
        // REQ: UI-6, D-10 — moving the plane; shadow; contour stack of a paraboloid → circles at √c.
        let (mut doc, jobs) = doc_with(&["z = x^2 + y^2", "slice z = 0"]);
        let mut s = Slicer::default();
        let slice = doc.rows[1].id;
        s.update(&mut doc, &jobs);
        // z = 0 only touches the paraboloid at the origin: at most a vanishing loop there.
        for p in s.view(slice).unwrap().layers[0].segments.iter().flatten() {
            assert!(p[0].hypot(p[1]) < 0.05, "{p:?}");
        }
        doc.rows[1].slice_shift = 4.0;
        s.update(&mut doc, &jobs);
        let v = s.view(slice).unwrap();
        assert_eq!(v.plane.offset, 4.0);
        for p in v.layers[0].segments.iter().flatten() {
            assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - 2.0).abs() < 1e-8);
        }
        assert_eq!(
            offset_range([0.0, 0.0, 1.0], &doc.view_box),
            Some([-10.0, 10.0])
        );
        assert_eq!(
            slider_range([0.0, 0.0, 1.0], &doc.view_box),
            Some([-10.0, 10.0])
        );

        doc.rows[1].slice_shift = 0.0;
        doc.rows[1].projection = ProjectionMode::Contours;
        s.update(&mut doc, &jobs);
        let v = s.view(slice).unwrap();
        let levels: Vec<f64> = v.layers[0].contours.iter().map(|c| c.0).collect();
        assert_eq!(levels, [2.0, 4.0, 6.0, 8.0, 10.0]);
        for (c, segs) in &v.layers[0].contours {
            for p in segs.iter().flatten() {
                assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - c.sqrt()).abs() < 1e-8);
            }
        }

        doc.rows[1].projection = ProjectionMode::Shadow;
        s.update(&mut doc, &jobs);
        let v = s.view(slice).unwrap();
        assert!(!v.layers[0].shadow.is_empty());
    }

    #[test]
    fn a_region_slices_to_a_filled_area() {
        // REQ: IN-10, D-75 — the ball x² + y² + z² ≤ 25 cut by z = 3: a filled disk of radius 4 with its circle.
        let (mut doc, jobs) = doc_with(&["x^2 + y^2 + z^2 <= 25", "slice z = 3"]);
        let mut s = Slicer::default();
        s.update(&mut doc, &jobs);
        let v = s.view(doc.rows[1].id).unwrap();
        let layer = &v.layers[0];
        let area: f64 = layer
            .fill
            .iter()
            .map(|[a, b, c]| {
                0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs()
            })
            .sum();
        assert!(
            (area - 16.0 * std::f64::consts::PI).abs() < 0.05,
            "area {area}"
        );
        assert!(!layer.segments.is_empty());
        for p in layer.segments.iter().flatten() {
            assert!((p[0].hypot(p[1]) - 4.0).abs() < 1e-6);
        }
        // Between two surfaces: only the parts of each boundary where the other bound holds.
        let (mut doc, jobs) = doc_with(&["0 <= z <= 4 - x^2 - y^2", "slice y = 0"]);
        s.update(&mut doc, &jobs);
        let v = s.view(doc.rows[1].id).unwrap();
        for p in v.layers[0].segments.iter().flatten() {
            // Plane coordinates (x, z): on z = 0 within |x| ≤ 2, or on the parabola above z = 0.
            let w = v.basis.from_plane(*p);
            assert!(w[2] >= -1e-6 && w[0].abs() <= 2.0 + 1e-6, "{w:?}");
        }
    }

    // REQ: UI-6
    #[test]
    fn the_offset_slider_spans_round_numbers_after_panning() {
        let mut vb = ViewBox::default();
        for r in &mut vb.ranges {
            *r = crate::ranges::AxisRange::new(r.min() + 0.731, r.max() + 0.731).unwrap();
        }
        assert_eq!(slider_range([0.0, 0.0, 1.0], &vb), Some([-10.0, 10.0]));
        let mut small = ViewBox::default();
        small.ranges[2] = crate::ranges::AxisRange::new(0.04, 1.04).unwrap();
        assert_eq!(slider_range([0.0, 0.0, 1.0], &small), Some([0.0, 1.0]));
    }
}
