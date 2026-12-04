//! Glue between the document, the meshing jobs and the renderer: which rows need meshes, with what inputs, and
//! how finished meshes are drawn (colours, D-34 style, frame → box transform).

use crate::jobs::{MeshJobs, MeshKey, MeshSettings};
use crate::ranges::{ViewBox, nice_step};
use crate::render::SceneObject;
use crate::state::Document;
use eframe::egui::Color32;
use nablab_math::Plot;

/// Mesh lines per axis across the view (D-34 mesh lines), roughly.
pub const MESH_LINES_PER_AXIS: usize = 16;

/// Meshing settings for the current view: line spacing follows the visible ranges.
/// Explicit surfaces get lines of constant independent variables; implicit ones constant-x, -y and -z contours.
pub fn mesh_settings(view_box: &ViewBox, plot: &Plot) -> Option<MeshSettings> {
    let spacing = |i: usize| nice_step(view_box.ranges[i].width(), MESH_LINES_PER_AXIS);
    Some(match (MeshSettings::for_plot(plot)?, plot) {
        (MeshSettings::Explicit(mut s), Plot::Explicit { dep, .. }) => {
            let [a, b] = dep.others();
            s.line_spacing = [spacing(a as usize), spacing(b as usize)];
            MeshSettings::Explicit(s)
        }
        (MeshSettings::Implicit(mut s), _) => {
            s.line_spacing = [0, 1, 2].map(spacing);
            MeshSettings::Implicit(s)
        }
        (other, _) => other,
    })
}

/// The mesh inputs for every visible row that can be meshed.
pub fn wanted(doc: &mut Document) -> Vec<(u64, MeshKey)> {
    let view_box = doc.view_box;
    let domain = nablab_mesh::Domain::new(view_box.as_array());
    doc.rows
        .iter_mut()
        .filter(|r| r.visible)
        .filter_map(|r| {
            let id = r.id;
            let plot = r.analysis().plot()?.clone();
            let settings = mesh_settings(&view_box, &plot)?;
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

/// Scene objects for the visible rows that have a finished mesh (possibly computed for older ranges: the
/// transform places it correctly until the new mesh arrives).
pub fn objects(doc: &Document, jobs: &MeshJobs) -> Vec<SceneObject> {
    doc.rows
        .iter()
        .filter(|r| r.visible)
        .filter_map(|r| {
            let ready = jobs.ready(r.id)?;
            if ready.mesh.is_empty() {
                return None;
            }
            let (scale, offset) = doc.view_box.frame_to_box(&ready.key.domain.ranges);
            Some(SceneObject {
                id: r.id,
                generation: ready.generation,
                mesh: ready.mesh.clone(),
                scale: scale.map(|v| v as f32),
                offset: offset.map(|v| v as f32),
                fill: straight(r.color, r.opacity.clamp(0.0, 1.0)),
                line: line_color(r.color),
                lit: r.lit(doc.display.lit),
                show_lines: r.show_lines,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    // REQ: UI-5, D-34
    use super::*;
    use crate::state::Shading;

    #[test]
    fn only_visible_explicit_rows_are_meshed() {
        let mut doc = Document::default();
        doc.rows[0].text = "z = x y".into();
        let hidden = doc.push_row("z = x");
        doc.row_mut(hidden).unwrap().visible = false;
        let sphere = doc.push_row("x^2 + y^2 + z^2 = 1"); // implicit (M4)
        doc.push_row("(1, 2, 3)");
        doc.push_row("(cos(t), sin(t), t)"); // curves: M5
        doc.push_row("x +");
        let w = wanted(&mut doc);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].0, doc.rows[0].id);
        assert_eq!(w[0].1.domain.ranges, doc.view_box.as_array());
        let MeshSettings::Explicit(s) = w[0].1.settings else {
            panic!("explicit settings expected")
        };
        assert_eq!(s.line_spacing, [1.0, 1.0]);
        assert_eq!(w[1].0, sphere);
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
            MeshSettings::Explicit(s) => s.line_spacing[0],
            MeshSettings::Implicit(s) => s.line_spacing[0],
        };
        assert!(spacing(&after) < spacing(&before));
    }

    #[test]
    fn objects_carry_style() {
        let mut doc = Document::default();
        doc.rows[0].text = "z = x y / 10".into();
        let mut jobs = MeshJobs::default();
        let w = wanted(&mut doc);
        jobs.update(&w, &|| {});
        jobs.wait_all(&|| {});
        let o = objects(&doc, &jobs);
        assert_eq!(o.len(), 1);
        assert!((o[0].fill[3] - crate::state::DEFAULT_OPACITY).abs() < 1e-6);
        assert!(!o[0].lit && o[0].show_lines);
        assert_eq!(o[0].scale, [1.0; 3]);
        doc.rows[0].shading = Shading::Lit;
        doc.rows[0].show_lines = false;
        let o = objects(&doc, &jobs);
        assert!(o[0].lit && !o[0].show_lines);
        doc.rows[0].visible = false;
        assert!(objects(&doc, &jobs).is_empty());
        let l = line_color(Color32::from_rgb(200, 100, 0));
        assert!(l[0] < 200.0 / 255.0 && l[3] > 0.5);
    }
}
