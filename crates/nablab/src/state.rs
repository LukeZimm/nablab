//! Document model: expression rows, axis ranges and display settings (saved form: `file.rs`).

use std::sync::Arc;

use eframe::egui::Color32;
use nablab_math::defs::{DefError, DefStatus, build_env, definition, inline, is_slider};
use nablab_math::diff::statement_has_derivatives;
use nablab_math::{
    Chain, Diagnostic, Env, ParseError, Plot, Statement, classify_with, expand_statement,
    parse_statement,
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

/// What a row defines (IN-9): a parameter (`a = 2`, a slider when the value is a number) or a function.
#[derive(Clone, Debug, PartialEq)]
pub struct DefInfo {
    pub name: String,
    /// `a = <number>`: the row gets a slider (D-58).
    pub slider: bool,
    /// The definition's outcome in the current graph.
    pub status: Option<DefStatus>,
}

/// Result of parsing and classifying a row's text. Re-parsed when the text changes and re-classified when the
/// graph's definitions change.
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
        /// Set when the row defines a parameter or function.
        def: Option<DefInfo>,
    },
}

impl Analysis {
    /// The row on its own (no other definitions).
    pub fn of(text: &str) -> Self {
        Self::with(text, &Env::default(), u64::MAX)
    }

    /// The row `key` given the graph's definitions.
    pub fn with(text: &str, env: &Env, key: u64) -> Self {
        if text.trim().is_empty() {
            return Analysis::Empty;
        }
        match parse_statement(text) {
            Err(e) => Analysis::ParseError(e),
            Ok(s) => {
                let display = statement_node(&s);
                let mut a = Analysis::Parsed {
                    statement: Box::new(s),
                    display,
                    expanded: None,
                    plot: Box::new(Err(Diagnostic::MissingEquals)),
                    def: None,
                };
                a.reclassify(env, key);
                a
            }
        }
    }

    /// Classifies again with new definitions (the parse is kept).
    pub fn reclassify(&mut self, env: &Env, key: u64) {
        if let Analysis::Parsed {
            statement,
            display,
            expanded,
            plot,
            def,
        } = self
        {
            let d = definition(statement);
            *def = d.as_ref().map(|d| DefInfo {
                name: d.name().to_owned(),
                slider: matches!(d, nablab_math::Definition::Param { value, .. } if is_slider(value)),
                status: env.row(key).cloned(),
            });
            **plot = classify_with(statement, env);
            // A line integral is typeset once it's known whether it's ∫ F·dr or ∫ f ds and whether the curve
            // closes up (∮, D-86).
            if let (
                Statement::LineIntegral { integrand, path },
                Ok(Plot::LineIntegral {
                    integrand: kind,
                    path: curve,
                }),
            ) = (&**statement, &**plot)
            {
                *display = crate::mathview::line_integral_node(
                    integrand,
                    path,
                    matches!(kind, nablab_math::LineIntegrand::Work(_)),
                    curve.is_closed(),
                );
            }
            // A surface integral is typeset once it's known whether it's a flux (D-89).
            if let (
                Statement::SurfaceIntegral { integrand, surface },
                Ok(Plot::SurfaceIntegral {
                    integrand: kind, ..
                }),
            ) = (&**statement, &**plot)
            {
                *display = crate::mathview::surface_integral_node(
                    integrand,
                    matches!(kind, nablab_math::LineIntegrand::Work(_)),
                    matches!(surface, nablab_math::Surface::Boundary(_)),
                );
            }
            *expanded = derivative_result(statement, d.is_some(), env);
        }
    }

    /// User-facing problem with this row, if any.
    pub fn error(&self) -> Option<String> {
        match self {
            Analysis::Empty => None,
            Analysis::ParseError(e) => Some(e.to_string()),
            Analysis::Parsed { plot, def, .. } => {
                match def.as_ref().and_then(|d| d.status.as_ref()) {
                    Some(DefStatus::Error(e)) => return Some(e.to_string()),
                    Some(DefStatus::Function { undefined }) if !undefined.is_empty() => {
                        return Some(DefError::Undefined(undefined.clone()).to_string());
                    }
                    _ => {}
                }
                match plot.as_ref() {
                    Err(Diagnostic::Definition(_)) | Ok(_) => None,
                    Err(d) => Some(d.to_string()),
                }
            }
        }
    }

    /// Names the row uses that nobody defined: it offers sliders for them (D-57).
    pub fn undefined(&self) -> Vec<String> {
        let Analysis::Parsed { plot, def, .. } = self else {
            return Vec::new();
        };
        match def.as_ref().and_then(|d| d.status.as_ref()) {
            Some(DefStatus::Error(DefError::Undefined(v))) => return v.clone(),
            Some(DefStatus::Function { undefined }) if !undefined.is_empty() => {
                return undefined.clone();
            }
            _ => {}
        }
        match plot.as_ref() {
            Err(Diagnostic::Undefined(v)) => v.clone(),
            _ => Vec::new(),
        }
    }

    pub fn def(&self) -> Option<&DefInfo> {
        match self {
            Analysis::Parsed { def, .. } => def.as_ref(),
            _ => None,
        }
    }

    pub fn statement(&self) -> Option<&Statement> {
        match self {
            Analysis::Parsed { statement, .. } => Some(statement),
            _ => None,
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
/// leading `=` (`d/dx sin x` → `= cos x`). User functions are written out first; parameters stay as letters.
fn derivative_result(s: &Statement, is_definition: bool, env: &Env) -> Option<Node> {
    if !statement_has_derivatives(s) {
        return None;
    }
    let s = inline_functions(s, is_definition, env)?;
    let expanded = expand_statement(&s).ok()?;
    let node = statement_node(&expanded);
    match &expanded {
        Statement::Relations(cs) if cs.len() == 1 && !cs[0].is_relation() => {
            Some(Node::Row(vec![Node::Text("=".into(), TextKind::Rel), node]))
        }
        _ => Some(node),
    }
}

/// The statement with user functions written out (a definition's own left side is kept).
fn inline_functions(s: &Statement, is_definition: bool, env: &Env) -> Option<Statement> {
    let chain = |c: &Chain, keep_first: bool| -> Option<Chain> {
        Some(Chain {
            first: if keep_first {
                c.first.clone()
            } else {
                inline(&c.first, env).ok()?
            },
            rest: c
                .rest
                .iter()
                .map(|(r, e)| Some((*r, inline(e, env).ok()?)))
                .collect::<Option<_>>()?,
        })
    };
    Some(match s {
        Statement::Slice(c) => Statement::Slice(chain(c, false)?),
        Statement::Integrate { integrand, region } => Statement::Integrate {
            integrand: inline(integrand, env).ok()?,
            region: region
                .iter()
                .map(|c| chain(c, false))
                .collect::<Option<_>>()?,
        },
        Statement::Relations(cs) => Statement::Relations(
            cs.iter()
                .map(|c| chain(c, is_definition))
                .collect::<Option<_>>()?,
        ),
        Statement::LineIntegral { integrand, path } => Statement::LineIntegral {
            integrand: inline(integrand, env).ok()?,
            path: path.try_map(&mut |e| inline(e, env)).ok()?,
        },
        Statement::SurfaceIntegral { integrand, surface } => Statement::SurfaceIntegral {
            integrand: inline(integrand, env).ok()?,
            surface: surface.try_map(&mut |e| inline(e, env)).ok()?,
        },
    })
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
        Plot::Region { .. } => "region".into(),
        Plot::Integral { double: true, .. } => "double integral".into(),
        Plot::Integral { double: false, .. } => "triple integral".into(),
        Plot::VectorField { .. } => "vector field".into(),
        Plot::LineIntegral {
            integrand: nablab_math::LineIntegrand::Work(_),
            ..
        } => "line integral of a field (work)".into(),
        Plot::LineIntegral { .. } => "line integral (by arc length)".into(),
        Plot::SurfaceIntegral {
            integrand: nablab_math::LineIntegrand::Work(_),
            ..
        } => "flux integral".into(),
        Plot::SurfaceIntegral { .. } => "surface integral (by area)".into(),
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
    /// Parameter rows: the slider's range, step and animation (D-58).
    pub slider: Slider,
    /// Vector-field rows: arrow density, arrows only on slices, flow lines (D-83, D-84).
    pub field: crate::fields::FieldOptions,
    /// The graph's definitions as of the last [`Document::sync_env`].
    env: Arc<Env>,
    analysis: Analysis,
    analysed_text: String,
    analysed_env: Arc<Env>,
}

/// A parameter row's slider (D-58). Bounds are typed like the parametric bounds (`2pi` works); an empty step
/// means any value.
#[derive(Clone, Debug, PartialEq)]
pub struct Slider {
    pub min: String,
    pub max: String,
    pub step: String,
    /// Animation speed (1 = one sweep from min to max in [`Slider::SWEEP_SECONDS`]).
    pub speed: f64,
    /// Animating (not saved).
    pub playing: bool,
    /// Animation direction: +1 up, −1 down (not saved).
    pub direction: f64,
    /// The animated value before rounding for the row's text, so slow animations don't stall (not saved).
    pub exact: Option<f64>,
}

impl Default for Slider {
    fn default() -> Self {
        Self {
            min: String::new(),
            max: String::new(),
            step: String::new(),
            speed: 1.0,
            playing: false,
            direction: 1.0,
            exact: None,
        }
    }
}

impl Slider {
    pub const DEFAULT_MIN: f64 = -10.0;
    pub const DEFAULT_MAX: f64 = 10.0;
    /// Seconds for one sweep from min to max at speed 1.
    pub const SWEEP_SECONDS: f64 = 4.0;

    /// The (min, max, step) in use; bad or empty fields fall back to the defaults, and the range is
    /// widened to include `value`.
    pub fn range(&self, value: f64) -> (f64, f64, Option<f64>) {
        let parse = |t: &str| crate::views::viewport3d::parse_limit(t).filter(|v| v.is_finite());
        let mut lo = parse(&self.min).unwrap_or(Self::DEFAULT_MIN);
        let mut hi = parse(&self.max).unwrap_or(Self::DEFAULT_MAX);
        if hi < lo {
            std::mem::swap(&mut lo, &mut hi);
        }
        if value.is_finite() {
            lo = lo.min(value);
            hi = hi.max(value);
        }
        let step = parse(&self.step).filter(|s| *s > 0.0);
        (lo, hi, step)
    }

    /// Moves an animated value on by `dt` seconds, bouncing at the ends (D-58). Returns the value to show
    /// (on the step grid, if there is a step); the unrounded value is kept in `exact` for the next frame.
    pub fn advance(&mut self, value: f64, dt: f64) -> f64 {
        let (lo, hi, step) = self.range(value);
        if hi <= lo {
            return value;
        }
        let resolution = step.unwrap_or((hi - lo) / 1000.0);
        let start = match self.exact {
            Some(e) if (e - value).abs() <= resolution => e,
            _ => value,
        };
        let mut v = start + self.direction * self.speed * (hi - lo) / Self::SWEEP_SECONDS * dt;
        if v >= hi {
            v = hi - (v - hi).min(hi - lo);
            self.direction = -1.0;
        } else if v <= lo {
            v = lo + (lo - v).min(hi - lo);
            self.direction = 1.0;
        }
        self.exact = Some(v);
        match step {
            Some(s) => snap(v, lo, s).clamp(lo, hi),
            None => v,
        }
    }
}

/// `v` rounded to `lo + k·step`.
pub fn snap(v: f64, lo: f64, step: f64) -> f64 {
    lo + ((v - lo) / step).round() * step
}

/// Text for a slider value: short, but fine enough for the slider's resolution.
pub fn slider_value_text(v: f64, lo: f64, hi: f64, step: Option<f64>) -> String {
    let resolution = step.unwrap_or((hi - lo) / 1000.0).abs().max(1e-12);
    let decimals = (-resolution.log10()).ceil().clamp(0.0, 10.0) as usize;
    let s = format!("{v:.decimals$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    };
    if s == "-0" { "0".to_owned() } else { s }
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
            slider: Slider::default(),
            field: crate::fields::FieldOptions::default(),
            env: Arc::default(),
            analysis: Analysis::of(text),
            analysed_text: text.to_owned(),
            analysed_env: Arc::default(),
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

    /// Parse/classification result for the current text and definitions (cached).
    pub fn analysis(&mut self) -> &Analysis {
        if self.analysed_text != self.text {
            self.analysis = Analysis::with(&self.text, &self.env, self.id);
            self.analysed_text.clone_from(&self.text);
            self.analysed_env = self.env.clone();
        } else if !Arc::ptr_eq(&self.analysed_env, &self.env) {
            self.analysis.reclassify(&self.env, self.id);
            self.analysed_env = self.env.clone();
        }
        &self.analysis
    }

    /// The parameter this row's slider sets and its current value (`a = 2`).
    pub fn slider_value(&mut self) -> Option<(String, f64)> {
        let def = self.analysis().def()?;
        if !def.slider {
            return None;
        }
        let name = def.name.clone();
        match def.status {
            Some(DefStatus::Value(v)) => Some((name, v)),
            _ => None,
        }
    }

    /// Sets a slider row's value by rewriting its text (`a = 2.5`), so the text stays the source of truth.
    pub fn set_slider_value(&mut self, name: &str, v: f64) {
        let (lo, hi, step) = self.slider.range(v);
        let shown = crate::scene::display_name(name);
        self.text = format!("{shown} = {}", slider_value_text(v, lo, hi, step));
    }
}

/// Global display toggles (D-30), plus the viewer's accessibility preferences (D-56; not saved in graph files).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Display {
    pub show_box: bool,
    pub show_labels: bool,
    pub show_axes: bool,
    pub show_grid: bool,
    /// Curves and points where plots meet (D-71: on by default).
    pub show_intersections: bool,
    /// Lit shading for surfaces whose row says "Auto" (D-34: off by default).
    pub lit: bool,
    /// Row and axis colours (a preference of the viewer, set by the app each frame).
    pub scheme: ColorScheme,
    /// Stronger box, grid and label lines (a preference of the viewer, set by the app each frame).
    pub high_contrast: bool,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            show_box: true,
            show_labels: true,
            show_axes: true,
            show_grid: true,
            show_intersections: true,
            lit: false,
            scheme: ColorScheme::Standard,
            high_contrast: false,
        }
    }
}

/// Colours for rows and axes (D-56).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ColorScheme {
    #[default]
    Standard,
    /// Okabe–Ito colours, told apart with any common colour-vision deficiency.
    ColorBlindSafe,
}

/// Okabe–Ito versions of [`PALETTE`], in the same order (red → vermillion, blue, green → bluish green, …).
pub const PALETTE_COLOR_BLIND: [Color32; 6] = [
    Color32::from_rgb(0xd5, 0x5e, 0x00), // vermillion
    Color32::from_rgb(0x00, 0x72, 0xb2), // blue
    Color32::from_rgb(0x00, 0x9e, 0x73), // bluish green
    Color32::from_rgb(0xcc, 0x79, 0xa7), // reddish purple
    Color32::from_rgb(0xe6, 0x9f, 0x00), // orange
    Color32::from_rgb(0x56, 0xb4, 0xe9), // sky blue
];

impl ColorScheme {
    pub fn palette(self) -> &'static [Color32; 6] {
        match self {
            ColorScheme::Standard => &PALETTE,
            ColorScheme::ColorBlindSafe => &PALETTE_COLOR_BLIND,
        }
    }

    /// Colours of the x, y and z axes (gizmo, traces).
    pub fn axis_colors(self) -> [Color32; 3] {
        match self {
            ColorScheme::Standard => [
                Color32::from_rgb(0xd9, 0x48, 0x48),
                Color32::from_rgb(0x3c, 0xa0, 0x4c),
                Color32::from_rgb(0x3a, 0x76, 0xd6),
            ],
            ColorScheme::ColorBlindSafe => [
                Color32::from_rgb(0xd5, 0x5e, 0x00),
                Color32::from_rgb(0x00, 0x9e, 0x73),
                Color32::from_rgb(0x00, 0x72, 0xb2),
            ],
        }
    }

    /// The colour in this scheme for a colour from the other scheme's palette (same position); other colours
    /// (picked by hand) stay.
    pub fn convert(self, c: Color32) -> Color32 {
        let other = match self {
            ColorScheme::Standard => &PALETTE_COLOR_BLIND,
            ColorScheme::ColorBlindSafe => &PALETTE,
        };
        other
            .iter()
            .position(|p| *p == c)
            .map_or(c, |i| self.palette()[i])
    }
}

#[derive(Clone, Debug)]
pub struct Document {
    pub rows: Vec<ExprRow>,
    next_id: u64,
    pub view_box: ViewBox,
    pub display: Display,
    /// Parameters and functions defined by the rows (IN-9), shared with every row.
    env: Arc<Env>,
}

impl Default for Document {
    fn default() -> Self {
        let mut d = Self {
            rows: Vec::new(),
            next_id: 0,
            view_box: ViewBox::default(),
            display: Display::default(),
            env: Arc::default(),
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

    /// Uses `scheme` for row and axis colours: rows with a palette colour of the other scheme switch to this one
    /// (D-56). Cheap; the app calls it every frame with the viewer's preference.
    pub fn apply_scheme(&mut self, scheme: ColorScheme, high_contrast: bool) {
        self.display.high_contrast = high_contrast;
        self.display.scheme = scheme;
        for r in &mut self.rows {
            r.color = scheme.convert(r.color);
        }
    }

    /// A document with the given rows (ids are reassigned in order), ranges and display toggles.
    pub fn from_parts(rows: Vec<ExprRow>, view_box: ViewBox, display: Display) -> Self {
        let mut d = Self {
            rows,
            next_id: 0,
            view_box,
            display,
            env: Arc::default(),
        };
        for r in &mut d.rows {
            r.id = d.next_id;
            d.next_id += 1;
        }
        if d.rows.is_empty() {
            d.push_row("");
        }
        d.sync_env();
        d
    }

    /// Works out the rows' definitions again and hands them to every row (rows re-classify only when something
    /// changed). Call after editing rows; the app calls it every frame. Returns whether the definitions changed.
    pub fn sync_env(&mut self) -> bool {
        let defs: Vec<_> = self
            .rows
            .iter_mut()
            .filter_map(|r| {
                let id = r.id;
                r.analysis()
                    .statement()
                    .and_then(definition)
                    .map(|d| (id, d))
            })
            .collect();
        let env = build_env(&defs);
        let changed = *self.env != env;
        if changed {
            self.env = Arc::new(env);
        }
        for r in &mut self.rows {
            if !Arc::ptr_eq(&r.env, &self.env) {
                r.env = self.env.clone();
            }
        }
        changed
    }

    pub fn env(&self) -> &Env {
        &self.env
    }

    /// Adds a slider row `name = 1` for each name after row `after` (D-57); returns the new rows' ids.
    pub fn add_sliders(&mut self, after: u64, names: &[String]) -> Vec<u64> {
        let mut at = self.index_of(after).map_or(self.rows.len(), |i| i + 1);
        let mut ids = Vec::new();
        for n in names {
            if self.env.defines(n) {
                continue;
            }
            let text = format!("{} = 1", crate::scene::display_name(n));
            ids.push(self.insert_row(at, &text));
            at += 1;
        }
        self.sync_env();
        ids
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
    // REQ: UI-5, IN-9
    use super::*;

    #[test]
    fn analysis_states() {
        assert!(matches!(Analysis::of("  "), Analysis::Empty));
        assert!(matches!(Analysis::of("x +"), Analysis::ParseError(_)));
        let a = Analysis::of("x^2 + y^2 + z^2 = 1");
        assert!(a.error().is_none());
        assert!(matches!(a.plot(), Some(Plot::Implicit { .. })));
        // A definition on its own draws nothing and isn't an error (IN-9).
        let a = Analysis::of("a = 2");
        assert!(a.error().is_none(), "{:?}", a.error());
        assert!(a.plot().is_none());
        assert_eq!(
            a.def().map(|d| (d.name.as_str(), d.slider)),
            Some(("a", true))
        );
        assert!(Analysis::of("x +").error().is_some());
        let a = Analysis::of("z = a x + b");
        assert_eq!(a.undefined(), ["a", "b"]);
        assert_eq!(a.error().as_deref(), Some("'a' and 'b' are not defined"));
    }

    fn doc(rows: &[&str]) -> Document {
        let mut d = Document::default();
        d.rows[0].text = rows[0].into();
        for r in &rows[1..] {
            d.push_row(r);
        }
        d.sync_env();
        d
    }

    #[test]
    fn rows_use_the_graphs_parameters_and_functions() {
        // REQ: IN-9, D-59
        let mut d = doc(&[
            "z = a x^2 + f(x, y)",
            "a = 2",
            "f(x, y) = x y",
            "b = 3a",
            "g(t) = t^2",
        ]);
        assert!(
            d.rows[0].analysis().error().is_none(),
            "{:?}",
            d.rows[0].analysis().error()
        );
        let Some(Plot::Explicit { expr, .. }) = d.rows[0].analysis().plot().cloned() else {
            panic!("{:?}", d.rows[0].analysis().plot());
        };
        assert_eq!(expr, nablab_math::parse_expr("2 x^2 + x y").unwrap());
        // f(x, y) is drawn too; g(t) only defines; b shows its value.
        assert!(matches!(
            d.rows[2].analysis().plot(),
            Some(Plot::Explicit { .. })
        ));
        assert!(d.rows[4].analysis().plot().is_none());
        assert_eq!(
            d.rows[3].analysis().def().and_then(|d| d.status.clone()),
            Some(DefStatus::Value(6.0))
        );
        assert_eq!(d.rows[1].slider_value(), Some(("a".into(), 2.0)));
        assert_eq!(d.rows[3].slider_value(), None);
        // Moving the slider rewrites the row and every row that uses it follows.
        d.rows[1].set_slider_value("a", -1.25);
        assert_eq!(d.rows[1].text, "a = -1.25");
        assert!(d.sync_env());
        let Some(Plot::Explicit { expr, .. }) = d.rows[0].analysis().plot().cloned() else {
            panic!();
        };
        let tape = nablab_math::Tape::compile(&expr, &["x", "y"]).unwrap();
        assert_eq!(tape.eval::<f64>(&[2.0, 3.0]), -1.25 * 4.0 + 6.0);
        assert!(!d.sync_env(), "nothing changed");
    }

    #[test]
    fn undefined_names_get_sliders() {
        // REQ: D-57
        let mut d = doc(&["z = k sin(m x)", ""]);
        assert_eq!(d.rows[0].analysis().undefined(), ["k", "m"]);
        let ids = d.add_sliders(d.rows[0].id, &["k".into(), "m".into()]);
        assert_eq!(ids.len(), 2);
        let texts: Vec<&str> = d.rows.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["z = k sin(m x)", "k = 1", "m = 1", ""]);
        assert!(d.rows[0].analysis().error().is_none());
        // Greek names are written as symbols; names already defined are skipped.
        let mut d = doc(&["z = α x + k", "k = 2"]);
        assert_eq!(d.rows[0].analysis().undefined(), ["alpha"]);
        d.add_sliders(d.rows[0].id, &["alpha".into(), "k".into()]);
        assert_eq!(d.rows[1].text, "α = 1");
        assert_eq!(d.rows.len(), 3);
    }

    #[test]
    fn sliders_animate_back_and_forth() {
        // REQ: D-58
        let mut s = Slider::default();
        assert_eq!(s.range(3.0), (-10.0, 10.0, None));
        assert_eq!(s.range(12.0), (-10.0, 12.0, None));
        s.min = "0".into();
        s.max = "2pi".into();
        let (lo, hi, _) = s.range(1.0);
        assert_eq!((lo, hi), (0.0, std::f64::consts::TAU));
        // One sweep takes SWEEP_SECONDS at speed 1, then the value turns back.
        let mut v = 0.0;
        let frames = (Slider::SWEEP_SECONDS * 60.0) as usize;
        for _ in 0..frames + 30 {
            v = s.advance(v, 1.0 / 60.0);
        }
        assert_eq!(s.direction, -1.0);
        assert!(
            (v - (hi - (hi - lo) / Slider::SWEEP_SECONDS * 0.5)).abs() < 1e-9,
            "{v}"
        );
        // With a step, shown values sit on the grid but slow animations still move.
        let mut s = Slider {
            step: "1".into(),
            speed: 0.25,
            ..Default::default()
        };
        let mut v = 0.0;
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..600 {
            v = s.advance(v, 1.0 / 60.0);
            assert_eq!(v, v.round());
            seen.insert(v as i64);
        }
        assert!(seen.len() > 5, "{seen:?}");
    }

    #[test]
    fn colour_schemes_swap_palette_colours_only() {
        // REQ: D-56
        let cb = ColorScheme::ColorBlindSafe;
        for (i, c) in PALETTE.iter().enumerate() {
            assert_eq!(cb.convert(*c), PALETTE_COLOR_BLIND[i]);
            assert_eq!(ColorScheme::Standard.convert(PALETTE_COLOR_BLIND[i]), *c);
        }
        let mine = Color32::from_rgb(1, 2, 3);
        assert_eq!(cb.convert(mine), mine);
        let mut d = doc(&["z = x", "z = y"]);
        d.rows[1].color = mine;
        d.apply_scheme(cb, true);
        assert_eq!(d.rows[0].color, PALETTE_COLOR_BLIND[0]);
        assert_eq!(d.rows[1].color, mine);
        assert!(d.display.high_contrast);
        assert_ne!(cb.axis_colors(), ColorScheme::Standard.axis_colors());
    }

    #[test]
    fn slider_values_are_written_briefly() {
        assert_eq!(slider_value_text(2.0, -10.0, 10.0, None), "2");
        assert_eq!(slider_value_text(1.23456, -10.0, 10.0, None), "1.23");
        assert_eq!(slider_value_text(0.123456, 0.0, 1.0, None), "0.123");
        assert_eq!(slider_value_text(2.5, 0.0, 10.0, Some(0.5)), "2.5");
        assert_eq!(slider_value_text(-0.0001, -10.0, 10.0, None), "0");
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
