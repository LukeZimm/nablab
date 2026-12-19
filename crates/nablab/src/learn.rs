//! Learning tools (§8; D-09, D-41).
//!
//! - Point tools, toggled on the pinned point's card: tangent plane (all surfaces), and for explicit surfaces the
//!   traces along both axes with their tangent lines, the gradient arrow and the directional derivative (direction
//!   set by dragging the arrow's tip or with the card's slider).
//! - Row tools, from an explicit surface's menu: level curves on the box floor, gradient field on the floor, critical
//!   points (max/min/saddle) and extrema on a constraint curve (another row, `g(a, b) = 0`).
//!
//! Everything is computed in world coordinates and drawn as overlay objects plus text labels.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::Color32;
use nablab_math::{Axis, Expr, Plot, Tape};
use nablab_mesh::calculus::{
    self, Constrained, ConstrainedKind, Criticals, Kind, Linearization, SolveSettings,
};
use nablab_mesh::slice::slice_zero_set;
use nablab_mesh::{Plane, SliceSettings};

use crate::inspect::{Detail, Probe, short};
use crate::ranges::{ViewBox, format_tick, nice_step};
use crate::render::SceneObject;
use crate::scene::{overlay, patch};
use crate::slicing::darker;
use crate::state::Document;

/// Ids of learning-tool overlay objects (row id | this bit, plus a small kind offset in bits 56..60).
pub const LEARN_ID_BIT: u64 = 1 << 61;

/// Tools enabled from a row's menu (explicit surfaces only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowTools {
    /// Level curves on the box floor.
    pub contours: bool,
    /// Gradient arrows on the box floor.
    pub gradient_field: bool,
    /// Critical points marked and classified.
    pub critical_points: bool,
    /// Extrema on the curve of another row (by id).
    pub constraint: Option<u64>,
}

impl RowTools {
    pub fn any(&self) -> bool {
        self.contours || self.gradient_field || self.critical_points || self.constraint.is_some()
    }
}

/// Tools shown at the pinned point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointTools {
    pub tangent_plane: bool,
    pub traces: bool,
    pub gradient: bool,
    pub directional: bool,
    /// Direction of the directional derivative: angle from the first independent axis, radians.
    pub angle: f64,
    /// Arrows for F and curl F of the visible vector fields at the point (D-84).
    pub field_arrows: bool,
}

impl Default for PointTools {
    fn default() -> Self {
        Self {
            tangent_plane: false,
            traces: false,
            gradient: false,
            directional: false,
            angle: std::f64::consts::FRAC_PI_6,
            field_arrows: false,
        }
    }
}

/// A text label at a world point.
#[derive(Clone, Debug, PartialEq)]
pub struct Label3d {
    pub world: [f64; 3],
    pub text: String,
    pub color: Color32,
}

/// An explicit surface `dep = f(a, b)`.
#[derive(Clone, Debug)]
pub struct Graph {
    pub dep: Axis,
    pub ab: [Axis; 2],
    pub expr: Expr,
    pub tape: Tape,
}

impl Graph {
    pub fn of(plot: &Plot) -> Option<Graph> {
        let Plot::Explicit { dep, expr } = plot else {
            return None;
        };
        let ab = dep.others();
        let tape = Tape::compile(expr, &[ab[0].name(), ab[1].name()]).ok()?;
        Some(Graph {
            dep: *dep,
            ab,
            expr: expr.clone(),
            tape,
        })
    }

    /// The world point with independent coordinates `(a, b)` and dependent value `v`.
    pub fn world(&self, a: f64, b: f64, v: f64) -> [f64; 3] {
        let mut p = [0.0; 3];
        p[self.ab[0] as usize] = a;
        p[self.ab[1] as usize] = b;
        p[self.dep as usize] = v;
        p
    }

    pub fn eval(&self, a: f64, b: f64) -> f64 {
        self.tape.eval::<f64>(&[a, b])
    }

    fn ranges(&self, vb: &ViewBox) -> ([f64; 2], [f64; 2], [f64; 2]) {
        let r = vb.as_array();
        (
            r[self.ab[0] as usize],
            r[self.ab[1] as usize],
            r[self.dep as usize],
        )
    }
}

/// The curve `g = 0` a row describes in the independent coordinates of `graph`, as an expression in them.
fn constraint_expr(plot: &Plot, dep: Axis) -> Option<Expr> {
    let g = match plot {
        Plot::Implicit { f } => f.clone(),
        Plot::Explicit { dep: d, expr } if *d != dep => {
            Expr::sub(Expr::var(d.name()), expr.clone())
        }
        _ => return None,
    };
    (!g.free_vars().contains(dep.name())).then_some(g)
}

/// Rows that can constrain `row`'s surface: curves in its independent coordinates (`x² + y² = 4`, `y = x²`).
pub fn constraint_candidates(doc: &mut Document, row: u64) -> Vec<(u64, usize)> {
    let Some(Plot::Explicit { dep, .. }) = doc.row_mut(row).and_then(|r| r.analysis().plot())
    else {
        return Vec::new();
    };
    let dep = *dep;
    let mut out = Vec::new();
    for (i, r) in doc.rows.iter_mut().enumerate() {
        if r.id == row {
            continue;
        }
        if r.analysis()
            .plot()
            .is_some_and(|p| constraint_expr(p, dep).is_some())
        {
            out.push((r.id, i));
        }
    }
    out
}

/// Results of a row's tools.
#[derive(Clone, Debug, Default)]
pub struct RowResult {
    pub contours: Vec<[[f64; 3]; 2]>,
    pub field: Vec<[[f64; 3]; 2]>,
    pub criticals: Option<Criticals>,
    pub constrained: Option<Constrained>,
    /// The constraint curve lifted onto the surface.
    pub constraint_curve: Vec<[[f64; 3]; 2]>,
    pub constraint_color: Option<Color32>,
    pub critical_points: Vec<([f64; 3], &'static str)>,
    pub constrained_points: Vec<([f64; 3], &'static str)>,
    pub note: Option<String>,
}

/// Cached row-tool results.
#[derive(Default)]
pub struct Learn {
    cache: HashMap<u64, (String, Arc<RowResult>)>,
}

impl Learn {
    /// Recomputes the results whose inputs changed.
    pub fn update(&mut self, doc: &mut Document) {
        let vb = doc.view_box;
        let mut live = Vec::new();
        let n = doc.rows.len();
        for i in 0..n {
            let (id, tools, visible) = (doc.rows[i].id, doc.rows[i].tools, doc.rows[i].visible);
            if !tools.any() || !visible {
                continue;
            }
            let Some(plot) = doc.rows[i].analysis().plot().cloned() else {
                continue;
            };
            let constraint = tools.constraint.and_then(|c| {
                let r = doc.row_mut(c)?;
                let color = r.color;
                Some((r.analysis().plot()?.clone(), color))
            });
            // Keyed by the resolved plots, not the rows' text: a slider changes what `z = a x^2` means without
            // changing its text.
            let key = format!(
                "{:?}|{tools:?}|{plot:?}|{:?}",
                vb.as_array(),
                constraint.as_ref()
            );
            live.push(id);
            if self.cache.get(&id).is_some_and(|(k, _)| *k == key) {
                continue;
            }
            let result = compute_row(
                &plot,
                &tools,
                constraint.as_ref().map(|(p, c)| (p, *c)),
                &vb,
            );
            self.cache.insert(id, (key, Arc::new(result)));
        }
        self.cache.retain(|id, _| live.contains(id));
    }

    pub fn result(&self, row: u64) -> Option<Arc<RowResult>> {
        self.cache.get(&row).map(|(_, r)| r.clone())
    }

    /// Notes for the rows' status lines.
    pub fn notes(&self) -> impl Iterator<Item = (u64, &str)> {
        self.cache
            .iter()
            .filter_map(|(id, (_, r))| r.note.as_deref().map(|n| (*id, n)))
    }

    /// Overlay objects for the rows' tools.
    pub fn objects(&self, doc: &Document) -> Vec<SceneObject> {
        let mut out = Vec::new();
        let vb = &doc.view_box;
        for r in doc.rows.iter().filter(|r| r.visible) {
            let Some((_, res)) = self.cache.get(&r.id) else {
                continue;
            };
            let id = |k: u64| r.id | LEARN_ID_BIT | (k << 56);
            if !res.contours.is_empty() {
                out.push(overlay(id(1), &res.contours, darker(r.color), 1.5, vb));
            }
            if !res.field.is_empty() {
                out.push(overlay(id(2), &res.field, Color32::from_gray(90), 1.3, vb));
            }
            if !res.constraint_curve.is_empty() {
                let c = res.constraint_color.unwrap_or(Color32::BLACK);
                out.push(overlay(id(3), &res.constraint_curve, darker(c), 3.0, vb));
            }
            for (k, pts) in [(4, &res.critical_points), (5, &res.constrained_points)] {
                for (j, (p, kind)) in pts.iter().enumerate() {
                    let color = kind_color(kind);
                    out.push(overlay(
                        id(k) | (j as u64) << 40,
                        &[[*p, *p]],
                        color,
                        -10.0,
                        vb,
                    ));
                }
            }
        }
        out
    }

    /// Labels next to critical and constrained points.
    pub fn labels(&self, doc: &Document) -> Vec<Label3d> {
        let mut out = Vec::new();
        for r in doc.rows.iter().filter(|r| r.visible) {
            let Some((_, res)) = self.cache.get(&r.id) else {
                continue;
            };
            for (p, kind) in res.critical_points.iter().chain(&res.constrained_points) {
                out.push(Label3d {
                    world: *p,
                    text: (*kind).to_owned(),
                    color: kind_color(kind),
                });
            }
        }
        out
    }
}

fn kind_color(kind: &str) -> Color32 {
    match kind {
        "max" => Color32::from_rgb(0xc0, 0x30, 0x30),
        "min" => Color32::from_rgb(0x20, 0x60, 0xc0),
        "saddle" => Color32::from_rgb(0x20, 0x90, 0x40),
        _ => Color32::from_gray(110),
    }
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Max => "max",
        Kind::Min => "min",
        Kind::Saddle => "saddle",
        Kind::Inconclusive => "?",
    }
}

fn constrained_name(k: ConstrainedKind) -> &'static str {
    match k {
        ConstrainedKind::Max => "max",
        ConstrainedKind::Min => "min",
        ConstrainedKind::Inconclusive => "?",
        ConstrainedKind::Singular => "singular",
    }
}

/// The plane of the box floor for `graph` (dep = its lowest visible value).
fn floor_plane(graph: &Graph, vb: &ViewBox) -> Option<Plane> {
    let mut n = [0.0; 3];
    n[graph.dep as usize] = 1.0;
    Plane::new(n, vb.as_array()[graph.dep as usize][0])
}

/// Zero set of `g(a, b)` drawn on the floor (world segments).
fn curve_on_floor(g: &Expr, graph: &Graph, vb: &ViewBox) -> Vec<[[f64; 3]; 2]> {
    let Ok(tape) = Tape::compile(g, &["x", "y", "z"]) else {
        return Vec::new();
    };
    let Some(plane) = floor_plane(graph, vb) else {
        return Vec::new();
    };
    let basis = plane.basis();
    let Some(rect) = basis.rect_in_box(&plane, &vb.as_array()) else {
        return Vec::new();
    };
    slice_zero_set(&tape, &plane, rect, SliceSettings::default())
        .into_iter()
        .map(|s| s.map(|q| basis.from_plane(q)))
        .collect()
}

fn compute_row(
    plot: &Plot,
    tools: &RowTools,
    constraint: Option<(&Plot, Color32)>,
    vb: &ViewBox,
) -> RowResult {
    let mut out = RowResult::default();
    let Some(graph) = Graph::of(plot) else {
        out.note = Some("tools work on surfaces z = f(x, y) (or x = …, y = …)".into());
        return out;
    };
    let (ra, rb, rd) = graph.ranges(vb);
    let rect = [ra, rb];
    let in_range = |v: f64| v.is_finite() && v >= rd[0] && v <= rd[1];
    let mut notes: Vec<String> = Vec::new();

    if tools.contours {
        let step = nice_step(rd[1] - rd[0], 10);
        let mut level = (rd[0] / step).ceil() * step;
        while level <= rd[1] + 1e-9 * step {
            let g = Expr::sub(graph.expr.clone(), Expr::num(level));
            out.contours.extend(curve_on_floor(&g, &graph, vb));
            level += step;
        }
        notes.push(format!("level curves every {}", format_tick(step, step)));
    }

    if tools.gradient_field {
        const N: usize = 14;
        let floor = rd[0];
        let (ca, cb) = ((ra[1] - ra[0]) / N as f64, (rb[1] - rb[0]) / N as f64);
        let mut samples = Vec::new();
        for j in 0..N {
            for i in 0..N {
                let (a, b) = (ra[0] + (i as f64 + 0.5) * ca, rb[0] + (j as f64 + 0.5) * cb);
                if let Some(l) = calculus::linearize(&graph.tape, [a, b]) {
                    samples.push(l);
                }
            }
        }
        let max = samples
            .iter()
            .map(|l| l.grad[0].hypot(l.grad[1]))
            .fold(0.0f64, f64::max);
        if max > 0.0 {
            for l in &samples {
                let k = 0.85 / max;
                let v = [l.grad[0] * k * ca, l.grad[1] * k * cb];
                arrow(&mut out.field, &graph, [l.at[0], l.at[1]], v, floor, 0.3);
            }
        }
    }

    if tools.critical_points {
        match calculus::critical_points(
            &graph.expr,
            [graph.ab[0].name(), graph.ab[1].name()],
            rect,
            SolveSettings::default(),
        ) {
            Ok(c) => {
                for p in &c.points {
                    if in_range(p.value) {
                        out.critical_points
                            .push((graph.world(p.at[0], p.at[1], p.value), kind_name(p.kind)));
                    }
                }
                notes.push(if c.curve {
                    "critical points form curves".into()
                } else {
                    summary(
                        "critical point",
                        &c.points
                            .iter()
                            .map(|p| kind_name(p.kind))
                            .collect::<Vec<_>>(),
                    )
                });
                out.criticals = Some(c);
            }
            Err(e) => notes.push(format!("critical points: {e}")),
        }
    }

    if let Some((cplot, color)) = constraint {
        match constraint_expr(cplot, graph.dep) {
            None => notes
                .push("the constraint must be a curve in the surface's other two variables".into()),
            Some(g) => {
                out.constraint_color = Some(color);
                out.constraint_curve = curve_on_floor(&g, &graph, vb)
                    .into_iter()
                    .filter_map(|s| {
                        let lift = |p: [f64; 3]| {
                            let (a, b) = (p[graph.ab[0] as usize], p[graph.ab[1] as usize]);
                            let v = graph.eval(a, b);
                            in_range(v).then(|| graph.world(a, b, v))
                        };
                        Some([lift(s[0])?, lift(s[1])?])
                    })
                    .collect();
                match calculus::constrained_extrema(
                    &graph.expr,
                    &g,
                    [graph.ab[0].name(), graph.ab[1].name()],
                    rect,
                    SolveSettings::default(),
                ) {
                    Ok(c) => {
                        for p in &c.points {
                            if in_range(p.value) {
                                out.constrained_points.push((
                                    graph.world(p.at[0], p.at[1], p.value),
                                    constrained_name(p.kind),
                                ));
                            }
                        }
                        let kinds: Vec<&str> =
                            c.points.iter().map(|p| constrained_name(p.kind)).collect();
                        notes.push(format!(
                            "on the constraint: {}",
                            summary("extremum", &kinds)
                        ));
                        out.constrained = Some(c);
                    }
                    Err(e) => notes.push(format!("constrained extrema: {e}")),
                }
            }
        }
    }
    out.note = (!notes.is_empty()).then(|| notes.join(" · "));
    out
}

/// "2 critical points: 1 min, 1 saddle"
fn summary(what: &str, kinds: &[&str]) -> String {
    if kinds.is_empty() {
        return format!("no {what}s in view");
    }
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for k in kinds {
        match counts.iter_mut().find(|(n, _)| n == k) {
            Some(c) => c.1 += 1,
            None => counts.push((k, 1)),
        }
    }
    let parts: Vec<String> = counts.iter().map(|(k, n)| format!("{n} {k}")).collect();
    let plural = if kinds.len() == 1 { "" } else { "s" };
    let what = if what == "extremum" && kinds.len() > 1 {
        "extrema".to_owned()
    } else {
        format!("{what}{plural}")
    };
    format!("{} {what}: {}", kinds.len(), parts.join(", "))
}

/// An arrow from `(a, b)` along `v` (independent coordinates) at height `at_dep`, head size `head` × length.
fn arrow(
    out: &mut Vec<[[f64; 3]; 2]>,
    g: &Graph,
    from: [f64; 2],
    v: [f64; 2],
    at_dep: f64,
    head: f64,
) {
    let tip = [from[0] + v[0], from[1] + v[1]];
    out.push([
        g.world(from[0], from[1], at_dep),
        g.world(tip[0], tip[1], at_dep),
    ]);
    for s in [1.0f64, -1.0] {
        let a = std::f64::consts::FRAC_PI_6;
        let (c, sn) = (a.cos(), (s * a).sin());
        let back = [
            -(v[0] * c - v[1] * sn) * head,
            -(v[0] * sn + v[1] * c) * head,
        ];
        out.push([
            g.world(tip[0], tip[1], at_dep),
            g.world(tip[0] + back[0], tip[1] + back[1], at_dep),
        ]);
    }
}

/// What the point tools draw and say for a pinned probe.
#[derive(Default)]
pub struct PointView {
    pub objects: Vec<SceneObject>,
    pub labels: Vec<Label3d>,
    /// Lines for the card (formulas with numbers).
    pub lines: Vec<String>,
    /// The directional-derivative arrow tip (drag handle), world.
    pub handle: Option<[f64; 3]>,
    /// Whether the surface is explicit (all four tools apply) or not (tangent plane only).
    pub explicit: bool,
}

const POINT_ID: u64 = LEARN_ID_BIT | (15 << 56);

/// Point tools for `probe` on its row's surface.
pub fn point_tools(probe: &Probe, tools: &PointTools, doc: &mut Document) -> PointView {
    let mut out = PointView::default();
    let vb = doc.view_box;
    let Some(row) = doc.row_mut(probe.row) else {
        return out;
    };
    let color = row.color;
    if !(tools.tangent_plane || tools.traces || tools.gradient || tools.directional) {
        // Nothing to draw: only say which checkboxes apply (no per-frame work while a point is pinned).
        out.explicit = matches!(row.analysis().plot(), Some(Plot::Explicit { .. }));
        return out;
    }
    let graph = row.analysis().plot().and_then(Graph::of);
    let p = probe.world;
    let id = |k: u64| POINT_ID | k;
    let span = |axis: usize| 0.18 * (vb.as_array()[axis][1] - vb.as_array()[axis][0]);

    let Some(graph) = graph else {
        // Implicit / parametric: tangent plane from the normal.
        if tools.tangent_plane
            && let Some(n) = probe.normal
        {
            out.objects.push(plane_patch(id(1), p, n, color, &vb));
            let grad = match &probe.detail {
                Detail::Implicit { grad, .. } => *grad,
                _ => n,
            };
            out.lines
                .push(format!("tangent plane: {}", linear_eq(grad, p)));
        }
        return out;
    };
    out.explicit = true;
    let (a0, b0) = (p[graph.ab[0] as usize], p[graph.ab[1] as usize]);
    let Some(lin) = calculus::linearize(&graph.tape, [a0, b0]) else {
        out.lines.push("not differentiable here".into());
        return out;
    };
    let (na, nb, nd) = (graph.ab[0].name(), graph.ab[1].name(), graph.dep.name());
    let (ia, ib) = (graph.ab[0] as usize, graph.ab[1] as usize);
    let (ha, hb) = (span(ia), span(ib));

    if tools.tangent_plane {
        let corner = |sa: f64, sb: f64| {
            let (a, b) = (a0 + sa * ha, b0 + sb * hb);
            graph.world(a, b, lin.eval([a, b]))
        };
        let quad = [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        out.objects.push(patch(id(1), quad, color, &vb));
        out.lines.push(format!(
            "tangent plane: {nd} = {}",
            linear_rhs(lin.value, &[(lin.grad[0], na, a0), (lin.grad[1], nb, b0)])
        ));
    }

    if tools.traces {
        let axis_colors = doc.display.scheme.axis_colors();
        for k in 0..2 {
            let (range, h) = if k == 0 {
                (graph.ranges(&vb).0, ha)
            } else {
                (graph.ranges(&vb).1, hb)
            };
            let c = axis_colors[graph.ab[k] as usize];
            let along = |t: f64| if k == 0 { (t, b0) } else { (a0, t) };
            let segs = sampled_curve(&graph, &vb, range, along);
            out.objects
                .push(overlay(id(2 + k as u64), &segs, c, 2.5, &vb));
            let slope = lin.grad[k];
            let (da, db) = if k == 0 { (h, 0.0) } else { (0.0, h) };
            let tangent = [
                graph.world(a0 - da, b0 - db, lin.value - slope * h),
                graph.world(a0 + da, b0 + db, lin.value + slope * h),
            ];
            out.objects.push(x_ray(overlay(
                id(4 + k as u64),
                &[tangent],
                darker(c),
                2.0,
                &vb,
            )));
        }
        out.lines.push(format!(
            "slopes: ∂{nd}/∂{na} = {}   ∂{nd}/∂{nb} = {}",
            short(lin.grad[0]),
            short(lin.grad[1])
        ));
    }

    // Arrows are scaled to a fixed size in the box; the card gives the numbers.
    let box_len = |v: [f64; 2]| {
        let half = |k: usize| 0.5 * (vb.as_array()[k][1] - vb.as_array()[k][0]);
        (v[0] / half(ia)).hypot(v[1] / half(ib))
    };
    if tools.gradient {
        let g = lin.grad;
        let len = box_len(g);
        if len > 0.0 {
            let k = 0.35 / len;
            let mut segs = Vec::new();
            arrow(
                &mut segs,
                &graph,
                [a0, b0],
                [g[0] * k, g[1] * k],
                p[graph.dep as usize],
                0.25,
            );
            out.objects.push(x_ray(overlay(
                id(6),
                &segs,
                Color32::from_rgb(0x7a, 0x2c, 0xbf),
                2.5,
                &vb,
            )));
        }
        out.lines.push(format!(
            "∇f = ({}, {})   |∇f| = {}",
            short(g[0]),
            short(g[1]),
            short(g[0].hypot(g[1]))
        ));
    }

    if tools.directional {
        let u = [tools.angle.cos(), tools.angle.sin()];
        let d = lin.directional(u).unwrap_or(0.0);
        let k = 0.35 / box_len(u).max(1e-300);
        let v = [u[0] * k, u[1] * k];
        let orange = Color32::from_rgb(0xe0, 0x7b, 0x10);
        let mut segs = Vec::new();
        arrow(&mut segs, &graph, [a0, b0], v, p[graph.dep as usize], 0.25);
        out.objects
            .push(x_ray(overlay(id(7), &segs, orange, 2.5, &vb)));
        out.handle = Some(graph.world(a0 + v[0], b0 + v[1], p[graph.dep as usize]));
        // The surface's section along u, and its tangent line (slope D_u f).
        let reach = {
            let (ra, rb, _) = graph.ranges(&vb);
            (ra[1] - ra[0]).hypot(rb[1] - rb[0])
        };
        let section = sampled_curve(&graph, &vb, [-reach, reach], |t| {
            (a0 + t * u[0], b0 + t * u[1])
        });
        out.objects
            .push(overlay(id(8), &section, darker(orange), 2.0, &vb));
        let h = 0.6 * k;
        out.objects.push(x_ray(overlay(
            id(9),
            &[[
                graph.world(a0 - h * u[0], b0 - h * u[1], lin.value - d * h),
                graph.world(a0 + h * u[0], b0 + h * u[1], lin.value + d * h),
            ]],
            orange,
            2.0,
            &vb,
        )));
        out.lines.push(format!(
            "D_u f = ∇f·u = {}   u = ({}, {}), {}°",
            short(d),
            short(u[0]),
            short(u[1]),
            short(tools.angle.to_degrees().rem_euclid(360.0))
        ));
    }
    out
}

/// Arrows and tangent lines float off the surface, which can hide them: their hidden parts are drawn faded (D-65).
fn x_ray(mut o: SceneObject) -> SceneObject {
    o.x_ray = true;
    o
}

/// The surface along a path `t ↦ (a, b)` for `t` in `range`, as segments inside the box (broken where undefined or
/// outside).
fn sampled_curve(
    g: &Graph,
    vb: &ViewBox,
    range: [f64; 2],
    path: impl Fn(f64) -> (f64, f64),
) -> Vec<[[f64; 3]; 2]> {
    const N: usize = 400;
    let r = vb.as_array();
    let inside = |p: &[f64; 3]| (0..3).all(|k| p[k] >= r[k][0] && p[k] <= r[k][1]);
    let mut out = Vec::new();
    let mut prev: Option<[f64; 3]> = None;
    for i in 0..=N {
        let t = range[0] + (range[1] - range[0]) * i as f64 / N as f64;
        let (a, b) = path(t);
        let p = g.world(a, b, g.eval(a, b));
        let ok = p.iter().all(|v| v.is_finite()) && inside(&p);
        if ok {
            if let Some(q) = prev {
                out.push([q, p]);
            }
            prev = Some(p);
        } else {
            prev = None;
        }
    }
    out
}

/// A square of the plane through `p` with normal `n` (world), sized in box space.
fn plane_patch(id: u64, p: [f64; 3], n: [f64; 3], color: Color32, vb: &ViewBox) -> SceneObject {
    // Work in box space, where the box is a cube: the normal transforms with the inverse scale.
    let pb = vb.to_box(p);
    let d = vb.box_delta_to_world([1.0, 1.0, 1.0]);
    let nb = [n[0] * d[0], n[1] * d[1], n[2] * d[2]];
    let len = (nb[0] * nb[0] + nb[1] * nb[1] + nb[2] * nb[2])
        .sqrt()
        .max(1e-300);
    let nb = nb.map(|v| v / len);
    let helper = if nb[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let e1 = normalize(cross(nb, helper));
    let e2 = cross(nb, e1);
    let s = 0.3;
    let corner =
        |a: f64, b: f64| vb.from_box([0, 1, 2].map(|k| pb[k] + s * (a * e1[k] + b * e2[k])));
    patch(
        id,
        [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ],
        color,
        vb,
    )
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(a: [f64; 3]) -> [f64; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-300);
    a.map(|v| v / l)
}

/// `c + m₁(a − a₀) + m₂(b − b₀)` written out: `9 + 2(x − 1) + 8(y − 2)`.
fn linear_rhs(c: f64, terms: &[(f64, &str, f64)]) -> String {
    let mut s = short(c);
    for (m, name, at) in terms {
        if *m == 0.0 {
            continue;
        }
        let sign = if *m < 0.0 { " − " } else { " + " };
        let m = m.abs();
        let coef = if (m - 1.0).abs() < 1e-12 {
            String::new()
        } else {
            short(m)
        };
        s.push_str(sign);
        s.push_str(&coef);
        s.push_str(&shifted(name, *at));
    }
    s
}

/// `(x − 1)`, `(x + 2)` or `x`.
fn shifted(name: &str, at: f64) -> String {
    if at == 0.0 {
        name.to_owned()
    } else if at < 0.0 {
        format!("({name} + {})", short(-at))
    } else {
        format!("({name} − {})", short(at))
    }
}

/// `n·(p − p₀) = 0` written out: `2(x − 1) + 4(y − 2) + 6(z − 3) = 0`.
fn linear_eq(n: [f64; 3], p: [f64; 3]) -> String {
    let names = ["x", "y", "z"];
    let mut s = String::new();
    for k in 0..3 {
        if n[k].abs() < 1e-12 * (n[0].abs() + n[1].abs() + n[2].abs()) {
            continue;
        }
        let m = n[k];
        if s.is_empty() {
            if m < 0.0 {
                s.push('−');
            }
        } else {
            s.push_str(if m < 0.0 { " − " } else { " + " });
        }
        if (m.abs() - 1.0).abs() > 1e-12 {
            s.push_str(&short(m.abs()));
        }
        s.push_str(&shifted(names[k], p[k]));
    }
    s.push_str(" = 0");
    s
}

/// The linearisation of a probe's explicit surface (for tests and the card).
pub fn linearization(probe: &Probe, doc: &mut Document) -> Option<Linearization> {
    let graph = doc
        .row_mut(probe.row)?
        .analysis()
        .plot()
        .and_then(Graph::of)?;
    let p = probe.world;
    calculus::linearize(
        &graph.tape,
        [p[graph.ab[0] as usize], p[graph.ab[1] as usize]],
    )
}

#[cfg(test)]
mod tests {
    // REQ: D-09, D-41 (§8 learning tools)
    use super::*;

    fn doc_with(rows: &[&str]) -> Document {
        let mut d = Document::default();
        d.rows[0].text = rows[0].to_owned();
        for r in &rows[1..] {
            d.push_row(r);
        }
        d
    }

    #[test]
    fn formulas_read_naturally() {
        assert_eq!(
            linear_rhs(9.0, &[(2.0, "x", 1.0), (8.0, "y", 2.0)]),
            "9 + 2(x − 1) + 8(y − 2)"
        );
        assert_eq!(
            linear_rhs(0.0, &[(-1.0, "x", -3.0), (0.0, "y", 1.0)]),
            "0 − (x + 3)"
        );
        assert_eq!(
            linear_eq([2.0, 4.0, 6.0], [1.0, 2.0, 3.0]),
            "2(x − 1) + 4(y − 2) + 6(z − 3) = 0"
        );
        assert_eq!(linear_eq([0.0, 0.0, -1.0], [0.0, 0.0, 0.0]), "−z = 0");
    }

    #[test]
    fn row_tools_find_level_curves_fields_and_critical_points() {
        let mut d = doc_with(&["z = x^3 - 3x + y^2", "x^2 + y^2 = 4"]);
        d.rows[0].tools = RowTools {
            contours: true,
            gradient_field: true,
            critical_points: true,
            constraint: Some(d.rows[1].id),
        };
        let mut l = Learn::default();
        l.update(&mut d);
        let r = l.result(d.rows[0].id).unwrap();
        assert!(!r.contours.is_empty());
        let floor = d.view_box.as_array()[2][0];
        assert!(
            r.contours.iter().flatten().all(|p| p[2] == floor),
            "on the floor"
        );
        assert_eq!(r.field.len(), 14 * 14 * 3, "arrow = shaft + 2 head strokes");
        let kinds: Vec<&str> = r.critical_points.iter().map(|(_, k)| *k).collect();
        assert_eq!(kinds, vec!["saddle", "min"]);
        // On the circle x² + y² = 4 the constrained extrema exist and the curve is lifted onto the surface.
        assert!(!r.constrained_points.is_empty());
        for s in &r.constraint_curve {
            for p in s {
                assert!((p[0] * p[0] + p[1] * p[1] - 4.0).abs() < 1e-3);
                assert!((p[2] - (p[0].powi(3) - 3.0 * p[0] + p[1] * p[1])).abs() < 1e-9);
            }
        }
        let note = r.note.as_deref().unwrap();
        assert!(
            note.contains("2 critical points: 1 saddle, 1 min"),
            "{note}"
        );
        assert!(l.objects(&d).len() >= 4);
        assert!(l.labels(&d).iter().any(|lb| lb.text == "min"));
        // Cached until something changes.
        let again = l.result(d.rows[0].id).unwrap();
        l.update(&mut d);
        assert!(Arc::ptr_eq(&again, &l.result(d.rows[0].id).unwrap()));
    }

    #[test]
    fn row_tools_follow_a_slider() {
        // REQ: IN-9, D-41 — a parameter change moves the critical point without changing the row's text.
        let mut d = doc_with(&["a = 1", "z = (x - a)^2 + y^2"]);
        d.rows[1].tools.critical_points = true;
        d.sync_env();
        let mut l = Learn::default();
        l.update(&mut d);
        let at = |l: &Learn, d: &Document| l.result(d.rows[1].id).unwrap().critical_points[0].0;
        let before = at(&l, &d);
        d.rows[0].text = "a = 3".into();
        d.sync_env();
        l.update(&mut d);
        let after = at(&l, &d);
        assert_ne!(before, after, "critical point didn't follow a");
    }

    #[test]
    fn constraint_candidates_are_curves_in_the_other_variables() {
        let mut d = doc_with(&[
            "z = x y",
            "x^2 + y^2 = 4",
            "y = x^2",
            "x^2 + z^2 = 1",
            "(1, 2, 3)",
        ]);
        let id = d.rows[0].id;
        let c: Vec<usize> = constraint_candidates(&mut d, id)
            .into_iter()
            .map(|(_, i)| i)
            .collect();
        assert_eq!(c, vec![1, 2]);
    }

    #[test]
    fn point_tools_at_a_point_of_a_paraboloid() {
        // REQ: D-41, D-46, D-65
        let mut d = doc_with(&["z = x^2 + 2y^2"]);
        let probe = Probe {
            row: d.rows[0].id,
            text: d.rows[0].text.clone(),
            plot: d.rows[0].analysis().plot().unwrap().clone(),
            world: [1.0, 2.0, 9.0],
            normal: None,
            detail: Detail::Explicit {
                dep: Axis::Z,
                partials: [2.0, 8.0],
            },
            meets: None,
        };
        let tools = PointTools {
            tangent_plane: true,
            traces: true,
            gradient: true,
            directional: true,
            angle: 0.0,
            field_arrows: false,
        };
        let v = point_tools(&probe, &tools, &mut d);
        assert!(v.explicit);
        assert_eq!(v.lines[0], "tangent plane: z = 9 + 2(x − 1) + 8(y − 2)");
        assert!(
            v.lines[1].contains("∂z/∂x = 2") && v.lines[1].contains("∂z/∂y = 8"),
            "{}",
            v.lines[1]
        );
        assert!(v.lines[2].starts_with("∇f = (2, 8)"), "{}", v.lines[2]);
        assert!(v.lines[3].starts_with("D_u f = ∇f·u = 2"), "{}", v.lines[3]);
        // The arrow tip handle points along +x from the point, at its height.
        let h = v.handle.unwrap();
        assert!(h[0] > 1.0 && (h[1] - 2.0).abs() < 1e-12 && (h[2] - 9.0).abs() < 1e-12);
        assert_eq!(linearization(&probe, &mut d).unwrap().grad, [2.0, 8.0]);
        // D-65: the arrows and tangent lines (2 trace tangents, gradient, directional arrow and tangent) show
        // faded where the surface hides them; the tangent plane and curves on the surface don't.
        let x_ray = v.objects.iter().filter(|o| o.x_ray).count();
        assert_eq!(x_ray, 5);
        assert!(
            v.objects
                .iter()
                .filter(|o| !o.mesh.indices.is_empty())
                .all(|o| !o.x_ray)
        );
    }

    #[test]
    fn implicit_surfaces_get_the_tangent_plane_only() {
        let mut d = doc_with(&["x^2 + y^2 + z^2 = 14"]);
        let probe = Probe {
            row: d.rows[0].id,
            text: d.rows[0].text.clone(),
            plot: d.rows[0].analysis().plot().unwrap().clone(),
            world: [1.0, 2.0, 3.0],
            normal: Some(normalize([2.0, 4.0, 6.0])),
            detail: Detail::Implicit {
                f: 0.0,
                grad: [2.0, 4.0, 6.0],
            },
            meets: None,
        };
        let tools = PointTools {
            tangent_plane: true,
            traces: true,
            ..PointTools::default()
        };
        let v = point_tools(&probe, &tools, &mut d);
        assert!(!v.explicit);
        assert_eq!(
            v.lines,
            vec!["tangent plane: 2(x − 1) + 4(y − 2) + 6(z − 3) = 0"]
        );
        assert_eq!(v.objects.len(), 1);
    }
}
