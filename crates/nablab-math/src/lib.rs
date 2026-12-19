//! Nablab math engine: lexer, parser, AST, printers (text / LaTeX), classification and the
//! compiled evaluation tape running on f64, interval and dual numbers.
//!
//! This crate must never depend on egui, eframe or wgpu (see `overview.md` §15).
//!
//! ```
//! use nablab_math::{parse_statement, classify, Plot};
//! let stmt = parse_statement("x^2 + y^2 + z^2 = 1").unwrap();
//! assert!(matches!(classify(&stmt), Ok(Plot::Implicit { .. })));
//! ```

pub mod ast;
pub mod classify;
pub mod defs;
pub mod diff;
pub mod error;
pub mod lexer;
pub mod names;
pub mod num;
pub mod parser;
pub mod print;
pub mod quad;
pub mod simplify;
pub mod special;
pub mod tape;

pub use ast::{BigOpKind, BinOp, Chain, Expr, Path, Rel, Statement, Surface};
pub use classify::{
    Axis, Bound, CurvePath, Diagnostic, LineIntegrand, Plot, SurfacePlot, classify, classify_with,
    to_cartesian,
};
pub use defs::{Definition, Env};
pub use diff::{DiffError, derivative, expand_derivatives, expand_statement, gradient};
pub use error::{ParseError, ParseErrorKind, Span};
pub use num::{Dual, Interval, Num};
pub use parser::{parse_expr, parse_statement};
pub use print::{statement_to_latex, statement_to_text, to_latex, to_text};
pub use simplify::simplify;
pub use tape::{CompileError, Tape};

/// Crate version, used by the app's About dialog.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
