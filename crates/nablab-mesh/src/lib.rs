//! Nablab meshing: adaptive explicit/implicit/parametric meshers, plane slicing,
//! projections and geometric queries (picking, line intersections).
//!
//! This crate must never depend on egui, eframe or wgpu (see `overview.md` §15).
//! Implementation starts in milestone M3.

/// Version of the math engine this mesher was built against.
pub fn math_version() -> &'static str {
    nablab_math::VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_against_math_crate() {
        assert_eq!(math_version(), nablab_math::VERSION);
    }
}
