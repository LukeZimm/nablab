//! Nablab meshing: adaptive explicit/implicit/parametric meshers, plane slicing,
//! projections and geometric queries (picking, line intersections).
//!
//! This crate must never depend on egui, eframe or wgpu (see `overview.md` §15).

pub mod calculus;
pub mod curve;
mod fxhash;
pub mod implicit;
pub mod integrate;
pub mod intersect;
pub mod mesh;
pub mod model;
pub mod quadtree;
pub mod query;
pub mod region;
pub mod slice;

pub use curve::{CurveJob, CurveSettings, mesh_curve};
pub use implicit::{ImplicitJob, ImplicitSettings, mesh_implicit};
pub use mesh::{Domain, EmptyReason, MeshStats, Step, SurfaceMesh};
pub use quadtree::{SurfaceJob, SurfaceSettings, mesh_explicit, mesh_parametric};
pub use query::{Bvh, Hit, line_roots};
pub use region::{FillSettings, RegionJob, RegionSettings, mesh_region};
pub use slice::{Basis, Plane, SliceSettings};
