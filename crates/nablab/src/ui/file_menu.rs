//! File menu (REQ: UI-9, D-15): open and save graphs as JSON. Native builds use the system's file dialogs; the web
//! build downloads the file and opens one with the browser's file picker. Opening is asynchronous on the web, so a
//! picked file arrives in a later frame through [`FileIo::take_opened`].

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, Ui};

use crate::file::EXTENSION;

const FILTER_NAME: &str = "Nablab graph";
const DEFAULT_NAME: &str = "graph.json";

pub const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
pub const SAVE_AS: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);
pub const OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
pub const EXPORT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::E);
pub const GUIDE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F1);

/// What the user asked for this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Open,
    Save,
    SaveAs,
    /// Export the active view as a PNG image (D-39).
    ExportPng,
    /// Copy or share a link to the graph (D-102).
    ShareLink,
    /// Export the visible surfaces as a 3D model (D-102).
    ExportModel,
    /// Show the About window (version, licences).
    About,
    /// Open the user guide (D-52).
    Guide,
    /// Open the examples gallery (D-52).
    Examples,
}

/// A picked file's name and contents, or why it couldn't be read.
pub type Opened = Result<(String, String), String>;

/// File state: where the graph was last saved (native), files being opened, and the last message.
#[derive(Default)]
pub struct FileIo {
    /// Native: the file the graph was opened from or last saved to ("Save" writes there without asking).
    #[cfg(not(target_arch = "wasm32"))]
    pub path: Option<std::path::PathBuf>,
    /// Display name of the current file.
    pub name: Option<String>,
    opened: Arc<Mutex<Option<Opened>>>,
    /// Last result to show under the header: text and whether it is an error.
    pub message: Option<(String, bool)>,
}

impl FileIo {
    /// A file picked (or, in tests, injected) since the last call.
    pub fn take_opened(&self) -> Option<Opened> {
        self.opened.lock().ok()?.take()
    }

    /// Hands file contents to the next frame as if the user had picked them (tests, drag-and-drop).
    pub fn inject(&self, name: &str, text: &str) {
        if let Ok(mut slot) = self.opened.lock() {
            *slot = Some(Ok((name.to_owned(), text.to_owned())));
        }
    }

    /// Opens a graph file dropped onto the window, if any (the result arrives like a picked file).
    pub fn take_dropped(&mut self, ctx: &egui::Context) {
        let Some(file) = ctx.input(|i| i.raw.dropped_files.first().cloned()) else {
            return;
        };
        let path = file.path().to_path_buf();
        let name = path
            .file_name()
            .map_or_else(|| DEFAULT_NAME.into(), |n| n.to_string_lossy().into_owned());
        let to_text = move |bytes: Result<Vec<u8>, String>| -> Opened {
            let bytes = bytes.map_err(|e| format!("could not read {name}: {e}"))?;
            String::from_utf8(bytes)
                .map(|text| (name.clone(), text))
                .map_err(|_| format!("{name} is not a text file"))
        };
        let slot = self.opened.clone();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = ctx;
            let result = to_text(file.bytes());
            if result.is_ok() && path.is_absolute() {
                self.path = Some(path);
            }
            if let Ok(mut s) = slot.lock() {
                *s = Some(result);
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let ctx = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let result = to_text(file.bytes_async().await);
                if let Ok(mut s) = slot.lock() {
                    *s = Some(result);
                }
                ctx.request_repaint();
            });
        }
    }

    /// Shows the system/browser picker; the result arrives through [`take_opened`](Self::take_opened).
    pub fn open(&mut self, ctx: &egui::Context) {
        let slot = self.opened.clone();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = ctx;
            let Some(path) = rfd::FileDialog::new()
                .add_filter(FILTER_NAME, &[EXTENSION])
                .pick_file()
            else {
                return;
            };
            let result = std::fs::read_to_string(&path)
                .map(|text| (file_name(&path), text))
                .map_err(|e| format!("could not read {}: {e}", path.display()));
            if result.is_ok() {
                self.path = Some(path);
            }
            if let Ok(mut s) = slot.lock() {
                *s = Some(result);
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let ctx = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let Some(file) = rfd::AsyncFileDialog::new()
                    .add_filter(FILTER_NAME, &[EXTENSION])
                    .pick_file()
                    .await
                else {
                    return;
                };
                let name = file.file_name();
                let result = String::from_utf8(file.read().await)
                    .map(|text| (name.clone(), text))
                    .map_err(|_| format!("{name} is not a text file"));
                if let Ok(mut s) = slot.lock() {
                    *s = Some(result);
                }
                ctx.request_repaint();
            });
        }
    }

    /// Saves `json`: to the current file (native "Save"), or asking where (native "Save as…" or no file yet), or as
    /// a download (web).
    pub fn save(&mut self, json: &str, ask: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = match (&self.path, ask) {
                (Some(p), false) => Some(p.clone()),
                _ => {
                    let mut dialog = rfd::FileDialog::new()
                        .add_filter(FILTER_NAME, &[EXTENSION])
                        .set_file_name(self.name.as_deref().unwrap_or(DEFAULT_NAME));
                    if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
                        dialog = dialog.set_directory(dir);
                    }
                    dialog.save_file()
                }
            };
            let Some(mut path) = path else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension(EXTENSION);
            }
            self.message = Some(match std::fs::write(&path, json) {
                Ok(()) => {
                    let name = file_name(&path);
                    self.name = Some(name.clone());
                    self.path = Some(path);
                    (format!("Saved {name}"), false)
                }
                Err(e) => (format!("could not save {}: {e}", path.display()), true),
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ask;
            let name = self.name.clone().unwrap_or_else(|| DEFAULT_NAME.into());
            self.message = Some(match download(&name, json.as_bytes(), "application/json") {
                Ok(()) => (format!("Downloaded {name}"), false),
                Err(e) => (format!("could not download the file: {e}"), true),
            });
        }
    }
}

impl FileIo {
    /// Saves a PNG image: asks where (native) or downloads it (web).
    pub fn save_png(&mut self, name: &str, png: &[u8]) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut dialog = rfd::FileDialog::new()
                .add_filter("PNG image", &["png"])
                .set_file_name(name);
            if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
                dialog = dialog.set_directory(dir);
            }
            let Some(mut path) = dialog.save_file() else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension("png");
            }
            self.message = Some(match std::fs::write(&path, png) {
                Ok(()) => (format!("Exported {}", file_name(&path)), false),
                Err(e) => (format!("could not save {}: {e}", path.display()), true),
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.message = Some(match download(name, png, "image/png") {
                Ok(()) => (format!("Downloaded {name}"), false),
                Err(e) => (format!("could not download the image: {e}"), true),
            });
        }
    }
}

/// One file of an export: its extension, contents and MIME type.
pub struct ExportFile {
    pub ext: &'static str,
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

impl FileIo {
    /// Saves an export of one or more files with a common name (`model.obj` + `model.mtl`): native asks where to put
    /// the first (`kind`, e.g. "STL model") and puts the rest next to it; the web downloads each. `make` gets the
    /// chosen name without extension (a file may name another, as an OBJ names its MTL).
    pub fn save_export(
        &mut self,
        kind: &str,
        default_stem: &str,
        first_ext: &'static str,
        make: impl FnOnce(&str) -> Vec<ExportFile>,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut dialog = rfd::FileDialog::new()
                .add_filter(kind, &[first_ext])
                .set_file_name(format!("{default_stem}.{first_ext}"));
            if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
                dialog = dialog.set_directory(dir);
            }
            let Some(path) = dialog.save_file() else {
                return;
            };
            let stem = path.file_stem().map_or_else(
                || default_stem.to_owned(),
                |s| s.to_string_lossy().into_owned(),
            );
            let mut names = Vec::new();
            for f in make(&stem) {
                let target = path.with_file_name(format!("{stem}.{}", f.ext));
                if let Err(e) = std::fs::write(&target, &f.bytes) {
                    self.message =
                        Some((format!("could not save {}: {e}", target.display()), true));
                    return;
                }
                names.push(file_name(&target));
            }
            self.message = Some((format!("Exported {}", names.join(" and ")), false));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (kind, first_ext);
            let mut names = Vec::new();
            for f in make(default_stem) {
                let name = format!("{default_stem}.{}", f.ext);
                if let Err(e) = download(&name, &f.bytes, f.mime) {
                    self.message = Some((format!("could not download {name}: {e}"), true));
                    return;
                }
                names.push(name);
            }
            self.message = Some((format!("Downloaded {}", names.join(" and ")), false));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| DEFAULT_NAME.into())
}

/// Starts a browser download of `bytes` (of type `mime`) as `name`.
#[cfg(target_arch = "wasm32")]
fn download(name: &str, bytes: &[u8], mime: &str) -> Result<(), String> {
    use eframe::wasm_bindgen::JsCast;
    let err = |e: eframe::wasm_bindgen::JsValue| format!("{e:?}");
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime);
    let blob =
        web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).map_err(err)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(err)?;
    let a: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(err)?
        .dyn_into()
        .map_err(|_| "no anchor element")?;
    a.set_href(&url);
    a.set_download(name);
    a.click();
    web_sys::Url::revoke_object_url(&url).map_err(err)?;
    Ok(())
}

/// The "File" menu button plus keyboard shortcuts; returns what was requested.
pub fn menu(ui: &mut Ui) -> Option<Request> {
    let mut request = ui.input_mut(|i| {
        if i.consume_shortcut(&SAVE_AS) {
            Some(Request::SaveAs)
        } else if i.consume_shortcut(&EXPORT) {
            Some(Request::ExportPng)
        } else if i.consume_shortcut(&SAVE) {
            Some(Request::Save)
        } else if i.consume_shortcut(&OPEN) {
            Some(Request::Open)
        } else {
            None
        }
    });
    ui.menu_button("File", |ui| {
        let ctx = ui.ctx().clone();
        let item = |ui: &mut Ui, text: &str, shortcut: &KeyboardShortcut| {
            ui.add(egui::Button::new(text).shortcut_text(ctx.format_shortcut(shortcut)))
                .clicked()
        };
        if item(ui, "Open…", &OPEN) {
            request = Some(Request::Open);
        }
        if item(ui, "Save", &SAVE) {
            request = Some(Request::Save);
        }
        if item(ui, "Save as…", &SAVE_AS) {
            request = Some(Request::SaveAs);
        }
        ui.separator();
        if ui.button("Share link").clicked() {
            request = Some(Request::ShareLink);
        }
        ui.separator();
        if item(ui, "Export view as PNG…", &EXPORT) {
            request = Some(Request::ExportPng);
        }
        if ui.button("Export 3D model…").clicked() {
            request = Some(Request::ExportModel);
        }
    });
    request
}

/// A share icon (three dots joined like a fork), painted: the app's fonts have no share symbol.
pub fn share_button(ui: &mut Ui) -> egui::Response {
    let size = egui::vec2(36.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Share link"));
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&resp);
        ui.painter()
            .rect_filled(rect, visuals.corner_radius, visuals.weak_bg_fill);
        let c = rect.center();
        let dots = [
            c + egui::vec2(5.0, -6.0),
            c + egui::vec2(-5.0, 0.0),
            c + egui::vec2(5.0, 6.0),
        ];
        let stroke = egui::Stroke::new(1.5, visuals.fg_stroke.color);
        ui.painter().line_segment([dots[0], dots[1]], stroke);
        ui.painter().line_segment([dots[1], dots[2]], stroke);
        for d in dots {
            ui.painter().circle_filled(d, 2.8, visuals.fg_stroke.color);
        }
    }
    resp.on_hover_text("Share a link to this graph")
}

/// The "Help" menu (guide, examples, about) plus F1 for the guide.
pub fn help_menu(ui: &mut Ui) -> Option<Request> {
    let mut request = ui
        .input_mut(|i| i.consume_shortcut(&GUIDE))
        .then_some(Request::Guide);
    ui.menu_button("Help", |ui| {
        let ctx = ui.ctx().clone();
        if ui
            .add(egui::Button::new("Guide").shortcut_text(ctx.format_shortcut(&GUIDE)))
            .clicked()
        {
            request = Some(Request::Guide);
        }
        if ui.button("Examples").clicked() {
            request = Some(Request::Examples);
        }
        ui.separator();
        if ui.button("About Nablab…").clicked() {
            request = Some(Request::About);
        }
    });
    request
}
