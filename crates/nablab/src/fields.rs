//! Vector fields (D-82 – D-85): arrows on a grid through the box (or only on the slice planes), sized by |F| and
//! coloured cool → warm by |F| with a legend; flow lines started from pinned points; and F, div F and curl F at the
//! pinned point.
//!
//! Arrows are laid out in *box space* (what is drawn), so their directions match the picture and flow lines
//! follow them even when the axes have different scales.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::Color32;
use nablab_math::{Expr, Plot, Tape, diff};
use nablab_mesh::{Domain, Plane, SurfaceMesh};

use crate::learn::Label3d;
use crate::ranges::ViewBox;
use crate::render::SceneObject;
use crate::state::Document;

/// Set in the ids of a field's scene objects (the row id in the low bits, the colour bucket above it).
pub const FIELD_ID_BIT: u64 = 1 << 58;
/// Arrows per axis by default (D-85).
pub const DEFAULT_DENSITY: u32 = 8;
/// The density slider's range.
pub const DENSITY_RANGE: std::ops::RangeInclusive<u32> = 3..=16;
/// Number of colours the arrows are sorted into (one scene object each).
const BUCKETS: usize = 8;
/// The longest arrow's share of its grid cell.
const FILL: f64 = 0.85;
/// Arrows are scaled so this share of them fit their cells; longer ones are clipped to the cell (D-85).
const SCALE_QUANTILE: f64 = 0.95;
/// Width of arrow shafts and flow lines, points.
const SHAFT_PT: f32 = 1.6;
const FLOW_PT: f32 = 2.2;
/// Flow-line step (box units) and limits.
const FLOW_STEP: f64 = 0.01;
const FLOW_MAX_STEPS: usize = 4000;
/// Flow lines get a small arrowhead every this many steps.
const FLOW_HEAD_EVERY: usize = 45;
/// At most this many flow lines per field are kept.
pub const MAX_FLOWS: usize = 24;

/// A field row's settings (saved with the graph).
#[derive(Clone, Debug, PartialEq)]
pub struct FieldOptions {
    /// Arrows per axis.
    pub density: u32,
    /// Arrows only on the visible slice planes instead of through the whole box (D-84).
    pub only_on_slices: bool,
    /// Starting points of flow lines (world).
    pub flows: Vec<[f64; 3]>,
}

impl Default for FieldOptions {
    fn default() -> Self {
        Self {
            density: DEFAULT_DENSITY,
            only_on_slices: false,
            flows: Vec::new(),
        }
    }
}

/// A field compiled for evaluation.
#[derive(Clone, Debug)]
pub struct Field {
    comps: [Tape; 3],
    div: Option<Tape>,
    curl: Option<[Tape; 3]>,
}

impl Field {
    pub fn of(comps: &[Expr; 3]) -> Option<Field> {
        let xyz = ["x", "y", "z"];
        let compile = |e: &Expr| Tape::compile(e, &xyz).ok();
        let field = Expr::Tuple(comps.to_vec());
        let div = diff::divergence(&field).ok().and_then(|e| compile(&e));
        let curl = diff::curl(&field).ok().and_then(|e| match e {
            Expr::Tuple(items) if items.len() == 3 => Some([
                compile(&items[0])?,
                compile(&items[1])?,
                compile(&items[2])?,
            ]),
            _ => None,
        });
        Some(Field {
            comps: [
                compile(&comps[0])?,
                compile(&comps[1])?,
                compile(&comps[2])?,
            ],
            div,
            curl,
        })
    }

    pub fn at(&self, p: [f64; 3]) -> [f64; 3] {
        self.comps.each_ref().map(|t| t.eval::<f64>(&p))
    }

    pub fn div(&self, p: [f64; 3]) -> f64 {
        self.div.as_ref().map_or(f64::NAN, |t| t.eval::<f64>(&p))
    }

    pub fn curl(&self, p: [f64; 3]) -> [f64; 3] {
        self.curl
            .as_ref()
            .map_or([f64::NAN; 3], |c| c.each_ref().map(|t| t.eval::<f64>(&p)))
    }
}

/// The colour ramp for |F|: blue → teal → yellow → red (`t` in 0..1).
pub fn ramp(t: f64) -> Color32 {
    const STOPS: [(f64, [f32; 3]); 4] = [
        (0.0, [59.0, 111.0, 212.0]),
        (0.35, [43.0, 181.0, 160.0]),
        (0.7, [232.0, 195.0, 58.0]),
        (1.0, [217.0, 69.0, 43.0]),
    ];
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let i = STOPS.iter().rposition(|s| s.0 <= t).unwrap_or(0).min(2);
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    let f = ((t - a.0) / (b.0 - a.0)) as f32;
    let c = [0, 1, 2].map(|k| (a.1[k] + (b.1[k] - a.1[k]) * f).round() as u8);
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The colour range of a field's arrows: |F| from `min` (coolest) to `max` (warmest); `clipped` when some arrows are
/// stronger than `max` (drawn at the warmest colour and cut to their cell).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Legend {
    pub min: f64,
    pub max: f64,
    pub clipped: bool,
}

impl Legend {
    pub fn t(&self, magnitude: f64) -> f64 {
        if self.max > self.min {
            (magnitude - self.min) / (self.max - self.min)
        } else {
            0.5
        }
    }
}

/// A colour key: its label, range and colour ramp (fields' |F|, line integrals' F·T or f).
pub type Key = (String, Legend, fn(f64) -> Color32);

/// One arrow: where it starts and its vector, in box space.
#[derive(Clone, Copy, Debug)]
struct Arrow {
    from: [f64; 3],
    vec: [f64; 3],
}

/// Everything a field row draws.
#[derive(Clone, Debug, Default)]
pub struct Built {
    pub objects: Vec<SceneObject>,
    pub legend: Option<Legend>,
    /// Box-space length of an arrow per unit of display |F| (for arrows drawn elsewhere at the same scale).
    pub per_unit: f64,
    pub arrows: usize,
    /// The flow lines as world polylines.
    pub flows: Vec<Vec<[f64; 3]>>,
    pub note: Option<String>,
}

struct Entry {
    key: String,
    field: Arc<Field>,
    built: Arc<Built>,
}

/// Fields of the visible rows, rebuilt when the field, the box, the slice planes or the options change.
#[derive(Default)]
pub struct Fields {
    cache: HashMap<u64, Entry>,
}

/// What the pinned-point card shows for one field (D-84).
#[derive(Clone, Debug)]
pub struct Readout {
    pub row: u64,
    pub number: usize,
    pub name: String,
    pub color: Color32,
    pub f: [f64; 3],
    pub div: f64,
    pub curl: [f64; 3],
}

impl Fields {
    pub fn update(&mut self, doc: &mut Document) {
        let vb = doc.view_box;
        let planes = slice_planes(doc);
        let mut live = Vec::new();
        for i in 0..doc.rows.len() {
            if !doc.rows[i].visible {
                continue;
            }
            let Some(Plot::VectorField { comps }) = doc.rows[i].analysis().plot().cloned() else {
                continue;
            };
            let r = &doc.rows[i];
            let (id, color, opts) = (r.id, r.color, r.field.clone());
            let key = format!(
                "{comps:?}|{:?}|{}|{opts:?}|{:?}|{color:?}",
                vb.as_array(),
                vb.lock_aspect,
                opts.only_on_slices.then_some(&planes)
            );
            live.push(id);
            if self.cache.get(&id).is_some_and(|e| e.key == key) {
                continue;
            }
            let Some(field) = Field::of(&comps) else {
                continue;
            };
            let built = build(id, &field, &opts, &planes, color, &vb);
            self.cache.insert(
                id,
                Entry {
                    key,
                    field: Arc::new(field),
                    built: Arc::new(built),
                },
            );
        }
        self.cache.retain(|id, _| live.contains(id));
    }

    pub fn objects(&self) -> impl Iterator<Item = &SceneObject> {
        self.cache.values().flat_map(|e| e.built.objects.iter())
    }

    pub fn built(&self, row: u64) -> Option<Arc<Built>> {
        self.cache.get(&row).map(|e| e.built.clone())
    }

    pub fn field(&self, row: u64) -> Option<Arc<Field>> {
        self.cache.get(&row).map(|e| e.field.clone())
    }

    /// Notes for the rows' status lines.
    pub fn notes(&self) -> impl Iterator<Item = (u64, &str)> {
        self.cache
            .iter()
            .filter_map(|(id, e)| e.built.note.as_deref().map(|n| (*id, n)))
    }

    /// The legends of the visible fields, in row order: (row number, name, legend).
    pub fn legends(&self, doc: &Document) -> Vec<(String, Legend)> {
        doc.rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let legend = self.cache.get(&r.id)?.built.legend?;
                Some((field_name(doc, i), legend))
            })
            .collect()
    }

    /// F, div F and curl F of every visible field at `p` (D-84).
    pub fn readouts(&self, doc: &Document, p: [f64; 3]) -> Vec<Readout> {
        doc.rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let field = &self.cache.get(&r.id)?.field;
                Some(Readout {
                    row: r.id,
                    number: i + 1,
                    name: field_name(doc, i),
                    color: r.color,
                    f: field.at(p),
                    div: field.div(p),
                    curl: field.curl(p),
                })
            })
            .collect()
    }

    /// Arrows for F and curl F at the pinned point (the card's toggle, D-84): F at the grid arrows' scale in the
    /// field's colour for |F|, curl F a fixed length (only its direction is drawn; its size is on the card).
    pub fn point_arrows(&self, doc: &Document, p: [f64; 3]) -> (Vec<SceneObject>, Vec<Label3d>) {
        const CURL_LEN: f64 = 0.3;
        let vb = &doc.view_box;
        let s = display_scale(vb);
        let from = vb.to_box(p);
        let mut objects = Vec::new();
        let mut labels = Vec::new();
        for (k, r) in self.readouts(doc, p).into_iter().enumerate() {
            let Some(e) = self.cache.get(&r.row) else {
                continue;
            };
            let k = k as u64;
            let id = |n: u64| r.row | FIELD_ID_BIT | (1 << 57) | (k << 52) | (n << 48);
            let d = mul(r.f, s);
            let per_unit = e.built.per_unit;
            if norm(d) > 0.0 && per_unit.is_finite() && per_unit > 0.0 {
                let mut v = d.map(|c| c * per_unit);
                let len = norm(v);
                if len > 0.6 {
                    v = v.map(|c| c * 0.6 / len);
                }
                let color = e.built.legend.map_or(r.color, |l| ramp(l.t(norm(r.f))));
                let a = Arrow { from, vec: v };
                objects.push(arrows_object(id(0), &[a], 0.06, color, 2.5, vb));
                labels.push(Label3d {
                    world: vb.from_box(add(from, v)),
                    text: r.name.clone(),
                    color,
                });
            }
            let c = mul(r.curl, s);
            if norm(c) > 1e-12 * (1.0 + norm(d)) && norm(c).is_finite() {
                let v = c.map(|x| x * CURL_LEN / norm(c));
                let color = Color32::from_rgb(0xd0, 0x4c, 0xd8);
                let a = Arrow { from, vec: v };
                objects.push(arrows_object(id(1), &[a], 0.06, color, 2.5, vb));
                labels.push(Label3d {
                    world: vb.from_box(add(from, v)),
                    text: format!("curl {}", r.name),
                    color,
                });
            }
        }
        (objects, labels)
    }

    /// Arrows of the visible fields in a slice view's plane (their in-plane part, D-84), in plane coordinates:
    /// `(from, vector, colour)`, sized to fit `density` arrows across the plane's footprint.
    pub fn plane_arrows(
        &self,
        doc: &Document,
        plane: &Plane,
        rect: [[f64; 2]; 2],
    ) -> Vec<([f64; 2], [f64; 2], Color32)> {
        let basis = plane.basis();
        let ranges = doc.view_box.as_array();
        let mut out = Vec::new();
        for r in &doc.rows {
            let Some(e) = self.cache.get(&r.id) else {
                continue;
            };
            let n = r
                .field
                .density
                .clamp(*DENSITY_RANGE.start(), *DENSITY_RANGE.end()) as usize;
            let step = [0, 1].map(|k| (rect[k][1] - rect[k][0]) / n as f64);
            let cell = step[0].min(step[1]);
            let mut pts = Vec::new();
            for i in 0..n {
                for j in 0..n {
                    let q = [
                        rect[0][0] + (i as f64 + 0.5) * step[0],
                        rect[1][0] + (j as f64 + 0.5) * step[1],
                    ];
                    let w = basis.from_plane(q);
                    if !inside(w, &ranges) {
                        continue;
                    }
                    let f = e.field.at(w);
                    let v = [dot(f, basis.s), dot(f, basis.t)];
                    if v.iter().all(|c| c.is_finite()) && norm(f).is_finite() {
                        pts.push((q, v, norm(f)));
                    }
                }
            }
            let mut lens: Vec<f64> = pts.iter().map(|p| p.1[0].hypot(p.1[1])).collect();
            let Some(reference) = quantile(&mut lens, SCALE_QUANTILE).filter(|v| *v > 0.0) else {
                continue;
            };
            let per_unit = FILL * cell / reference;
            for (q, v, m) in pts {
                let len = v[0].hypot(v[1]) * per_unit;
                if len <= 1e-3 * cell {
                    continue;
                }
                let k = per_unit * (FILL * cell).min(len) / len;
                let v = [v[0] * k, v[1] * k];
                let color = e.built.legend.map_or(r.color, |l| ramp(l.t(m)));
                out.push(([q[0] - v[0] / 2.0, q[1] - v[1] / 2.0], v, color));
            }
        }
        out
    }
}

/// The name a field goes by: its definition's name (`F`), else "Expression n".
fn field_name(doc: &Document, index: usize) -> String {
    let r = &doc.rows[index];
    let text = r.text.trim();
    // `F(x, y, z) = …`: the name before the bracket.
    if let Some((head, _)) = text.split_once('(')
        && text.contains('=')
        && !head.trim().is_empty()
        && head.trim().chars().all(|c| c.is_alphanumeric() || c == '_')
    {
        return head.trim().to_owned();
    }
    format!("Expression {}", index + 1)
}

/// The planes of the visible slice rows.
fn slice_planes(doc: &mut Document) -> Vec<Plane> {
    let mut out = Vec::new();
    for r in doc.rows.iter_mut().filter(|r| r.visible) {
        let shift = r.slice_shift;
        if let Some(Plot::Slice { normal, offset }) = r.analysis().plot()
            && let Some(p) = crate::slicing::row_plane(*normal, *offset, shift)
        {
            out.push(p);
        }
    }
    out
}

/// Box units per world unit on each axis.
fn display_scale(vb: &ViewBox) -> [f64; 3] {
    vb.world_to_box_affine().0
}

fn build(
    id: u64,
    field: &Field,
    opts: &FieldOptions,
    planes: &[Plane],
    color: Color32,
    vb: &ViewBox,
) -> Built {
    let n = opts
        .density
        .clamp(*DENSITY_RANGE.start(), *DENSITY_RANGE.end()) as usize;
    let ranges = vb.as_array();
    let s = display_scale(vb);
    let half = vb.box_scale();
    // Grid points (world) and the cell size in box units.
    let mut points = Vec::new();
    let cell;
    if opts.only_on_slices {
        let mut c = f64::INFINITY;
        for plane in planes {
            let basis = plane.basis();
            let Some(rect) = basis.rect_in_box(plane, &ranges) else {
                continue;
            };
            let step = [0, 1].map(|k| (rect[k][1] - rect[k][0]) / n as f64);
            c = c
                .min(norm(mul(basis.s, s)) * step[0])
                .min(norm(mul(basis.t, s)) * step[1]);
            for i in 0..n {
                for j in 0..n {
                    let w = basis.from_plane([
                        rect[0][0] + (i as f64 + 0.5) * step[0],
                        rect[1][0] + (j as f64 + 0.5) * step[1],
                    ]);
                    if inside(w, &ranges) {
                        points.push(w);
                    }
                }
            }
        }
        cell = c;
    } else {
        cell = (0..3)
            .map(|k| 2.0 * half[k] / n as f64)
            .fold(f64::INFINITY, f64::min);
        for i in 0..n {
            for j in 0..n {
                for k in 0..n {
                    let ijk = [i, j, k];
                    points.push(std::array::from_fn(|a| {
                        ranges[a][0]
                            + (ijk[a] as f64 + 0.5) * (ranges[a][1] - ranges[a][0]) / n as f64
                    }));
                }
            }
        }
    }
    let mut built = Built::default();
    if opts.only_on_slices && planes.is_empty() {
        built.note = Some("add a slice row (slice z = 0) to show arrows on it".into());
    }
    // Field values, in box space.
    let samples: Vec<([f64; 3], [f64; 3], f64)> = points
        .iter()
        .filter_map(|&w| {
            let f = field.at(w);
            let m = norm(f);
            (m.is_finite() && f.iter().all(|c| c.is_finite())).then(|| (vb.to_box(w), mul(f, s), m))
        })
        .collect();
    let mut display: Vec<f64> = samples.iter().map(|x| norm(x.1)).collect();
    let mut magnitudes: Vec<f64> = samples.iter().map(|x| x.2).collect();
    let reference = quantile(&mut display, SCALE_QUANTILE);
    let top = quantile(&mut magnitudes, SCALE_QUANTILE);
    let bottom = magnitudes.first().copied();
    if let (Some(reference), Some(top), Some(bottom)) = (reference, top, bottom)
        && reference > 0.0
        && cell.is_finite()
    {
        let legend = Legend {
            min: bottom,
            max: top,
            clipped: magnitudes.last().is_some_and(|m| *m > top * (1.0 + 1e-9)),
        };
        built.legend = Some(legend);
        built.per_unit = FILL * cell / reference;
        let mut buckets: Vec<Vec<Arrow>> = vec![Vec::new(); BUCKETS];
        for (b, d, m) in samples {
            let len = norm(d) * built.per_unit;
            if len <= 1e-3 * cell {
                continue;
            }
            let v = d.map(|c| c * (FILL * cell).min(len) / norm(d));
            let t = legend.t(m);
            let k = ((t * BUCKETS as f64) as usize).min(BUCKETS - 1);
            buckets[k].push(Arrow {
                from: sub(b, v.map(|c| c / 2.0)),
                vec: v,
            });
            built.arrows += 1;
        }
        let head = (0.22 * cell).min(0.06);
        for (k, arrows) in buckets.iter().enumerate() {
            if arrows.is_empty() {
                continue;
            }
            let c = ramp((k as f64 + 0.5) / BUCKETS as f64);
            built.objects.push(arrows_object(
                id | FIELD_ID_BIT | ((k as u64) << 48),
                arrows,
                head,
                c,
                SHAFT_PT,
                vb,
            ));
        }
    } else if samples.is_empty() && !points.is_empty() {
        built.note = Some("no real values in view".into());
    } else if !points.is_empty() {
        built.note = Some("the field is zero everywhere in view".into());
    }
    // Flow lines.
    let mut heads = Vec::new();
    let mut segments = Vec::new();
    for &seed in opts.flows.iter().take(MAX_FLOWS) {
        let line = flow_line(field, seed, vb);
        for (i, w) in line.windows(2).enumerate() {
            segments.push([w[0], w[1]]);
            if i % FLOW_HEAD_EVERY == FLOW_HEAD_EVERY / 2 {
                let (a, b) = (vb.to_box(w[0]), vb.to_box(w[1]));
                let dir = sub(b, a);
                if norm(dir) > 0.0 {
                    let v = dir.map(|c| c * 0.045 / norm(dir));
                    heads.push(Arrow {
                        from: sub(b, v),
                        vec: v,
                    });
                }
            }
        }
        built.flows.push(line);
    }
    if !segments.is_empty() {
        built.objects.push(crate::scene::overlay(
            id | FIELD_ID_BIT | (1 << 56),
            &segments,
            color,
            FLOW_PT,
            vb,
        ));
    }
    if !heads.is_empty() {
        // Heads only: the shafts are the flow line itself.
        let mut o = arrows_object(
            id | FIELD_ID_BIT | (1 << 56) | (1 << 48),
            &heads,
            0.045,
            color,
            FLOW_PT,
            vb,
        );
        Arc::make_mut(&mut o.mesh).lines.clear();
        o.generation ^= 0x5a5a;
        built.objects.push(o);
    }
    built
}

/// A flow line through `seed` (world), traced both ways along F in box space with RK4 until it leaves the box,
/// stops (F = 0), closes on itself or reaches the step limit. Returned in order from its start to its end.
pub fn flow_line(field: &Field, seed: [f64; 3], vb: &ViewBox) -> Vec<[f64; 3]> {
    let ranges = vb.as_array();
    let s = display_scale(vb);
    // Unit-speed motion in box space: d(world)/dτ = F / |F ⊙ s|.
    let velocity = |p: [f64; 3]| -> Option<[f64; 3]> {
        let f = field.at(p);
        let d = norm(mul(f, s));
        (d.is_finite() && d > 1e-300).then(|| f.map(|c| c / d))
    };
    let start_box = vb.to_box(seed);
    let trace = |sign: f64| -> (Vec<[f64; 3]>, bool) {
        let mut out = Vec::new();
        let mut p = seed;
        let h = sign * FLOW_STEP;
        let mut last: Option<[f64; 3]> = None;
        for i in 0..FLOW_MAX_STEPS {
            // Stop at a sink or source: the direction turns back on itself.
            let Some(v) = velocity(p) else {
                break;
            };
            if last.is_some_and(|l| dot(mul(l, s), mul(v, s)) < -0.5) {
                break;
            }
            last = Some(v);
            let step = (|| {
                let k1 = velocity(p)?;
                let k2 = velocity(add(p, k1.map(|c| c * h / 2.0)))?;
                let k3 = velocity(add(p, k2.map(|c| c * h / 2.0)))?;
                let k4 = velocity(add(p, k3.map(|c| c * h)))?;
                Some(std::array::from_fn(|k| {
                    p[k] + h / 6.0 * (k1[k] + 2.0 * k2[k] + 2.0 * k3[k] + k4[k])
                }))
            })();
            let Some(q): Option<[f64; 3]> = step else {
                break;
            };
            // Not finite, or stalled at a zero of the field.
            if !q.iter().all(|c| c.is_finite()) || norm(mul(sub(q, p), s)) < 0.1 * FLOW_STEP {
                break;
            }
            if !inside(q, &ranges) {
                // End on the box wall.
                let t = exit_fraction(p, q, &ranges);
                out.push(std::array::from_fn(|k| p[k] + (q[k] - p[k]) * t));
                break;
            }
            out.push(q);
            p = q;
            // A closed loop: back near the start after going round.
            if i > 50 && norm(sub(vb.to_box(q), start_box)) < 0.75 * FLOW_STEP {
                out.push(seed);
                return (out, true);
            }
        }
        (out, false)
    };
    let (forward, closed) = trace(1.0);
    let mut line: Vec<[f64; 3]> = if closed {
        Vec::new()
    } else {
        let (mut back, _) = trace(-1.0);
        back.reverse();
        back
    };
    line.push(seed);
    line.extend(forward);
    line
}

/// How far along `p → q` (0..1) the segment leaves the box (`p` inside).
fn exit_fraction(p: [f64; 3], q: [f64; 3], ranges: &[[f64; 2]; 3]) -> f64 {
    let mut t = 1.0f64;
    for k in 0..3 {
        let d = q[k] - p[k];
        if d > 0.0 && q[k] > ranges[k][1] {
            t = t.min((ranges[k][1] - p[k]) / d);
        } else if d < 0.0 && q[k] < ranges[k][0] {
            t = t.min((ranges[k][0] - p[k]) / d);
        }
    }
    t.clamp(0.0, 1.0)
}

fn inside(p: [f64; 3], ranges: &[[f64; 2]; 3]) -> bool {
    (0..3).all(|k| {
        let pad = 1e-9 * (ranges[k][1] - ranges[k][0]);
        p[k] >= ranges[k][0] - pad && p[k] <= ranges[k][1] + pad
    })
}

/// The `q`-quantile of `v` (sorted in place); `None` when empty.
fn quantile(v: &mut [f64], q: f64) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    let last = v.len().checked_sub(1)?;
    Some(v[((last as f64) * q).round() as usize])
}

/// Arrows given as (start, vector) in box space as one scene object (line integrals' arrows, D-87).
pub fn arrow_object(
    id: u64,
    arrows: &[([f64; 3], [f64; 3])],
    head: f64,
    color: Color32,
    width_pt: f32,
    vb: &ViewBox,
) -> SceneObject {
    let arrows: Vec<Arrow> = arrows
        .iter()
        .map(|&(from, vec)| Arrow { from, vec })
        .collect();
    arrows_object(id, &arrows, head, color, width_pt, vb)
}

/// Arrows (box space) as one scene object: shafts as lines, heads as lit cones of length `head` (box units, at most
/// 35 % of the arrow).
fn arrows_object(
    id: u64,
    arrows: &[Arrow],
    head: f64,
    color: Color32,
    width_pt: f32,
    vb: &ViewBox,
) -> SceneObject {
    const SIDES: usize = 10;
    let half = vb.box_scale();
    // Box space → the mesh frame (the view box normalised to [-1, 1] on each axis); normals the other way round.
    let frame = |b: [f64; 3]| [0, 1, 2].map(|k| (b[k] / half[k]) as f32);
    let frame_normal = |n: [f64; 3]| {
        let m = mul(n, half);
        let l = norm(m).max(1e-300);
        m.map(|c| (c / l) as f32)
    };
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut lines = Vec::new();
    for a in arrows {
        let len = norm(a.vec);
        if len <= 0.0 || !len.is_finite() {
            continue;
        }
        let dir = a.vec.map(|c| c / len);
        let hl = head.min(0.35 * len);
        let hr = 0.38 * hl;
        let tip = add(a.from, a.vec);
        let base = sub(tip, dir.map(|c| c * hl));
        lines.push([frame(a.from), frame(base)]);
        // Two directions across the arrow.
        let helper = if dir[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let u = unit(cross(dir, helper));
        let w = cross(dir, u);
        let ring: Vec<[f64; 3]> = (0..SIDES)
            .map(|i| {
                let t = std::f64::consts::TAU * i as f64 / SIDES as f64;
                add(u.map(|c| c * t.cos()), w.map(|c| c * t.sin()))
            })
            .collect();
        for i in 0..SIDES {
            let (r0, r1) = (ring[i], ring[(i + 1) % SIDES]);
            let i0 = positions.len() as u32;
            for r in [r0, r1] {
                positions.push(frame(add(base, r.map(|c| c * hr))));
                normals.push(frame_normal(add(r.map(|c| c * hl), dir.map(|c| c * hr))));
            }
            positions.push(frame(tip));
            let mid = unit(add(r0, r1));
            normals.push(frame_normal(add(mid.map(|c| c * hl), dir.map(|c| c * hr))));
            indices.extend([i0, i0 + 1, i0 + 2]);
            // The base disc.
            let j0 = positions.len() as u32;
            for p in [
                base,
                add(base, r1.map(|c| c * hr)),
                add(base, r0.map(|c| c * hr)),
            ] {
                positions.push(frame(p));
                normals.push(frame_normal(dir.map(|c| -c)));
            }
            indices.extend([j0, j0 + 1, j0 + 2]);
        }
    }
    let generation = positions
        .iter()
        .flatten()
        .chain(lines.iter().flatten().flatten())
        .fold(
            0x2545_f491_4f6c_dd1du64
                ^ u64::from(color.to_array()[0]) << 8
                ^ u64::from(color.to_array()[1]) << 16
                ^ u64::from(color.to_array()[2]) << 24,
            |h, v| (h ^ u64::from(v.to_bits())).wrapping_mul(0x100_0000_01b3),
        )
        | (1 << 63);
    let domain = Domain::new(vb.as_array());
    let (scale, offset) = vb.frame_to_box(&domain.ranges);
    let rgba = color.to_normalized_gamma_f32();
    let straight = [rgba[0], rgba[1], rgba[2], 1.0];
    SceneObject {
        id,
        generation,
        mesh: Arc::new(SurfaceMesh {
            domain: Some(domain),
            positions,
            normals,
            indices,
            lines,
            ..SurfaceMesh::default()
        }),
        scale: scale.map(|v| v as f32),
        offset: offset.map(|v| v as f32),
        fill: straight,
        line: straight,
        line_width: width_pt,
        lit: true,
        show_lines: true,
        x_ray: false,
    }
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = norm(a);
    if l > 0.0 { a.map(|c| c / l) } else { a }
}

#[cfg(test)]
mod tests {
    // REQ: D-83, D-84, D-85 (vector fields)
    use super::*;

    fn field(src: &str) -> Field {
        let s = nablab_math::parse_statement(src).unwrap();
        let Ok(Plot::VectorField { comps }) = nablab_math::classify(&s) else {
            panic!("{src}: not a field");
        };
        Field::of(&comps).unwrap()
    }

    #[test]
    fn values_divergence_and_curl() {
        let f = field("curl((0, 0, x y))");
        // curl(0, 0, xy) = (x, -y, 0).
        assert_eq!(f.at([2.0, 3.0, 1.0]), [2.0, -3.0, 0.0]);
        let g = field("∇(x^2 + y^2 + z^2)");
        assert_eq!(g.div([1.0, 2.0, 3.0]), 6.0);
        assert_eq!(g.curl([1.0, 2.0, 3.0]), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn grid_arrows_fit_their_cells_and_are_coloured_by_size() {
        let f = field("∇(x^2 + y^2 + z^2)");
        let vb = ViewBox::default();
        let opts = FieldOptions {
            density: 4,
            ..Default::default()
        };
        let b = build(7, &f, &opts, &[], Color32::RED, &vb);
        assert_eq!(b.arrows, 64);
        let l = b.legend.unwrap();
        assert!(l.min > 0.0 && l.max > l.min, "{l:?}");
        // Every object is the field's and every shaft fits in a cell (2/4 box units wide).
        let cell = 2.0 * vb.box_scale()[0] / 4.0;
        for o in &b.objects {
            assert_eq!(o.id & FIELD_ID_BIT, FIELD_ID_BIT);
            for [a, c] in &o.mesh.lines {
                let d: f64 = (0..3)
                    .map(|k| f64::from(c[k] - a[k]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                assert!(d <= FILL * cell + 1e-6, "{d}");
            }
        }
        // Weak arrows near the centre and strong ones at the corners use different colours.
        assert!(b.objects.len() >= 2);
        assert_ne!(ramp(0.0), ramp(1.0));
    }

    #[test]
    fn arrows_on_slices_only() {
        let f = field("F(x, y, z) = (1, 0, 0)");
        let vb = ViewBox::default();
        let opts = FieldOptions {
            density: 5,
            only_on_slices: true,
            flows: Vec::new(),
        };
        let none = build(1, &f, &opts, &[], Color32::RED, &vb);
        assert_eq!(none.arrows, 0);
        assert!(none.note.is_some());
        let plane = Plane::new([0.0, 0.0, 1.0], 2.0).unwrap();
        let one = build(1, &f, &opts, &[plane], Color32::RED, &vb);
        assert_eq!(one.arrows, 25);
        // All of them lie in the plane z = 2.
        let z = vb.to_box([0.0, 0.0, 2.0])[2] / vb.box_scale()[2];
        for o in &one.objects {
            for [a, c] in &o.mesh.lines {
                assert!((f64::from(a[2]) - z).abs() < 1e-5 && (f64::from(c[2]) - z).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn flow_lines_follow_the_field() {
        // Circles about the z axis: the flow line through (3, 0, 1) is the circle of radius 3 at z = 1, and closes.
        let f = field("F(x, y, z) = (-y, x, 0)");
        let vb = ViewBox::default();
        let line = flow_line(&f, [3.0, 0.0, 1.0], &vb);
        assert!(line.len() > 100);
        for p in &line {
            assert!((p[0].hypot(p[1]) - 3.0).abs() < 1e-3, "{p:?}");
            assert!((p[2] - 1.0).abs() < 1e-9);
        }
        assert_eq!(line.last(), Some(&[3.0, 0.0, 1.0]));
        // A uniform flow runs from wall to wall through the seed.
        let g = field("F(x, y, z) = (1, 0, 0)");
        let line = flow_line(&g, [0.0, 2.0, 0.0], &vb);
        let r = vb.as_array();
        assert!((line[0][0] - r[0][0]).abs() < 1e-9);
        assert!((line.last().unwrap()[0] - r[0][1]).abs() < 1e-9);
        // Stops at a zero of the field.
        let h = field("F(x, y, z) = (-x, 0, 0)");
        let line = flow_line(&h, [5.0, 0.0, 0.0], &vb);
        assert!(line.iter().all(|p| p[0] > -0.2), "{:?}", line.last());
        assert!(
            line.len() < 200,
            "{} {:?} {:?}",
            line.len(),
            line.first(),
            &line[line.len() - 3..]
        );
    }

    #[test]
    fn colour_ramp_runs_cool_to_warm() {
        let (a, b) = (ramp(0.0), ramp(1.0));
        assert!(a.b() > a.r() && b.r() > b.b());
        assert_eq!(ramp(f64::NAN), ramp(0.0));
    }
}
