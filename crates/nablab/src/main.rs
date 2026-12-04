//! Entry points: native binary (`cargo run -p nablab`) and web (`trunk serve` in this crate).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window on Windows release builds

use nablab::NablabApp;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    use nablab::APP_NAME;

    env_logger::init();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(NablabApp::new(cc)))),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;

    eframe::WebLogger::init(log::LevelFilter::Info).ok();

    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window()
            .and_then(|w| w.document())
            .expect("no document");
        let canvas = document
            .get_element_by_id("nablab_canvas")
            .expect("missing <canvas id=\"nablab_canvas\">")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("#nablab_canvas is not a canvas");

        let result = eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|cc| Ok(Box::new(NablabApp::new(cc)))),
            )
            .await;

        // Replace the loading text with the outcome.
        if let Some(loading) = document.get_element_by_id("loading_text") {
            match result {
                Ok(()) => loading.remove(),
                Err(e) => {
                    loading.set_inner_html(
                        "<p>Nablab failed to start. See the browser console for details.</p>",
                    );
                    log::error!("failed to start nablab: {e:?}");
                }
            }
        }
    });
}
