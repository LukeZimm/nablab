//! Glue between the document, the meshing jobs and the renderer: which rows need meshes, with what inputs, and
//! how finished meshes are drawn (colours, D-34 style, frame → box transform).

use std::sync::Arc;

use eframe::egui::Color32;
use nablab_math::{Axis, Bound, Expr, Plot, classify::Range};
use nablab_mesh::{Domain, SurfaceMesh};

use crate::jobs::{MeshJobs, MeshKey, MeshSettings};
use crate::ranges::{ViewBox, nice_step};
use crate::render::SceneObject;
use crate::state::Document;
use crate::views::viewport3d::parse_limit;

/// Mesh lines per axis across the view (D-34 mesh lines), roughly.
pub const MESH_LINES_PER_AXIS: usize = 16;
/// Width of parametric curves, in points.
pub const CURVE_WIDTH_PT: f32 = 2.5;
/// Diameter of points, in points (drawn as round dots).
pub const POINT_DIAMETER_PT: f32 = 9.0;

/// Meshing settings for the current view. Mesh lines follow constant parameters at a nice spacing: the visible
/// ranges of the independent axes for explicit surfaces, the parameter ranges for parametric ones, and constant-x,
/// Regions are drawn at this fraction of their row's opacity, so the shell and caps read as see-through material
/// (D-76).
pub const REGION_OPACITY: f32 = 0.5;
/// Scene and mesh-job id of the part of a double integral's solid below z = 0 (D-80): this bit plus the row id.
pub const NEGATIVE_PART_BIT: u64 = 1 << 59;

/// What an integral row draws (D-80): a triple integral its region; a double integral the solid between z = 0 and
/// z = f over D, split into the part above z = 0 (`f ≥ 0`, first) and the part below (`f ≤ 0`).
pub fn integral_solids(integrand: &Expr, bounds: &[Bound], double: bool) -> Vec<Plot> {
    if !double {
        return vec![Plot::Region {
            bounds: bounds.to_vec(),
        }];
    }
    let z = Expr::var("z");
    let plane = |e: &Expr| Plot::Explicit {
        dep: Axis::Z,
        expr: e.clone(),
    };
    let with = |a: Expr, b: Expr, a_surface: Plot, b_surface: Plot| {
        let mut out = bounds.to_vec();
        out.push(Bound {
            level: a,
            surface: a_surface,
            strict: false,
        });
        out.push(Bound {
            level: b,
            surface: b_surface,
            strict: false,
        });
        Plot::Region { bounds: out }
    };
    let zero = Expr::num(0.0);
    vec![
        // 0 ≤ z ≤ f
        with(
            Expr::neg(z.clone()),
            Expr::sub(z.clone(), integrand.clone()),
            plane(&zero),
            plane(integrand),
        ),
        // f ≤ z ≤ 0
        with(
            z.clone(),
            Expr::sub(integrand.clone(), z),
            plane(&zero),
            plane(integrand),
        ),
    ]
}

/// The colour of the part of a double integral below z = 0: the row colour's opposite hue (D-80).
pub fn negative_color(c: Color32) -> Color32 {
    let mut h = eframe::egui::ecolor::Hsva::from(c);
    h.h = (h.h + 0.5).fract();
    h.into()
}

/// The integral rows' values to compute (D-80).
pub fn wanted_integrals(doc: &mut Document) -> Vec<(u64, crate::integrals::IntegralKey)> {
    let ranges = doc.view_box.as_array();
    let mut out = Vec::new();
    for r in &mut doc.rows {
        let id = r.id;
        if let Some(Plot::Integral {
            integrand,
            bounds,
            double,
        }) = r.analysis().plot()
        {
            out.push((
                id,
                crate::integrals::IntegralKey {
                    integrand: integrand.clone(),
                    levels: bounds.iter().map(|b| b.level.clone()).collect(),
                    double: *double,
                    ranges,
                },
            ));
        }
    }
    out
}

/// -y and -z contours for implicit surfaces.
pub fn mesh_settings(view_box: &ViewBox, plot: &Plot) -> Option<MeshSettings> {
    let spacing = |i: usize| nice_step(view_box.ranges[i].width(), MESH_LINES_PER_AXIS);
    Some(match (MeshSettings::for_plot(plot)?, plot) {
        (MeshSettings::Surface(mut s), Plot::Explicit { dep, .. }) => {
            let [a, b] = dep.others();
            s.line_spacing = [spacing(a as usize), spacing(b as usize)];
            MeshSettings::Surface(s)
        }
        (MeshSettings::Surface(mut s), Plot::ParametricSurface { ranges, .. }) => {
            s.line_spacing = ranges.map(|(a, b)| match (a, b) {
                (Some(a), Some(b)) => nice_step(b - a, MESH_LINES_PER_AXIS),
                _ => 0.0,
            });
            MeshSettings::Surface(s)
        }
        (MeshSettings::Implicit(mut s), _) => {
            s.line_spacing = [0, 1, 2].map(spacing);
            MeshSettings::Implicit(s)
        }
        (MeshSettings::Region(mut s), _) => {
            s.line_spacing = [0, 1, 2].map(spacing);
            MeshSettings::Region(s)
        }
        (other, _) => other,
    })
}

/// One typed bound: `None` when empty (use the default), `Err` when not a number.
fn typed_bound(text: &str) -> Result<Option<f64>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    parse_limit(t)
        .map(Some)
        .ok_or_else(|| format!("bound “{t}” is not a number"))
}

/// Resolves the parameter ranges of a parametric plot to finite bounds: typed bounds where given, else the
/// classification default, else (open ends of polar forms) what the view needs — `z` spans the visible z range and
/// `r` reaches the farthest visible corner. Other plots are returned unchanged. `Err` explains invalid bounds.
pub fn resolve_ranges(
    plot: &Plot,
    bounds: &[[String; 2]; 2],
    view_box: &ViewBox,
) -> Result<Plot, String> {
    let open_end = |param: &str, upper: bool| -> f64 {
        match param {
            "z" => {
                let r = view_box.ranges[2];
                if upper { r.max() } else { r.min() }
            }
            "r" if upper => {
                let [x, y] = [view_box.ranges[0], view_box.ranges[1]];
                x.min()
                    .abs()
                    .max(x.max().abs())
                    .hypot(y.min().abs().max(y.max().abs()))
            }
            "r" => 0.0,
            _ => {
                if upper {
                    1.0
                } else {
                    0.0
                }
            }
        }
    };
    let resolve = |i: usize, name: &str, (lo, hi): Range| -> Result<Range, String> {
        let lo = typed_bound(&bounds[i][0])?
            .or(lo)
            .unwrap_or_else(|| open_end(name, false));
        let hi = typed_bound(&bounds[i][1])?
            .or(hi)
            .unwrap_or_else(|| open_end(name, true));
        if lo < hi {
            Ok((Some(lo), Some(hi)))
        } else {
            Err(format!(
                "{}: the lower bound must be below the upper",
                display_param(name)
            ))
        }
    };
    Ok(match plot {
        Plot::ParametricCurve {
            param,
            comps,
            range,
        } => Plot::ParametricCurve {
            param: param.clone(),
            comps: comps.clone(),
            range: resolve(0, param, *range)?,
        },
        Plot::ParametricSurface {
            params,
            comps,
            ranges,
        } => Plot::ParametricSurface {
            params: params.clone(),
            comps: comps.clone(),
            ranges: [
                resolve(0, &params[0], ranges[0])?,
                resolve(1, &params[1], ranges[1])?,
            ],
        },
        // A region's polar boundaries (`ρ ≤ 2`, `r ≤ f(θ, z)`) take the view's ranges where open.
        Plot::Region { bounds } => Plot::Region {
            bounds: bounds
                .iter()
                .map(|b| {
                    Ok(nablab_math::Bound {
                        surface: resolve_ranges(&b.surface, &Default::default(), view_box)?,
                        ..b.clone()
                    })
                })
                .collect::<Result<_, String>>()?,
        },
        Plot::Integral {
            integrand,
            bounds,
            double,
        } => {
            let Plot::Region { bounds } = resolve_ranges(
                &Plot::Region {
                    bounds: bounds.clone(),
                },
                &Default::default(),
                view_box,
            )?
            else {
                unreachable!("a region resolves to a region")
            };
            Plot::Integral {
                integrand: integrand.clone(),
                bounds,
                double: *double,
            }
        }
        other => other.clone(),
    })
}

/// A parameter name as shown to the user.
pub fn display_param(name: &str) -> &str {
    match name {
        "theta" => "θ",
        "phi" => "φ",
        "rho" => "ρ",
        n => n,
    }
}

/// A defined name as typed and shown: Greek letters as symbols (`alpha_1` → `α_1`).
pub fn display_name(name: &str) -> String {
    let (base, sub) = match name.split_once('_') {
        Some((b, s)) => (b, Some(s)),
        None => (name, None),
    };
    let mut out =
        nablab_math::names::greek_char(base).map_or_else(|| base.to_owned(), String::from);
    if let Some(sub) = sub {
        out.push('_');
        out.push_str(sub);
    }
    out
}

/// Whether a plot's parameter bounds are editable in its row (tuples; polar forms use their natural ranges).
pub fn has_editable_bounds(plot: &Plot) -> bool {
    match plot {
        Plot::ParametricCurve { param, .. } => is_tuple_param(param),
        Plot::ParametricSurface { params, .. } => params.iter().all(|p| is_tuple_param(p)),
        _ => false,
    }
}

fn is_tuple_param(p: &str) -> bool {
    matches!(p, "t" | "u" | "v")
}

/// The mesh inputs for every visible row that can be meshed.
pub fn wanted(doc: &mut Document) -> Vec<(u64, MeshKey)> {
    let view_box = doc.view_box;
    let domain = Domain::new(view_box.as_array());
    doc.rows
        .iter_mut()
        .filter(|r| r.visible)
        .flat_map(|r| {
            let id = r.id;
            let Some(plot) = r.analysis().plot().cloned() else {
                return Vec::new();
            };
            let Ok(plot) = resolve_ranges(&plot, &r.bounds, &view_box) else {
                return Vec::new();
            };
            let plots = match &plot {
                Plot::Integral {
                    integrand,
                    bounds,
                    double,
                } => integral_solids(integrand, bounds, *double),
                _ => vec![plot],
            };
            plots
                .into_iter()
                .enumerate()
                .filter_map(|(i, plot)| {
                    let settings = mesh_settings(&view_box, &plot)?;
                    let id = if i == 0 { id } else { id | NEGATIVE_PART_BIT };
                    Some((
                        id,
                        MeshKey {
                            plot,
                            domain,
                            settings,
                        },
                    ))
                })
                .collect()
        })
        .collect()
}

/// A translucent quadrilateral (world corners, in order) with an outline, e.g. a tangent plane.
pub fn patch(id: u64, quad: [[f64; 3]; 4], color: Color32, view_box: &ViewBox) -> SceneObject {
    let domain = Domain::new(view_box.as_array());
    let pts: Vec<[f32; 3]> = quad
        .iter()
        .map(|p| [0, 1, 2].map(|k| domain.normalize(k, p[k]) as f32))
        .collect();
    let (a, b, c) = (pts[0], pts[1], pts[2]);
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-30);
    let n = n.map(|x| x / l);
    let lines: Vec<[[f32; 3]; 2]> = (0..4).map(|i| [pts[i], pts[(i + 1) % 4]]).collect();
    let generation = pts.iter().flatten().fold(0x84222325u64, |h, v| {
        (h ^ u64::from(v.to_bits())).wrapping_mul(0x100_0000_01b3)
    }) | (1 << 63);
    let (scale, offset) = view_box.frame_to_box(&domain.ranges);
    let mesh = SurfaceMesh {
        domain: Some(domain),
        positions: pts,
        normals: vec![n; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
        lines,
        ..SurfaceMesh::default()
    };
    SceneObject {
        id,
        generation,
        mesh: Arc::new(mesh),
        scale: scale.map(|v| v as f32),
        offset: offset.map(|v| v as f32),
        fill: straight(color, 0.35),
        line: straight(crate::slicing::darker(color), 1.0),
        line_width: 1.5,
        lit: false,
        show_lines: true,
        x_ray: false,
    }
}

fn straight(c: Color32, alpha: f32) -> [f32; 4] {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    [
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        alpha,
    ]
}

/// Colour of the mesh lines drawn over a fill of colour `c`: a darker shade of it.
pub fn line_color(c: Color32) -> [f32; 4] {
    let [r, g, b, _] = straight(c, 1.0);
    [r * 0.55, g * 0.55, b * 0.55, 0.75]
}

/// Width of typed lines, in points.
pub const LINE_WIDTH_PT: f32 = 2.0;

/// Segments (or dots: zero-length segments) given in world coordinates, as a scene object in the frame of the
/// current view. `width_pt < 0` draws round dots of that diameter.
pub fn overlay(
    id: u64,
    segments: &[[[f64; 3]; 2]],
    color: Color32,
    width_pt: f32,
    view_box: &ViewBox,
) -> SceneObject {
    let domain = Domain::new(view_box.as_array());
    let lines: Vec<[[f32; 3]; 2]> = segments
        .iter()
        .map(|s| s.map(|p| [0, 1, 2].map(|k| domain.normalize(k, p[k]) as f32)))
        .collect();
    // The upload is redone when the generation changes: derive it from what is drawn (top bit set so it can never
    // equal a meshing job's generation).
    let generation = lines
        .iter()
        .flat_map(|l| l.iter().flatten())
        .fold(0xcbf2_9ce4_8422_2325u64, |h, v| {
            (h ^ u64::from(v.to_bits())).wrapping_mul(0x100_0000_01b3)
        })
        | (1 << 63);
    let (scale, offset) = view_box.frame_to_box(&domain.ranges);
    let mesh = SurfaceMesh {
        domain: Some(domain),
        lines,
        ..SurfaceMesh::default()
    };
    SceneObject {
        id,
        generation,
        mesh: Arc::new(mesh),
        scale: scale.map(|v| v as f32),
        offset: offset.map(|v| v as f32),
        fill: straight(color, 1.0),
        line: straight(color, 1.0),
        line_width: width_pt,
        lit: false,
        show_lines: true,
        x_ray: false,
    }
}

/// Scene objects for the visible rows: points, and rows that have a finished mesh (possibly computed for older
/// ranges: the transform places it correctly until the new mesh arrives).
pub fn objects(doc: &mut Document, jobs: &MeshJobs) -> Vec<SceneObject> {
    let view_box = doc.view_box;
    let lit = doc.display.lit;
    let mut out = doc
        .rows
        .iter_mut()
        .filter(|r| r.visible)
        .filter_map(|r| {
            let (id, color) = (r.id, r.color);
            match r.analysis().plot() {
                Some(Plot::Point(p)) => {
                    return Some(overlay(
                        id,
                        &[[*p, *p]],
                        color,
                        -POINT_DIAMETER_PT,
                        &view_box,
                    ));
                }
                Some(Plot::Line { point, dir }) => {
                    let [s0, s1] = crate::inspect::clip_line(*point, *dir, &view_box)?;
                    let at = |s: f64| [0, 1, 2].map(|k| point[k] + dir[k] * s);
                    return Some(overlay(
                        id,
                        &[[at(s0), at(s1)]],
                        color,
                        LINE_WIDTH_PT,
                        &view_box,
                    ));
                }
                _ => {}
            }
            let ready = jobs.ready(id)?;
            let curve = matches!(ready.key.plot, Plot::ParametricCurve { .. });
            // A region is see-through material (D-76): its shell and caps at a fraction of the row's opacity.
            let fill_alpha = if matches!(ready.key.plot, Plot::Region { .. }) {
                REGION_OPACITY * r.opacity
            } else {
                r.opacity
            };
            if ready.mesh.is_empty() && !(curve && !ready.mesh.lines.is_empty()) {
                return None;
            }
            let (scale, offset) = view_box.frame_to_box(&ready.key.domain.ranges);
            Some(SceneObject {
                id,
                generation: ready.generation,
                mesh: ready.mesh.clone(),
                scale: scale.map(|v| v as f32),
                offset: offset.map(|v| v as f32),
                fill: straight(color, fill_alpha.clamp(0.0, 1.0)),
                line: if curve {
                    straight(color, 1.0)
                } else {
                    line_color(color)
                },
                line_width: if curve { CURVE_WIDTH_PT } else { 1.0 },
                // Regions are lit unless their row says otherwise: a flat solid reads as a disc (D-76).
                lit: r.lit(lit || matches!(ready.key.plot, Plot::Region { .. })),
                // A curve is its line; the toggle is for mesh lines over surfaces.
                show_lines: curve || r.show_lines,
                x_ray: false,
            })
        })
        .collect::<Vec<_>>();
    // The part of a double integral's solid below z = 0, in the opposite colour (D-80).
    for r in doc.rows.iter_mut().filter(|r| r.visible) {
        if !matches!(
            r.analysis().plot(),
            Some(Plot::Integral { double: true, .. })
        ) {
            continue;
        }
        let id = r.id | NEGATIVE_PART_BIT;
        let Some(ready) = jobs.ready(id).filter(|m| !m.mesh.is_empty()) else {
            continue;
        };
        let color = negative_color(r.color);
        let (scale, offset) = view_box.frame_to_box(&ready.key.domain.ranges);
        out.push(SceneObject {
            id,
            generation: ready.generation,
            mesh: ready.mesh.clone(),
            scale: scale.map(|v| v as f32),
            offset: offset.map(|v| v as f32),
            fill: straight(color, (REGION_OPACITY * r.opacity).clamp(0.0, 1.0)),
            line: line_color(color),
            line_width: 1.0,
            lit: r.lit(true),
            show_lines: r.show_lines,
            x_ray: false,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    // REQ: UI-5, D-34
    use super::*;
    use crate::state::Shading;

    #[test]
    fn visible_meshable_rows_are_meshed() {
        let mut doc = Document::default();
        doc.rows[0].text = "z = x y".into();
        let hidden = doc.push_row("z = x");
        doc.row_mut(hidden).unwrap().visible = false;
        let sphere = doc.push_row("x^2 + y^2 + z^2 = 1"); // implicit (M4)
        doc.push_row("(1, 2, 3)"); // points need no mesh
        let helix = doc.push_row("(cos(t), sin(t), t)"); // curves (M5)
        doc.push_row("x +");
        let w = wanted(&mut doc);
        assert_eq!(
            w.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            [doc.rows[0].id, sphere, helix]
        );
        assert_eq!(w[0].1.domain.ranges, doc.view_box.as_array());
        let MeshSettings::Surface(s) = w[0].1.settings else {
            panic!("surface settings expected")
        };
        assert_eq!(s.line_spacing, [1.0, 1.0]);
        let MeshSettings::Implicit(s) = w[1].1.settings else {
            panic!("implicit settings expected")
        };
        assert_eq!(s.line_spacing, [1.0; 3]);
    }

    #[test]
    fn zooming_changes_mesh_inputs() {
        // REQ: UI-8, D-28 — finer meshing (new domain, finer line spacing) when zoomed in.
        let mut doc = Document::default();
        doc.rows[0].text = "z = x y".into();
        let before = wanted(&mut doc)[0].1.clone();
        doc.view_box.zoom_about([0.0; 3], 0.1);
        let after = wanted(&mut doc)[0].1.clone();
        assert_ne!(before, after);
        let spacing = |k: &MeshKey| match k.settings {
            MeshSettings::Surface(s) => s.line_spacing[0],
            _ => f64::NAN,
        };
        assert!(spacing(&after) < spacing(&before));
    }

    #[test]
    fn parameter_ranges_resolve_from_bounds_defaults_and_view() {
        // REQ: IN-3 — default 0 ≤ t ≤ 1, typed bounds (constant expressions), open polar ranges from the view.
        let vb = ViewBox::default();
        let curve =
            nablab_math::classify(&nablab_math::parse_statement("(cos(t), sin(t), t)").unwrap())
                .unwrap();
        let none: [[String; 2]; 2] = Default::default();
        let Ok(Plot::ParametricCurve { range, .. }) = resolve_ranges(&curve, &none, &vb) else {
            panic!()
        };
        assert_eq!(range, (Some(0.0), Some(1.0)));
        let typed = [["-pi".to_string(), "2pi".to_string()], Default::default()];
        let Ok(Plot::ParametricCurve { range, .. }) = resolve_ranges(&curve, &typed, &vb) else {
            panic!()
        };
        assert_eq!(
            range,
            (Some(-std::f64::consts::PI), Some(std::f64::consts::TAU))
        );
        let bad = [["x".to_string(), String::new()], Default::default()];
        assert!(
            resolve_ranges(&curve, &bad, &vb)
                .unwrap_err()
                .contains("not a number")
        );
        let backwards = [["2".to_string(), "1".to_string()], Default::default()];
        assert!(
            resolve_ranges(&curve, &backwards, &vb)
                .unwrap_err()
                .contains("lower bound")
        );

        let cyl =
            nablab_math::classify(&nablab_math::parse_statement("r = 2 + cos(theta)").unwrap())
                .unwrap();
        let Ok(Plot::ParametricSurface { ranges, .. }) = resolve_ranges(&cyl, &none, &vb) else {
            panic!()
        };
        assert_eq!(
            ranges[1],
            (Some(vb.ranges[2].min()), Some(vb.ranges[2].max()))
        );
        let polar =
            nablab_math::classify(&nablab_math::parse_statement("z = r cos(theta)").unwrap())
                .unwrap();
        let Ok(Plot::ParametricSurface { ranges, .. }) = resolve_ranges(&polar, &none, &vb) else {
            panic!()
        };
        assert_eq!(ranges[0].0, Some(0.0));
        assert!((ranges[0].1.unwrap() - 200f64.sqrt()).abs() < 1e-9);
        assert!(has_editable_bounds(&curve) && !has_editable_bounds(&cyl));
    }

    #[test]
    fn objects_carry_style() {
        let mut doc = Document::default();
        doc.rows[0].text = "z = x y / 10".into();
        let mut jobs = MeshJobs::default();
        let w = wanted(&mut doc);
        jobs.update(&w, &|| {});
        jobs.wait_all(&|| {});
        let o = objects(&mut doc, &jobs);
        assert_eq!(o.len(), 1);
        assert!((o[0].fill[3] - crate::state::DEFAULT_OPACITY).abs() < 1e-6);
        assert!(!o[0].lit && o[0].show_lines);
        assert_eq!(o[0].scale, [1.0; 3]);
        doc.rows[0].shading = Shading::Lit;
        doc.rows[0].show_lines = false;
        let o = objects(&mut doc, &jobs);
        assert!(o[0].lit && !o[0].show_lines);
        doc.rows[0].visible = false;
        assert!(objects(&mut doc, &jobs).is_empty());
        let l = line_color(Color32::from_rgb(200, 100, 0));
        assert!(l[0] < 200.0 / 255.0 && l[3] > 0.5);
    }

    #[test]
    fn curves_and_points_are_drawn_as_lines_and_dots() {
        // REQ: IN-3, UI-3
        let mut doc = Document::default();
        doc.rows[0].text = "(cos(t), sin(t), t)".into();
        let point = doc.push_row("(1, 2, 3)");
        doc.rows[0].show_lines = false; // ignored for curves
        let mut jobs = MeshJobs::default();
        let w = wanted(&mut doc);
        jobs.update(&w, &|| {});
        jobs.wait_all(&|| {});
        let o = objects(&mut doc, &jobs);
        assert_eq!(o.len(), 2);
        assert!(o[0].show_lines && o[0].line_width > 1.0 && o[0].line[3] == 1.0);
        assert_eq!(o[1].id, point);
        assert!(o[1].line_width < 0.0, "points are round dots");
        let q = o[1].mesh.lines[0][0];
        let world = [0, 1, 2].map(|k| {
            doc.view_box.ranges[k].min()
                + (f64::from(q[k]) + 1.0) * 0.5 * doc.view_box.ranges[k].width()
        });
        assert!((world[0] - 1.0).abs() < 1e-5 && (world[2] - 3.0).abs() < 1e-5);
    }

    #[test]
    fn integral_rows_draw_their_solid_and_get_a_value() {
        // REQ: D-80 — ∬ x y over a square: the solid above z = 0 in the row colour and the one below in the
        // opposite hue; the value (0) is computed in the background. A triple integral draws its region only.
        let mut doc = Document::default();
        doc.rows[0].text = "integrate x y over -2 <= x <= 2, 0 <= y <= 2".into();
        let triple = doc.push_row("integrate z over x^2 + y^2 + z^2 <= 9 {z >= 0}");
        doc.sync_env();
        let id = doc.rows[0].id;
        let w = wanted(&mut doc);
        let ids: Vec<u64> = w.iter().map(|(i, _)| *i).collect();
        assert_eq!(ids, [id, id | NEGATIVE_PART_BIT, triple]);
        assert!(w.iter().all(|(_, k)| matches!(k.plot, Plot::Region { .. })));
        let mut jobs = MeshJobs::default();
        let ints = wanted_integrals(&mut doc);
        assert_eq!(ints.len(), 2);
        assert!(ints[0].1.double && !ints[1].1.double);
        jobs.integrals.update(&ints, &|| {});
        jobs.update(&w, &|| {});
        jobs.wait_all(&|| {});
        let value = |id| match jobs.integrals.value(id) {
            (Some(crate::integrals::Value::Done(e)), false) => e.value,
            other => panic!("{other:?}"),
        };
        assert!(value(id).abs() < 1e-9);
        assert!((value(triple) - 81.0 * std::f64::consts::PI / 4.0).abs() < 1e-6);
        let objs = objects(&mut doc, &jobs);
        let neg = objs
            .iter()
            .find(|o| o.id == id | NEGATIVE_PART_BIT)
            .expect("the part below z = 0");
        let pos = objs.iter().find(|o| o.id == id).expect("the part above");
        assert_ne!(neg.fill[..3], pos.fill[..3]);
        // Below z = 0 means x y < 0: x < 0 here.
        let below = neg.mesh.world_triangles().flatten().all(|p| p[2] <= 1e-9);
        assert!(below);
    }
}
