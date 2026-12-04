//! Nablab application (egui/eframe). Shared by the native binary and the web build.

mod app;

pub use app::NablabApp;

/// Window / page title.
pub const APP_NAME: &str = "Nablab";
