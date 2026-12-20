//! Nablab application crate: egui UI, wgpu rendering and the native/web entry points.

mod app;
pub mod camera;
pub mod examples;
pub mod export;
pub mod fields;
pub mod file;
pub mod inspect;
pub mod integrals;
pub mod intersections;
pub mod jobs;
pub mod learn;
pub mod line_integrals;
pub mod mathview;
pub mod mobile;
pub mod model_export;
pub mod ranges;
pub mod render;
pub mod scene;
pub mod share;
pub mod slicing;
pub mod state;
pub mod surface_integrals;
pub mod ui;
pub mod views;

pub use app::NablabApp;

pub const APP_NAME: &str = "Nablab";
