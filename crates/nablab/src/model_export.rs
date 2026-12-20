//! 3D model export (REQ: UI-10, D-102, D-103): the dialog, meshing the visible surfaces again at the chosen detail
//! (in the background, like the view's meshes), and turning them into an STL, OBJ + MTL or glTF file with
//! `nablab_mesh::model`.

use eframe::egui;
use nablab_mesh::model::{self, Part, Size};
use nablab_mesh::{ImplicitSettings, SurfaceMesh};

use crate::jobs::{MeshJobs, MeshKey, MeshSettings};
use crate::scene::NEGATIVE_PART_BIT;
use crate::state::Document;
use crate::ui::file_menu::{ExportFile, FileIo};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// For 3D printing: one solid, no colours.
    Stl,
    /// For Blender and other 3D programs: an object per surface, colours in a separate MTL file.
    Obj,
    /// glTF binary: one file with colours.
    Glb,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Stl => "stl",
            Format::Obj => "obj",
            Format::Glb => "glb",
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Format::Stl => "STL model",
            Format::Obj => "OBJ model",
            Format::Glb => "glTF model",
        }
    }
}

/// How finely surfaces are meshed again for the file (agent default: twice and four times as fine).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    AsShown,
    Fine,
    VeryFine,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub format: Format,
    pub detail: Detail,
    /// Fit the longest side to `longest_mm` (true), or `mm_per_unit` (false) (D-103).
    pub fit: bool,
    pub longest_mm: f64,
    pub mm_per_unit: f64,
    /// Give open surfaces this thickness (D-103).
    pub thicken: bool,
    pub thickness_mm: f64,
    /// Close surfaces the box cuts into solids (D-103).
    pub close: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            format: Format::Stl,
            detail: Detail::Fine,
            fit: true,
            longest_mm: 100.0,
            mm_per_unit: 10.0,
            thicken: false,
            thickness_mm: 1.0,
            close: false,
        }
    }
}

/// One surface to export.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: u64,
    pub key: MeshKey,
    pub name: String,
    /// sRGB, 0..1.
    pub color: [f32; 3],
    /// Meshed as a closed solid (D-103), so not cut to the box again.
    pub solid: bool,
}

/// Every visible surface of `doc` with the mesh it needs (curves, arrows and points are left out).
pub fn items(doc: &mut Document, opts: &Options) -> Vec<Item> {
    let ranges = doc.view_box.as_array();
    crate::scene::wanted(doc)
        .into_iter()
        .filter(|(_, key)| !matches!(key.settings, MeshSettings::Curve(_)))
        .map(|(id, key)| {
            let row = doc.rows.iter().find(|r| r.id == id & !NEGATIVE_PART_BIT);
            let name = row.map_or_else(String::new, |r| r.text.trim().to_owned());
            let color = row.map_or([0.6; 3], |r| {
                let [red, g, b, _] = r.color.to_array();
                [red, g, b].map(|c| f32::from(c) / 255.0)
            });
            let closed = opts
                .close
                .then(|| model::closed_plot(&key.plot, ranges))
                .flatten();
            let solid = closed.is_some();
            let key = match closed {
                Some(plot) => MeshKey {
                    plot,
                    domain: key.domain,
                    settings: finer(
                        MeshSettings::Implicit(ImplicitSettings::default()),
                        opts.detail,
                    ),
                },
                None => MeshKey {
                    settings: finer(key.settings, opts.detail),
                    ..key
                },
            };
            Item {
                id,
                key,
                name,
                color,
                solid,
            }
        })
        .collect()
}

/// Mesh settings for the file: no mesh lines, and finer for [`Detail::Fine`] and [`Detail::VeryFine`].
fn finer(settings: MeshSettings, detail: Detail) -> MeshSettings {
    let (depth, tol, cells) = match detail {
        Detail::AsShown => (0, 1.0, 1),
        Detail::Fine => (1, 0.25, 3),
        Detail::VeryFine => (2, 1.0 / 16.0, 6),
    };
    let surface = |mut s: nablab_mesh::SurfaceSettings| {
        s.max_depth += depth;
        s.tol *= tol;
        s.max_cells *= cells;
        s.line_spacing = [0.0; 2];
        s
    };
    let implicit = |mut s: ImplicitSettings| {
        s.max_depth += depth;
        s.max_cells *= cells;
        s.line_spacing = [0.0; 3];
        s
    };
    match settings {
        MeshSettings::Surface(s) => MeshSettings::Surface(surface(s)),
        MeshSettings::Implicit(s) => MeshSettings::Implicit(implicit(s)),
        MeshSettings::Region(mut r) => {
            r.surface = surface(r.surface);
            r.implicit = implicit(r.implicit);
            r.line_spacing = [0.0; 3];
            r.cap.depth += depth;
            MeshSettings::Region(r)
        }
        other => other,
    }
}

/// The parts of the model from the items' meshes: cut to the box, in millimetres, standing on z = 0.
pub fn parts(items: &[Item], meshes: &[&SurfaceMesh], doc: &Document, opts: &Options) -> Vec<Part> {
    let ranges = doc.view_box.as_array();
    let size = if opts.fit {
        Size::Fit {
            longest_mm: opts.longest_mm,
            box_scale: doc.view_box.box_scale(),
        }
    } else {
        Size::Unit {
            mm_per_unit: opts.mm_per_unit,
        }
    };
    let thickness = opts.thicken.then_some(opts.thickness_mm);
    let mut parts: Vec<Part> = items
        .iter()
        .zip(meshes)
        .filter_map(|(item, mesh)| {
            let tris = model::world_triangles(mesh);
            let tris = if item.solid {
                tris
            } else {
                model::clip_to_box(&tris, ranges)
            };
            let tris: Vec<_> = tris
                .into_iter()
                .map(|t| t.map(|p| size.map(ranges, p)))
                .collect();
            let part = Part::new(&item.name, item.color, &tris, thickness);
            (part.triangle_count() > 0).then_some(part)
        })
        .collect();
    model::place_on_bed(&mut parts);
    parts
}

/// The files of the model named `stem`.
pub fn files(parts: &[Part], format: Format, stem: &str) -> Vec<ExportFile> {
    match format {
        Format::Stl => vec![ExportFile {
            ext: "stl",
            bytes: model::stl(parts),
            mime: "model/stl",
        }],
        Format::Obj => {
            let (obj, mtl) = model::obj(parts, &format!("{stem}.mtl"));
            vec![
                ExportFile {
                    ext: "obj",
                    bytes: obj.into_bytes(),
                    mime: "model/obj",
                },
                ExportFile {
                    ext: "mtl",
                    bytes: mtl.into_bytes(),
                    mime: "model/mtl",
                },
            ]
        }
        Format::Glb => vec![ExportFile {
            ext: "glb",
            bytes: model::glb(parts),
            mime: "model/gltf-binary",
        }],
    }
}

/// Meshes and builds the model right away (tests; the app meshes in the background).
#[cfg(not(target_arch = "wasm32"))]
pub fn build_now(doc: &mut Document, opts: &Options) -> Vec<Part> {
    let items = items(doc, opts);
    let mut jobs = MeshJobs::default();
    let wanted: Vec<(u64, MeshKey)> = items.iter().map(|i| (i.id, i.key.clone())).collect();
    let noop = || {};
    jobs.update(&wanted, &noop);
    jobs.wait_all(&noop);
    let meshes: Vec<&SurfaceMesh> = items
        .iter()
        .filter_map(|i| jobs.ready(i.id).map(|r| r.mesh.as_ref()))
        .collect();
    parts(&items, &meshes, doc, opts)
}

/// Where finished files go instead of a save dialog or download (tests): name and contents.
pub type ModelSink = Box<dyn FnMut(&str, &[u8])>;

/// The export dialog and the meshing in progress.
#[derive(Default)]
pub struct ModelExport {
    pub open: bool,
    pub options: Options,
    running: Option<(Vec<Item>, MeshJobs)>,
    pub sink: Option<ModelSink>,
}

impl ModelExport {
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// The dialog; meshes in the background once asked and saves the file when done.
    pub fn show(&mut self, ctx: &egui::Context, doc: &mut Document, files_io: &mut FileIo) {
        if let Some((items, jobs)) = &mut self.running {
            let repaint = {
                let ctx = ctx.clone();
                move || ctx.request_repaint()
            };
            let wanted: Vec<(u64, MeshKey)> = items.iter().map(|i| (i.id, i.key.clone())).collect();
            jobs.update(&wanted, &repaint);
            let done = items
                .iter()
                .all(|i| jobs.ready(i.id).is_some_and(|r| r.key == i.key));
            if done {
                let meshes: Vec<&SurfaceMesh> = items
                    .iter()
                    .filter_map(|i| jobs.ready(i.id).map(|r| r.mesh.as_ref()))
                    .collect();
                let parts = parts(items, &meshes, doc, &self.options);
                let format = self.options.format;
                if parts.is_empty() {
                    files_io.message = Some(("there is no visible surface to export".into(), true));
                } else if let Some(sink) = &mut self.sink {
                    for f in files(&parts, format, "nablab-model") {
                        sink(&format!("nablab-model.{}", f.ext), &f.bytes);
                    }
                } else {
                    files_io.save_export(format.kind(), "nablab-model", format.ext(), |stem| {
                        files(&parts, format, stem)
                    });
                }
                self.running = None;
                self.open = false;
            } else {
                ctx.request_repaint();
            }
        }
        if !self.open {
            return;
        }
        let mut open = true;
        let mut start = false;
        let mut cancel = false;
        egui::Window::new("Export 3D model")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let o = &mut self.options;
                ui.add_enabled_ui(self.running.is_none(), |ui| {
                    ui.label("Every visible surface, cut to the box as shown.");
                    ui.add_space(4.0);
                    egui::Grid::new("model_export").num_columns(2).show(ui, |ui| {
                        ui.label("Format");
                        ui.vertical(|ui| {
                            ui.radio_value(&mut o.format, Format::Stl, "STL: for 3D printing");
                            ui.radio_value(&mut o.format, Format::Obj, "OBJ: Blender etc., with colours (+ .mtl)");
                            ui.radio_value(&mut o.format, Format::Glb, "glTF (.glb): one file with colours");
                        });
                        ui.end_row();
                        ui.label("Detail");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut o.detail, Detail::AsShown, "As shown");
                            ui.radio_value(&mut o.detail, Detail::Fine, "Fine");
                            ui.radio_value(&mut o.detail, Detail::VeryFine, "Very fine");
                        });
                        ui.end_row();
                        ui.label("Size");
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut o.fit, true, "Longest side");
                                ui.add_enabled(
                                    o.fit,
                                    egui::DragValue::new(&mut o.longest_mm)
                                        .range(1.0..=2000.0)
                                        .suffix(" mm"),
                                );
                            });
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut o.fit, false, "1 unit =");
                                ui.add_enabled(
                                    !o.fit,
                                    egui::DragValue::new(&mut o.mm_per_unit)
                                        .range(0.01..=1000.0)
                                        .speed(0.1)
                                        .suffix(" mm"),
                                );
                            });
                        });
                        ui.end_row();
                        ui.label("Printing");
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut o.thicken, "Give sheets a thickness");
                                ui.add_enabled(
                                    o.thicken,
                                    egui::DragValue::new(&mut o.thickness_mm)
                                        .range(0.5..=5.0)
                                        .speed(0.05)
                                        .suffix(" mm"),
                                );
                            });
                            ui.checkbox(&mut o.close, "Close cut surfaces into solids")
                                .on_hover_text(
                                    "Fills the holes where the box cuts a surface: a cut sphere becomes a solid, a \
                                     graph z = f(x, y) the solid under it down to the box's floor.",
                                );
                        });
                        ui.end_row();
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if let Some((items, _)) = &self.running {
                        ui.spinner();
                        ui.label(format!(
                            "Meshing {} surface{}…",
                            items.len(),
                            if items.len() == 1 { "" } else { "s" }
                        ));
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    } else if ui.button("Export").clicked() {
                        start = true;
                    }
                });
            });
        if start {
            let items = items(doc, &self.options);
            if items.is_empty() {
                files_io.message = Some(("there is no visible surface to export".into(), true));
                self.open = false;
            } else {
                self.running = Some((items, MeshJobs::default()));
                ctx.request_repaint();
            }
        }
        // Cancel stops the meshing and keeps the dialog; closing it stops both.
        if cancel || !open {
            self.running = None;
        }
        if !open {
            self.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    // REQ: UI-10, D-102, D-103
    use super::*;
    use crate::state::Document;

    fn doc(rows: &[&str]) -> Document {
        let mut d = Document::default();
        d.rows.clear();
        for r in rows {
            d.push_row(r);
        }
        d.sync_env();
        d
    }

    #[test]
    fn surfaces_are_exported_and_curves_left_out() {
        let mut d = doc(&["z = x^2 - y^2", "(cos t, sin t, t)", "x^2 + y^2 + z^2 = 4"]);
        let parts = build_now(&mut d, &Options::default());
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].name, "z = x^2 - y^2");
        assert!(!parts[0].closed, "a saddle is a sheet");
        assert!(parts[1].closed, "a sphere inside the box is a solid");
    }

    #[test]
    fn the_model_fits_its_size_and_stands_on_the_bed() {
        let mut d = doc(&["z = x^2 - y^2"]);
        let parts = build_now(&mut d, &Options::default());
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in parts.iter().flat_map(|p| &p.positions) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let longest = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
        assert!((longest - 100.0).abs() < 1e-6, "{longest}");
        assert!(lo[2].abs() < 1e-9);
    }

    #[test]
    fn printing_options_make_every_part_a_solid() {
        let mut d = doc(&["z = x^2 - y^2", "x^2 + y^2 + z^2 = 64"]);
        let opts = Options {
            thicken: true,
            ..Options::default()
        };
        assert!(build_now(&mut d, &opts).iter().all(|p| p.closed));
        let opts = Options {
            close: true,
            detail: Detail::AsShown,
            ..Options::default()
        };
        let parts = build_now(&mut d, &opts);
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().all(|p| p.closed && p.volume() > 0.0));
    }

    #[test]
    fn each_format_gives_its_files() {
        let mut d = doc(&["x^2 + y^2 + z^2 = 4"]);
        let parts = build_now(
            &mut d,
            &Options {
                detail: Detail::AsShown,
                ..Options::default()
            },
        );
        let names = |f: Format| {
            files(&parts, f, "bowl")
                .iter()
                .map(|f| f.ext)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(Format::Stl), ["stl"]);
        assert_eq!(names(Format::Obj), ["obj", "mtl"]);
        assert_eq!(names(Format::Glb), ["glb"]);
        let obj = &files(&parts, Format::Obj, "bowl")[0].bytes;
        assert!(String::from_utf8_lossy(obj).contains("mtllib bowl.mtl"));
    }

    #[test]
    fn sample_files() {
        // To look at real files: NABLAB_TEST_OUT=<dir> cargo test -p nablab --lib sample_files
        let Ok(dir) = std::env::var("NABLAB_TEST_OUT") else {
            return;
        };
        let mut d = doc(&["z = x^2/5 - y^2/5", "x^2 + y^2 + z^2 = 30"]);
        let cases = [
            ("surfaces", Options::default()),
            (
                "printable",
                Options {
                    thicken: true,
                    close: true,
                    ..Options::default()
                },
            ),
        ];
        for (name, opts) in cases {
            let parts = build_now(&mut d, &opts);
            for format in [Format::Stl, Format::Obj, Format::Glb] {
                for f in files(&parts, format, name) {
                    std::fs::write(format!("{dir}/{name}.{}", f.ext), &f.bytes).unwrap();
                }
            }
        }
    }
}
