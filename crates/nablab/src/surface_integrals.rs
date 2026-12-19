//! Surface integrals (D-89, D-90): ∬ F·n dS and ∬ f dS across a parametric surface, a graph over a region, or the
//! boundary of a solid.
//!
//! Every surface is split into *pieces*, each a map from a region of a parameter plane (coordinates named x and y)
//! onto the surface: a parametric surface is one piece; a graph is one piece over its region; a boundary has one piece
//! per face (a graph sheet of the face's equation, or its polar parametrisation), cut to where the solid's other
//! inequalities hold. Each piece's value is a double integral over its plane region, computed by the region-integral
//! engine (D-80) in the background; the row shows their sum. The same pieces are tessellated for the picture: the
//! surface coloured by F·n (or f), with arrows for the normal and for F.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::Color32;
use nablab_math::{
    Axis, Bound, Expr, Interval, LineIntegrand, Plot, SurfacePlot, Tape, derivative, names::Func,
    simplify,
};
use nablab_mesh::{Domain, SurfaceMesh};

use crate::fields::{Legend, arrow_object};
use crate::integrals::IntegralKey;
use crate::line_integrals::diverging;
use crate::ranges::ViewBox;
use crate::render::SceneObject;
use crate::state::Document;

/// Set in the ids of the pieces' integral jobs (the piece number above it).
pub const PIECE_ID_BIT: u64 = 1 << 54;
/// Set in the ids of a surface integral's scene objects.
pub const SURFACE_ID_BIT: u64 = 1 << 55;
/// Cells per side of the pass that checks whether the surface leaves the box and finds where each piece is.
const GRID: usize = 64;
/// Cells per side of the drawn grid, over the part of a piece's rectangle the surface actually covers (D-91).
const DRAW_GRID: usize = 96;
/// Colours the surface is sorted into.
const BUCKETS: usize = 24;
/// Normal arrows on the whole surface, and arrow lengths in box units.
const ARROWS: usize = 16;
const NORMAL_LEN: f64 = 0.14;
const FIELD_LEN: f64 = 0.2;

/// One piece of a surface: a map from a region of the (x, y) parameter plane onto the surface.
#[derive(Clone, Debug)]
pub struct Piece {
    /// The piece's value as a double integral over its plane region.
    pub key: IntegralKey,
    /// The surface point (world) at plane point (x, y).
    pos: [Expr; 3],
    /// The oriented normal there (any length).
    normal: [Expr; 3],
    /// dS / dA: surface area per unit of plane area.
    area: Expr,
    /// Levels that cut the surface to the box (a point outside the box has one > 0).
    box_levels: Vec<Expr>,
    /// Whether reaching the edge of the parameter rectangle means reaching the box (graphs and faces, whose plane
    /// coordinates are world coordinates), not the end of a parameter's range.
    plane_is_box: bool,
}

/// A surface integral row's pieces and picture.
#[derive(Clone, Debug, Default)]
pub struct SurfaceResult {
    pub pieces: Vec<Piece>,
    pub flux: bool,
    pub closed: bool,
    /// Part of the surface is outside the box (and not counted).
    pub clipped: bool,
    /// Why there are no pieces (a face that can't be parametrised yet).
    pub error: Option<String>,
    pub objects: Vec<SceneObject>,
    pub key: Option<(String, Legend)>,
}

/// Surface integral rows, rebuilt when the row's resolved plot, colour or the box changes.
#[derive(Default)]
pub struct SurfaceIntegrals {
    cache: HashMap<u64, (String, Arc<SurfaceResult>)>,
}

impl SurfaceIntegrals {
    pub fn update(&mut self, doc: &mut Document) {
        let vb = doc.view_box;
        let mut live = Vec::new();
        for i in 0..doc.rows.len() {
            let Some(Plot::SurfaceIntegral { integrand, surface }) =
                doc.rows[i].analysis().plot().cloned()
            else {
                continue;
            };
            let (id, color, visible) = (doc.rows[i].id, doc.rows[i].color, doc.rows[i].visible);
            live.push(id);
            let key = format!(
                "{integrand:?}|{surface:?}|{color:?}|{visible}|{:?}|{}",
                vb.as_array(),
                vb.lock_aspect
            );
            if self.cache.get(&id).is_some_and(|(k, _)| *k == key) {
                continue;
            }
            let r = compute(id, &integrand, &surface, color, visible, &vb);
            self.cache.insert(id, (key, Arc::new(r)));
        }
        self.cache.retain(|id, _| live.contains(id));
    }

    pub fn result(&self, row: u64) -> Option<Arc<SurfaceResult>> {
        self.cache.get(&row).map(|(_, r)| r.clone())
    }

    /// The pieces' integrals for the background jobs: (job id, key).
    pub fn wanted(&self) -> Vec<(u64, IntegralKey)> {
        self.cache
            .iter()
            .flat_map(|(id, (_, r))| {
                r.pieces
                    .iter()
                    .enumerate()
                    .map(move |(k, p)| (piece_id(*id, k), p.key.clone()))
            })
            .collect()
    }

    pub fn objects(&self) -> impl Iterator<Item = &SceneObject> {
        self.cache.values().flat_map(|(_, r)| r.objects.iter())
    }

    /// The colour keys of the visible surface integrals, in row order.
    pub fn keys(&self, doc: &Document) -> Vec<(String, Legend)> {
        doc.rows
            .iter()
            .filter(|r| r.visible)
            .filter_map(|r| self.cache.get(&r.id)?.1.key.clone())
            .collect()
    }
}

/// The integral job id of piece `k` of row `row`.
pub fn piece_id(row: u64, k: usize) -> u64 {
    row | PIECE_ID_BIT | ((k as u64) << 44)
}

fn var(n: &str) -> Expr {
    Expr::var(n)
}

fn dot3(a: &[Expr; 3], b: &[Expr; 3]) -> Expr {
    Expr::add(
        Expr::add(
            Expr::mul(a[0].clone(), b[0].clone()),
            Expr::mul(a[1].clone(), b[1].clone()),
        ),
        Expr::mul(a[2].clone(), b[2].clone()),
    )
}

fn length(a: &[Expr; 3]) -> Expr {
    Expr::call1(Func::Sqrt, dot3(a, a))
}

fn cross3(a: &[Expr; 3], b: &[Expr; 3]) -> [Expr; 3] {
    let m = |i: usize, j: usize| Expr::mul(a[i].clone(), b[j].clone());
    [
        Expr::sub(m(1, 2), m(2, 1)),
        Expr::sub(m(2, 0), m(0, 2)),
        Expr::sub(m(0, 1), m(1, 0)),
    ]
}

/// `e` with x, y, z replaced by the point `p` (all at once).
fn at(e: &Expr, p: &[Expr; 3]) -> Expr {
    e.substitute_all(&[("x", &p[0]), ("y", &p[1]), ("z", &p[2])])
}

fn grad(e: &Expr) -> Option<[Expr; 3]> {
    Some([
        derivative(e, "x").ok()?,
        derivative(e, "y").ok()?,
        derivative(e, "z").ok()?,
    ])
}

/// The world point of plane coordinates for a graph `dep = g` over axes `ab` (g in world names): x, y stand for the
/// two plane axes.
fn graph_point(dep: Axis, g: &Expr) -> [Expr; 3] {
    let [a, b] = dep.others();
    let plane = |e: &Expr| e.substitute_all(&[(a.name(), &var("x")), (b.name(), &var("y"))]);
    let mut p = [var("x"), var("y"), var("z")];
    p[a as usize] = var("x");
    p[b as usize] = var("y");
    p[dep as usize] = plane(g);
    p
}

/// What is integrated per unit of plane area, given the surface point, oriented normal N (|N| = dS/dA) and the
/// integrand.
fn per_area(f: &LineIntegrand, p: &[Expr; 3], n: &[Expr; 3], area: &Expr) -> Expr {
    match f {
        LineIntegrand::Work(field) => {
            dot3(&[at(&field[0], p), at(&field[1], p), at(&field[2], p)], n)
        }
        LineIntegrand::Scalar(g) => Expr::mul(at(g, p), area.clone()),
    }
}

/// Levels keeping a world point `p` inside the box on the given axes.
fn box_levels(p: &[Expr; 3], vb: &ViewBox, axes: &[usize]) -> Vec<Expr> {
    let r = vb.as_array();
    axes.iter()
        .flat_map(|&k| {
            [
                Expr::sub(p[k].clone(), Expr::num(r[k][1])),
                Expr::sub(Expr::num(r[k][0]), p[k].clone()),
            ]
        })
        .collect()
}

/// A parametric piece: `pos(x, y)` over a rectangle, normal N = pos_x × pos_y times `orient`.
fn parametric_piece(
    f: &LineIntegrand,
    pos: [Expr; 3],
    ranges: [[f64; 2]; 2],
    orient: Option<&Expr>,
    region: Vec<Expr>,
    vb: &ViewBox,
) -> Option<Piece> {
    let d = |k: &str| -> Option<[Expr; 3]> {
        Some([
            derivative(&pos[0], k).ok()?,
            derivative(&pos[1], k).ok()?,
            derivative(&pos[2], k).ok()?,
        ])
    };
    let n = cross3(&d("x")?, &d("y")?);
    // Outward for a face: flip N where it points into the solid.
    let n = match orient {
        Some(level) => {
            let g = grad(level)?;
            let s = Expr::call1(
                Func::Sign,
                dot3(&[at(&g[0], &pos), at(&g[1], &pos), at(&g[2], &pos)], &n),
            );
            n.map(|c| Expr::mul(s.clone(), c))
        }
        None => n,
    };
    let area = length(&n);
    let boxes = box_levels(&pos, vb, &[0, 1, 2]);
    Some(Piece {
        key: IntegralKey {
            integrand: simplify(&per_area(f, &pos, &n, &area)),
            levels: region.into_iter().chain(boxes.iter().cloned()).collect(),
            double: true,
            ranges: [ranges[0], ranges[1], [0.0, 1.0]],
        },
        pos,
        normal: n,
        area,
        box_levels: boxes,
        plane_is_box: false,
    })
}

/// A graph-like sheet `dep = g` (g in world names, without `dep`) of the level set `level = 0`, over the plane region
/// where `region` (world names) holds, normal along ∇level (outward for a face) — or along +dep (`level` = None).
fn sheet_piece(
    f: &LineIntegrand,
    dep: Axis,
    g: &Expr,
    level: Option<&Expr>,
    region: &[Expr],
    extra: Vec<Expr>,
    vb: &ViewBox,
) -> Option<Piece> {
    let pos = graph_point(dep, g);
    let [a, b] = dep.others();
    let plane = |e: &Expr| e.substitute_all(&[(a.name(), &var("x")), (b.name(), &var("y"))]);
    // N with a unit dep component: e_dep − ∂g/∂a e_a − ∂g/∂b e_b; for a face, ∇level / |∂level/∂dep| (same line).
    let n: [Expr; 3] = match level {
        None => {
            let mut n = [Expr::num(0.0), Expr::num(0.0), Expr::num(0.0)];
            n[dep as usize] = Expr::num(1.0);
            n[a as usize] = Expr::neg(derivative(&pos[dep as usize], "x").ok()?);
            n[b as usize] = Expr::neg(derivative(&pos[dep as usize], "y").ok()?);
            n
        }
        Some(level) => {
            let gr = grad(level)?;
            let gp = [at(&gr[0], &pos), at(&gr[1], &pos), at(&gr[2], &pos)];
            let scale = Expr::call1(Func::Abs, gp[dep as usize].clone());
            gp.map(|c| Expr::div(c, scale.clone()))
        }
    };
    let area = length(&n);
    let boxes = box_levels(&pos, vb, &[dep as usize]);
    let levels: Vec<Expr> = region
        .iter()
        .map(|l| at(l, &pos))
        .chain(extra.iter().map(&plane))
        .chain(boxes.iter().cloned())
        .collect();
    let r = vb.as_array();
    Some(Piece {
        key: IntegralKey {
            integrand: simplify(&per_area(f, &pos, &n, &area)),
            levels,
            double: true,
            ranges: [r[a as usize], r[b as usize], [0.0, 1.0]],
        },
        pos,
        normal: n,
        area,
        box_levels: boxes,
        plane_is_box: true,
    })
}

/// The sheets of `level = 0` as graphs `dep = g` over the other two axes, when the level is linear or quadratic in
/// `dep`, and the condition for them to exist (−discriminant ≤ 0, world names).
fn solve_for(level: &Expr, dep: Axis) -> Option<(Vec<Expr>, Option<Expr>)> {
    let zero = |e: &Expr| matches!(simplify(e), Expr::Num(v) if v == 0.0);
    let d = dep.name();
    if !level.free_vars().contains(d) {
        return None;
    }
    let d1 = derivative(level, d).ok()?;
    let d2 = derivative(&d1, d).ok()?;
    if d2.free_vars().contains(d) || !zero(&derivative(&d2, d).ok()?) {
        return None;
    }
    let at0 = |e: &Expr| simplify(&e.substitute(d, &Expr::num(0.0)));
    let (qa, qb, qc) = (
        simplify(&Expr::div(d2.clone(), Expr::num(2.0))),
        at0(&d1),
        at0(level),
    );
    if zero(&qa) {
        if zero(&qb) {
            return None;
        }
        return Some((vec![simplify(&Expr::div(Expr::neg(qc), qb))], None));
    }
    let disc = simplify(&Expr::sub(
        Expr::mul(qb.clone(), qb.clone()),
        Expr::mul(Expr::num(4.0), Expr::mul(qa.clone(), qc)),
    ));
    let root = Expr::call1(Func::Sqrt, disc.clone());
    let two_a = Expr::mul(Expr::num(2.0), qa);
    let sheet = |sign: f64| {
        simplify(&Expr::div(
            Expr::add(
                Expr::neg(qb.clone()),
                Expr::mul(Expr::num(sign), root.clone()),
            ),
            two_a.clone(),
        ))
    };
    Some((vec![sheet(1.0), sheet(-1.0)], Some(Expr::neg(disc))))
}

fn pieces(f: &LineIntegrand, surface: &SurfacePlot, vb: &ViewBox) -> Result<Vec<Piece>, String> {
    let fail =
        || "this surface can't be integrated across (a derivative couldn't be taken)".to_owned();
    match surface {
        SurfacePlot::Parametric {
            params,
            comps,
            ranges,
        } => {
            let pos = comps.clone().map(|c| {
                c.substitute_all(&[
                    (params[0].as_str(), &var("x")),
                    (params[1].as_str(), &var("y")),
                ])
            });
            Ok(vec![
                parametric_piece(f, pos, *ranges, None, Vec::new(), vb).ok_or_else(fail)?,
            ])
        }
        SurfacePlot::Graph { dep, expr, region } => {
            let [a, b] = dep.others();
            let plane =
                |e: &Expr| e.substitute_all(&[(a.name(), &var("x")), (b.name(), &var("y"))]);
            let levels: Vec<Expr> = region.iter().map(|b| plane(&b.level)).collect();
            let mut p = sheet_piece(f, *dep, expr, None, &[], Vec::new(), vb).ok_or_else(fail)?;
            p.key.levels.extend(levels);
            Ok(vec![p])
        }
        SurfacePlot::Boundary { bounds } => {
            let mut out = Vec::new();
            for (i, b) in bounds.iter().enumerate() {
                let others: Vec<Expr> = bounds
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, o)| o.level.clone())
                    .collect();
                out.extend(face_pieces(f, b, &others, vb)?);
            }
            Ok(out)
        }
    }
}

/// The pieces of one face of a solid: where `b.level = 0` and every other level ≤ 0, outward.
fn face_pieces(
    f: &LineIntegrand,
    b: &Bound,
    others: &[Expr],
    vb: &ViewBox,
) -> Result<Vec<Piece>, String> {
    let fail = || {
        "a face of this solid can't be integrated across (a derivative couldn't be taken)"
            .to_owned()
    };
    match &b.surface {
        Plot::ParametricSurface { .. } => {
            let Ok(Plot::ParametricSurface {
                params,
                comps,
                ranges,
            }) = crate::scene::resolve_ranges(&b.surface, &Default::default(), vb)
            else {
                return Err("a face's parameter ranges couldn't be worked out".into());
            };
            let rng = |r: nablab_math::classify::Range| -> Option<[f64; 2]> { Some([r.0?, r.1?]) };
            let (Some(r0), Some(r1)) = (rng(ranges[0]), rng(ranges[1])) else {
                return Err("a face's parameter ranges couldn't be worked out".into());
            };
            let pos = comps.map(|c| {
                c.substitute_all(&[
                    (params[0].as_str(), &var("x")),
                    (params[1].as_str(), &var("y")),
                ])
            });
            let region = others.iter().map(|l| at(l, &pos)).collect();
            Ok(vec![
                parametric_piece(f, pos, [r0, r1], Some(&b.level), region, vb).ok_or_else(fail)?,
            ])
        }
        _ => {
            // Every axis the face can be solved for gives sheets; each sheet keeps the part where its axis has the
            // largest normal component (of those axes), so dS/dA = |∇L| / |∂L/∂dep| ≤ √3 stays bounded — no infinitely
            // steep edge for the double integrals to resolve. Ties go to the earlier axis.
            let solved: Vec<(Axis, Vec<Expr>, Option<Expr>)> = [Axis::Z, Axis::X, Axis::Y]
                .into_iter()
                .filter_map(|d| solve_for(&b.level, d).map(|(s, e)| (d, s, e)))
                .collect();
            if solved.is_empty() {
                return Err(format!(
                    "the face {} = 0 can't be integrated across yet: write the solid with z = …, or in cylindrical or spherical coordinates",
                    nablab_math::print::to_text(&b.level)
                ));
            }
            let g = grad(&b.level).ok_or_else(fail)?;
            let comp = |d: Axis| Expr::call1(Func::Abs, g[d as usize].clone());
            let mut out = Vec::new();
            for (i, (dep, sheets, extra)) in solved.iter().enumerate() {
                let mut region = others.to_vec();
                for (j, (e, _, _)) in solved.iter().enumerate() {
                    if j == i {
                        continue;
                    }
                    let (mine, theirs) = if j < i {
                        (comp(*dep), Expr::mul(Expr::num(1.0 + 1e-9), comp(*e)))
                    } else {
                        (Expr::mul(Expr::num(1.0 + 1e-9), comp(*dep)), comp(*e))
                    };
                    region.push(Expr::sub(theirs, mine));
                }
                for sheet in sheets {
                    out.push(
                        sheet_piece(
                            f,
                            *dep,
                            sheet,
                            Some(&b.level),
                            &region,
                            extra.iter().cloned().collect(),
                            vb,
                        )
                        .ok_or_else(fail)?,
                    );
                }
            }
            Ok(out)
        }
    }
}

/// Drops levels that interval arithmetic proves ≤ 0 over the whole rectangle (they cut nothing).
/// Returns false when one is proved > 0 everywhere (the piece is empty), and whether that one is a box level.
fn prune(piece: &mut Piece) -> (bool, bool) {
    let [rx, ry, _] = piece.key.ranges;
    let whole = [Interval::new(rx[0], rx[1]), Interval::new(ry[0], ry[1])];
    let (mut empty, mut by_box) = (false, false);
    let boxes = &piece.box_levels;
    piece.key.levels.retain(|l| {
        let Ok(t) = Tape::compile(l, &["x", "y"]) else {
            return true;
        };
        let i = t.eval::<Interval>(&whole);
        if i.lo > 0.0 {
            empty = true;
            by_box |= boxes.contains(l);
        }
        // Keep it unless proved ≤ 0 (a NaN bound keeps it).
        !matches!(
            i.hi.partial_cmp(&0.0),
            Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
        )
    });
    (!empty, by_box)
}

fn compute(
    id: u64,
    integrand: &LineIntegrand,
    surface: &SurfacePlot,
    color: Color32,
    visible: bool,
    vb: &ViewBox,
) -> SurfaceResult {
    let mut out = SurfaceResult {
        flux: matches!(integrand, LineIntegrand::Work(_)),
        closed: matches!(surface, SurfacePlot::Boundary { .. }),
        ..Default::default()
    };
    match pieces(integrand, surface, vb) {
        Ok(mut ps) => {
            ps.retain_mut(|p| {
                let (keep, by_box) = prune(p);
                out.clipped |= by_box;
                keep
            });
            out.pieces = ps;
        }
        Err(e) => {
            out.error = Some(e);
            return out;
        }
    }
    draw(id, integrand, color, visible, vb, &mut out);
    out
}

/// A drawn triangle: world corners, unit normals at the corners, and the density there.
type Triangle = ([[f64; 3]; 3], [[f64; 3]; 3], f64);

/// A piece compiled for drawing.
struct Compiled {
    pos: [Tape; 3],
    normal: [Tape; 3],
    density: Tape,
    levels: Vec<Tape>,
    boxes: Vec<Tape>,
}

impl Compiled {
    fn of(p: &Piece) -> Option<Compiled> {
        let xy = ["x", "y"];
        let c = |e: &Expr| Tape::compile(e, &xy).ok();
        Some(Compiled {
            pos: [c(&p.pos[0])?, c(&p.pos[1])?, c(&p.pos[2])?],
            normal: [c(&p.normal[0])?, c(&p.normal[1])?, c(&p.normal[2])?],
            density: c(&Expr::div(p.key.integrand.clone(), p.area.clone()))?,
            levels: p.key.levels.iter().map(c).collect::<Option<_>>()?,
            boxes: p.box_levels.iter().map(c).collect::<Option<_>>()?,
        })
    }

    fn inside(&self, q: [f64; 2]) -> bool {
        self.levels.iter().all(|l| l.eval::<f64>(&q) <= 0.0)
    }
}

/// A piece's triangles: the grid of [`DRAW_GRID`] cells per side over the part of its rectangle where the surface is
/// (found on a coarse grid, one cell of margin); corners evaluated once and shared, cells crossing a cut clipped.
fn tessellate(c: &Compiled, p: &Piece, tris: &mut Vec<Triangle>) {
    let [rx, ry, _] = p.key.ranges;
    // Where the surface is: the coarse cells with a corner inside, plus a cell all round.
    let coarse = |i: usize, j: usize| {
        [
            rx[0] + (rx[1] - rx[0]) * i as f64 / GRID as f64,
            ry[0] + (ry[1] - ry[0]) * j as f64 / GRID as f64,
        ]
    };
    let (mut lo, mut hi) = ([usize::MAX; 2], [0usize; 2]);
    for i in 0..=GRID {
        for j in 0..=GRID {
            if c.inside(coarse(i, j)) {
                lo = [lo[0].min(i), lo[1].min(j)];
                hi = [hi[0].max(i), hi[1].max(j)];
            }
        }
    }
    if lo[0] == usize::MAX {
        return;
    }
    let a = coarse(lo[0].saturating_sub(1), lo[1].saturating_sub(1));
    let b = coarse((hi[0] + 1).min(GRID), (hi[1] + 1).min(GRID));
    let n = DRAW_GRID;
    let pt = |i: usize, j: usize| {
        [
            a[0] + (b[0] - a[0]) * i as f64 / n as f64,
            a[1] + (b[1] - a[1]) * j as f64 / n as f64,
        ]
    };
    let world = |q: &[f64; 2]| c.pos.each_ref().map(|t| t.eval::<f64>(q));
    let normal = |q: &[f64; 2]| unit(c.normal.each_ref().map(|t| t.eval::<f64>(q)));
    // Corner values: (inside, world point, unit normal, density).
    let corners: Vec<(bool, [f64; 3], [f64; 3], f64)> = (0..=n)
        .flat_map(|i| (0..=n).map(move |j| (i, j)))
        .map(|(i, j)| {
            let q = pt(i, j);
            let inside = c.inside(q);
            if inside {
                (true, world(&q), normal(&q), c.density.eval::<f64>(&q))
            } else {
                (false, [f64::NAN; 3], [f64::NAN; 3], f64::NAN)
            }
        })
        .collect();
    let at = |i: usize, j: usize| &corners[i * (n + 1) + j];
    let finite = |w: &[[f64; 3]; 3], nn: &[[f64; 3]; 3]| {
        w.iter()
            .flatten()
            .chain(nn.iter().flatten())
            .all(|v| v.is_finite())
    };
    for i in 0..n {
        for j in 0..n {
            let quad = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            if quad.iter().all(|&(a, b)| at(a, b).0) {
                // Wholly inside: two triangles from the shared corners, each coloured by its corners' mean.
                for tri in [[0, 1, 2], [0, 2, 3]] {
                    let v = tri.map(|k| at(quad[k].0, quad[k].1));
                    let w = v.map(|c| c.1);
                    let nn = v.map(|c| c.2);
                    let d = (v[0].3 + v[1].3 + v[2].3) / 3.0;
                    if finite(&w, &nn) {
                        tris.push((w, nn, d));
                    }
                }
                continue;
            }
            let mut poly: Vec<[f64; 2]> = quad.iter().map(|&(a, b)| pt(a, b)).collect();
            for l in &c.levels {
                poly = clip(&poly, l);
                if poly.len() < 3 {
                    break;
                }
            }
            if poly.len() < 3 {
                continue;
            }
            for k in 1..poly.len() - 1 {
                let qs = [poly[0], poly[k], poly[k + 1]];
                let w = qs.map(|q| world(&q));
                let nn = qs.map(|q| normal(&q));
                let d = qs.iter().map(|q| c.density.eval::<f64>(q)).sum::<f64>() / 3.0;
                if finite(&w, &nn) {
                    tris.push((w, nn, d));
                }
            }
        }
    }
}

/// The polygon `poly` (plane points) cut to where `level ≤ 0`, the crossing found by linear interpolation.
fn clip(poly: &[[f64; 2]], level: &Tape) -> Vec<[f64; 2]> {
    let v: Vec<f64> = poly.iter().map(|p| level.eval::<f64>(p)).collect();
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let j = (i + 1) % poly.len();
        let (a, b, va, vb) = (poly[i], poly[j], v[i], v[j]);
        let (ina, inb) = (va <= 0.0, vb <= 0.0);
        if ina {
            out.push(a);
        }
        if ina != inb && va.is_finite() && vb.is_finite() {
            let t = va / (va - vb);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

fn draw(
    id: u64,
    integrand: &LineIntegrand,
    color: Color32,
    visible: bool,
    vb: &ViewBox,
    out: &mut SurfaceResult,
) {
    let compiled: Vec<(Compiled, &Piece)> = out
        .pieces
        .iter()
        .filter_map(|p| Some((Compiled::of(p)?, p)))
        .collect();
    // Triangles (world corners, unit normals at the corners, density), and whether the surface leaves the box.
    let mut tris: Vec<Triangle> = Vec::new();
    for (c, p) in &compiled {
        let [rx, ry, _] = p.key.ranges;
        let n = GRID;
        let pt = |i: usize, j: usize| {
            [
                rx[0] + (rx[1] - rx[0]) * i as f64 / n as f64,
                ry[0] + (ry[1] - ry[0]) * j as f64 / n as f64,
            ]
        };
        for i in 0..=n {
            for j in 0..=n {
                let q = pt(i, j);
                let region = c
                    .levels
                    .iter()
                    .zip(&p.key.levels)
                    .filter(|(_, e)| !p.box_levels.contains(e))
                    .all(|(l, _)| l.eval::<f64>(&q) <= 0.0);
                if !region {
                    continue;
                }
                let outside = c.boxes.iter().any(|b| b.eval::<f64>(&q) > 0.0);
                // On the edge of a plane that is the box's: cut off only if the region carries on past it (a
                // region typed with exactly the box's limits is whole).
                let edge = p.plane_is_box && (i == 0 || j == 0 || i == n || j == n) && {
                    let past = |k: usize, r: [f64; 2]| -> f64 {
                        let step = 1e-6 * (r[1] - r[0]);
                        let at = if k == 0 { i } else { j };
                        if at == 0 {
                            -step
                        } else if at == n {
                            step
                        } else {
                            0.0
                        }
                    };
                    let out = [q[0] + past(0, rx), q[1] + past(1, ry)];
                    c.levels
                        .iter()
                        .zip(&p.key.levels)
                        .filter(|(_, e)| !p.box_levels.contains(e))
                        .all(|(l, _)| l.eval::<f64>(&out) <= 0.0)
                };
                if outside || edge {
                    out.clipped = true;
                }
            }
        }
        if !visible {
            continue;
        }
        tessellate(c, p, &mut tris);
    }
    if !visible {
        return;
    }
    let ranges = vb.as_array();
    let inside_box = |w: &[f64; 3]| (0..3).all(|k| w[k] >= ranges[k][0] && w[k] <= ranges[k][1]);
    let m = tris
        .iter()
        .filter(|t| t.2.is_finite() && t.0.iter().all(inside_box))
        .fold(0.0f64, |m, t| m.max(t.2.abs()));
    let legend = Legend {
        min: -m,
        max: m,
        clipped: false,
    };
    // The surface, one object per colour.
    let domain = Domain::new(vb.as_array());
    let half = [0, 1, 2].map(|k| domain.half(k));
    let frame = |w: [f64; 3]| [0, 1, 2].map(|k| domain.normalize(k, w[k]) as f32);
    let frame_normal = |n: [f64; 3]| unit([0, 1, 2].map(|k| n[k] * half[k])).map(|c| c as f32);
    let mut meshes: Vec<SurfaceMesh> = (0..BUCKETS).map(|_| SurfaceMesh::default()).collect();
    for (w, nn, d) in &tris {
        let t = if m > 0.0 && d.is_finite() {
            legend.t(*d)
        } else {
            0.5
        };
        let k = ((t * BUCKETS as f64) as usize).min(BUCKETS - 1);
        let mesh = &mut meshes[k];
        let base = mesh.positions.len() as u32;
        for c in 0..3 {
            mesh.positions.push(frame(w[c]));
            mesh.normals.push(frame_normal(nn[c]));
        }
        mesh.indices.extend([base, base + 1, base + 2]);
    }
    let (scale, offset) = vb.frame_to_box(&domain.ranges);
    for (k, mut mesh) in meshes.into_iter().enumerate() {
        if mesh.indices.is_empty() {
            continue;
        }
        mesh.domain = Some(domain);
        let generation = mesh
            .positions
            .iter()
            .flatten()
            .fold(0x9e37_79b9_7f4a_7c15u64 ^ k as u64, |h, v| {
                (h ^ u64::from(v.to_bits())).wrapping_mul(0x100_0000_01b3)
            })
            | (1 << 63);
        let c = diverging((k as f64 + 0.5) / BUCKETS as f64).to_normalized_gamma_f32();
        out.objects.push(SceneObject {
            id: id | SURFACE_ID_BIT | ((k as u64) << 48),
            generation,
            mesh: Arc::new(mesh),
            scale: scale.map(|v| v as f32),
            offset: offset.map(|v| v as f32),
            fill: [c[0], c[1], c[2], 0.8],
            line: [c[0], c[1], c[2], 1.0],
            line_width: 1.0,
            lit: true,
            show_lines: false,
            x_ray: false,
        });
    }
    // Normal arrows (the row colour) and, for a flux, F's arrows (light grey), at points spread over the surface.
    let s = vb.world_to_box_affine().0;
    let samples = spread(
        &tris
            .iter()
            .map(|(w, n, _)| {
                let c = [0, 1, 2].map(|k| (w[0][k] + w[1][k] + w[2][k]) / 3.0);
                (c, [0, 1, 2].map(|k| n[0][k] + n[1][k] + n[2][k]))
            })
            .filter(|(c, _)| inside_box(c))
            .collect::<Vec<_>>(),
        vb,
    );
    let normals: Vec<([f64; 3], [f64; 3])> = samples
        .iter()
        .filter(|(w, _)| inside_box(w))
        .map(|(w, n)| {
            let d = unit([n[0] * s[0], n[1] * s[1], n[2] * s[2]]).map(|c| c * NORMAL_LEN);
            (vb.to_box(*w), d)
        })
        .collect();
    if !normals.is_empty() {
        out.objects.push(arrow_object(
            id | SURFACE_ID_BIT | (1 << 53),
            &normals,
            0.04,
            color,
            2.0,
            vb,
        ));
    }
    if let LineIntegrand::Work(field) = integrand
        && let Some(tapes) = field
            .iter()
            .map(|e| Tape::compile(e, &["x", "y", "z"]).ok())
            .collect::<Option<Vec<Tape>>>()
    {
        let at: Vec<([f64; 3], [f64; 3])> = samples
            .iter()
            .filter(|(w, _)| inside_box(w))
            .map(|(w, _)| {
                let f: [f64; 3] = std::array::from_fn(|k| tapes[k].eval::<f64>(w) * s[k]);
                (vb.to_box(*w), f)
            })
            .filter(|(_, f)| f.iter().all(|c| c.is_finite()))
            .collect();
        let longest = at.iter().fold(0.0f64, |m, (_, f)| m.max(norm(*f)));
        if longest > 0.0 {
            let arrows: Vec<_> = at
                .iter()
                .filter(|(_, f)| norm(*f) > 1e-3 * longest)
                .map(|(b, f)| (*b, f.map(|c| c * FIELD_LEN / longest)))
                .collect();
            out.objects.push(arrow_object(
                id | SURFACE_ID_BIT | (1 << 53) | (1 << 48),
                &arrows,
                0.04,
                Color32::from_gray(200),
                1.6,
                vb,
            ));
        }
    }
    if m > 0.0 {
        let label = if out.flux { "F·n" } else { "f" };
        out.key = Some((label.into(), legend));
    }
}

/// About [`ARROWS`] of the points, spread evenly over them in box space (farthest-point sampling).
fn spread(points: &[([f64; 3], [f64; 3])], vb: &ViewBox) -> Vec<([f64; 3], [f64; 3])> {
    if points.is_empty() {
        return Vec::new();
    }
    let step = points.len().div_ceil(3000);
    let cand: Vec<_> = points.iter().step_by(step).collect();
    let boxed: Vec<[f64; 3]> = cand.iter().map(|(w, _)| vb.to_box(*w)).collect();
    let mut dist = vec![f64::INFINITY; cand.len()];
    let mut out = Vec::new();
    let mut next = cand.len() / 2;
    for _ in 0..ARROWS.min(cand.len()) {
        out.push(*cand[next]);
        let b = boxed[next];
        for (d, p) in dist.iter_mut().zip(&boxed) {
            *d = d.min(norm([p[0] - b[0], p[1] - b[1], p[2] - b[2]]));
        }
        next = (0..cand.len()).fold(0, |m, i| if dist[i] > dist[m] { i } else { m });
        if dist[next] < 0.05 {
            break;
        }
    }
    out
}

fn norm(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = norm(a);
    if l > 0.0 { a.map(|c| c / l) } else { a }
}

#[cfg(test)]
mod tests {
    // REQ: D-89, D-90 (surface integrals)
    use super::*;
    use std::f64::consts::PI;

    fn result(src: &str) -> SurfaceResult {
        let s = nablab_math::parse_statement(src).unwrap();
        let Ok(Plot::SurfaceIntegral { integrand, surface }) = nablab_math::classify(&s) else {
            panic!("{src}: not a surface integral");
        };
        compute(
            1,
            &integrand,
            &surface,
            Color32::RED,
            true,
            &ViewBox::default(),
        )
    }

    /// The value: the sum of the pieces' double integrals.
    fn value(src: &str) -> (f64, SurfaceResult) {
        let r = result(src);
        assert!(r.error.is_none(), "{src}: {:?}", r.error);
        let v = r
            .pieces
            .iter()
            .map(|p| {
                nablab_mesh::integrate::integrate(
                    &p.key.integrand,
                    &p.key.levels,
                    true,
                    p.key.ranges,
                )
                .unwrap()
                .value
            })
            .sum();
        (v, r)
    }

    #[test]
    fn values() {
        let sphere = "(2 cos u sin v, 2 sin u sin v, 2 cos v), 0 <= u <= 2pi, 0 <= v <= pi";
        let cases = [
            // Area of a sphere of radius 2 (parametric): 16π. r_u × r_v points inward here (u before v), so the
            // flux of (x, y, z) is −4π·8 = −32π.
            (format!("integrate 1 across {sphere}"), 16.0 * PI),
            (format!("integrate (x, y, z) across {sphere}"), -32.0 * PI),
            // Graph: the paraboloid z = 4 − x² − y² over the disc r ≤ 2, upward flux of (0, 0, 1) = disc area 4π.
            (
                "integrate (0, 0, 1) across z = 4 - x^2 - y^2 over x^2 + y^2 <= 4".into(),
                4.0 * PI,
            ),
            // A plane x = 1 over a square in y, z: area 1, flux of (x, 0, 0) towards +x = 1.
            (
                "integrate (x, 0, 0) across x = 1 over 0 <= y <= 1, 0 <= z <= 1".into(),
                1.0,
            ),
            // Boundaries (outward): flux of (x, y, z) = 3 × volume.
            (
                "integrate (x, y, z) across boundary of x^2 + y^2 + z^2 <= 4".into(),
                32.0 * PI,
            ),
            (
                "integrate (x, y, z) across boundary of rho <= 2".into(),
                32.0 * PI,
            ),
            // Cylinder x² + y² ≤ 1, 0 ≤ z ≤ 3: 3 × 3π.
            (
                "integrate (x, y, z) across boundary of x^2 + y^2 <= 1, 0 <= z <= 3".into(),
                9.0 * PI,
            ),
            // Paraboloid solid 0 ≤ z ≤ 4 − x² − y²: volume 8π, flux 24π; its surface area (lid + bowl).
            (
                "integrate (x, y, z) across boundary of 0 <= z <= 4 - x^2 - y^2".into(),
                24.0 * PI,
            ),
            (
                "integrate 1 across boundary of 0 <= z <= 4 - x^2 - y^2".into(),
                4.0 * PI + PI / 6.0 * (17f64.powf(1.5) - 1.0),
            ),
        ];
        for (src, exact) in cases {
            let (v, _) = value(&src);
            assert!(
                (v - exact).abs() < 1e-5 * (1.0 + exact.abs()),
                "{src}: {v} vs {exact}"
            );
        }
    }

    #[test]
    fn picture_and_flags() {
        // Outward flux through a sphere: positive everywhere (red), with normals and F's arrows.
        let r = result("integrate (x, y, z) across boundary of x^2 + y^2 + z^2 <= 4");
        assert!(r.closed && r.flux && !r.clipped);
        let (label, legend) = r.key.clone().unwrap();
        assert_eq!(label, "F·n");
        assert!((legend.max - 2.0).abs() < 1e-6, "{legend:?}");
        let surface: Vec<_> = r.objects.iter().filter(|o| o.id & (1 << 53) == 0).collect();
        assert!(!surface.is_empty());
        assert!(surface.iter().all(|o| o.fill[0] > o.fill[2]), "all red");
        assert_eq!(r.objects.len() - surface.len(), 2, "normal and F arrows");
        // A sphere bigger than the box is cut to it, and says so.
        let r = result("integrate 1 across boundary of x^2 + y^2 + z^2 <= 400");
        assert!(r.clipped);
        // A graph over exactly the box's limits (what the row menu fills in) is whole; one over more is cut.
        let r = result("integrate 1 across z = x y / 20 over -10 <= x <= 10, -10 <= y <= 10");
        assert!(!r.clipped);
        let r = result("integrate 1 across z = x y / 20 over -12 <= x <= 10, -10 <= y <= 10");
        assert!(r.clipped);
        // A face that can't be solved for any axis.
        let r = result("integrate 1 across boundary of x^4 + y^4 + z^4 <= 1");
        assert!(r.error.is_some());
    }
}
