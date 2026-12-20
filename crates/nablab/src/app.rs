//! Top-level application state and layout: expression list on the left; the views (3D views and 2D slice views) in
//! a docking area in the centre (D-04, D-37). With a single view the dock's tab bar is hidden.

use std::collections::HashMap;

use eframe::egui::{self, Align2, Rect, Vec2};
use eframe::egui_wgpu;
use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::{DockArea, Style, TabViewer};

use crate::export::{self, Exporter};
use crate::fields::Fields;
use crate::file;
use crate::inspect::{Inspector, world_ray};
use crate::intersections::{Intersections, Meet};
use crate::jobs::MeshJobs;
use crate::learn::{Graph, Label3d, Learn, PointTools, PointView, point_tools};
use crate::mathview::install_fonts;
use crate::render::SceneObject;
use crate::scene;
use crate::slicing::Slicer;
use crate::state::Document;
use crate::ui::expr_list::{self, ListState};
use crate::ui::file_menu::{self, FileIo, Request};
use crate::ui::help::{self, HelpAction, HelpState};
use crate::ui::inspector;
use crate::ui::settings::{self, SettingsState};
use crate::views::{Layout, Preset, Tab, View2d, View3d, view2d, viewport3d};

/// Root application state.
pub struct NablabApp {
    pub doc: Document,
    pub list: ListState,
    /// The main 3D view (always open; extra 3D views live in `layout`).
    pub view: View3d,
    pub settings: SettingsState,
    /// Meshing jobs, one per drawable row.
    pub jobs: MeshJobs,
    /// Picking, point/line results and markers (M6).
    pub inspector: Inspector,
    /// The view the pinned point was picked in (its card is shown there).
    pub pinned_view: Tab,
    /// Slice rows' results and 3D overlays (M7).
    pub slicer: Slicer,
    /// Where plots meet (D-71).
    pub intersections: Intersections,
    /// Row learning tools' results (M8, D-41).
    pub learn: Learn,
    /// Vector fields' arrows and flow lines (D-83).
    pub fields: Fields,
    /// Touch screens and phones (D-94): layout, keypad.
    pub touch: crate::mobile::Touch,
    /// Point tools shown at the pinned point (D-41).
    pub point_tools: PointTools,
    /// Docked views (M7, D-37).
    pub layout: Layout,
    /// What the 3D view that last saw input did that frame (for tests and, later, re-meshing).
    pub last_interaction: viewport3d::Interaction,
    /// Open/save state (M9).
    pub files: FileIo,
    /// PNG export of a view at a chosen size (D-39, D-48).
    pub exporter: Exporter,
    /// 3D model export (D-102).
    pub model_export: crate::model_export::ModelExport,
    /// Where finished PNG exports go instead of a save dialog / download (tests).
    pub png_sink: Option<export::PngSink>,
    /// The GPU (for exports); `None` in tests without one.
    render_state: Option<egui_wgpu::RenderState>,
    /// Whether the About window is open.
    pub about: bool,
    /// Guide and examples windows (D-52).
    pub help: HelpState,
    /// Where each view was drawn last frame (for exporting it).
    pub view_rects: HashMap<Tab, Rect>,
    /// The viewer's appearance preferences (D-56), remembered between sessions.
    pub prefs: settings::Prefs,
    /// The high-contrast setting the egui styles were last set for.
    applied_contrast: Option<bool>,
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
            pinned_view: Tab::View3d(0),
            slicer: Slicer::default(),
            intersections: Intersections::default(),
            learn: Learn::default(),
            fields: Fields::default(),
            touch: crate::mobile::Touch::default(),
            point_tools: PointTools::default(),
            layout: Layout::default(),
            last_interaction: viewport3d::Interaction::default(),
            files: FileIo::default(),
            exporter: Exporter::default(),
            model_export: crate::model_export::ModelExport::default(),
            png_sink: None,
            render_state: None,
            about: false,
            help: HelpState::default(),
            view_rects: HashMap::new(),
            prefs: settings::Prefs::default(),
            applied_contrast: None,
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
        let prefs: settings::Prefs = cc
            .storage
            .and_then(|s| eframe::get_value(s, settings::PREFS_KEY))
            .unwrap_or_default();
        if (0.5..=3.0).contains(&prefs.text_scale) {
            cc.egui_ctx.set_zoom_factor(prefs.text_scale);
        }
        #[allow(unused_mut)]
        let mut app = Self {
            fonts_installed: true,
            render_state: cc.wgpu_render_state.clone(),
            prefs,
            ..Self::default()
        };
        // Website links to examples: `?example=<id>` (D-53).
        #[cfg(target_arch = "wasm32")]
        if let Some(id) = crate::examples::from_address() {
            app.open_example(&id);
        }
        // Share links: the graph after `#g=` (D-102).
        if let Some(graph) = crate::share::from_address() {
            app.open_link(graph);
        }
        // Phones and tablets start in touch mode, so the phone keyboard is kept down from the first frame (D-97).
        app.touch.touch = crate::mobile::touch_screen();
        app
    }

    /// Moves playing sliders on (D-58); returns whether any is playing.
    fn animate_sliders(&mut self, ctx: &egui::Context) -> bool {
        let dt = f64::from(ctx.input(|i| i.stable_dt)).min(0.1);
        let mut any = false;
        for row in &mut self.doc.rows {
            if !row.slider.playing {
                continue;
            }
            match row.slider_value() {
                Some((name, v)) => {
                    let next = row.slider.advance(v, dt);
                    row.set_slider_value(&name, next);
                    any = true;
                }
                None => row.slider.playing = false,
            }
        }
        if any {
            ctx.request_repaint();
        }
        any
    }

    /// While the phone keyboard is in use, a bar above it that switches back to the math keypad (D-97).
    fn keyboard_bar(&mut self, ui: &mut egui::Ui) {
        let r = egui::Panel::bottom("keyboard_bar")
            .resizable(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // The same ⌄ as the keypad's hide key, in the same corner (D-101).
                    let hide = crate::ui::keypad::hide_button(ui);
                    crate::mobile::note("Hide keyboard", hide.rect);
                    if hide
                        .on_hover_text("Hide the keyboard (ends the edit)")
                        .clicked()
                    {
                        crate::ui::keypad::hide(ui.ctx(), &mut self.list);
                        ui.ctx().request_repaint();
                    }
                    ui.weak("Typing with the phone keyboard");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button =
                            egui::Button::new(egui::RichText::new("Math keypad").size(16.0))
                                .min_size(egui::vec2(0.0, 36.0));
                        let button = ui.add(button);
                        crate::mobile::note("Math keypad", button.rect);
                        if button
                            .on_hover_text(
                                "Type with Nablab's math keypad instead of the phone keyboard",
                            )
                            .clicked()
                        {
                            self.touch.input = crate::mobile::InputMode::Keypad;
                            ui.ctx().request_repaint();
                        }
                    });
                });
            });
        // Like the keypad: a press here doesn't end the edit.
        self.touch.keypad_rect = Some(r.response.rect);
    }

    /// The math keypad (D-94) at the bottom of `ui`.
    fn keypad_panel(&mut self, ui: &mut egui::Ui, key_height: f32) {
        let r = egui::Panel::bottom("keypad")
            .resizable(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                crate::ui::keypad::show(
                    ui,
                    &mut self.doc,
                    &mut self.list,
                    &mut self.touch,
                    key_height,
                );
                ui.add_space(2.0);
            });
        self.touch.keypad_rect = Some(r.response.rect);
    }

    /// The expression list with its header (app name, menus) and the toolbar.
    fn list_panel(&mut self, ui: &mut egui::Ui) {
        let mut request = None;
        let mut view_request = None;
        ui.horizontal(|ui| {
            ui.heading(crate::APP_NAME);
            ui.weak(format!("v{}", nablab_math::VERSION));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Phones and tablets: sharing a link at one tap (D-102).
                if self.touch.touch && file_menu::share_button(ui).clicked() {
                    request = Some(file_menu::Request::ShareLink);
                }
                let help = file_menu::help_menu(ui);
                view_request = view_menu(ui, self.layout.tabs().len());
                request = request.or(file_menu::menu(ui)).or(help);
            });
        });
        self.file_request(ui.ctx(), request);
        self.view_request(view_request);
        self.file_message(ui);
        ui.add_space(4.0);
        let mut notes = self.inspector.notes.clone();
        for (id, n) in self.learn.notes().chain(self.fields.notes()) {
            notes
                .entry(id)
                .and_modify(|e| {
                    e.push_str(" · ");
                    e.push_str(n);
                })
                .or_insert_with(|| n.to_owned());
        }
        expr_list::show(ui, &mut self.doc, &mut self.list, &self.jobs, &notes);
        // Edits and slider moves take effect this frame.
        self.doc.sync_env();
    }

    /// Draws the whole UI. Separate from [`eframe::App::ui`] so tests can drive it without a `Frame`.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if !self.fonts_installed {
            install_fonts(ui.ctx());
            self.fonts_installed = true;
        }
        self.prefs.apply(ui.ctx(), &mut self.applied_contrast);
        self.doc
            .apply_scheme(self.prefs.scheme, self.prefs.high_contrast);
        let animating = self.animate_sliders(ui.ctx());
        self.doc.sync_env();

        // Touch screens and phones (D-94, D-97).
        self.touch.vibrate = self.prefs.vibrate;
        self.touch.observe(ui.ctx());
        self.touch.sync_native_keyboard();
        // (As tall as the screen has been at this width: the phone keyboard mustn't turn the layout sideways.)
        let screen = self.touch.layout_screen(ui.max_rect());
        let form = crate::mobile::form_factor(screen);
        // (Also not on the frame a finger lifts: the click is still being handled against the old layout.)
        let down = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        // The keypad is for a row whose edit began, or whose field was tapped, by touch (D-97).
        let editing = self.list.editing;
        let field_tapped = editing.is_some_and(|id| {
            let press = ui.input(|i| {
                i.pointer
                    .primary_pressed()
                    .then(|| i.pointer.interact_pos())
                    .flatten()
            });
            // (Not `read_response`: that runs egui's click-elsewhere check before the keypad's press is exempted from
            // it, which ended the edit on a quick tap of a key that doesn't type, D-101.)
            press.is_some_and(|p| {
                self.list
                    .field_rect
                    .is_some_and(|(row, r)| row == id && r.contains(p))
            })
        });
        self.touch.arm(editing, field_tapped);
        let by_touch = self.touch.editing_by_touch(editing);
        let keypad = self.touch.keypad_visible(by_touch, down);
        let bar = self.touch.bar_visible(by_touch);
        // A press on the keypad must not take focus from the row being edited.
        let surrender = ui.ctx().options(|o| o.input_options.surrender_focus_on);
        let on_keypad = (keypad || bar)
            && self.touch.keypad_rect.is_some_and(|r| {
                ui.input(|i| i.pointer.interact_pos().or(i.pointer.latest_pos()))
                    .is_some_and(|p| r.contains(p))
            });
        if on_keypad {
            ui.ctx().options_mut(|o| {
                o.input_options.surrender_focus_on = egui::SurrenderFocusOn::Never;
            });
        }
        // Enter from the keypad, once the row's field has focus again.
        if let Some(id) = self.list.editing
            && !self.touch.pending.is_empty()
            && ui
                .ctx()
                .memory(|m| m.has_focus(expr_list::text_edit_id(id)))
        {
            let events = std::mem::take(&mut self.touch.pending);
            ui.ctx().input_mut(|i| i.events.extend(events));
        }
        self.touch.keypad_rect = None;
        self.list.keypad = keypad;
        let sideways = form == crate::mobile::FormFactor::PhoneLandscape;
        let key_height = crate::ui::keypad::key_height(screen.height(), sideways);
        // Across the bottom; on a phone turned sideways, under the expressions so the graph keeps its height.
        if keypad && !sideways {
            self.keypad_panel(ui, key_height);
        }
        if bar && !sideways {
            self.keyboard_bar(ui);
        }
        match form {
            crate::mobile::FormFactor::Wide => {
                egui::Panel::left("expressions")
                    .resizable(true)
                    .default_size(340.0)
                    .min_size(220.0)
                    .show(ui, |ui| self.list_panel(ui));
            }
            crate::mobile::FormFactor::PhoneLandscape => {
                egui::Panel::left("expressions_landscape")
                    .resizable(true)
                    .default_size(ui.max_rect().width() * 0.45)
                    .min_size(200.0)
                    .show(ui, |ui| {
                        if keypad {
                            self.keypad_panel(ui, key_height);
                        }
                        if bar {
                            self.keyboard_bar(ui);
                        }
                        self.list_panel(ui);
                    });
            }
            crate::mobile::FormFactor::PhonePortrait => {
                // Graph on top, expressions below, with a divider to move between them.
                let height = ui.available_rect_before_wrap().height();
                let list = (height * (1.0 - self.touch.split)).clamp(
                    (height * (1.0 - crate::mobile::SPLIT_RANGE.end())).min(height),
                    (height * (1.0 - crate::mobile::SPLIT_RANGE.start())).max(0.0),
                );
                egui::Panel::bottom("expressions_portrait")
                    .resizable(false)
                    .exact_size(list)
                    .show(ui, |ui| {
                        crate::mobile::divider(ui, &mut self.touch.split, height);
                        self.list_panel(ui);
                    });
            }
        }

        // Slice views follow the visible slice rows.
        let slices: Vec<u64> = self
            .doc
            .rows
            .iter_mut()
            .filter(|r| r.visible)
            .filter_map(|r| {
                matches!(r.analysis().plot(), Some(nablab_math::Plot::Slice { .. })).then_some(r.id)
            })
            .collect();
        // On a phone, slice views open as tabs next to the graph rather than squeezed beside it.
        self.layout
            .sync_slices(&slices, form != crate::mobile::FormFactor::Wide);

        let mut objects = scene::objects(&mut self.doc, &self.jobs);
        objects.extend(self.inspector.markers(&self.doc));
        objects.extend(self.slicer.objects(&self.doc));
        // Intersections (D-71, D-72): near-white on a dark theme, near-black on a light one.
        let meet_color = if ui.visuals().dark_mode {
            egui::Color32::from_gray(240)
        } else {
            egui::Color32::from_gray(20)
        };
        objects.extend(self.intersections.objects(&self.doc.view_box, meet_color));
        objects.extend(self.learn.objects(&self.doc));
        objects.extend(self.fields.objects().cloned());
        objects.extend(self.jobs.lines.objects().cloned());
        objects.extend(self.jobs.surfaces.objects().cloned());
        let point_view = self
            .inspector
            .pinned
            .clone()
            .map(|p| point_tools(&p, &self.point_tools, &mut self.doc));
        let mut labels = self.learn.labels(&self.doc);
        if let Some(v) = &point_view {
            objects.extend(v.objects.iter().cloned());
            labels.extend(v.labels.iter().cloned());
        }
        if self.point_tools.field_arrows
            && let Some(p) = &self.inspector.pinned
        {
            let (o, l) = self.fields.point_arrows(&self.doc, p.world);
            objects.extend(o);
            labels.extend(l);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.inspector.pinned = None;
        }
        self.inspector.hover = None;
        if let Some((name, png)) = self.exporter.take(ui.input(|i| i.time)) {
            match png {
                Ok(png) => match &mut self.png_sink {
                    Some(sink) => sink(&name, &png),
                    None => self.files.save_png(&name, &png),
                },
                Err(e) => self.files.message = Some((format!("could not export: {e}"), true)),
            }
        }
        if self.exporter.busy() {
            // Check on the read-back every few frames until the image arrives.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(30));
        }
        let mut export_tab = None;
        let export_job = self.exporter.take_job();

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(ui.visuals().extreme_bg_color))
            .show(ui, |ui| {
                let single = self.layout.tabs().len() == 1 && !self.layout.has_windows();
                let Layout {
                    dock,
                    views3d,
                    views2d,
                    active3d,
                    ..
                } = &mut self.layout;
                let mut viewer = Viewer {
                    doc: &mut self.doc,
                    main: &mut self.view,
                    views3d,
                    views2d,
                    objects: &objects,
                    inspector: &mut self.inspector,
                    pinned_view: &mut self.pinned_view,
                    jobs: &self.jobs,
                    slicer: &self.slicer,
                    intersections: &self.intersections,
                    settings: &mut self.settings,
                    active3d,
                    last_interaction: &mut self.last_interaction,
                    rects: &mut self.view_rects,
                    capture: false,
                    export_tab: &mut export_tab,
                    labels: &labels,
                    point_view: point_view.as_ref(),
                    point_tools: &mut self.point_tools,
                    fields: &self.fields,
                };
                if single {
                    // Just the main view, without a tab bar.
                    let mut tab = Tab::View3d(0);
                    viewer.ui(ui, &mut tab);
                } else {
                    DockArea::new(dock)
                        .id(egui::Id::unique("nablab_dock"))
                        .style(Style::from_egui(ui.style()))
                        .show_add_buttons(false)
                        .show_leaf_close_all_buttons(false)
                        .show_leaf_collapse_buttons(false)
                        .show_inside(ui, &mut viewer);
                }
                // A PNG export draws its view again, offscreen, at the chosen size (D-48).
                if let Some((job, name)) = export_job {
                    match &self.render_state {
                        Some(rs) => {
                            viewer.capture = true;
                            let mut tab = job.tab;
                            export::render(&mut self.exporter, ui.ctx(), rs, &job, name, |ui| {
                                viewer.ui(ui, &mut tab);
                            });
                        }
                        None => self.exporter.fail(name, "no GPU renderer"),
                    }
                }
            });
        self.layout.drop_closed_views();
        if let Some(tab) = export_tab {
            self.export(ui.ctx(), tab);
        }

        let active = self.layout.active3d;
        let view = match self.layout.views3d.get_mut(&active) {
            Some(v) => v,
            None => &mut self.view,
        };
        settings::window(
            ui.ctx(),
            &mut self.settings,
            &mut self.doc,
            view,
            &mut self.prefs,
        );
        crate::ui::about::window(ui.ctx(), &mut self.about);
        let empty = self.doc.rows.iter().all(|r| r.text.trim().is_empty());
        let actions = [
            help::guide_window(ui.ctx(), &mut self.help),
            help::examples_window(ui.ctx(), &mut self.help, empty),
        ];
        for a in actions.into_iter().flatten() {
            self.help_action(ui.ctx(), a);
        }
        self.model_export
            .show(ui.ctx(), &mut self.doc, &mut self.files);
        if let Some((tab, view, size)) = export::dialog(ui.ctx(), &mut self.exporter.dialog) {
            let name = self.export_name(tab);
            self.exporter.queue(tab, view, size, &name);
            ui.ctx().request_repaint();
        }

        // After all edits of this frame (typing, zooming): start/refresh meshing jobs.
        self.doc.sync_env();
        self.jobs.finish_outdated = animating || self.list.sliding;
        let wanted = scene::wanted(&mut self.doc);
        let ctx = ui.ctx().clone();
        self.jobs.surfaces.update(&mut self.doc);
        let mut integrals = scene::wanted_integrals(&mut self.doc);
        integrals.extend(self.jobs.surfaces.wanted());
        let repaint = {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        self.jobs.integrals.update(&integrals, &repaint);
        self.jobs.update(&wanted, &move || ctx.request_repaint());
        self.inspector.update(&mut self.doc, &self.jobs);
        self.slicer.update(&mut self.doc, &self.jobs);
        self.intersections
            .update(&mut self.doc, &self.jobs, &mut self.inspector);
        self.learn.update(&mut self.doc);
        self.fields.update(&mut self.doc);
        self.jobs.lines.update(&mut self.doc);

        // Touch screens (D-94, D-97). The phone keyboard is kept down by the text field's `inputmode`
        // (`Touch::sync_native_keyboard`), not by hiding the field's focus: physical keyboards keep working.
        ui.ctx()
            .options_mut(|o| o.input_options.surrender_focus_on = surrender);
        self.touch.sync_native_keyboard();
        self.touch.arm(self.list.editing, false);
        let by_touch_now = self.touch.editing_by_touch(self.list.editing);
        let keypad_now = self.touch.keypad_visible(by_touch_now, down);
        // Held back only because a finger just lifted: another frame brings it up, or it would wait for the next input
        // (a quick tap on the phone keyboard's Math keypad button left neither bar nor keypad up, D-101).
        let held_back = keypad_now != self.touch.keypad_visible(by_touch_now, false);
        if keypad_now != keypad || held_back || !self.touch.pending.is_empty() {
            ui.ctx().request_repaint();
        }
        self.touch.showing = keypad_now;
        crate::mobile::publish(
            ui.ctx(),
            &self.touch,
            self.list.editing,
            self.doc.rows.iter().map(|r| r.text.clone()).collect(),
        );
    }

    /// The graph as saved JSON (rows, ranges, main camera, layout).
    pub fn to_json(&self) -> String {
        let layout = self.layout.to_saved(|id| self.doc.index_of(id));
        file::to_json(&self.doc, &self.view.camera, layout.as_ref())
    }

    /// Replaces the graph with a saved one; on error nothing changes.
    pub fn load_json(&mut self, text: &str) -> Result<(), file::LoadError> {
        let (doc, camera, layout) = file::from_json(text)?;
        self.layout = match &layout {
            Some(saved) => Layout::from_saved(saved, |i| doc.rows.get(i).map(|r| r.id)),
            None => Layout::default(),
        };
        self.doc = doc;
        self.view.camera = camera;
        self.list = ListState::default();
        // Old meshes, picks and slices belong to the old rows (ids are reused).
        self.jobs = MeshJobs::default();
        self.inspector = Inspector::default();
        self.slicer = Slicer::default();
        self.learn = Learn::default();
        self.fields = Fields::default();
        Ok(())
    }

    /// A link to the graph as it is now: the phone's share sheet, or copied (D-102).
    pub fn share_link(&mut self, ctx: &egui::Context) {
        let url = crate::share::link(&crate::share::base(), &self.to_json());
        self.files.message = Some((crate::share::share(ctx, &url, self.touch.touch), false));
    }

    /// Opens a graph from a share link (D-102).
    pub fn open_link(&mut self, graph: Result<String, String>) {
        self.files.message = Some(match graph.map(|json| self.load_json(&json)) {
            Ok(Ok(())) => {
                self.files.name = None;
                ("Opened a shared graph".to_owned(), false)
            }
            Ok(Err(e)) => (format!("could not open the shared graph: {e}"), true),
            Err(e) => (format!("could not open the shared graph: {e}"), true),
        });
    }

    /// Does what the guide or the examples gallery asked for (D-52).
    fn help_action(&mut self, ctx: &egui::Context, action: HelpAction) {
        match action {
            HelpAction::Add(lines) => {
                self.list.editing = None;
                for line in &lines {
                    match self.doc.rows.last_mut() {
                        Some(r) if r.text.trim().is_empty() => line.clone_into(&mut r.text),
                        _ => {
                            self.doc.push_row(line);
                        }
                    }
                }
                let n = lines.len();
                self.files.message = Some((
                    format!("Added {n} expression{}", if n == 1 { "" } else { "s" }),
                    false,
                ));
            }
            HelpAction::Open(e) => {
                self.open_example(&e.id);
            }
            HelpAction::Url(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
        }
    }

    /// Replaces the graph with an example (D-52).
    pub fn open_example(&mut self, id: &str) {
        let Some(json) = crate::examples::graph(id) else {
            return;
        };
        let title = crate::examples::list()
            .into_iter()
            .find(|e| e.id == id)
            .map_or_else(|| id.to_owned(), |e| e.title);
        self.files.message = Some(match self.load_json(json) {
            Ok(()) => {
                self.files.name = None;
                (format!("Opened the example “{title}”"), false)
            }
            Err(e) => (format!("could not open the example: {e}"), true),
        });
    }

    /// Starts a PNG export of `tab`: opens the size dialog (D-48).
    pub fn export(&mut self, ctx: &egui::Context, tab: Tab) {
        if let Some(rect) = self.view_rects.get(&tab) {
            self.exporter.open(tab, rect.size(), ctx.pixels_per_point());
        }
    }

    /// The file name an exported view is saved as.
    fn export_name(&self, tab: Tab) -> String {
        match tab {
            Tab::View3d(0) => "nablab-3d.png".to_owned(),
            Tab::View3d(id) => format!("nablab-3d-{}.png", id + 1),
            Tab::Slice(id) => format!(
                "nablab-slice-{}.png",
                self.doc.index_of(id).map_or(0, |i| i + 1)
            ),
        }
    }

    fn view_request(&mut self, request: Option<ViewRequest>) {
        match request {
            Some(ViewRequest::New3d) => {
                let camera = self
                    .layout
                    .views3d
                    .get(&self.layout.active3d)
                    .map_or(self.view.camera, |v| v.camera);
                let id = self.layout.add_view3d(camera);
                self.layout.active3d = id;
            }
            Some(ViewRequest::Preset(p)) => self.layout.apply(p),
            None => {}
        }
    }

    fn file_request(&mut self, ctx: &egui::Context, request: Option<Request>) {
        match request {
            Some(Request::Open) => self.files.open(ctx),
            Some(Request::Save) => self.files.save(&self.to_json(), false),
            Some(Request::SaveAs) => self.files.save(&self.to_json(), true),
            Some(Request::ExportPng) => self.export(ctx, Tab::View3d(self.layout.active3d)),
            Some(Request::ExportModel) => self.model_export.open = true,
            Some(Request::ShareLink) => self.share_link(ctx),
            Some(Request::About) => self.about = true,
            Some(Request::Guide) => self.help.open_guide(None),
            Some(Request::Examples) => self.help.examples_open = true,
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
}

/// What the View menu asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewRequest {
    New3d,
    Preset(Preset),
}

/// The "View" menu: another 3D view, and layout presets (UI-7).
fn view_menu(ui: &mut egui::Ui, tabs: usize) -> Option<ViewRequest> {
    let mut request = None;
    ui.menu_button("View", |ui| {
        if ui.button("New 3D view").clicked() {
            request = Some(ViewRequest::New3d);
        }
        ui.separator();
        ui.label(egui::RichText::new("Arrange views").weak());
        for p in Preset::ALL {
            if ui
                .add_enabled(tabs > 1, egui::Button::new(p.label()))
                .clicked()
            {
                request = Some(ViewRequest::Preset(p));
            }
        }
    });
    request
}

/// How close to an intersection curve or point the pointer must be to hover or pick it, in points (D-72).
const MEET_REACH_PT: f64 = 8.0;

/// Draws the dock's tabs.
struct Viewer<'a> {
    doc: &'a mut Document,
    main: &'a mut View3d,
    views3d: &'a mut HashMap<u64, View3d>,
    views2d: &'a mut HashMap<u64, View2d>,
    objects: &'a [SceneObject],
    inspector: &'a mut Inspector,
    pinned_view: &'a mut Tab,
    jobs: &'a MeshJobs,
    slicer: &'a Slicer,
    intersections: &'a Intersections,
    settings: &'a mut SettingsState,
    active3d: &'a mut u64,
    last_interaction: &'a mut viewport3d::Interaction,
    rects: &'a mut HashMap<Tab, Rect>,
    /// Drawing a view for a PNG export: no buttons, hover tips or handles, and no changes to the views (D-48).
    capture: bool,
    export_tab: &'a mut Option<Tab>,
    labels: &'a [Label3d],
    point_view: Option<&'a PointView>,
    point_tools: &'a mut PointTools,
    fields: &'a Fields,
}

impl Viewer<'_> {
    /// Points in a 2D slice view (owner review, D-67): hovering near a slice curve shows the point's coordinates,
    /// a click pins it (like a click on a surface in 3D) and the card shows in this view; the pinned point is
    /// marked here when it lies in the plane.
    fn slice_points(
        &mut self,
        ui: &mut egui::Ui,
        id: u64,
        resp: &egui::Response,
        view: &View2d,
        slice: &crate::slicing::SliceView,
    ) {
        /// How close to a curve the pointer must be, in points.
        const REACH_PT: f64 = 10.0;
        let rect = resp.rect;
        let upp = view2d::units_per_point(view, rect);
        let reach = REACH_PT * upp;
        let probe_near = |s: &mut Self, pos: egui::Pos2| {
            let (row, q, dir) = slice.nearest(view2d::plane_at(view, rect, pos), reach)?;
            let at = slice.basis.from_plane(q);
            s.inspector
                .pick_near(s.doc, s.jobs, row, at, slice.across(dir), 2.0 * reach)
        };
        let painter = ui.painter_at(rect);
        if !self.capture {
            if resp.clicked()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.inspector.pinned = probe_near(self, pos);
                *self.pinned_view = Tab::Slice(id);
            }
            if resp.hovered()
                && !resp.dragged()
                && let Some(pos) = resp.hover_pos()
                && let Some(p) = probe_near(self, pos)
            {
                let at = view2d::screen_at(view, rect, slice.basis.to_plane(p.world));
                painter.circle_stroke(at, 5.0, egui::Stroke::new(1.5, ui.visuals().text_color()));
                inspector::hover_tip(ui, rect, (pos - rect.min).to_pos2(), &p);
            }
        }
        if let Some(p) = &self.inspector.pinned {
            let scale = self.doc.view_box.box_radius().max(1e-300);
            if slice.plane.distance(p.world).abs() <= 1e-6 * scale {
                let at = view2d::screen_at(view, rect, slice.basis.to_plane(p.world));
                inspector::pinned_marker(&painter, at);
            }
        }
        if *self.pinned_view == Tab::Slice(id) {
            self.pinned_card(ui, rect);
        }
    }

    /// The visible vector fields' in-plane arrows in a slice view (D-84), coloured like the 3D arrows.
    fn slice_fields(
        &self,
        ui: &egui::Ui,
        resp: &egui::Response,
        view: &View2d,
        slice: &crate::slicing::SliceView,
    ) {
        let Some(footprint) = slice.rect else {
            return;
        };
        let rect = resp.rect;
        let painter = ui.painter_at(rect);
        for (from, v, color) in self.fields.plane_arrows(self.doc, &slice.plane, footprint) {
            let a = view2d::screen_at(view, rect, from);
            let b = view2d::screen_at(view, rect, [from[0] + v[0], from[1] + v[1]]);
            let d = b - a;
            let len = d.length();
            if len < 1.0 {
                continue;
            }
            let dir = d / len;
            let head = (0.35 * len).min(9.0);
            let side = Vec2::new(-dir.y, dir.x) * head * 0.45;
            let base = b - dir * head;
            painter.line_segment([a, base], egui::Stroke::new(1.6, color));
            painter.add(egui::Shape::convex_polygon(
                vec![b, base + side, base - side],
                color,
                egui::Stroke::NONE,
            ));
        }
    }

    /// The pinned point's card (D-41), with the vector fields' values there and their flow-line buttons (D-84).
    fn pinned_card(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Some(probe) = self.inspector.pinned.clone() else {
            return;
        };
        let readouts = self.fields.readouts(self.doc, probe.world);
        let out = inspector::card(
            ui,
            rect,
            &probe,
            self.doc,
            self.point_tools,
            self.point_view,
            &readouts,
        );
        if out.closed {
            self.inspector.pinned = None;
        }
        if let Some(row) = out.flow
            && let Some(r) = self.doc.row_mut(row)
        {
            let flows = &mut r.field.flows;
            if flows.len() >= crate::fields::MAX_FLOWS {
                flows.remove(0);
            }
            flows.push(probe.world);
        }
    }

    fn view3d(&mut self, ui: &mut egui::Ui, id: u64) {
        let rect = ui.max_rect();
        let capture = self.capture;
        if !capture {
            self.rects.insert(Tab::View3d(id), rect);
        }
        let view = match self.views3d.get_mut(&id) {
            Some(v) if id != 0 => v,
            _ => &mut *self.main,
        };
        // An export draws a copy of the view into its own offscreen target.
        let mut copy;
        let view = if capture {
            copy = View3d {
                id: crate::render::EXPORT_VIEW_ID,
                ..view.clone()
            };
            &mut copy
        } else {
            view
        };
        let act = viewport3d::show(
            ui,
            rect,
            view,
            &mut self.doc.view_box,
            self.doc.display,
            self.objects.to_vec(),
        );
        let touched = act != viewport3d::Interaction::default()
            && (act.orbited
                || act.panned
                || act.zoomed_ranges
                || act.dollied
                || act.reset
                || act.snapped.is_some()
                || act.click.is_some());
        if touched && !capture {
            *self.active3d = id;
        }
        if (id == 0 || touched) && !capture {
            *self.last_interaction = act;
        }

        // Picking: a click pins a surface point, hovering shows a readout (M6).
        let camera = view.camera;
        let frame = camera.frame(
            self.doc.view_box.box_radius(),
            [rect.width(), rect.height()],
        );
        let view_box = self.doc.view_box;
        let ray = |p: egui::Pos2| {
            let (o, d) = frame.ray(glam::DVec2::new(f64::from(p.x), f64::from(p.y)));
            world_ray(&view_box, o.to_array(), d.to_array())
        };
        // Intersections take precedence within a few points of the pointer, where no surface hides them (D-71).
        let (meets, jobs) = (self.intersections, self.jobs);
        let meet_at = |insp: &mut Inspector,
                       doc: &mut Document,
                       at: egui::Pos2|
         -> Option<(std::sync::Arc<Meet>, [f64; 3])> {
            let project = |w: [f64; 3]| {
                frame
                    .project(glam::DVec3::from_array(view_box.to_box(w)))
                    .map(|(p, _)| [p.x, p.y])
            };
            let (meet, w) = meets.nearest_on_screen(
                project,
                [f64::from(at.x), f64::from(at.y)],
                MEET_REACH_PT,
            )?;
            let (o, d) = ray(at);
            let along = |p: [f64; 3]| {
                (0..3).map(|k| (p[k] - o[k]) * d[k]).sum::<f64>()
                    / (0..3).map(|k| d[k] * d[k]).sum::<f64>()
            };
            let len = (0..3).map(|k| d[k] * d[k]).sum::<f64>().sqrt();
            let slack = 0.01
                * view_box
                    .ranges
                    .iter()
                    .map(|r| r.width())
                    .fold(0.0, f64::max)
                / len;
            if let Some(front) = insp.pick(doc, jobs, o, d)
                && along(front.world) < along(w) - slack
            {
                return None;
            }
            Some((meet, w))
        };
        if let Some(p) = act.click {
            self.inspector.pinned = match meet_at(self.inspector, self.doc, p) {
                // A point on an intersection is pinned on one of its surfaces and remembers the other row.
                Some((meet, w)) => {
                    let [a, b] = meet.rows;
                    let on = |insp: &mut Inspector, doc: &mut Document, row: u64, other: u64| {
                        insp.probe_at(doc, jobs, row, w)
                            .map(|q| crate::inspect::Probe {
                                meets: Some(other),
                                ..q
                            })
                    };
                    on(self.inspector, self.doc, a, b)
                        .or_else(|| on(self.inspector, self.doc, b, a))
                }
                None => {
                    let (o, d) = ray(p);
                    self.inspector.pick(self.doc, self.jobs, o, d)
                }
            };
            *self.pinned_view = Tab::View3d(id);
        }
        if let Some(at) = act.hover.filter(|_| !capture) {
            if let Some((_, w)) = meet_at(self.inspector, self.doc, at) {
                if let Some(s) = frame.project(glam::DVec3::from_array(view_box.to_box(w))) {
                    let c = rect.min + Vec2::new(s.0.x as f32, s.0.y as f32);
                    ui.painter_at(rect).circle_stroke(
                        c,
                        6.0,
                        egui::Stroke::new(1.5, ui.visuals().text_color()),
                    );
                }
                inspector::hover_text(ui, rect, at, &crate::inspect::short3(w));
            } else {
                let (o, d) = ray(at);
                self.inspector.hover = self.inspector.pick(self.doc, self.jobs, o, d);
                if let Some(probe) = &self.inspector.hover {
                    inspector::hover_tip(ui, rect, at, probe);
                }
            }
        }
        // Labels of critical points etc.
        let painter = ui.painter_at(rect);
        if let Some(p) = &self.inspector.pinned
            && let Some(s) = frame.project(glam::DVec3::from_array(view_box.to_box(p.world)))
        {
            inspector::pinned_marker(&painter, rect.min + Vec2::new(s.0.x as f32, s.0.y as f32));
        }
        let to_screen = |w: [f64; 3]| {
            let b = view_box.to_box(w);
            frame
                .project(glam::DVec3::from_array(b))
                .map(|(s, _)| rect.min + Vec2::new(s.x as f32, s.y as f32))
        };
        for l in self.labels {
            if let Some(s) = to_screen(l.world).filter(|s| rect.contains(*s)) {
                painter.text(
                    s + Vec2::new(7.0, -5.0),
                    Align2::LEFT_BOTTOM,
                    &l.text,
                    egui::FontId::proportional(12.0),
                    l.color,
                );
            }
        }

        // Directional derivative: drag the arrow's tip to turn it (D-41).
        if *self.pinned_view == Tab::View3d(id)
            && !capture
            && self.point_tools.directional
            && let Some(handle) = self.point_view.and_then(|v| v.handle)
            && let Some(probe) = &self.inspector.pinned
            && let Some(at) = to_screen(handle)
        {
            let r = Rect::from_center_size(at, Vec2::splat(24.0));
            let resp = ui
                .interact(
                    r,
                    ui.scope_id().with(("direction_handle", id)),
                    egui::Sense::drag(),
                )
                .on_hover_cursor(egui::CursorIcon::Grab);
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Slider, true, "direction handle")
            });
            painter.circle_stroke(
                at,
                if resp.hovered() || resp.dragged() {
                    8.0
                } else {
                    6.0
                },
                egui::Stroke::new(2.0, egui::Color32::from_rgb(0xe0, 0x7b, 0x10)),
            );
            if resp.dragged()
                && let Some(pos) = resp.interact_pointer_pos()
                && let Some(graph) = self
                    .doc
                    .row_mut(probe.row)
                    .and_then(|r| r.analysis().plot().and_then(Graph::of))
            {
                let local = pos - rect.min;
                let (o, d) = ray(egui::pos2(local.x, local.y));
                let dep = graph.dep as usize;
                if d[dep].abs() > 1e-12 {
                    let t = (probe.world[dep] - o[dep]) / d[dep];
                    let hit = [0, 1, 2].map(|k| o[k] + t * d[k]);
                    let (ia, ib) = (graph.ab[0] as usize, graph.ab[1] as usize);
                    let v = [hit[ia] - probe.world[ia], hit[ib] - probe.world[ib]];
                    if v[0] != 0.0 || v[1] != 0.0 {
                        self.point_tools.angle = v[1].atan2(v[0]);
                    }
                }
            }
        }

        let mut keys: Vec<crate::fields::Key> = self
            .fields
            .legends(self.doc)
            .into_iter()
            .map(|(name, l)| {
                (
                    format!("|{name}|"),
                    l,
                    crate::fields::ramp as fn(f64) -> egui::Color32,
                )
            })
            .collect();
        keys.extend(
            self.jobs
                .lines
                .keys(self.doc)
                .into_iter()
                .map(|(label, l)| {
                    (
                        label,
                        l,
                        crate::line_integrals::diverging as fn(f64) -> egui::Color32,
                    )
                }),
        );
        keys.extend(
            self.jobs
                .surfaces
                .keys(self.doc)
                .into_iter()
                .map(|(label, l)| {
                    (
                        label,
                        l,
                        crate::line_integrals::diverging as fn(f64) -> egui::Color32,
                    )
                }),
        );
        field_legends(ui, rect, &keys);

        if !capture {
            overlay_buttons(ui, rect, self.settings, &mut self.doc.view_box, view);
        }
        if *self.pinned_view == Tab::View3d(id) {
            self.pinned_card(ui, rect);
        }
    }
}

/// Colour keys in a 3D view's bottom-right corner: vector fields' |F| (D-83) and line integrals' F·T or f (D-87).
fn field_legends(ui: &egui::Ui, rect: Rect, legends: &[crate::fields::Key]) {
    const BAR: Vec2 = Vec2::new(110.0, 8.0);
    let painter = ui.painter_at(rect);
    let text = ui.visuals().text_color();
    let font = egui::FontId::proportional(11.0);
    let mut bottom = rect.bottom() - 16.0;
    for (name, l, ramp) in legends.iter().rev() {
        let right = rect.right() - 12.0;
        let bar = Rect::from_min_size(egui::pos2(right - BAR.x, bottom - BAR.y), BAR);
        const STEPS: usize = 22;
        for i in 0..STEPS {
            let a = bar.left() + bar.width() * i as f32 / STEPS as f32;
            let b = bar.left() + bar.width() * (i + 1) as f32 / STEPS as f32;
            painter.rect_filled(
                Rect::from_min_max(egui::pos2(a, bar.top()), egui::pos2(b + 0.5, bar.bottom())),
                0.0,
                ramp((i as f64 + 0.5) / STEPS as f64),
            );
        }
        let short = crate::inspect::short;
        let y = bar.top() - 2.0;
        painter.text(
            egui::pos2(bar.left(), y),
            Align2::LEFT_BOTTOM,
            short(l.min),
            font.clone(),
            text,
        );
        let top = if l.clipped {
            format!("{}+", short(l.max))
        } else {
            short(l.max)
        };
        painter.text(
            egui::pos2(bar.right(), y),
            Align2::RIGHT_BOTTOM,
            top,
            font.clone(),
            text,
        );
        painter.text(
            egui::pos2(bar.left() - 6.0, bar.center().y),
            Align2::RIGHT_CENTER,
            name.clone(),
            font.clone(),
            text,
        );
        bottom -= BAR.y + 20.0;
    }
}

/// Settings (⚙) and reset (⌂) buttons in a 3D view's top-right corner.
fn overlay_buttons(
    ui: &mut egui::Ui,
    rect: Rect,
    settings: &mut SettingsState,
    view_box: &mut crate::ranges::ViewBox,
    view: &mut View3d,
) {
    let size = Vec2::new(30.0, 30.0);
    let settings_rect = Align2::RIGHT_TOP.align_size_within_rect(size, rect.shrink(8.0));
    let home_rect = settings_rect.translate(Vec2::new(-size.x - 6.0, 0.0));
    let gear = ui
        .put(
            settings_rect,
            egui::Button::new("⚙").selected(settings.open),
        )
        .on_hover_text("Graph settings");
    if gear.clicked() {
        settings.open = !settings.open;
    }
    let home = ui
        .put(home_rect, egui::Button::new("⌂"))
        .on_hover_text("Reset view (ranges and camera)");
    if home.clicked() {
        settings::reset_view(view_box, view);
    }
}

impl TabViewer for Viewer<'_> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Tab) -> egui::Id {
        egui::Id::unique(("nablab_tab", *tab))
    }

    fn title(&mut self, tab: &mut Tab) -> egui::WidgetText {
        match *tab {
            Tab::View3d(0) => "3D".into(),
            Tab::View3d(id) => format!("3D ({})", id + 1).into(),
            Tab::Slice(id) => {
                let (i, text) = self
                    .doc
                    .rows
                    .iter()
                    .enumerate()
                    .find(|(_, r)| r.id == id)
                    .map_or((0, ""), |(i, r)| (i, r.text.trim()));
                let plane = text.strip_prefix("slice").unwrap_or(text).trim();
                format!("Slice {}: {plane}", i + 1).into()
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Tab) {
        match *tab {
            Tab::View3d(id) => self.view3d(ui, id),
            Tab::Slice(id) => {
                let Some(slice) = self.slicer.view(id) else {
                    return;
                };
                let (resp, view) = if self.capture {
                    let mut view = self.views2d.get(&id).cloned().unwrap_or_default();
                    (view2d::show(ui, &mut view, &slice), view)
                } else {
                    self.rects.insert(*tab, ui.max_rect());
                    let view = self.views2d.entry(id).or_default();
                    (view2d::show(ui, view, &slice), view.clone())
                };
                self.slice_fields(ui, &resp, &view, &slice);
                self.slice_points(ui, id, &resp, &view, &slice);
            }
        }
    }

    fn context_menu(&mut self, ui: &mut egui::Ui, tab: &mut Tab, _path: egui_dock::NodePath) {
        if ui.button("Export as PNG…").clicked() {
            *self.export_tab = Some(*tab);
            ui.close();
        }
    }

    fn is_closeable(&self, tab: &Tab) -> bool {
        *tab != Tab::View3d(0)
    }

    fn on_close(&mut self, tab: &mut Tab) -> OnCloseResponse {
        // Closing a slice view hides its row (showing the row brings the view back).
        if let Tab::Slice(id) = *tab
            && let Some(r) = self.doc.row_mut(id)
        {
            r.visible = false;
        }
        OnCloseResponse::Close
    }

    fn scroll_bars(&self, _tab: &Tab) -> [bool; 2] {
        [false, false]
    }
}

impl eframe::App for NablabApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    /// Remembers the appearance preferences (D-56).
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, settings::PREFS_KEY, &self.prefs);
    }
}
