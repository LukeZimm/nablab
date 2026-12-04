//! Nablab math engine: lexer, parser, AST, classification, symbolic differentiation and
//! the compiled evaluation tape (f64 / interval / dual numbers).
//!
//! This crate must never depend on egui, eframe or wgpu (see `overview.md` §15).
//! Implementation starts in milestone M1.

/// Crate version, used by the app's About dialog.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_set() {
        assert!(!VERSION.is_empty());
    }
}
