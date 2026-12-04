//! Top-level application state and layout: expression list on the left, 3D view in the centre.

use eframe::egui::{self, Align2, Vec2};

use crate::inspect::{Inspector, world_ray};
use crate::jobs::MeshJobs;
use crate::mathview::install_fonts;
use crate::scene;
use crate::state::Document;
use crate::ui::expr_list::{self, ListState};
use crate::ui::inspector;
use crate::ui::settings::{self, SettingsState};
use crate::views::{View3d, viewport3d};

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
    /// What the 3D view did last frame (for tests and, later, re-meshing).
    pub last_interaction: viewport3d::Interaction,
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
            last_interaction: viewport3d::Interaction::default(),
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
                ui.horizontal(|ui| {
                    ui.heading(crate::APP_NAME);
                    ui.weak(format!("v{}", nablab_math::VERSION));
                });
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
