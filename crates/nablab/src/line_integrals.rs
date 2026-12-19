//! Line integrals (D-86, D-87): ∫ F·dr and ∫ f ds along a parametric curve or a chain of segments, the curve drawn
//! coloured by how much each bit adds, F's arrows along it, arrowheads for its direction, and for a closed plane
//! curve the matching double integral of curl F over the flat region it encloses (Green's / Stokes' theorem).

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::Color32;
use nablab_math::{CurvePath, Expr, LineIntegrand, Plot, Tape, derivative};
use nablab_mesh::integrate::adaptive_1d;

use crate::fields::{Legend, arrow_object};
use crate::ranges::ViewBox;
use crate::render::SceneObject;
use crate::state::Document;

/// Set in the ids of a line integral's scene objects.
pub const LINE_ID_BIT: u64 = 1 << 57;
/// Relative accuracy asked of the value.
const REL_TOL: f64 = 1e-10;
/// Most integrand evaluations per curve piece.
const MAX_EVALS: usize = 200_000;
/// Samples per parametric piece / per segment for the drawing.
const CURVE_SAMPLES: usize = 600;
const SEGMENT_SAMPLES: usize = 60;
/// Colours the curve is sorted into (one scene object each).
const BUCKETS: usize = 9;
/// Width of the curve, points.
const CURVE_PT: f32 = 4.0;
/// F arrows along the curve, and the longest one's length (box units).
const ARROWS: usize = 16;
const ARROW_LEN: f64 = 0.22;
/// Direction arrowheads along the curve.
const HEADS: usize = 6;

/// What the Green's / Stokes' check found for a closed curve (D-86).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Check {
    /// Not a closed ∫ F·dr.
    None,
    /// A closed curve in a plane z = c: ∬_D (∂Q/∂x − ∂P/∂y) dA.
    Green(f64),
    /// A closed curve in another plane: ∬_S curl F · n dS over the flat region.
    Stokes(f64),
    /// A closed curve that isn't flat: the check needs a surface (comes with surface integrals).
    NotFlat,
}

/// A line integral row's result.
#[derive(Clone, Debug)]
pub struct LineResult {
    pub value: f64,
    pub work: bool,
    pub closed: bool,
    pub check: Check,
    pub objects: Vec<SceneObject>,
    /// The colour key: what the colours show ("F·T" or "f") and their range (blue negative, red positive).
    pub key: Option<(String, Legend)>,
}

/// Line integral rows' results, recomputed when the row's (resolved) plot, colour or the box changes.
#[derive(Default)]
pub struct LineIntegrals {
    cache: HashMap<u64, (String, Arc<LineResult>)>,
}

impl LineIntegrals {
    pub fn update(&mut self, doc: &mut Document) {
        let vb = doc.view_box;
        let mut live = Vec::new();
        for i in 0..doc.rows.len() {
            let Some(Plot::LineIntegral { integrand, path }) =
                doc.rows[i].analysis().plot().cloned()
            else {
                continue;
            };
            let (id, color, visible) = (doc.rows[i].id, doc.rows[i].color, doc.rows[i].visible);
            live.push(id);
            let key = format!(
                "{integrand:?}|{path:?}|{color:?}|{visible}|{:?}|{}",
                vb.as_array(),
                vb.lock_aspect
            );
            if self.cache.get(&id).is_some_and(|(k, _)| *k == key) {
                continue;
            }
            if let Some(r) = compute(id, &integrand, &path, color, visible, &vb) {
                self.cache.insert(id, (key, Arc::new(r)));
            } else {
                self.cache.remove(&id);
            }
        }
        self.cache.retain(|id, _| live.contains(id));
    }

    pub fn result(&self, row: u64) -> Option<Arc<LineResult>> {
        self.cache.get(&row).map(|(_, r)| r.clone())
    }

    pub fn objects(&self) -> impl Iterator<Item = &SceneObject> {
        self.cache.values().flat_map(|(_, r)| r.objects.iter())
    }

    /// The colour keys of the visible line integrals, in row order.
    pub fn keys(&self, doc: &Document) -> Vec<(String, Legend)> {
        doc.rows
            .iter()
            .filter(|r| r.visible)
            .filter_map(|r| self.cache.get(&r.id)?.1.key.clone())
            .collect()
    }
}

/// Blue (negative) → grey (zero) → red (positive), `t` in 0..1 with zero at 0.5.
pub fn diverging(t: f64) -> Color32 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let (a, b, f) = if t < 0.5 {
        ([59.0, 111.0, 212.0], [150.0, 150.0, 150.0], t / 0.5)
    } else {
        ([150.0, 150.0, 150.0], [217.0, 69.0, 43.0], (t - 0.5) / 0.5)
    };
    let c: [u8; 3] = std::array::from_fn(|k| (a[k] + (b[k] - a[k]) * f).round() as u8);
    Color32::from_rgb(c[0], c[1], c[2])
}

/// One smooth piece of the curve, `τ ∈ range`. (Only a handful exist at a time, so the size difference between
/// the variants doesn't matter.)
#[allow(clippy::large_enum_variant)]
enum Piece {
    Curve {
        comps: [Tape; 3],
        velocity: Option<[Tape; 3]>,
        range: [f64; 2],
    },
    Segment {
        a: [f64; 3],
        b: [f64; 3],
    },
}

impl Piece {
    fn range(&self) -> [f64; 2] {
        match self {
            Piece::Curve { range, .. } => *range,
            Piece::Segment { .. } => [0.0, 1.0],
        }
    }

    fn at(&self, t: f64) -> [f64; 3] {
        match self {
            Piece::Curve { comps, .. } => comps.each_ref().map(|c| c.eval::<f64>(&[t])),
            Piece::Segment { a, b } => std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t),
        }
    }

    /// dr/dτ: symbolic when the derivative could be taken, else by central differences.
    fn velocity(&self, t: f64) -> [f64; 3] {
        match self {
            Piece::Curve {
                velocity: Some(v), ..
            } => v.each_ref().map(|c| c.eval::<f64>(&[t])),
            Piece::Curve { range, .. } => {
                let h = 1e-6 * (range[1] - range[0]);
                let (p, q) = (self.at(t + h), self.at(t - h));
                std::array::from_fn(|k| (p[k] - q[k]) / (2.0 * h))
            }
            Piece::Segment { a, b } => std::array::from_fn(|k| b[k] - a[k]),
        }
    }
}

fn pieces(path: &CurvePath) -> Option<Vec<Piece>> {
    Some(match path {
        CurvePath::Polyline(points) => points
            .windows(2)
            .map(|w| Piece::Segment { a: w[0], b: w[1] })
            .collect(),
        CurvePath::Curve {
            param,
            comps,
            range,
        } => {
            let p = [param.as_str()];
            let compile = |e: &Expr| Tape::compile(e, &p).ok();
            let velocity = comps
                .iter()
                .map(|c| derivative(c, param).ok().and_then(|d| compile(&d)))
                .collect::<Option<Vec<Tape>>>()
                .and_then(|v| <[Tape; 3]>::try_from(v).ok());
            vec![Piece::Curve {
                comps: [
                    compile(&comps[0])?,
                    compile(&comps[1])?,
                    compile(&comps[2])?,
                ],
                velocity,
                range: *range,
            }]
        }
    })
}

/// What is integrated, compiled.
#[allow(clippy::large_enum_variant)]
enum Integrand {
    Work([Tape; 3], Option<[Tape; 3]>),
    Scalar(Tape),
}

impl Integrand {
    fn of(i: &LineIntegrand) -> Option<Integrand> {
        let xyz = ["x", "y", "z"];
        let compile = |e: &Expr| Tape::compile(e, &xyz).ok();
        Some(match i {
            LineIntegrand::Work(f) => {
                let curl = nablab_math::diff::curl(&Expr::Tuple(f.to_vec()))
                    .ok()
                    .and_then(|c| match c {
                        Expr::Tuple(items) if items.len() == 3 => Some([
                            compile(&items[0])?,
                            compile(&items[1])?,
                            compile(&items[2])?,
                        ]),
                        _ => None,
                    });
                Integrand::Work([compile(&f[0])?, compile(&f[1])?, compile(&f[2])?], curl)
            }
            LineIntegrand::Scalar(f) => Integrand::Scalar(compile(f)?),
        })
    }

    /// The integrand per unit of τ: F(r)·r′ or f(r)|r′|.
    fn per_tau(&self, p: [f64; 3], v: [f64; 3]) -> f64 {
        match self {
            Integrand::Work(f, _) => dot(f.each_ref().map(|c| c.eval::<f64>(&p)), v),
            Integrand::Scalar(f) => f.eval::<f64>(&p) * norm(v),
        }
    }

    /// What each bit adds per unit length: F·T or f.
    fn density(&self, p: [f64; 3], v: [f64; 3]) -> f64 {
        let s = norm(v);
        if s > 0.0 { self.per_tau(p, v) / s } else { 0.0 }
    }
}

fn compute(
    id: u64,
    integrand: &LineIntegrand,
    path: &CurvePath,
    color: Color32,
    visible: bool,
    vb: &ViewBox,
) -> Option<LineResult> {
    let pieces = pieces(path)?;
    let f = Integrand::of(integrand)?;
    let work = matches!(f, Integrand::Work(..));
    let value: f64 = pieces
        .iter()
        .map(|piece| {
            let [a, b] = piece.range();
            let mut g = |t: f64| f.per_tau(piece.at(t), piece.velocity(t));
            adaptive_1d(&mut g, a, b, REL_TOL, 0.0, MAX_EVALS).0
        })
        .sum();
    let closed = path.is_closed();
    let check = match (&f, closed) {
        (Integrand::Work(_, Some(curl)), true) => stokes(&pieces, curl),
        _ => Check::None,
    };
    let mut result = LineResult {
        value,
        work,
        closed,
        check,
        objects: Vec::new(),
        key: None,
    };
    if visible {
        draw(id, &pieces, &f, color, vb, &mut result);
    }
    Some(result)
}

/// A point of the curve sampled for drawing: (world point, velocity, density).
type Sample = ([f64; 3], [f64; 3], f64);

/// The curve sampled for drawing, in order, one list per piece.
fn samples(pieces: &[Piece], f: &Integrand) -> Vec<Vec<Sample>> {
    pieces
        .iter()
        .map(|piece| {
            let n = match piece {
                Piece::Curve { .. } => CURVE_SAMPLES,
                Piece::Segment { .. } => SEGMENT_SAMPLES,
            };
            let [a, b] = piece.range();
            (0..=n)
                .map(|i| {
                    let t = a + (b - a) * i as f64 / n as f64;
                    let (p, v) = (piece.at(t), piece.velocity(t));
                    (p, v, f.density(p, v))
                })
                .collect()
        })
        .collect()
}

fn draw(
    id: u64,
    pieces: &[Piece],
    f: &Integrand,
    color: Color32,
    vb: &ViewBox,
    out: &mut LineResult,
) {
    let samples = samples(pieces, f);
    let all = || samples.iter().flatten();
    let ranges = vb.as_array();
    let inside = |p: [f64; 3]| (0..3).all(|k| p[k] >= ranges[k][0] && p[k] <= ranges[k][1]);
    let m = all()
        .filter(|s| s.2.is_finite() && inside(s.0))
        .fold(0.0f64, |m, s| m.max(s.2.abs()));
    let legend = Legend {
        min: -m,
        max: m,
        clipped: false,
    };
    // The curve, sorted into colours by what each bit adds.
    let mut buckets: Vec<Vec<[[f64; 3]; 2]>> = vec![Vec::new(); BUCKETS];
    for list in &samples {
        for w in list.windows(2) {
            let (a, b) = (w[0], w[1]);
            if !(a.0.iter().chain(&b.0).all(|v| v.is_finite())) {
                continue;
            }
            let d = 0.5 * (a.2 + b.2);
            let t = if m > 0.0 && d.is_finite() {
                legend.t(d)
            } else {
                0.5
            };
            let k = ((t * BUCKETS as f64) as usize).min(BUCKETS - 1);
            buckets[k].push([a.0, b.0]);
        }
    }
    for (k, segs) in buckets.iter().enumerate() {
        if !segs.is_empty() {
            let c = diverging((k as f64 + 0.5) / BUCKETS as f64);
            out.objects.push(crate::scene::overlay(
                id | LINE_ID_BIT | ((k as u64) << 48),
                segs,
                c,
                CURVE_PT,
                vb,
            ));
        }
    }
    // Arrowheads showing the direction, spread along the curve (inside the box).
    let flat: Vec<_> = all().filter(|s| inside(s.0) && norm(s.1) > 0.0).collect();
    let pick = |n: usize| -> Vec<&Sample> {
        if flat.is_empty() {
            return Vec::new();
        }
        (0..n)
            .map(|i| flat[((i as f64 + 0.5) / n as f64 * flat.len() as f64) as usize % flat.len()])
            .collect()
    };
    let s = vb.world_to_box_affine().0;
    let heads: Vec<([f64; 3], [f64; 3])> = pick(HEADS)
        .into_iter()
        .map(|(p, v, _)| {
            let d = mul(*v, s);
            let d = d.map(|c| c * 0.07 / norm(d));
            (sub(vb.to_box(*p), d.map(|c| c / 2.0)), d)
        })
        .collect();
    if !heads.is_empty() {
        let mut o = arrow_object(
            id | LINE_ID_BIT | (1 << 56),
            &heads,
            0.07,
            color,
            CURVE_PT,
            vb,
        );
        // Heads only: the curve is the shaft.
        Arc::make_mut(&mut o.mesh).lines.clear();
        o.generation ^= 0x1717;
        out.objects.push(o);
    }
    // F along the curve.
    if let Integrand::Work(field, _) = f {
        let at: Vec<([f64; 3], [f64; 3])> = pick(ARROWS)
            .into_iter()
            .map(|(p, _, _)| (*p, mul(field.each_ref().map(|c| c.eval::<f64>(p)), s)))
            .filter(|(_, d)| d.iter().all(|c| c.is_finite()))
            .collect();
        let longest = at.iter().fold(0.0f64, |m, (_, d)| m.max(norm(*d)));
        if longest > 0.0 {
            let arrows: Vec<_> = at
                .iter()
                .filter(|(_, d)| norm(*d) > 1e-3 * longest)
                .map(|(p, d)| (vb.to_box(*p), d.map(|c| c * ARROW_LEN / longest)))
                .collect();
            out.objects.push(arrow_object(
                id | LINE_ID_BIT | (1 << 56) | (1 << 48),
                &arrows,
                0.05,
                color,
                1.8,
                vb,
            ));
        }
    }
    if m > 0.0 {
        let label = if matches!(f, Integrand::Work(..)) {
            "F·T"
        } else {
            "f"
        };
        out.key = Some((label.into(), legend));
    }
}

/// Green's / Stokes' theorem for a closed curve: if it lies in a plane, ∬ curl F · n̂ dA over the flat region it
/// encloses (counted with its winding number), computed as ∮ P dτ with P(s, t) = ∫₀ˢ curl F · n̂ dσ in plane
/// coordinates — a double integral, not the line integral again.
fn stokes(pieces: &[Piece], curl: &[Tape; 3]) -> Check {
    // Points around the curve, for its plane.
    let pts: Vec<[f64; 3]> = pieces
        .iter()
        .flat_map(|p| {
            let [a, b] = p.range();
            (0..256).map(move |i| p.at(a + (b - a) * i as f64 / 256.0))
        })
        .collect();
    if pts.len() < 3 || !pts.iter().flatten().all(|v| v.is_finite()) {
        return Check::None;
    }
    let centre: [f64; 3] =
        std::array::from_fn(|k| pts.iter().map(|p| p[k]).sum::<f64>() / pts.len() as f64);
    let scale = pts
        .iter()
        .fold(0.0f64, |m, p| m.max(norm(sub(*p, centre))))
        .max(1e-300);
    // Newell's normal (area-weighted); a curve enclosing no net area falls back to the plane of its spread.
    let mut n = [0.0; 3];
    for i in 0..pts.len() {
        let (a, b) = (sub(pts[i], centre), sub(pts[(i + 1) % pts.len()], centre));
        n = add(n, cross(a, b));
    }
    if norm(n) <= 1e-9 * scale * scale {
        let far = pts
            .iter()
            .map(|p| sub(*p, centre))
            .max_by(|a, b| norm(*a).total_cmp(&norm(*b)))
            .unwrap_or([1.0, 0.0, 0.0]);
        n = pts
            .iter()
            .map(|p| cross(far, sub(*p, centre)))
            .max_by(|a, b| norm(*a).total_cmp(&norm(*b)))
            .unwrap_or([0.0; 3]);
        if norm(n) <= 1e-9 * scale * scale {
            // A curve along one line encloses nothing.
            return Check::Stokes(0.0);
        }
    }
    let n = n.map(|c| c / norm(n));
    if pts
        .iter()
        .any(|p| dot(sub(*p, centre), n).abs() > 1e-7 * scale)
    {
        return Check::NotFlat;
    }
    // Plane coordinates: s along ŝ, t along t̂, ŝ × t̂ = n̂.
    let helper = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let sh = unit(cross(helper, n));
    let th = cross(n, sh);
    let g = |s: f64, t: f64| -> f64 {
        let p = add(centre, add(sh.map(|c| c * s), th.map(|c| c * t)));
        dot(curl.each_ref().map(|c| c.eval::<f64>(&p)), n)
    };
    // P(s, t) = ∫₀ˢ g(σ, t) dσ by Gauss–Legendre on panels about a quarter of the curve's size.
    const GL: [(f64, f64); 8] = [
        (-0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
        (-0.796_666_477_413_626_7, 0.222_381_034_453_374_47),
        (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
        (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
        (0.183_434_642_495_649_8, 0.362_683_783_378_362),
        (0.525_532_409_916_329, 0.313_706_645_877_887_3),
        (0.796_666_477_413_626_7, 0.222_381_034_453_374_47),
        (0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
    ];
    let inner = |s: f64, t: f64| -> f64 {
        let panels = ((s.abs() / (0.25 * scale)).ceil() as usize).clamp(1, 64);
        let h = s / panels as f64;
        (0..panels)
            .map(|i| {
                let (a, b) = (i as f64 * h, (i + 1) as f64 * h);
                let (m, r) = (0.5 * (a + b), 0.5 * (b - a));
                GL.iter().map(|(x, w)| w * g(m + r * x, t)).sum::<f64>() * r
            })
            .sum()
    };
    let total: f64 = pieces
        .iter()
        .map(|piece| {
            let [a, b] = piece.range();
            let mut h = |tau: f64| {
                let p = sub(piece.at(tau), centre);
                let v = piece.velocity(tau);
                inner(dot(p, sh), dot(p, th)) * dot(v, th)
            };
            adaptive_1d(&mut h, a, b, 1e-9, 0.0, 20_000).0
        })
        .sum();
    if n[2].abs() > 1.0 - 1e-12 {
        // In a plane z = c: Green's form ∬ (∂Q/∂x − ∂P/∂y) dA, the region counted with the curve's winding
        // (the same number whichever way n̂ points).
        Check::Green(total)
    } else {
        Check::Stokes(total)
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
    // REQ: D-86, D-87 (line integrals)
    use super::*;
    use std::f64::consts::{PI, TAU};

    fn result(src: &str) -> LineResult {
        let s = nablab_math::parse_statement(src).unwrap();
        let Ok(Plot::LineIntegral { integrand, path }) = nablab_math::classify(&s) else {
            panic!("{src}: not a line integral");
        };
        compute(
            1,
            &integrand,
            &path,
            Color32::RED,
            true,
            &ViewBox::default(),
        )
        .unwrap()
    }

    #[test]
    fn values() {
        let cases = [
            // Circulation of (−y, x) round the unit circle: 2π.
            (
                "integrate (-y, x, 0) along (cos t, sin t, 0), 0 <= t <= 2pi",
                TAU,
            ),
            // Arc length of one turn of a helix: 2π√2.
            (
                "integrate 1 along (cos t, sin t, t), 0 <= t <= 2pi",
                TAU * 2f64.sqrt(),
            ),
            // ∫ x ds along the segment (0,0,0) → (3,4,0): length 5, mean x 1.5.
            ("integrate x along from (0, 0, 0) to (3, 4, 0)", 7.5),
            // A gradient field: the potential difference, along any path (here a chain).
            (
                "integrate ∇(x y z) along from (0, 0, 0) to (1, 0, 0) to (1, 2, 0) to (1, 2, 3)",
                6.0,
            ),
            ("integrate ∇(x y z) along (t, 2t^2, 3t^3)", 6.0),
            // A quarter circle with ds = r dθ: ∫ y ds = 1 − cos(π/2) = 1.
            ("integrate y along (cos t, sin t), 0 <= t <= pi/2", 1.0),
        ];
        for (src, exact) in cases {
            let r = result(src);
            assert!(
                (r.value - exact).abs() < 1e-9,
                "{src}: {} vs {exact}",
                r.value
            );
        }
    }

    #[test]
    fn closed_curves_check_greens_and_stokes_theorems() {
        // Green: ∮ (−y, x)·dr round the unit circle = ∬ 2 dA = 2π.
        let r = result("integrate (-y, x, 0) along (cos t, sin t, 0), 0 <= t <= 2pi");
        assert!(r.closed && r.work);
        let Check::Green(v) = r.check else {
            panic!("{:?}", r.check)
        };
        assert!((v - TAU).abs() < 1e-7, "{v}");
        // Clockwise: both change sign.
        let r = result("integrate (-y, x, 0) along (cos t, -sin t, 0), 0 <= t <= 2pi");
        let Check::Green(v) = r.check else { panic!() };
        assert!((r.value + TAU).abs() < 1e-9 && (v + TAU).abs() < 1e-7);
        // A triangle chain in z = 1 with a field whose curl varies: Green's area integral matches.
        let r = result(
            "integrate (x y^2, x^2 + z, 0) along from (0, 0, 1) to (2, 0, 1) to (0, 1, 1) to (0, 0, 1)",
        );
        let Check::Green(v) = r.check else { panic!() };
        assert!((r.value - v).abs() < 1e-7, "{} vs {v}", r.value);
        // A tilted circle (plane x + z = 0): Stokes, matching the line integral.
        let r =
            result("integrate (z^2, x, y) along (cos t, sin t * sqrt(2), -cos t), 0 <= t <= 2pi");
        let Check::Stokes(v) = r.check else {
            panic!("{:?}", r.check)
        };
        assert!((r.value - v).abs() < 1e-7, "{} vs {v}", r.value);
        // Not flat: no check; ∫ f ds on a closed curve: no check either.
        let r = result("integrate (-y, x, 0) along (cos t, sin t, sin 2t), 0 <= t <= 2pi");
        assert_eq!(r.check, Check::NotFlat);
        let r = result("integrate 1 along (cos t, sin t, 0), 0 <= t <= 2pi");
        assert!(r.closed && r.check == Check::None && (r.value - TAU).abs() < 1e-9);
        // Open curves aren't closed.
        assert!(!result("integrate 1 along (t, t, t)").closed);
        let _ = PI;
    }

    #[test]
    fn the_curve_is_coloured_by_what_it_adds() {
        // (1, 0, 0) along a circle: F·T = −sin t, negative then positive.
        let r = result("integrate (1, 0, 0) along (5 cos t, 5 sin t, 0), 0 <= t <= 2pi");
        let (label, legend) = r.key.clone().unwrap();
        assert_eq!(label, "F·T");
        assert!((legend.max - 1.0).abs() < 1e-3 && (legend.min + 1.0).abs() < 1e-3);
        let curve: Vec<_> = r.objects.iter().filter(|o| o.id >> 56 & 1 == 0).collect();
        assert!(curve.len() >= 3, "several colours");
        // Blue and red both used.
        assert!(
            curve.iter().any(|o| o.line[2] > o.line[0])
                && curve.iter().any(|o| o.line[0] > o.line[2])
        );
        // Heads and arrows of F are drawn too.
        assert!(r.objects.iter().any(|o| !o.mesh.indices.is_empty()));
        assert_ne!(diverging(0.0), diverging(1.0));
    }
}
