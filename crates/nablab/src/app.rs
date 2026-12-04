//! Top-level application state and layout: expression list on the left, 3D view in the centre.

use eframe::egui::{self, Align2, Vec2};

use crate::file;
use crate::inspect::{Inspector, world_ray};
use crate::jobs::MeshJobs;
use crate::mathview::install_fonts;
use crate::scene;
use crate::slicing::Slicer;
use crate::state::Document;
use crate::ui::expr_list::{self, ListState};
use crate::ui::file_menu::{self, FileIo, Request};
use crate::ui::inspector;
use crate::ui::settings::{self, SettingsState};
use crate::views::{View2d, View3d, view2d, viewport3d};

/// Root application state.
pub struct NablabApp {
    pub doc: Document,
    pub list: ListState,
    pub view: View3d,
    pub settings: SettingsState,
    /// Meshing jobs, one per drawable row.
    pub jobs: MeshJobs,
    /// Picking, point/line results and markers (M6).
    pub inspector: Inspector,
    /// Slice rows' results and 3D overlays (M7).
    pub slicer: Slicer,
    /// Pan/zoom of each slice row's 2D view.
    pub views2d: std::collections::HashMap<u64, View2d>,
    /// What the 3D view did last frame (for tests and, later, re-meshing).
    pub last_interaction: viewport3d::Interaction,
    /// Open/save state (M9).
    pub files: FileIo,
    fonts_installed: bool,
}

impl Default for NablabApp {
    fn default() -> Self {
        let doc = Document::default();
        let mut list = ListState::default();
        list.edit(doc.rows[0].id);
        Self {
            doc,
            list,
            view: View3d::new(0),
            settings: SettingsState::default(),
            jobs: MeshJobs::default(),
            inspector: Inspector::default(),
            slicer: Slicer::default(),
            views2d: std::collections::HashMap::new(),
            last_interaction: viewport3d::Interaction::default(),
            files: FileIo::default(),
            fonts_installed: false,
        }
    }
}

impl NablabApp {
    /// Called once by eframe when the window/canvas is created.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        if let Some(rs) = &cc.wgpu_render_state {
            crate::render::install(rs);
        } else {
            log::warn!("no wgpu render state: 3D views will be blank");
        }
        Self {
            fonts_installed: true,
            ..Self::default()
        }
    }

    /// Draws the whole UI. Separate from [`eframe::App::ui`] so tests can drive it without a `Frame`.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if !self.fonts_installed {
            install_fonts(ui.ctx());
            self.fonts_installed = true;
        }

        egui::Panel::left("expressions")
            .resizable(true)
            .default_size(340.0)
            .min_size(220.0)
            .show(ui, |ui| {
                let mut request = None;
                ui.horizontal(|ui| {
                    ui.heading(crate::APP_NAME);
                    ui.weak(format!("v{}", nablab_math::VERSION));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        request = file_menu::menu(ui);
                    });
                });
                self.file_request(ui.ctx(), request);
                self.file_message(ui);
                ui.add_space(4.0);
                expr_list::show(
                    ui,
                    &mut self.doc,
                    &mut self.list,
                    &self.jobs,
                    &self.inspector.notes,
                );
            });

        let mut objects = scene::objects(&mut self.doc, &self.jobs);
        objects.extend(self.inspector.markers(&self.doc));
        objects.extend(self.slicer.objects(&self.doc));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(ui.visuals().extreme_bg_color))
            .show(ui, |ui| {
                let rect = ui.max_rect();
                self.last_interaction = viewport3d::show(
                    ui,
                    rect,
                    &mut self.view,
                    &mut self.doc.view_box,
                    self.doc.display,
                    objects,
                );
                self.inspect(ui, rect);
                self.slice_windows(ui, rect);

                // Overlay buttons, top-right of the view.
                let size = Vec2::new(30.0, 30.0);
                let settings_rect =
                    Align2::RIGHT_TOP.align_size_within_rect(size, rect.shrink(8.0));
                let home_rect = settings_rect.translate(Vec2::new(-size.x - 6.0, 0.0));
                let gear = ui
                    .put(
                        settings_rect,
                        egui::Button::new("⚙").selected(self.settings.open),
                    )
                    .on_hover_text("Graph settings");
                if gear.clicked() {
                    self.settings.open = !self.settings.open;
                }
                let home = ui
                    .put(home_rect, egui::Button::new("⌂"))
                    .on_hover_text("Reset view (ranges and camera)");
                if home.clicked() {
                    settings::reset_view(&mut self.doc.view_box, &mut self.view);
                }
            });

        settings::window(ui.ctx(), &mut self.settings, &mut self.doc, &mut self.view);

        // After all edits of this frame (typing, zooming): start/refresh meshing jobs.
        let wanted = scene::wanted(&mut self.doc);
        let ctx = ui.ctx().clone();
        self.jobs.update(&wanted, &move || ctx.request_repaint());
        self.inspector.update(&mut self.doc, &self.jobs);
        self.slicer.update(&mut self.doc, &self.jobs);
    }

    /// The graph as saved JSON.
    pub fn to_json(&self) -> String {
        file::to_json(&self.doc, &self.view.camera)
    }

    /// Replaces the graph with a saved one; on error nothing changes.
    pub fn load_json(&mut self, text: &str) -> Result<(), file::LoadError> {
        let (doc, camera) = file::from_json(text)?;
        self.doc = doc;
        self.view.camera = camera;
        self.list = ListState::default();
        // Old meshes, picks and slices belong to the old rows (ids are reused).
        self.jobs = MeshJobs::default();
        self.inspector = Inspector::default();
        self.slicer = Slicer::default();
        self.views2d.clear();
        Ok(())
    }

    fn file_request(&mut self, ctx: &egui::Context, request: Option<Request>) {
        match request {
            Some(Request::Open) => self.files.open(ctx),
            Some(Request::Save) => self.files.save(&self.to_json(), false),
            Some(Request::SaveAs) => self.files.save(&self.to_json(), true),
            None => {}
        }
        self.files.take_dropped(ctx);
        if let Some(opened) = self.files.take_opened() {
            self.files.message = Some(
                match opened.map(|(name, text)| (self.load_json(&text), name)) {
                    Ok((Ok(()), name)) => {
                        self.files.name = Some(name.clone());
                        (format!("Opened {name}"), false)
                    }
                    Ok((Err(e), name)) => (format!("could not open {name}: {e}"), true),
                    Err(e) => (e, true),
                },
            );
        }
    }

    /// The last open/save result, under the header (× dismisses it).
    fn file_message(&mut self, ui: &mut egui::Ui) {
        let Some((text, error)) = &self.files.message else {
            return;
        };
        let mut close = false;
        ui.horizontal(|ui| {
            let text = if *error {
                egui::RichText::new(format!("⚠ {text}")).color(ui.visuals().error_fg_color)
            } else {
                egui::RichText::new(text).weak()
            };
            ui.add(egui::Label::new(text).wrap());
            close = ui.small_button("×").on_hover_text("Dismiss").clicked();
        });
        if close {
            self.files.message = None;
        }
    }

    /// One floating window with a 2D view per visible slice row. (Interim placement until the docking layout,
    /// D-04, is decided.)
    fn slice_windows(&mut self, ui: &mut egui::Ui, view_rect: egui::Rect) {
        let mut live = Vec::new();
        let mut k = 0.0;
        for (i, r) in self.doc.rows.iter().enumerate() {
            if !r.visible {
                continue;
            }
            let Some(slice) = self.slicer.view(r.id) else {
                continue;
            };
            live.push(r.id);
            let text = r.text.trim();
            let plane = text.strip_prefix("slice").unwrap_or(text).trim();
            let view = self.views2d.entry(r.id).or_default();
            egui::Window::new(format!("Slice {}: {plane}", i + 1))
                .id(egui::Id::unique(("slice_window", r.id)))
                .default_size([360.0, 340.0])
                .default_pos(view_rect.right_top() + Vec2::new(-380.0, 50.0 + k))
                .resizable(true)
                .show(ui.ctx(), |ui| {
                    view2d::show(ui, view, &slice);
                });
            k += 30.0;
        }
        self.views2d.retain(|id, _| live.contains(id));
    }

    /// Picking (click pins a surface point, hover shows a readout) and the inspector card.
    fn inspect(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let act = self.last_interaction;
        let frame = self.view.camera.frame(
            self.doc.view_box.box_radius(),
            [rect.width(), rect.height()],
        );
        let view_box = self.doc.view_box;
        let ray = |p: egui::Pos2| {
            let (o, d) = frame.ray(glam::DVec2::new(f64::from(p.x), f64::from(p.y)));
            world_ray(&view_box, o.to_array(), d.to_array())
        };
        if let Some(p) = act.click {
            let (o, d) = ray(p);
            self.inspector.pinned = self.inspector.pick(&mut self.doc, &self.jobs, o, d);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.inspector.pinned = None;
        }
        self.inspector.hover = act.hover.and_then(|p| {
            let (o, d) = ray(p);
            self.inspector.pick(&mut self.doc, &self.jobs, o, d)
        });
        if let (Some(at), Some(probe)) = (act.hover, &self.inspector.hover) {
            inspector::hover_tip(ui, rect, at, probe);
        }
        if let Some(probe) = &self.inspector.pinned
            && inspector::card(ui, rect, probe, &self.doc)
        {
            self.inspector.pinned = None;
        }
    }
}

impl eframe::App for NablabApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}
