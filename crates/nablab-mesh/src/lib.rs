//! Nablab meshing: adaptive explicit/implicit/parametric meshers, plane slicing,
//! projections and geometric queries (picking, line intersections).
//!
//! This crate must never depend on egui, eframe or wgpu (see `overview.md` §15).

pub mod explicit;
mod fxhash;
pub mod implicit;
pub mod mesh;

pub use explicit::{ExplicitJob, ExplicitSettings, mesh_explicit};
pub use implicit::{ImplicitJob, ImplicitSettings, mesh_implicit};
pub use mesh::{Domain, EmptyReason, MeshStats, Step, SurfaceMesh};
