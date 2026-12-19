//! Decides what a statement plots (overview §6.1).
//!
//! Coordinate conventions (D-03): `r` = √(x²+y²) (cylindrical), `rho` = √(x²+y²+z²) (spherical),
//! `theta` = angle around z from +x, `phi` = angle down from +z. Parametric tuples use `t`
//! (curves) or `u`, `v` (surfaces).

use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};
use std::fmt;

use crate::ast::{BinOp, Chain, Expr, Path, Rel, Statement, Surface};
use crate::defs::{Definition, Env, ResolveError, UserFn, definition, resolve};
use crate::diff::{DiffError, expand_derivatives, expand_statement, statement_has_derivatives};
use crate::names::Func;
use crate::num::Dual;
use crate::tape::{CompileError, Tape};

/// Cartesian axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub fn name(self) -> &'static str {
        match self {
            Axis::X => "x",
            Axis::Y => "y",
            Axis::Z => "z",
        }
    }

    /// The two other axes, in (x, y, z) order.
    pub fn others(self) -> [Axis; 2] {
        match self {
            Axis::X => [Axis::Y, Axis::Z],
            Axis::Y => [Axis::X, Axis::Z],
            Axis::Z => [Axis::X, Axis::Y],
        }
    }
}

/// Parameter range; `None` bounds are filled in by the view (e.g. the axis limits).
pub type Range = (Option<f64>, Option<f64>);

/// What a statement draws.
#[derive(Debug, Clone, PartialEq)]
pub enum Plot {
    /// `dep = expr(other two axes)`; a missing axis means the surface is extruded along it.
    Explicit {
        dep: Axis,
        expr: Expr,
    },
    /// Zero set of `f(x, y, z)`.
    Implicit {
        f: Expr,
    },
    /// `(x(t), y(t), z(t))`.
    ParametricCurve {
        param: String,
        comps: [Expr; 3],
        range: Range,
    },
    /// `(x(u,v), y(u,v), z(u,v))`; also used for `r = f(θ, z)`, `ρ = f(θ, φ)`, `z = f(r, θ)`.
    ParametricSurface {
        params: [String; 2],
        comps: [Expr; 3],
        ranges: [Range; 2],
    },
    Point([f64; 3]),
    /// Line `point + s·dir` (from two plane equations).
    Line {
        point: [f64; 3],
        dir: [f64; 3],
    },
    /// `slice <plane>`: plane `normal · p = offset`.
    Slice {
        normal: [f64; 3],
        offset: f64,
    },
    /// Constant expression: show its value.
    Value(f64),
    /// Inequality region (IN-10, D-75): the points where every bound's `level ≤ 0` (`< 0` when strict).
    Region {
        bounds: Vec<Bound>,
    },
    /// A vector field `F(x, y, z) = (P, Q, R)` (D-83), also `∇f` and `curl(F)` rows; Cartesian components (a
    /// 2-component field has R = 0).
    VectorField {
        comps: [Expr; 3],
    },
    /// `integrate f over <region>` (D-80): `f` (Cartesian) over the region's bounds. `double` when neither uses z:
    /// ∬_D f dA over a region D of the xy-plane, else ∭_E f dV.
    Integral {
        integrand: Expr,
        bounds: Vec<Bound>,
        double: bool,
    },
    /// `integrate f along <path>` (D-86): ∫ F·dr for a vector field, ∫ f ds for a function (Cartesian).
    LineIntegral {
        integrand: LineIntegrand,
        path: CurvePath,
    },
    /// `integrate f across <surface>` (D-89): ∬ F·n dS for a vector field (`Work` holds F), ∬ f dS for a function.
    SurfaceIntegral {
        integrand: LineIntegrand,
        surface: SurfacePlot,
    },
}

/// The surface of a surface integral (D-89), with its normal: r_u × r_v, towards +dep for a graph, outward for a
/// boundary.
#[derive(Debug, Clone, PartialEq)]
pub enum SurfacePlot {
    /// `(x(u,v), y(u,v), z(u,v))` over `ranges[0]` × `ranges[1]` (parameters in alphabetical order).
    Parametric {
        params: [String; 2],
        comps: [Expr; 3],
        ranges: [[f64; 2]; 2],
    },
    /// `dep = expr` over the region of the other two axes where every bound holds.
    Graph {
        dep: Axis,
        expr: Expr,
        region: Vec<Bound>,
    },
    /// Every face of the solid where all bounds hold.
    Boundary { bounds: Vec<Bound> },
}

/// What a line integral adds up (D-86).
#[derive(Debug, Clone, PartialEq)]
pub enum LineIntegrand {
    /// ∫ F·dr: the work (circulation) of the field F.
    Work([Expr; 3]),
    /// ∫ f ds: f along the curve, by arc length.
    Scalar(Expr),
}

impl CurvePath {
    /// The start and end points (`None` if the curve can't be evaluated there).
    pub fn ends(&self) -> Option<([f64; 3], [f64; 3])> {
        match self {
            CurvePath::Polyline(p) => Some((*p.first()?, *p.last()?)),
            CurvePath::Curve {
                param,
                comps,
                range,
            } => {
                let tapes: Vec<Tape> = comps
                    .iter()
                    .map(|c| Tape::compile(c, &[param.as_str()]).ok())
                    .collect::<Option<_>>()?;
                let at =
                    |t: f64| -> [f64; 3] { std::array::from_fn(|k| tapes[k].eval::<f64>(&[t])) };
                Some((at(range[0]), at(range[1])))
            }
        }
    }

    /// Whether the curve ends where it starts (∮, D-86).
    pub fn is_closed(&self) -> bool {
        let Some((a, b)) = self.ends() else {
            return false;
        };
        let scale = a.iter().chain(&b).fold(1.0f64, |m, v| m.max(v.abs()));
        let gap = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt();
        gap.is_finite() && gap <= 1e-9 * scale
    }
}

/// The curve of a line integral (D-86), oriented from its start to its end.
#[derive(Debug, Clone, PartialEq)]
pub enum CurvePath {
    /// `(x(t), y(t), z(t))` for `range[0] ≤ t ≤ range[1]`.
    Curve {
        param: String,
        comps: [Expr; 3],
        range: [f64; 2],
    },
    /// Straight segments through the points.
    Polyline(Vec<[f64; 3]>),
}

/// One inequality of a region: `level(x, y, z) ≤ 0` (Cartesian), and the surface `level = 0` as a plot (explicit,
/// implicit or a polar parametric form) for drawing the region's boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct Bound {
    pub level: Expr,
    pub surface: Plot,
    pub strict: bool,
}

/// Why a statement cannot be plotted.
#[derive(Debug, Clone, PartialEq)]
pub enum Diagnostic {
    UnknownVariable(String),
    /// The row defines a parameter or a function (of inputs other than x and y) and draws nothing itself.
    Definition(String),
    /// Names used but defined nowhere (sorted; the row offers sliders for them, D-57).
    Undefined(Vec<String>),
    /// A problem with the definitions the row uses.
    Resolve(ResolveError),
    /// An inequality where only equations make sense (slices, lines).
    InequalityNotSupported,
    /// `=` mixed with `<`, `≤`, `>`, `≥` in one chain.
    MixedRelations,
    /// `1 = 2`
    NeverTrue,
    /// `1 = 1`
    AlwaysTrue,
    /// Expression in z (or 3 variables) without `=`.
    MissingEquals,
    /// `t`, `u`, `v` used outside a tuple.
    ParameterOutsideTuple(String),
    /// Tuple with x/y/z inside, or mixed parameters.
    BadTuple(String),
    WrongTupleSize(usize),
    VectorArithmetic,
    NotAPlane,
    /// Two equations that are not two non-parallel planes.
    NotALine,
    TooManyEquations,
    Compile(CompileError),
    /// A derivative that can't be taken (D-08).
    Derivative(DiffError),
    /// `∇f`: a vector field (plotting them comes with the vector-calculus tools).
    VectorField,
    /// `integrate … over` something that isn't a region of inequalities.
    NotARegion,
    /// `integrate … along` something that isn't a curve (D-86).
    NotACurve,
    /// A line integral's parameter range that isn't `a <= t <= b` with numbers.
    BadParameterRange(String),
    /// `from P to Q` with a P or Q that isn't a point.
    NotAPoint,
    /// `integrate … across` something that isn't a surface (D-89).
    NotASurface,
    /// `z = f` without `over <region>`, or a region using z.
    GraphRegion(String),
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Diagnostic::*;
        match self {
            UnknownVariable(v) => write!(f, "Unknown variable '{v}'"),
            Definition(v) => write!(f, "defines {v}"),
            Undefined(names) => write!(f, "{} not defined", crate::defs::undefined_phrase(names)),
            Resolve(e) => write!(f, "{e}"),
            InequalityNotSupported => write!(f, "Only an equation (=) works here"),
            MixedRelations => write!(f, "A region uses only <, ≤, >, ≥ (like 0 ≤ z ≤ 1), not ="),
            NeverTrue => write!(f, "This equation is never true"),
            AlwaysTrue => write!(f, "This equation is always true"),
            MissingEquals => write!(f, "Add '=' to make an equation, e.g. … = 0"),
            ParameterOutsideTuple(v) => {
                write!(
                    f,
                    "'{v}' is a parameter: use it inside (x(t), y(t), z(t)) tuples"
                )
            }
            BadTuple(why) => write!(f, "{why}"),
            WrongTupleSize(n) => write!(f, "Points and curves need 3 coordinates, got {n}"),
            VectorArithmetic => write!(f, "Arithmetic on points/vectors is coming later"),
            NotAPlane => write!(
                f,
                "A slice needs a plane, e.g. slice z = 0 or slice x + y = 1"
            ),
            NotALine => write!(
                f,
                "A line needs two non-parallel plane equations, e.g. x = 1, y = 2"
            ),
            TooManyEquations => write!(f, "Use at most two comma-separated equations (a line)"),
            Compile(e) => write!(f, "{e}"),
            Derivative(e) => write!(f, "{e}"),
            VectorField => write!(
                f,
                "This isn't a vector: a field is written F(x, y, z) = (P, Q, R)"
            ),
            NotARegion => write!(
                f,
                "After 'over', give the region with <, ≤, >, ≥, e.g. x^2 + y^2 <= 4"
            ),
            NotACurve => write!(
                f,
                "After 'along', give a curve, e.g. (cos t, sin t, 0), 0 <= t <= 2pi, or from (0, 0, 0) to (1, 2, 3)"
            ),
            BadParameterRange(p) => write!(
                f,
                "Give the range of {p} with numbers at both ends, e.g. 0 <= {p} <= 2pi"
            ),
            NotAPoint => write!(
                f,
                "After 'from' and 'to', give points with numbers, e.g. from (0, 0, 0) to (1, 2, 3)"
            ),
            NotASurface => write!(
                f,
                "After 'across', give a surface: (u, v, u v), 0 <= u <= 1, 0 <= v <= 1, or z = x y over x^2 + y^2 <= 1, or boundary of x^2 + y^2 + z^2 <= 4"
            ),
            GraphRegion(why) => write!(f, "{why}"),
        }
    }
}

impl From<CompileError> for Diagnostic {
    fn from(e: CompileError) -> Self {
        Diagnostic::Compile(e)
    }
}

const CART: [&str; 3] = ["x", "y", "z"];
const COORD: [&str; 4] = ["r", "rho", "theta", "phi"];
const PARAMS: [&str; 3] = ["t", "u", "v"];

/// Names with a fixed meaning (coordinates and tuple parameters), which can't be defined or called.
pub fn is_reserved_var(v: &str) -> bool {
    is_cart(v) || is_coord(v) || is_param(v)
}

fn is_cart(v: &str) -> bool {
    CART.contains(&v)
}
fn is_coord(v: &str) -> bool {
    COORD.contains(&v)
}
fn is_param(v: &str) -> bool {
    PARAMS.contains(&v)
}

fn sq(e: Expr) -> Expr {
    Expr::pow(e, Expr::Num(2.0))
}

/// Cartesian expression for a coordinate variable.
fn coord_expr(name: &str) -> Expr {
    let (x, y, z) = (Expr::var("x"), Expr::var("y"), Expr::var("z"));
    match name {
        "r" => Expr::call1(Func::Sqrt, Expr::add(sq(x), sq(y))),
        "rho" => Expr::call1(Func::Sqrt, Expr::add(Expr::add(sq(x), sq(y)), sq(z))),
        "theta" => Expr::Call(Func::Atan2, vec![y, x]),
        "phi" => Expr::call1(Func::Acos, Expr::div(z, coord_expr("rho"))),
        _ => Expr::var(name),
    }
}

/// Rewrites r, ρ, θ, φ into x, y, z.
pub fn to_cartesian(e: &Expr) -> Expr {
    let mut out = e.clone();
    for c in COORD {
        if out.free_vars().contains(c) {
            out = out.substitute(c, &coord_expr(c));
        }
    }
    out
}

/// Classifies one expression-list row.
pub fn classify(stmt: &Statement) -> Result<Plot, Diagnostic> {
    classify_with(stmt, &Env::default())
}

/// Classifies a row given the graph's definitions (IN-9): parameters become numbers, functions are inlined.
/// A definition row gives [`Diagnostic::Definition`], except a function of x and y, which is drawn as
/// z = f(x, y) (D-59).
pub fn classify_with(stmt: &Statement, env: &Env) -> Result<Plot, Diagnostic> {
    let surface;
    let stmt = match definition(stmt) {
        Some(Definition::Function { name, params, body }) => {
            let f = UserFn { params, body };
            // A function of x, y, z whose value is a vector is a vector field (D-83).
            if f.params
                .iter()
                .all(|p| matches!(p.as_str(), "x" | "y" | "z"))
            {
                let bare = Statement::Relations(vec![Chain {
                    first: f.body.clone(),
                    rest: Vec::new(),
                }]);
                if let Ok(resolved) = resolve(&bare, env)
                    && let Some(field) = as_field(&resolved.statement)
                {
                    if !resolved.undefined.is_empty() {
                        return Err(Diagnostic::Undefined(resolved.undefined));
                    }
                    return field;
                }
            }
            if !f.is_surface() {
                return Err(Diagnostic::Definition(name));
            }
            surface = Statement::Relations(vec![Chain::relation(Expr::var("z"), Rel::Eq, f.body)]);
            &surface
        }
        Some(def) => return Err(Diagnostic::Definition(def.name().to_owned())),
        None => stmt,
    };
    let resolved = resolve(stmt, env).map_err(|e| match e {
        ResolveError::Derivative(d) => Diagnostic::Derivative(d),
        other => Diagnostic::Resolve(other),
    })?;
    if !resolved.undefined.is_empty() {
        return Err(Diagnostic::Undefined(resolved.undefined));
    }
    classify_unresolved(&resolved.statement)
}

/// A bare vector (`(P, Q, R)`, `∇f`, `curl(F)`) as a vector field; `None` when the statement isn't one.
fn as_field(stmt: &Statement) -> Option<Result<Plot, Diagnostic>> {
    let Statement::Relations(chains) = stmt else {
        return None;
    };
    let [c] = chains.as_slice() else {
        return None;
    };
    if c.is_relation() || !matches!(c.first, Expr::Tuple(_) | Expr::Grad(_) | Expr::Curl(_)) {
        return None;
    }
    Some((|| {
        let e = expand_derivatives(&c.first).map_err(Diagnostic::Derivative)?;
        let e = to_cartesian(&e);
        let Expr::Tuple(items) = &e else {
            return Err(Diagnostic::VectorField);
        };
        for v in e.free_vars() {
            if !is_cart(&v) {
                return Err(if is_param(&v) {
                    Diagnostic::ParameterOutsideTuple(v)
                } else {
                    Diagnostic::UnknownVariable(v)
                });
            }
        }
        let comps = match items.as_slice() {
            [p, q] => [p.clone(), q.clone(), Expr::num(0.0)],
            [p, q, r] => [p.clone(), q.clone(), r.clone()],
            _ => return Err(Diagnostic::WrongTupleSize(items.len())),
        };
        for c in &comps {
            Tape::compile(c, &["x", "y", "z"])?;
        }
        Ok(Plot::VectorField { comps })
    })())
}

fn classify_unresolved(stmt: &Statement) -> Result<Plot, Diagnostic> {
    // `∇f` and `curl(F)` rows are vector fields (D-83). (A bare tuple in x, y, z stays an error: fields are
    // named, `F(x, y, z) = (…)`.)
    if let Statement::Relations(chains) = stmt
        && let [c] = chains.as_slice()
        && !c.is_relation()
        && matches!(c.first, Expr::Grad(_) | Expr::Curl(_))
        && let Some(field) = as_field(stmt)
    {
        return field;
    }
    if statement_has_derivatives(stmt) {
        let expanded = expand_statement(stmt).map_err(Diagnostic::Derivative)?;
        return classify_expanded(&expanded);
    }
    classify_expanded(stmt)
}

fn classify_expanded(stmt: &Statement) -> Result<Plot, Diagnostic> {
    match stmt {
        Statement::Slice(chain) => {
            let (lhs, rhs) = single_equation(chain)?;
            let (normal, offset) = plane_of(lhs, rhs).ok_or(Diagnostic::NotAPlane)?;
            Ok(Plot::Slice { normal, offset })
        }
        Statement::Integrate { integrand, region } => classify_integral(integrand, region),
        Statement::LineIntegral { integrand, path } => classify_line_integral(integrand, path),
        Statement::SurfaceIntegral { integrand, surface } => {
            classify_surface_integral(integrand, surface)
        }
        Statement::Relations(chains) => match chains.as_slice() {
            [one] => classify_chain(one),
            [a, b] => line_of(a, b),
            _ => Err(Diagnostic::TooManyEquations),
        },
    }
}

fn single_equation(chain: &Chain) -> Result<(&Expr, &Expr), Diagnostic> {
    match chain.rest.as_slice() {
        [(Rel::Eq, rhs)] => Ok((&chain.first, rhs)),
        [] => Err(Diagnostic::MissingEquals),
        [(Rel::Eq, _), ..] => Err(Diagnostic::TooManyEquations),
        _ => Err(Diagnostic::InequalityNotSupported),
    }
}

fn check_vars(vars: &BTreeSet<String>, allow_params: bool) -> Result<(), Diagnostic> {
    for v in vars {
        if is_cart(v) || is_coord(v) {
            continue;
        }
        if is_param(v) {
            if !allow_params {
                return Err(Diagnostic::ParameterOutsideTuple(v.clone()));
            }
            continue;
        }
        return Err(Diagnostic::UnknownVariable(v.clone()));
    }
    Ok(())
}

fn classify_chain(chain: &Chain) -> Result<Plot, Diagnostic> {
    if !chain.is_relation() {
        return classify_bare(&chain.first);
    }
    if chain.rest.iter().any(|(r, _)| *r != Rel::Eq) {
        return classify_region(chain);
    }
    let (lhs, rhs) = single_equation(chain)?;
    classify_equation(lhs, rhs)
}

/// `a < b ≤ c …` (D-75): every link of the chain is an inequality; each one in x, y, z is a bound of the region,
/// constant ones must hold.
fn classify_region(chain: &Chain) -> Result<Plot, Diagnostic> {
    if chain.rest.iter().any(|(r, _)| *r == Rel::Eq) {
        return Err(Diagnostic::MixedRelations);
    }
    // Trailing restrictions that are inequalities become bounds too, so the cut is closed by a face:
    // `x² + y² + z² < 36 {x ≥ 0}` is a half ball with its flat side.
    let mut chain = chain.clone();
    let mut extra: Vec<Chain> = Vec::new();
    if let Some((_, last)) = chain.rest.last_mut() {
        // `{a}{b}` at the end: the parser hoisted only the last one; take them off one by one.
        while let Some(r) = crate::parser::take_trailing_restriction(last) {
            match &r {
                Expr::Piecewise {
                    cases,
                    otherwise: None,
                } if cases.len() == 1
                    && cases[0].0.is_relation()
                    && cases[0].0.rest.iter().all(|(rel, _)| *rel != Rel::Eq) =>
                {
                    extra.push(cases[0].0.clone());
                }
                _ => {
                    let body = std::mem::replace(last, Expr::Num(0.0));
                    *last = Expr::mul(body, r);
                    break;
                }
            }
        }
    }
    let mut bounds = Vec::new();
    for c in &extra {
        if let Plot::Region { bounds: b } = classify_region(c)? {
            bounds.extend(b);
        }
    }
    let chain = &chain;
    let mut lhs = &chain.first;
    for (rel, rhs) in &chain.rest {
        let (lo, hi) = match rel {
            Rel::Lt | Rel::Le => (lhs, rhs),
            _ => (rhs, lhs),
        };
        let surface = match classify_equation(lo, hi) {
            Ok(p) => p,
            Err(Diagnostic::AlwaysTrue | Diagnostic::NeverTrue) => {
                // Constant: `1 < 2` holds everywhere (drop it), `2 < 1` nowhere.
                let a = Tape::compile(lo, &[])?.eval::<f64>(&[]);
                let b = Tape::compile(hi, &[])?.eval::<f64>(&[]);
                let holds = if matches!(rel, Rel::Lt | Rel::Gt) {
                    a < b
                } else {
                    a <= b
                };
                if !holds {
                    return Err(Diagnostic::NeverTrue);
                }
                lhs = rhs;
                continue;
            }
            Err(e) => return Err(e),
        };
        if !matches!(
            surface,
            Plot::Explicit { .. } | Plot::Implicit { .. } | Plot::ParametricSurface { .. }
        ) {
            return Err(Diagnostic::InequalityNotSupported);
        }
        bounds.push(Bound {
            level: Expr::sub(to_cartesian(lo), to_cartesian(hi)),
            surface,
            strict: matches!(rel, Rel::Lt | Rel::Gt),
        });
        lhs = rhs;
    }
    if bounds.is_empty() {
        return Err(Diagnostic::AlwaysTrue);
    }
    Ok(Plot::Region { bounds })
}

/// `integrate f over <region>` (D-80).
fn classify_integral(integrand: &Expr, region: &[Chain]) -> Result<Plot, Diagnostic> {
    let mut bounds = Vec::new();
    for c in region {
        if !c.is_relation() || c.rest.iter().any(|(r, _)| *r == Rel::Eq) {
            return Err(Diagnostic::NotARegion);
        }
        match classify_region(c) {
            Ok(Plot::Region { bounds: b }) => bounds.extend(b),
            // `0 <= 1`: holds everywhere.
            Err(Diagnostic::AlwaysTrue) => {}
            Err(e) => return Err(e),
            Ok(_) => return Err(Diagnostic::NotARegion),
        }
    }
    if bounds.is_empty() {
        return Err(Diagnostic::NotARegion);
    }
    if matches!(integrand, Expr::Tuple(_)) {
        return Err(Diagnostic::VectorArithmetic);
    }
    let vars = integrand.free_vars();
    check_vars(&vars, false)?;
    let integrand = to_cartesian(integrand);
    let uses_z = |e: &Expr| e.free_vars().contains("z");
    let double = !uses_z(&integrand) && !bounds.iter().any(|b| uses_z(&b.level));
    Tape::compile(&integrand, &["x", "y", "z"])?;
    Ok(Plot::Integral {
        integrand,
        bounds,
        double,
    })
}

fn classify_line_integral(integrand: &Expr, path: &Path) -> Result<Plot, Diagnostic> {
    let integrand = field_or_function(integrand)?;
    let constant = |e: &Expr| -> Result<f64, Diagnostic> {
        let v = Tape::compile(e, &[])?.eval::<f64>(&[]);
        Ok(v)
    };
    // Two coordinates: a curve in the xy-plane.
    let three = |items: &[Expr]| -> Option<[Expr; 3]> {
        match items {
            [a, b] => Some([a.clone(), b.clone(), Expr::num(0.0)]),
            [a, b, c] => Some([a.clone(), b.clone(), c.clone()]),
            _ => None,
        }
    };
    let path = match path {
        Path::Points(points) => {
            let mut out = Vec::new();
            for p in points {
                let Some(items) = restricted_tuple(p).and_then(|i| three(&i)) else {
                    return Err(Diagnostic::NotAPoint);
                };
                let mut q = [0.0; 3];
                for (k, c) in items.iter().enumerate() {
                    if !c.free_vars().is_empty() {
                        return Err(Diagnostic::NotAPoint);
                    }
                    q[k] = constant(c)?;
                }
                if !q.iter().all(|v| v.is_finite()) {
                    return Err(Diagnostic::NotAPoint);
                }
                out.push(q);
            }
            CurvePath::Polyline(out)
        }
        Path::Curve { curve, range } => {
            let Some(comps) = restricted_tuple(curve).and_then(|i| three(&i)) else {
                return Err(Diagnostic::NotACurve);
            };
            let params = tuple_params(&comps)?;
            let [param] = params.as_slice() else {
                return Err(if params.is_empty() {
                    Diagnostic::NotACurve
                } else {
                    Diagnostic::BadTuple(
                        "A curve has one parameter (like t): two make a surface".into(),
                    )
                });
            };
            let range = match range {
                None => [0.0, 1.0],
                Some(c) => match param_range(c)? {
                    (p, r) if p == *param => r,
                    _ => return Err(Diagnostic::BadParameterRange(param.clone())),
                },
            };
            for c in &comps {
                Tape::compile(c, &[param.as_str()])?;
            }
            CurvePath::Curve {
                param: param.clone(),
                comps,
                range,
            }
        }
    };
    Ok(Plot::LineIntegral { integrand, path })
}

fn classify_surface_integral(integrand: &Expr, surface: &Surface) -> Result<Plot, Diagnostic> {
    let integrand = field_or_function(integrand)?;
    // A list of inequality chains as bounds (`0 <= 1` holds everywhere and is dropped).
    let bounds_of = |chains: &[Chain]| -> Result<Vec<Bound>, Diagnostic> {
        let mut bounds = Vec::new();
        for c in chains {
            if !c.is_relation() || c.rest.iter().any(|(r, _)| *r == Rel::Eq) {
                return Err(Diagnostic::NotARegion);
            }
            match classify_region(c) {
                Ok(Plot::Region { bounds: b }) => bounds.extend(b),
                Err(Diagnostic::AlwaysTrue) => {}
                Err(e) => return Err(e),
                Ok(_) => return Err(Diagnostic::NotARegion),
            }
        }
        Ok(bounds)
    };
    let surface = match surface {
        Surface::Boundary(region) => {
            let bounds = bounds_of(region)?;
            if bounds.is_empty() {
                return Err(Diagnostic::NotARegion);
            }
            SurfacePlot::Boundary { bounds }
        }
        Surface::Graph { equation, region } => {
            let Ok(Plot::Explicit { dep, expr }) =
                classify_expanded(&Statement::Relations(vec![equation.clone()]))
            else {
                return Err(Diagnostic::GraphRegion(
                    "A surface after 'across' is a graph like z = f(x, y) over a region, a parametric surface, or boundary of a solid".into(),
                ));
            };
            let [a, b] = dep.others();
            if region.is_empty() {
                return Err(Diagnostic::GraphRegion(format!(
                    "Add 'over' and a region in {} and {}, e.g. over {}^2 + {}^2 <= 4",
                    a.name(),
                    b.name(),
                    a.name(),
                    b.name()
                )));
            }
            let region = bounds_of(region)?;
            if region
                .iter()
                .any(|b| b.level.free_vars().contains(dep.name()))
            {
                return Err(Diagnostic::GraphRegion(format!(
                    "The region under the graph uses only {} and {} (not {})",
                    a.name(),
                    b.name(),
                    dep.name()
                )));
            }
            SurfacePlot::Graph { dep, expr, region }
        }
        Surface::Parametric { surface, ranges } => {
            let Some(comps) = restricted_tuple(surface).and_then(|i| match i.as_slice() {
                [a, b, c] => Some([a.clone(), b.clone(), c.clone()]),
                _ => None,
            }) else {
                return Err(Diagnostic::NotASurface);
            };
            let params = tuple_params(&comps)?;
            let [p, q] = params.as_slice() else {
                return Err(if params.len() < 2 {
                    Diagnostic::BadTuple(
                        "A surface has two parameters, like (u, v, u v): one makes a curve".into(),
                    )
                } else {
                    Diagnostic::NotASurface
                });
            };
            let mut r = [[0.0, 1.0]; 2];
            for c in ranges {
                let (name, range) = param_range(c)?;
                let Some(k) = [p, q].iter().position(|n| **n == name) else {
                    return Err(Diagnostic::BadParameterRange(name));
                };
                r[k] = range;
            }
            for c in &comps {
                Tape::compile(c, &[p.as_str(), q.as_str()])?;
            }
            SurfacePlot::Parametric {
                params: [p.clone(), q.clone()],
                comps,
                ranges: r,
            }
        }
    };
    Ok(Plot::SurfaceIntegral { integrand, surface })
}

/// The parameters (t, u, v) a curve's or surface's components use, in alphabetical order; x, y, z or unknown names
/// are errors.
fn tuple_params(comps: &[Expr; 3]) -> Result<Vec<String>, Diagnostic> {
    let mut vars = BTreeSet::new();
    for c in comps {
        if c.contains_nested_tuple() {
            return Err(Diagnostic::VectorArithmetic);
        }
        vars.extend(c.free_vars());
    }
    if let Some(v) = vars.iter().find(|v| !is_param(v)) {
        return Err(if is_cart(v) || is_coord(v) {
            Diagnostic::BadTuple(format!(
                "A curve or surface is written with parameters like t (or u and v), not '{v}': e.g. (cos t, sin t, 0)"
            ))
        } else {
            Diagnostic::UnknownVariable(v.clone())
        });
    }
    Ok(vars.into_iter().collect())
}

/// `a <= t <= b` (or `b >= t >= a`) with numbers at the ends: the parameter and its range.
fn param_range(c: &Chain) -> Result<(String, [f64; 2]), Diagnostic> {
    let name = match c.rest.as_slice() {
        [(_, Expr::Var(v)), _] => v.clone(),
        _ => match &c.first {
            Expr::Var(v) => v.clone(),
            _ => "t".into(),
        },
    };
    let bad = || Diagnostic::BadParameterRange(name.clone());
    let [(r1, Expr::Var(p)), (r2, _)] = c.rest.as_slice() else {
        return Err(bad());
    };
    let (lo, hi) = match (r1, r2) {
        (Rel::Le | Rel::Lt, Rel::Le | Rel::Lt) => (&c.first, &c.rest[1].1),
        (Rel::Ge | Rel::Gt, Rel::Ge | Rel::Gt) => (&c.rest[1].1, &c.first),
        _ => return Err(bad()),
    };
    if !is_param(p) || !lo.free_vars().is_empty() || !hi.free_vars().is_empty() {
        return Err(bad());
    }
    let (a, b) = (
        Tape::compile(lo, &[])?.eval::<f64>(&[]),
        Tape::compile(hi, &[])?.eval::<f64>(&[]),
    );
    if !(a.is_finite() && b.is_finite() && a < b) {
        return Err(bad());
    }
    Ok((p.clone(), [a, b]))
}

/// What a line or surface integral adds up: a vector (∫ F·dr, ∬ F·n dS) or a function (∫ f ds, ∬ f dS), in x, y, z.
fn field_or_function(integrand: &Expr) -> Result<LineIntegrand, Diagnostic> {
    let integrand = to_cartesian(integrand);
    let vars = integrand.free_vars();
    check_vars(&vars, false)?;
    let integrand = match &integrand {
        Expr::Tuple(items) => {
            let [p, q, r] = match items.as_slice() {
                [p, q] => [p.clone(), q.clone(), Expr::num(0.0)],
                [p, q, r] => [p.clone(), q.clone(), r.clone()],
                _ => return Err(Diagnostic::WrongTupleSize(items.len())),
            };
            for c in [&p, &q, &r] {
                if c.contains_nested_tuple() || matches!(c, Expr::Tuple(_)) {
                    return Err(Diagnostic::VectorArithmetic);
                }
                Tape::compile(c, &["x", "y", "z"])?;
            }
            LineIntegrand::Work([p, q, r])
        }
        e if e.contains_nested_tuple() => return Err(Diagnostic::VectorArithmetic),
        e => {
            Tape::compile(e, &["x", "y", "z"])?;
            LineIntegrand::Scalar(e.clone())
        }
    };
    Ok(integrand)
}

/// `(…, …, …) {cond}…`: a tuple followed by restrictions, with the restrictions moved into each component (so a
/// curve or surface is clipped where a condition fails).
fn restricted_tuple(e: &Expr) -> Option<Vec<Expr>> {
    match e {
        Expr::Tuple(items) => Some(items.clone()),
        Expr::Bin(BinOp::Mul, a, r) if matches!(&**r, Expr::Piecewise { cases, otherwise: None } if cases.len() == 1) =>
        {
            let items = restricted_tuple(a)?;
            Some(
                items
                    .into_iter()
                    .map(|i| Expr::mul(i, (**r).clone()))
                    .collect(),
            )
        }
        _ => None,
    }
}

fn classify_bare(e: &Expr) -> Result<Plot, Diagnostic> {
    if let Some(items) = restricted_tuple(e) {
        return classify_tuple(&items);
    }
    if e.contains_nested_tuple() {
        return Err(Diagnostic::VectorArithmetic);
    }
    let vars = e.free_vars();
    check_vars(&vars, false)?;
    if vars.is_empty() {
        // Shown as a number: integrals with number limits are computed adaptively (D-92).
        let tape = Tape::compile(&crate::quad::evaluate_constant_integrals(e), &[])?;
        return Ok(Plot::Value(tape.eval::<f64>(&[])));
    }
    // Desmos convention: an expression in x, y (or r, θ) means z = expression.
    if vars
        .iter()
        .all(|v| matches!(v.as_str(), "x" | "y" | "r" | "theta"))
    {
        return classify_equation(&Expr::var("z"), e);
    }
    Err(Diagnostic::MissingEquals)
}

fn classify_tuple(items: &[Expr]) -> Result<Plot, Diagnostic> {
    if items.len() != 3 {
        return Err(Diagnostic::WrongTupleSize(items.len()));
    }
    if items
        .iter()
        .any(|i| matches!(i, Expr::Tuple(_)) || i.contains_nested_tuple())
    {
        return Err(Diagnostic::VectorArithmetic);
    }
    let mut vars = BTreeSet::new();
    for i in items {
        vars.extend(i.free_vars());
    }
    check_vars(&vars, true)?;
    if let Some(v) = vars.iter().find(|v| !is_param(v)) {
        return Err(Diagnostic::BadTuple(format!(
            "Use t (curves) or u, v (surfaces) inside a tuple, not '{v}'"
        )));
    }
    let comps = [items[0].clone(), items[1].clone(), items[2].clone()];
    let params: Vec<&String> = vars.iter().collect();
    match params.as_slice() {
        [] => {
            let mut p = [0.0; 3];
            for (k, c) in comps.iter().enumerate() {
                p[k] = Tape::compile(c, &[])?.eval::<f64>(&[]);
            }
            Ok(Plot::Point(p))
        }
        [t] => Ok(Plot::ParametricCurve {
            param: (*t).clone(),
            comps,
            range: (Some(0.0), Some(1.0)),
        }),
        [u, v] => Ok(Plot::ParametricSurface {
            params: [(*u).clone(), (*v).clone()],
            comps,
            ranges: [(Some(0.0), Some(1.0)), (Some(0.0), Some(1.0))],
        }),
        _ => Err(Diagnostic::BadTuple(
            "A tuple can use at most two parameters (u, v)".into(),
        )),
    }
}

fn as_var(e: &Expr) -> Option<&str> {
    match e {
        Expr::Var(v) => Some(v),
        _ => None,
    }
}

fn subset(vars: &BTreeSet<String>, allowed: &[&str]) -> bool {
    vars.iter().all(|v| allowed.contains(&v.as_str()))
}

fn classify_equation(lhs: &Expr, rhs: &Expr) -> Result<Plot, Diagnostic> {
    if lhs.contains_nested_tuple()
        || rhs.contains_nested_tuple()
        || matches!(lhs, Expr::Tuple(_))
        || matches!(rhs, Expr::Tuple(_))
    {
        return Err(Diagnostic::VectorArithmetic);
    }
    let lvars = lhs.free_vars();
    let rvars = rhs.free_vars();

    let mut all = lvars.clone();
    all.extend(rvars.iter().cloned());
    check_vars(&all, false)?;

    if all.is_empty() {
        let a = Tape::compile(lhs, &[])?.eval::<f64>(&[]);
        let b = Tape::compile(rhs, &[])?.eval::<f64>(&[]);
        let tol = 1e-12 * (1.0 + a.abs().max(b.abs()));
        return Err(if (a - b).abs() <= tol {
            Diagnostic::AlwaysTrue
        } else {
            Diagnostic::NeverTrue
        });
    }

    // Natural parametric forms in cylindrical/spherical coordinates (seam-free, unlike atan2).
    for (side, other, other_vars) in [(lhs, rhs, &rvars), (rhs, lhs, &lvars)] {
        match as_var(side) {
            Some("r") if subset(other_vars, &["theta", "z"]) && other_vars.contains("theta") => {
                let (th, z) = (Expr::var("theta"), Expr::var("z"));
                return Ok(Plot::ParametricSurface {
                    params: ["theta".into(), "z".into()],
                    comps: [
                        Expr::mul(other.clone(), Expr::call1(Func::Cos, th.clone())),
                        Expr::mul(other.clone(), Expr::call1(Func::Sin, th)),
                        z,
                    ],
                    ranges: [(Some(0.0), Some(TAU)), (None, None)],
                });
            }
            Some("rho") if subset(other_vars, &["theta", "phi"]) => {
                let (th, ph) = (Expr::var("theta"), Expr::var("phi"));
                let s = Expr::mul(other.clone(), Expr::call1(Func::Sin, ph.clone()));
                return Ok(Plot::ParametricSurface {
                    params: ["theta".into(), "phi".into()],
                    comps: [
                        Expr::mul(s.clone(), Expr::call1(Func::Cos, th.clone())),
                        Expr::mul(s, Expr::call1(Func::Sin, th)),
                        Expr::mul(other.clone(), Expr::call1(Func::Cos, ph)),
                    ],
                    ranges: [(Some(0.0), Some(TAU)), (Some(0.0), Some(PI))],
                });
            }
            Some("z") if subset(other_vars, &["r", "theta"]) && other_vars.contains("theta") => {
                let (r, th) = (Expr::var("r"), Expr::var("theta"));
                return Ok(Plot::ParametricSurface {
                    params: ["r".into(), "theta".into()],
                    comps: [
                        Expr::mul(r.clone(), Expr::call1(Func::Cos, th.clone())),
                        Expr::mul(r, Expr::call1(Func::Sin, th)),
                        other.clone(),
                    ],
                    ranges: [(Some(0.0), None), (Some(0.0), Some(TAU))],
                });
            }
            _ => {}
        }
    }

    let lc = to_cartesian(lhs);
    let rc = to_cartesian(rhs);
    // Explicit: a lone Cartesian variable on one side that the other side does not use.
    for axis in [Axis::Z, Axis::Y, Axis::X] {
        let n = axis.name();
        if as_var(lhs) == Some(n) && !rc.free_vars().contains(n) {
            return Ok(Plot::Explicit {
                dep: axis,
                expr: rc,
            });
        }
        if as_var(rhs) == Some(n) && !lc.free_vars().contains(n) {
            return Ok(Plot::Explicit {
                dep: axis,
                expr: lc,
            });
        }
    }
    Ok(Plot::Implicit {
        f: Expr::sub(lc, rc),
    })
}

/// If `lhs = rhs` is a plane, returns `(normal, offset)` with `normal · p = offset`.
pub fn plane_of(lhs: &Expr, rhs: &Expr) -> Option<([f64; 3], f64)> {
    let f = Expr::sub(to_cartesian(lhs), to_cartesian(rhs));
    if !subset(&f.free_vars(), &CART) {
        return None;
    }
    let tape = Tape::compile(&f, &CART).ok()?;
    let at = |p: [f64; 3]| {
        let inputs = [
            Dual::<3>::var(p[0], 0),
            Dual::<3>::var(p[1], 1),
            Dual::<3>::var(p[2], 2),
        ];
        tape.eval(&inputs)
    };
    let o = at([0.0, 0.0, 0.0]);
    let g = o.d;
    if !o.v.is_finite() || g.iter().any(|v| !v.is_finite()) || g.iter().all(|v| *v == 0.0) {
        return None;
    }
    // Affine check at a few points.
    let scale = 1.0 + o.v.abs() + g.iter().map(|v| v.abs()).sum::<f64>();
    for p in [[1.3, -0.7, 2.1], [-3.0, 5.0, 0.25], [10.0, 20.0, -30.0]] {
        let s = at(p);
        let predicted = o.v + g[0] * p[0] + g[1] * p[1] + g[2] * p[2];
        if (s.v - predicted).abs() > 1e-9 * scale * 30.0 {
            return None;
        }
        if (0..3).any(|k| (s.d[k] - g[k]).abs() > 1e-9 * scale) {
            return None;
        }
    }
    Some((g, -o.v))
}

fn line_of(a: &Chain, b: &Chain) -> Result<Plot, Diagnostic> {
    let (l1, r1) = single_equation(a).map_err(|_| Diagnostic::NotALine)?;
    let (l2, r2) = single_equation(b).map_err(|_| Diagnostic::NotALine)?;
    let (n1, d1) = plane_of(l1, r1).ok_or(Diagnostic::NotALine)?;
    let (n2, d2) = plane_of(l2, r2).ok_or(Diagnostic::NotALine)?;
    let dir = cross(n1, n2);
    let len2 = dot(dir, dir);
    if len2 < 1e-24 * dot(n1, n1) * dot(n2, n2) {
        return Err(Diagnostic::NotALine);
    }
    // Point on both planes closest to the origin: p = (d1 (n2 × dir) + d2 (dir × n1)) / |dir|²
    let a = cross(n2, dir);
    let b = cross(dir, n1);
    let point = [
        (d1 * a[0] + d2 * b[0]) / len2,
        (d1 * a[1] + d2 * b[1]) / len2,
        (d1 * a[2] + d2 * b[2]) / len2,
    ];
    Ok(Plot::Line { point, dir })
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
