//! Parameters and user functions (IN-9, D-55 – D-59).
//!
//! A row `a = 2` defines a *parameter* (a slider when the right side is a number); `f(x, y) = …` defines a
//! *function*. Definitions can use each other in any order. [`build_env`] works out every definition once per
//! change; [`resolve`] then rewrites a row so the rest of the engine never sees them: function calls are
//! inlined (after their derivatives are worked out), parameters become numbers, and `a(x + 1)` with no
//! function `a` is a product.
//!
//! ```
//! use nablab_math::defs::{build_env, definition};
//! use nablab_math::{classify_with, parse_statement, Plot};
//! let rows = ["a = 2", "f(x, y) = a x y", "z = f(x, y) + 1"];
//! let parsed: Vec<_> = rows.iter().map(|r| parse_statement(r).unwrap()).collect();
//! let defs: Vec<_> = parsed.iter().enumerate()
//!     .filter_map(|(i, s)| definition(s).map(|d| (i as u64, d))).collect();
//! let env = build_env(&defs);
//! assert_eq!(env.value("a"), Some(2.0));
//! assert!(matches!(classify_with(&parsed[2], &env), Ok(Plot::Explicit { .. })));
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::ast::{BinOp, Chain, Expr, Rel, Statement};
use crate::classify::is_reserved_var;
use crate::diff::{DiffError, expand_derivatives, has_derivatives};
use crate::tape::Tape;

/// What a row defines.
#[derive(Debug, Clone, PartialEq)]
pub enum Definition {
    /// `a = value`.
    Param { name: String, value: Expr },
    /// `f(x, y) = body`.
    Function {
        name: String,
        params: Vec<String>,
        body: Expr,
    },
}

impl Definition {
    pub fn name(&self) -> &str {
        match self {
            Definition::Param { name, .. } | Definition::Function { name, .. } => name,
        }
    }
}

/// The definition a row makes, if any: `a = …` with `a` a free name (not x, y, z, r, ρ, θ, φ, t, u, v),
/// or `f(p, q, …) = …` with distinct parameter names.
pub fn definition(s: &Statement) -> Option<Definition> {
    let Statement::Relations(chains) = s else {
        return None;
    };
    let [chain] = chains.as_slice() else {
        return None;
    };
    let [(Rel::Eq, rhs)] = chain.rest.as_slice() else {
        return None;
    };
    match &chain.first {
        Expr::Var(name) if !is_reserved_var(name) => Some(Definition::Param {
            name: name.clone(),
            value: rhs.clone(),
        }),
        Expr::Apply { name, args } => {
            let mut params = Vec::with_capacity(args.len());
            for a in args {
                match a {
                    Expr::Var(p) if !params.contains(p) && p != name => params.push(p.clone()),
                    _ => return None,
                }
            }
            Some(Definition::Function {
                name: name.clone(),
                params,
                body: rhs.clone(),
            })
        }
        _ => None,
    }
}

/// Whether a parameter's value is a plain number (so the row gets a slider).
pub fn is_slider(value: &Expr) -> bool {
    match value {
        Expr::Num(_) => true,
        Expr::Neg(a) => matches!(**a, Expr::Num(_)),
        _ => false,
    }
}

/// A defined function, with its body ready to inline (its own derivatives worked out, other functions inlined).
#[derive(Debug, Clone, PartialEq)]
pub struct UserFn {
    pub params: Vec<String>,
    pub body: Expr,
}

impl UserFn {
    /// A function of x and y (in either order) is also drawn as the surface z = f(x, y) (D-59).
    pub fn is_surface(&self) -> bool {
        let mut p: Vec<&str> = self.params.iter().map(String::as_str).collect();
        p.sort_unstable();
        p == ["x", "y"]
    }
}

/// Why a definition can't be used.
#[derive(Debug, Clone, PartialEq)]
pub enum DefError {
    /// The same name is defined in several rows.
    Duplicate(String),
    /// Definitions that depend on each other in a circle (names in order).
    Cycle(Vec<String>),
    /// A parameter whose value uses names nobody defined (offer sliders for them, D-57).
    Undefined(Vec<String>),
    /// A parameter whose value uses x, y, z, … (a parameter is a number).
    UsesCoordinate { name: String, var: String },
    /// A parameter whose value uses a definition that has a problem itself.
    Broken(String),
    /// Anything else (a bad derivative or call).
    Other(String),
}

impl fmt::Display for DefError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DefError::Duplicate(n) => write!(f, "'{n}' is defined more than once"),
            DefError::Cycle(names) => {
                if let [one] = names.as_slice() {
                    write!(f, "'{one}' is defined in terms of itself")
                } else {
                    write!(f, "{} are defined in terms of each other", list(names))
                }
            }
            DefError::Undefined(names) => write!(f, "{} not defined", undefined_phrase(names)),
            DefError::UsesCoordinate { name, var } => write!(
                f,
                "'{name}' is a number, so it can't use {var}; for a surface write e.g. z = …"
            ),
            DefError::Broken(n) => write!(f, "'{n}' has a problem (see its row)"),
            DefError::Other(why) => write!(f, "{why}"),
        }
    }
}

fn list(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();
    match quoted.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// "'a' is" / "'a' and 'b' are".
pub fn undefined_phrase(names: &[String]) -> String {
    format!(
        "{} {}",
        list(names),
        if names.len() == 1 { "is" } else { "are" }
    )
}

/// Outcome of a definition row.
#[derive(Debug, Clone, PartialEq)]
pub enum DefStatus {
    /// A parameter and its value.
    Value(f64),
    /// A usable function; `undefined` lists names its body uses that nobody defined.
    Function {
        undefined: Vec<String>,
    },
    Error(DefError),
}

/// All definitions, worked out. Compare two envs to see whether anything changed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Env {
    values: BTreeMap<String, f64>,
    functions: BTreeMap<String, UserFn>,
    /// Defined names that can't be used, and why.
    broken: BTreeMap<String, DefError>,
    /// Status of each definition row, by the key the caller gave it.
    rows: BTreeMap<u64, DefStatus>,
}

impl Env {
    pub fn value(&self, name: &str) -> Option<f64> {
        self.values.get(name).copied()
    }

    pub fn function(&self, name: &str) -> Option<&UserFn> {
        self.functions.get(name)
    }

    /// Status of the definition row with this key.
    pub fn row(&self, key: u64) -> Option<&DefStatus> {
        self.rows.get(&key)
    }

    /// Whether `name` is defined (usable or not).
    pub fn defines(&self, name: &str) -> bool {
        self.values.contains_key(name)
            || self.functions.contains_key(name)
            || self.broken.contains_key(name)
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// Works out all definitions (`(row key, definition)` pairs, in row order).
pub fn build_env(defs: &[(u64, Definition)]) -> Env {
    let mut env = Env::default();
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, (_, d)) in defs.iter().enumerate() {
        by_name.entry(d.name()).or_default().push(i);
    }
    let mut unique = BTreeMap::new();
    for (name, rows) in &by_name {
        if rows.len() > 1 {
            let err = DefError::Duplicate((*name).to_owned());
            env.broken.insert((*name).to_owned(), err.clone());
            for &i in rows {
                env.rows.insert(defs[i].0, DefStatus::Error(err.clone()));
            }
        } else {
            unique.insert((*name).to_owned(), rows[0]);
        }
    }
    let mut builder = Builder {
        defs,
        unique: &unique,
        state: BTreeMap::new(),
        stack: Vec::new(),
        env,
    };
    for name in unique.keys() {
        builder.ensure(name);
    }
    builder.env
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Visiting,
    Done,
}

struct Builder<'a> {
    defs: &'a [(u64, Definition)],
    unique: &'a BTreeMap<String, usize>,
    state: BTreeMap<String, State>,
    stack: Vec<String>,
    env: Env,
}

impl Builder<'_> {
    fn ensure(&mut self, name: &str) {
        if self.state.contains_key(name) {
            return;
        }
        let Some(&i) = self.unique.get(name) else {
            return;
        };
        self.state.insert(name.to_owned(), State::Visiting);
        self.stack.push(name.to_owned());
        let (key, def) = &self.defs[i];
        for dep in dependencies(def) {
            if !self.unique.contains_key(&dep) {
                continue;
            }
            match self.state.get(&dep) {
                Some(State::Visiting) => {
                    let from = self.stack.iter().position(|n| *n == dep).unwrap_or(0);
                    let cycle: Vec<String> = self.stack[from..].to_vec();
                    for n in &cycle {
                        self.fail(n, DefError::Cycle(cycle.clone()));
                    }
                }
                Some(State::Done) => {}
                None => self.ensure(&dep),
            }
        }
        self.stack.pop();
        self.state.insert(name.to_owned(), State::Done);
        if self.env.broken.contains_key(name) {
            return; // in a cycle
        }
        let status = match def {
            Definition::Param { value, .. } => match self.param_value(name, value) {
                Ok(v) => {
                    self.env.values.insert(name.to_owned(), v);
                    DefStatus::Value(v)
                }
                Err(e) => {
                    self.env.broken.insert(name.to_owned(), e.clone());
                    DefStatus::Error(e)
                }
            },
            Definition::Function { params, body, .. } => match self.function_body(params, body) {
                Ok(body) => {
                    let mut undefined: Vec<String> = body
                        .free_vars()
                        .into_iter()
                        .filter(|v| {
                            !params.contains(v) && !is_reserved_var(v) && !self.env.defines(v)
                        })
                        .collect();
                    undefined.sort();
                    self.env.functions.insert(
                        name.to_owned(),
                        UserFn {
                            params: params.clone(),
                            body,
                        },
                    );
                    DefStatus::Function { undefined }
                }
                Err(e) => {
                    self.env.broken.insert(name.to_owned(), e.clone());
                    DefStatus::Error(e)
                }
            },
        };
        self.env.rows.insert(*key, status);
    }

    fn fail(&mut self, name: &str, err: DefError) {
        if let Some(&i) = self.unique.get(name) {
            self.env
                .rows
                .insert(self.defs[i].0, DefStatus::Error(err.clone()));
        }
        self.env.broken.insert(name.to_owned(), err);
    }

    fn param_value(&self, name: &str, value: &Expr) -> Result<f64, DefError> {
        let e = inline(value, &self.env).map_err(|e| e.into_def_error())?;
        let e = if has_derivatives(&e) {
            expand_derivatives(&e).map_err(|err| DefError::Other(err.to_string()))?
        } else {
            e
        };
        let e = substitute_values(&e, &self.env).map_err(|e| e.into_def_error())?;
        let free = e.free_vars();
        if let Some(var) = free.iter().find(|v| is_reserved_var(v)) {
            return Err(DefError::UsesCoordinate {
                name: name.to_owned(),
                var: var.clone(),
            });
        }
        if !free.is_empty() {
            return Err(DefError::Undefined(free.into_iter().collect()));
        }
        if e.contains_nested_tuple() || matches!(e, Expr::Tuple(_)) {
            return Err(DefError::Other("A parameter is a single number".into()));
        }
        // A number: integrals with number limits are computed adaptively (D-92).
        let e = crate::quad::evaluate_constant_integrals(&e);
        let tape = Tape::compile(&e, &[]).map_err(|err| DefError::Other(err.to_string()))?;
        Ok(tape.eval::<f64>(&[]))
    }

    fn function_body(&self, params: &[String], body: &Expr) -> Result<Expr, DefError> {
        // Parameters shadow definitions with the same name.
        let mut env = self.env.clone();
        for p in params {
            env.values.remove(p);
            env.functions.remove(p);
            env.broken.remove(p);
        }
        let e = inline(body, &env).map_err(|e| e.into_def_error())?;
        if has_derivatives(&e) {
            expand_derivatives(&e).map_err(|err| DefError::Other(err.to_string()))
        } else {
            Ok(e)
        }
    }
}

/// Names a definition refers to (its own parameters excluded).
fn dependencies(def: &Definition) -> BTreeSet<String> {
    let (expr, params): (&Expr, &[String]) = match def {
        Definition::Param { value, .. } => (value, &[]),
        Definition::Function { params, body, .. } => (body, params),
    };
    let mut out = expr.free_vars();
    collect_called(expr, &mut out);
    out.retain(|n| !params.contains(n));
    out
}

fn collect_called(e: &Expr, out: &mut BTreeSet<String>) {
    if let Expr::Apply { name, .. } = e {
        out.insert(name.clone());
    }
    e.visit_children(&mut |c| collect_called(c, out));
}

/// Why a row can't be resolved.
#[derive(Debug, Clone, PartialEq)]
pub enum ResolveError {
    /// Uses a definition that has a problem.
    Broken(String),
    /// `f(1)` for a function of two inputs.
    Arity {
        name: String,
        expected: usize,
        got: usize,
    },
    /// `g(1, 2)` with no function `g`.
    NotAFunction(String),
    /// A function name used without inputs: `z = f`.
    NeedsInputs(String),
    Derivative(DiffError),
}

impl ResolveError {
    fn into_def_error(self) -> DefError {
        match self {
            ResolveError::Broken(n) => DefError::Broken(n),
            other => DefError::Other(other.to_string()),
        }
    }
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ResolveError::Broken(n) => write!(f, "'{n}' has a problem (see its row)"),
            ResolveError::Arity {
                name,
                expected,
                got,
            } => write!(
                f,
                "{name} takes {expected} input{}, not {got}",
                if *expected == 1 { "" } else { "s" }
            ),
            ResolveError::NotAFunction(n) => {
                write!(
                    f,
                    "'{n}' isn't defined: define it first, e.g. {n}(x, y) = x y"
                )
            }
            ResolveError::NeedsInputs(n) => {
                write!(f, "'{n}' is a function: give its inputs, e.g. {n}(x, y)")
            }
            ResolveError::Derivative(e) => write!(f, "{e}"),
        }
    }
}

/// Inlines function calls and turns `a(…)` without a function `a` into a product.
/// The body of `F` when `a` is the bare name of a function of x, y, z (in any order, some may be missing).
fn field_body(a: &Expr, env: &Env) -> Option<Expr> {
    let Expr::Var(v) = a else {
        return None;
    };
    let f = env.function(v)?;
    f.params
        .iter()
        .all(|p| matches!(p.as_str(), "x" | "y" | "z"))
        .then(|| f.body.clone())
}

pub fn inline(e: &Expr, env: &Env) -> Result<Expr, ResolveError> {
    match e {
        // `a(x)^2` with a parameter a: a·x², as typed.
        Expr::Bin(BinOp::Pow, base, exp) => {
            if let Expr::Apply { name, args } = &**base
                && env.function(name).is_none()
                && !env.broken.contains_key(name)
                && let [arg] = args.as_slice()
            {
                return Ok(Expr::mul(
                    Expr::Var(name.clone()),
                    Expr::pow(inline(arg, env)?, inline(exp, env)?),
                ));
            }
            Ok(Expr::pow(inline(base, env)?, inline(exp, env)?))
        }
        Expr::Apply { name, args } => {
            let args: Vec<Expr> = args
                .iter()
                .map(|a| inline(a, env))
                .collect::<Result<_, _>>()?;
            if let Some(f) = env.function(name) {
                if f.params.len() != args.len() {
                    return Err(ResolveError::Arity {
                        name: name.clone(),
                        expected: f.params.len(),
                        got: args.len(),
                    });
                }
                let with: Vec<(&str, &Expr)> = f
                    .params
                    .iter()
                    .map(String::as_str)
                    .zip(args.iter())
                    .collect();
                return Ok(f.body.substitute_all(&with));
            }
            if env.broken.contains_key(name) {
                return Err(ResolveError::Broken(name.clone()));
            }
            match <[Expr; 1]>::try_from(args) {
                Ok([arg]) => Ok(Expr::mul(Expr::Var(name.clone()), arg)),
                Err(_) => Err(ResolveError::NotAFunction(name.clone())),
            }
        }
        // `div(F)`, `curl(F)`, `∇f`: a bare function of x, y, z stands for its body (D-83).
        Expr::Grad(a) | Expr::Div(a) | Expr::Curl(a) if let Some(body) = field_body(a, env) => {
            let body = Box::new(inline(&body, env)?);
            Ok(match e {
                Expr::Grad(_) => Expr::Grad(body),
                Expr::Div(_) => Expr::Div(body),
                _ => Expr::Curl(body),
            })
        }
        Expr::Var(v) if env.function(v).is_some() => Err(ResolveError::NeedsInputs(v.clone())),
        _ => e.try_map_children(&mut |c| inline(c, env)),
    }
}

/// Replaces parameters with their values (bound variables of ∫/Σ/Π and d/dx are left alone).
pub fn substitute_values(e: &Expr, env: &Env) -> Result<Expr, ResolveError> {
    let mut out = e.clone();
    for v in e.free_vars() {
        if let Some(value) = env.value(&v) {
            out = out.substitute(&v, &number(value));
        } else if env.broken.contains_key(&v) {
            return Err(ResolveError::Broken(v));
        }
    }
    Ok(out)
}

/// A number as an expression (literals are non-negative; negatives get a `Neg`).
pub fn number(v: f64) -> Expr {
    if v < 0.0 {
        Expr::neg(Expr::Num(-v))
    } else {
        Expr::Num(v)
    }
}

/// A row with its definitions resolved, and the names it uses that nobody defined.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub statement: Statement,
    pub undefined: Vec<String>,
}

/// Resolves a (non-definition) row: functions inlined, derivatives worked out, parameters substituted.
/// A bare `∇f` is kept as written (it's reported as a vector field).
pub fn resolve(s: &Statement, env: &Env) -> Result<Resolved, ResolveError> {
    let map = |c: &Chain, f: &dyn Fn(&Expr) -> Result<Expr, ResolveError>| {
        Ok::<_, ResolveError>(Chain {
            first: f(&c.first)?,
            rest: c
                .rest
                .iter()
                .map(|(r, e)| Ok((*r, f(e)?)))
                .collect::<Result<_, ResolveError>>()?,
        })
    };
    let step = |e: &Expr| -> Result<Expr, ResolveError> {
        let e = inline(e, env)?;
        // A bare ∇f or curl(F) is a vector field: classified (and expanded) as one (D-83).
        let bare_field = matches!(e, Expr::Grad(_) | Expr::Curl(_));
        let e = if has_derivatives(&e) && !bare_field {
            expand_derivatives(&e).map_err(ResolveError::Derivative)?
        } else {
            e
        };
        substitute_values(&e, env)
    };
    let statement = match s {
        Statement::Slice(c) => Statement::Slice(map(c, &step)?),
        Statement::Integrate { integrand, region } => Statement::Integrate {
            integrand: step(integrand)?,
            region: region
                .iter()
                .map(|c| map(c, &step))
                .collect::<Result<_, _>>()?,
        },
        Statement::Relations(cs) => {
            Statement::Relations(cs.iter().map(|c| map(c, &step)).collect::<Result<_, _>>()?)
        }
        Statement::LineIntegral { integrand, path } => Statement::LineIntegral {
            // A field's (or function's) bare name stands for its formula: `integrate F along …` (D-86).
            integrand: match field_body(integrand, env) {
                Some(body) => step(&body)?,
                None => step(integrand)?,
            },
            path: path.try_map(&mut |e| step(e))?,
        },
        Statement::SurfaceIntegral { integrand, surface } => Statement::SurfaceIntegral {
            integrand: match field_body(integrand, env) {
                Some(body) => step(&body)?,
                None => step(integrand)?,
            },
            surface: surface.try_map(&mut |e| step(e))?,
        },
    };
    let mut names = BTreeSet::new();
    match &statement {
        Statement::Slice(c) => c.exprs().for_each(|e| names.extend(e.free_vars())),
        Statement::Integrate { integrand, region } => {
            names.extend(integrand.free_vars());
            region
                .iter()
                .flat_map(Chain::exprs)
                .for_each(|e| names.extend(e.free_vars()));
        }
        Statement::Relations(cs) => cs
            .iter()
            .flat_map(Chain::exprs)
            .for_each(|e| names.extend(e.free_vars())),
        Statement::LineIntegral { integrand, path } => {
            names.extend(integrand.free_vars());
            path.exprs()
                .into_iter()
                .for_each(|e| names.extend(e.free_vars()));
        }
        Statement::SurfaceIntegral { integrand, surface } => {
            names.extend(integrand.free_vars());
            surface
                .exprs()
                .into_iter()
                .for_each(|e| names.extend(e.free_vars()));
        }
    }
    let undefined = names
        .into_iter()
        .filter(|n| !is_reserved_var(n) && !env.defines(n))
        .collect();
    Ok(Resolved {
        statement,
        undefined,
    })
}

#[cfg(test)]
mod tests {
    // REQ: IN-9 (D-55, D-57, D-59)
    use super::*;
    use crate::parse_statement;

    fn env_of(rows: &[&str]) -> Env {
        let defs: Vec<(u64, Definition)> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| definition(&parse_statement(r).unwrap()).map(|d| (i as u64, d)))
            .collect();
        build_env(&defs)
    }

    #[test]
    fn definitions_are_recognised() {
        let d = |s: &str| definition(&parse_statement(s).unwrap());
        assert!(matches!(d("a = 2"), Some(Definition::Param { name, .. }) if name == "a"));
        assert!(matches!(d("a_1 = -3"), Some(Definition::Param { name, .. }) if name == "a_1"));
        assert!(matches!(d("α = 1"), Some(Definition::Param { name, .. }) if name == "alpha"));
        assert!(
            matches!(d("f(x, y) = x y"), Some(Definition::Function { name, params, .. }) if name == "f" && params == ["x", "y"])
        );
        for not in [
            "z = 2",
            "r = 1",
            "t = 3",
            "x = a",
            "2 = a",
            "a = 1, b = 2",
            "f(x, x) = 1",
            "a < 2",
        ] {
            assert!(d(not).is_none(), "{not}");
        }
        assert!(is_slider(
            &parse_statement("a = -2.5")
                .map(|s| match definition(&s) {
                    Some(Definition::Param { value, .. }) => value,
                    _ => unreachable!(),
                })
                .unwrap()
        ));
    }

    #[test]
    fn vector_fields_and_div_curl() {
        // REQ: D-83 (fields typed F(x, y, z) = (P, Q, R); div and curl in rows)
        use crate::{Plot, Tape, classify_with};
        let rows = [
            "F(x, y, z) = (y, -x, z)",
            "G(x, y) = (y, -x)",
            "f(x, y, z) = x^2 y + z",
            "d(x, y, z) = div(F)",
            "c(x, y, z) = curl(F)",
            "∇f",
            "curl(F)",
            "z = div(F) + x",
        ];
        let env = env_of(&rows);
        let class = |i: usize| classify_with(&parse_statement(rows[i]).unwrap(), &env);
        let at =
            |e: &Expr, p: [f64; 3]| Tape::compile(e, &["x", "y", "z"]).unwrap().eval::<f64>(&p);
        let field = |i: usize| match class(i) {
            Ok(Plot::VectorField { comps }) => comps,
            other => panic!("{}: {other:?}", rows[i]),
        };
        let f = field(0);
        assert_eq!(
            f.iter().map(|c| at(c, [1.0, 2.0, 3.0])).collect::<Vec<_>>(),
            [2.0, -1.0, 3.0]
        );
        // Two components: R = 0.
        let g = field(1);
        assert_eq!(at(&g[2], [1.0, 2.0, 3.0]), 0.0);
        // ∇f = (2xy, x², 1).
        let grad = field(5);
        assert_eq!(
            grad.iter()
                .map(|c| at(c, [2.0, 3.0, 0.0]))
                .collect::<Vec<_>>(),
            [12.0, 4.0, 1.0]
        );
        // curl(y, -x, z) = (0, 0, -2).
        let curl = field(6);
        assert_eq!(
            curl.iter()
                .map(|c| at(c, [0.3, -1.0, 2.0]))
                .collect::<Vec<_>>(),
            [0.0, 0.0, -2.0]
        );
        // div(y, -x, z) = 1: a scalar function of x, y, z (a definition, like any other) usable in other rows.
        assert!(matches!(class(3), Err(crate::Diagnostic::Definition(n)) if n == "d"));
        match class(7) {
            Ok(Plot::Explicit { expr, .. }) => {
                let t = Tape::compile(&expr, &["x", "y"]).unwrap();
                assert_eq!(t.eval::<f64>(&[2.0, 5.0]), 3.0);
            }
            other => panic!("{other:?}"),
        }
        // A scalar function of x, y, z stays a plain definition.
        assert!(matches!(class(2), Err(crate::Diagnostic::Definition(_))));
        assert!(matches!(class(4), Ok(Plot::VectorField { .. })));
    }

    #[test]
    fn values_follow_each_other_in_any_order() {
        let env = env_of(&["b = 2a + 1", "a = 3", "c = f(b)", "f(t) = t^2"]);
        assert_eq!(env.value("a"), Some(3.0));
        assert_eq!(env.value("b"), Some(7.0));
        assert_eq!(env.value("c"), Some(49.0));
        assert_eq!(env.row(0), Some(&DefStatus::Value(7.0)));
    }

    #[test]
    fn problems_are_reported_on_their_rows() {
        let env = env_of(&[
            "a = b",
            "b = a",
            "c = 1",
            "c = 2",
            "d = x",
            "w_1 = k + m",
            "g = a",
        ]);
        assert!(matches!(
            env.row(0),
            Some(DefStatus::Error(DefError::Cycle(_)))
        ));
        assert!(matches!(
            env.row(1),
            Some(DefStatus::Error(DefError::Cycle(_)))
        ));
        assert!(matches!(
            env.row(2),
            Some(DefStatus::Error(DefError::Duplicate(_)))
        ));
        assert!(matches!(
            env.row(4),
            Some(DefStatus::Error(DefError::UsesCoordinate { .. }))
        ));
        assert_eq!(
            env.row(5),
            Some(&DefStatus::Error(DefError::Undefined(vec![
                "k".into(),
                "m".into()
            ])))
        );
        assert!(matches!(env.row(6), Some(DefStatus::Error(DefError::Broken(n))) if n == "a"));
        let s = env_of(&["a = a + 1"]);
        assert_eq!(
            s.row(0).map(|r| match r {
                DefStatus::Error(e) => e.to_string(),
                _ => String::new(),
            }),
            Some("'a' is defined in terms of itself".into())
        );
    }

    #[test]
    fn rows_resolve_functions_and_parameters() {
        let env = env_of(&["a = 2", "f(x, y) = a x - y", "g(u) = d/du (u^3)"]);
        let r = |s: &str| resolve(&parse_statement(s).unwrap(), &env);
        // Arguments are swapped in at once.
        let got = r("z = f(y, x)").unwrap();
        assert_eq!(got.statement, parse_statement("z = 2 y - x").unwrap());
        assert!(got.undefined.is_empty());
        // Derivatives in a function are worked out before inlining.
        let got = r("z = g(x)").unwrap();
        assert_eq!(got.statement, parse_statement("z = 3 x^2").unwrap());
        // Not a function: a product, with `a(x)^2` = a·x².
        let got = r("z = a(x + 1) + a(y)^2").unwrap();
        assert_eq!(
            got.statement,
            parse_statement("z = 2 (x + 1) + 2 y^2").unwrap()
        );
        assert_eq!(r("z = k x + m").unwrap().undefined, ["k", "m"]);
        assert!(matches!(
            r("z = f(x)"),
            Err(ResolveError::Arity {
                expected: 2,
                got: 1,
                ..
            })
        ));
        assert!(matches!(
            r("z = h(x, y)"),
            Err(ResolveError::NotAFunction(_))
        ));
        assert!(matches!(r("z = f"), Err(ResolveError::NeedsInputs(_))));
        // Bound variables are not parameters.
        let env = env_of(&["n = 5"]);
        let got = resolve(&parse_statement("z = sum_{n=1}^{3} n x + n").unwrap(), &env).unwrap();
        assert_eq!(
            got.statement,
            parse_statement("z = sum_{n=1}^{3} n x + 5").unwrap()
        );
    }

    #[test]
    fn function_parameters_shadow_definitions() {
        let env = env_of(&["a = 10", "f(a) = a + 1", "y_0 = f(1)"]);
        assert_eq!(env.value("y_0"), Some(2.0));
    }
}
