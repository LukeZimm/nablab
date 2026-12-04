//! Nablab meshing: adaptive explicit/implicit/parametric meshers, plane slicing,
//! projections and geometric queries (picking, line intersections).
//!
//! This crate must never depend on egui, eframe or wgpu (see `overview.md` §15).

pub mod explicit;
pub mod mesh;

pub use explicit::{ExplicitJob, ExplicitSettings, Step, mesh_explicit};
pub use mesh::{Domain, EmptyReason, MeshStats, SurfaceMesh};
