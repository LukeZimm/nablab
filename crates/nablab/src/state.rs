//! Document model: expression rows, axis ranges and display settings (saved form: `file.rs`).

use eframe::egui::Color32;
use nablab_math::diff::statement_has_derivatives;
use nablab_math::{
    Diagnostic, ParseError, Plot, Statement, classify, expand_statement, parse_statement,
};

use crate::mathview::{Node, TextKind, statement_node};
use crate::ranges::ViewBox;

/// Default colours assigned to new rows in turn.
pub const PALETTE: [Color32; 6] = [
    Color32::from_rgb(0xc7, 0x44, 0x40), // red
    Color32::from_rgb(0x2d, 0x70, 0xb3), // blue
    Color32::from_rgb(0x38, 0x8c, 0x46), // green
    Color32::from_rgb(0x60, 0x42, 0xa6), // purple
    Color32::from_rgb(0xfa, 0x7e, 0x19), // orange
    Color32::from_rgb(0x1a, 0x9e, 0x9e), // teal
];

/// Result of parsing and classifying a row's text. Recomputed only when the text changes.
#[derive(Clone, Debug)]
pub enum Analysis {
    Empty,
    ParseError(ParseError),
    Parsed {
        statement: Box<Statement>,
        display: Node,
        /// Rows with `d/dx`, `∂` or `∇`: the statement with the derivatives worked out (D-08), typeset.
        expanded: Option<Node>,
        plot: Box<Result<Plot, Diagnostic>>,
    },
}

impl Analysis {
    pub fn of(text: &str) -> Self {
        if text.trim().is_empty() {
            return Analysis::Empty;
        }
        match parse_statement(text) {
            Err(e) => Analysis::ParseError(e),
            Ok(s) => {
                let display = statement_node(&s);
                let plot = classify(&s);
                let expanded = derivative_result(&s);
                Analysis::Parsed {
                    statement: Box::new(s),
                    display,
                    expanded,
                    plot: Box::new(plot),
                }
            }
        }
    }

    /// User-facing problem with this row, if any.
    pub fn error(&self) -> Option<String> {
        match self {
            Analysis::Empty => None,
            Analysis::ParseError(e) => Some(e.to_string()),
            Analysis::Parsed { plot, .. } => plot.as_ref().as_ref().err().map(|d| d.to_string()),
        }
    }

    pub fn plot(&self) -> Option<&Plot> {
        match self {
            Analysis::Parsed { plot, .. } => plot.as_ref().as_ref().ok(),
            _ => None,
        }
    }
}

/// The worked-out form of a row containing derivatives: `z = d/dx(x²y)` → `z = 2xy`; a bare expression gets a
/// leading `=` (`d/dx sin x` → `= cos x`).
fn derivative_result(s: &Statement) -> Option<Node> {
    if !statement_has_derivatives(s) {
        return None;
    }
    let expanded = expand_statement(s).ok()?;
    let node = statement_node(&expanded);
    match &expanded {
        Statement::Relations(cs) if cs.len() == 1 && !cs[0].is_relation() => {
            Some(Node::Row(vec![Node::Text("=".into(), TextKind::Rel), node]))
        }
        _ => Some(node),
    }
}

/// Short description of what a row will draw (shown under the expression).
pub fn plot_kind(p: &Plot) -> String {
    match p {
        Plot::Explicit { dep, .. } => format!("surface, {} as a function", dep.name()),
        Plot::Implicit { .. } => "implicit surface".into(),
        Plot::ParametricCurve { .. } => "parametric curve".into(),
        Plot::ParametricSurface { .. } => "parametric surface".into(),
        Plot::Point(p) => format!(
            "point ({}, {}, {})",
            format_value(p[0]),
            format_value(p[1]),
            format_value(p[2])
        ),
        Plot::Line { .. } => "line".into(),
        Plot::Slice { .. } => "slice plane".into(),
        Plot::Value(v) => format!("= {}", format_value(*v)),
    }
}

/// Formats a computed value with up to 10 significant digits.
pub fn format_value(v: f64) -> String {
    if v.is_nan() {
        return "undefined".into();
    }
    if v.is_infinite() {
        return if v > 0.0 {
            "∞".into()
        } else {
            "−∞".into()
        };
    }
    let s = if v != 0.0 && (v.abs() >= 1e10 || v.abs() < 1e-6) {
        format!("{v:.6e}")
    } else {
        let s = format!("{v:.10}");
        let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
        if s == "-0" { "0".into() } else { s }
    };
    s.replace('-', "−")
}

/// Per-expression shading override (D-34: lit shading is a global toggle plus a per-expression choice).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Shading {
    /// Follow the global setting.
    #[default]
    Auto,
    Flat,
    Lit,
}

/// What a slice row shows besides the plain slice (D-10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ProjectionMode {
    /// Only the slice curves.
    #[default]
    None,
    /// Orthogonal projection: curves' shadows, surfaces' shadow regions and silhouettes.
    Shadow,
    /// Slices at evenly spaced parallel planes, all drawn on this plane.
    Contours,
}

/// Default fill opacity: "slightly translucent" (D-34).
pub const DEFAULT_OPACITY: f32 = 0.8;

#[derive(Clone, Debug)]
pub struct ExprRow {
    /// Stable id (survives reordering and deletion of other rows).
    pub id: u64,
    pub text: String,
    pub color: Color32,
    pub visible: bool,
    /// Fill opacity 0..1.
    pub opacity: f32,
    /// Draw mesh lines over the fill (D-34; on by default).
    pub show_lines: bool,
    pub shading: Shading,
    /// Typed bounds of the parameters of a parametric row, `bounds[param][lower/upper]`; empty = the default
    /// (`0 ≤ t ≤ 1` for tuples, the natural range for polar forms).
    pub bounds: [[String; 2]; 2],
    /// Slice rows: movement of the plane along its normal set with the offset slider (world units).
    pub slice_shift: f64,
    /// Slice rows: shadow / contour-stack projection (D-10).
    pub projection: ProjectionMode,
    /// Learning tools from the row menu (D-41).
    pub tools: crate::learn::RowTools,
    analysis: Analysis,
    analysed_text: String,
}

impl ExprRow {
    pub fn new(id: u64, text: &str) -> Self {
        Self {
            id,
            text: text.to_owned(),
            color: PALETTE[(id as usize) % PALETTE.len()],
            visible: true,
            opacity: DEFAULT_OPACITY,
            show_lines: true,
            shading: Shading::Auto,
            bounds: Default::default(),
            slice_shift: 0.0,
            projection: ProjectionMode::None,
            tools: crate::learn::RowTools::default(),
            analysis: Analysis::of(text),
            analysed_text: text.to_owned(),
        }
    }

    /// Whether this row is drawn lit, given the global toggle.
    pub fn lit(&self, global: bool) -> bool {
        match self.shading {
            Shading::Auto => global,
            Shading::Flat => false,
            Shading::Lit => true,
        }
    }

    /// Parse/classification result for the current text (cached).
    pub fn analysis(&mut self) -> &Analysis {
        if self.analysed_text != self.text {
            self.analysis = Analysis::of(&self.text);
            self.analysed_text.clone_from(&self.text);
        }
        &self.analysis
    }
}

/// Global display toggles (D-30).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Display {
    pub show_box: bool,
    pub show_labels: bool,
    pub show_axes: bool,
    pub show_grid: bool,
    /// Lit shading for surfaces whose row says "Auto" (D-34: off by default).
    pub lit: bool,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            show_box: true,
            show_labels: true,
            show_axes: true,
            show_grid: true,
            lit: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Document {
    pub rows: Vec<ExprRow>,
    next_id: u64,
    pub view_box: ViewBox,
    pub display: Display,
}

impl Default for Document {
    fn default() -> Self {
        let mut d = Self {
            rows: Vec::new(),
            next_id: 0,
            view_box: ViewBox::default(),
            display: Display::default(),
        };
        d.push_row("");
        d
    }
}

impl Document {
    /// Appends a row and returns its id.
    pub fn push_row(&mut self, text: &str) -> u64 {
        self.insert_row(self.rows.len(), text)
    }

    /// Inserts a row at `index` (clamped) and returns its id.
    pub fn insert_row(&mut self, index: usize, text: &str) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let index = index.min(self.rows.len());
        self.rows.insert(index, ExprRow::new(id, text));
        id
    }

    /// Removes a row; the list always keeps at least one (empty) row.
    pub fn remove_row(&mut self, id: u64) {
        self.rows.retain(|r| r.id != id);
        if self.rows.is_empty() {
            self.push_row("");
        }
    }

    /// A document with the given rows (ids are reassigned in order), ranges and display toggles.
    pub fn from_parts(rows: Vec<ExprRow>, view_box: ViewBox, display: Display) -> Self {
        let mut d = Self {
            rows,
            next_id: 0,
            view_box,
            display,
        };
        for r in &mut d.rows {
            r.id = d.next_id;
            d.next_id += 1;
        }
        if d.rows.is_empty() {
            d.push_row("");
        }
        d
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.rows.iter().position(|r| r.id == id)
    }

    pub fn row_mut(&mut self, id: u64) -> Option<&mut ExprRow> {
        self.rows.iter_mut().find(|r| r.id == id)
    }
}

#[cfg(test)]
mod tests {
    // REQ: UI-5
    use super::*;

    #[test]
    fn analysis_states() {
        assert!(matches!(Analysis::of("  "), Analysis::Empty));
        assert!(matches!(Analysis::of("x +"), Analysis::ParseError(_)));
        let a = Analysis::of("x^2 + y^2 + z^2 = 1");
        assert!(a.error().is_none());
        assert!(matches!(a.plot(), Some(Plot::Implicit { .. })));
        let a = Analysis::of("a = 2");
        assert!(a.error().unwrap().contains('a'), "{:?}", a.error());
        assert!(a.plot().is_none());
        assert!(Analysis::of("x +").error().is_some());
    }

    #[test]
    fn analysis_is_cached_until_text_changes() {
        let mut r = ExprRow::new(0, "x +");
        assert!(r.analysis().error().is_some());
        r.text = "z = x".into();
        assert!(r.analysis().error().is_none());
        assert!(matches!(r.analysis().plot(), Some(Plot::Explicit { .. })));
    }

    #[test]
    fn rows_get_ids_and_palette_colours() {
        let mut d = Document::default();
        assert_eq!(d.rows.len(), 1);
        let a = d.push_row("z = x");
        let b = d.insert_row(0, "z = y");
        assert_ne!(a, b);
        assert_eq!(d.index_of(b), Some(0));
        let ca = d.row_mut(a).unwrap().color;
        assert_ne!(ca, d.row_mut(b).unwrap().color);
        d.remove_row(a);
        d.remove_row(b);
        d.remove_row(d.rows[0].id);
        assert_eq!(d.rows.len(), 1, "never empty");
        assert!(d.rows[0].text.is_empty());
    }

    #[test]
    fn shading_override() {
        // REQ: D-34
        let mut r = ExprRow::new(0, "z = x");
        assert!(!r.lit(false) && r.lit(true));
        r.shading = Shading::Lit;
        assert!(r.lit(false));
        r.shading = Shading::Flat;
        assert!(!r.lit(true));
        assert!(r.show_lines && (r.opacity - DEFAULT_OPACITY).abs() < 1e-6);
        assert!(!Display::default().lit);
    }

    #[test]
    fn kinds_and_values() {
        assert_eq!(plot_kind(&Plot::Value(10.0)), "= 10");
        assert_eq!(format_value(0.1 + 0.2), "0.3");
        assert_eq!(format_value(-2.5), "−2.5");
        assert_eq!(format_value(f64::NAN), "undefined");
        assert_eq!(format_value(1e20), "1.000000e20");
        let a = Analysis::of("(1,2,3)");
        assert_eq!(plot_kind(a.plot().unwrap()), "point (1, 2, 3)");
    }
}
