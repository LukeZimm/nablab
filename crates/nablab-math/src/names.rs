//! Built-in function names, constants, Greek letters and keywords.

/// Built-in functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Func {
    Sin,
    Cos,
    Tan,
    Sec,
    Csc,
    Cot,
    Asin,
    Acos,
    Atan,
    Asec,
    Acsc,
    Acot,
    Sinh,
    Cosh,
    Tanh,
    Sech,
    Csch,
    Coth,
    Asinh,
    Acosh,
    Atanh,
    Exp,
    Ln,
    /// Base-10 logarithm.
    Log,
    /// `log_b(x)`: arguments `[b, x]`.
    LogBase,
    Sqrt,
    /// `root(n, x)` = n-th root of x: arguments `[n, x]`.
    Root,
    Abs,
    Sign,
    Floor,
    Ceil,
    Round,
    Min,
    Max,
    Mod,
    /// `atan2(y, x)`.
    Atan2,
}

/// How many arguments a function takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arity {
    Fixed(usize),
    AtLeast(usize),
}

impl Func {
    /// Canonical plain-text name (re-parses to the same function).
    pub fn name(self) -> &'static str {
        use Func::*;
        match self {
            Sin => "sin",
            Cos => "cos",
            Tan => "tan",
            Sec => "sec",
            Csc => "csc",
            Cot => "cot",
            Asin => "asin",
            Acos => "acos",
            Atan => "atan",
            Asec => "asec",
            Acsc => "acsc",
            Acot => "acot",
            Sinh => "sinh",
            Cosh => "cosh",
            Tanh => "tanh",
            Sech => "sech",
            Csch => "csch",
            Coth => "coth",
            Asinh => "asinh",
            Acosh => "acosh",
            Atanh => "atanh",
            Exp => "exp",
            Ln => "ln",
            Log => "log",
            LogBase => "log",
            Sqrt => "sqrt",
            Root => "root",
            Abs => "abs",
            Sign => "sign",
            Floor => "floor",
            Ceil => "ceil",
            Round => "round",
            Min => "min",
            Max => "max",
            Mod => "mod",
            Atan2 => "atan2",
        }
    }

    /// LaTeX command for this function (standard command where one exists, else `\operatorname{…}`).
    pub fn latex(self) -> String {
        use Func::*;
        match self {
            Sin | Cos | Tan | Sec | Csc | Cot | Sinh | Cosh | Tanh | Coth | Exp | Ln | Log
            | LogBase | Min | Max => format!("\\{}", self.name()),
            Asin => "\\arcsin".into(),
            Acos => "\\arccos".into(),
            Atan => "\\arctan".into(),
            _ => format!("\\operatorname{{{}}}", self.name()),
        }
    }

    pub fn arity(self) -> Arity {
        use Func::*;
        match self {
            LogBase | Root | Mod | Atan2 => Arity::Fixed(2),
            Min | Max => Arity::AtLeast(1),
            _ => Arity::Fixed(1),
        }
    }

    /// Functions that accept `f^2 x` (power) and `f^-1 x` (inverse) notation.
    pub fn allows_power_notation(self) -> bool {
        self.inverse().is_some()
    }

    /// Inverse function used for `f^-1`.
    pub fn inverse(self) -> Option<Func> {
        use Func::*;
        Some(match self {
            Sin => Asin,
            Cos => Acos,
            Tan => Atan,
            Sec => Asec,
            Csc => Acsc,
            Cot => Acot,
            Sinh => Asinh,
            Cosh => Acosh,
            Tanh => Atanh,
            _ => return None,
        })
    }
}

/// Named mathematical constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Constant {
    Pi,
    E,
    Tau,
}

impl Constant {
    pub fn value(self) -> f64 {
        match self {
            Constant::Pi => std::f64::consts::PI,
            Constant::E => std::f64::consts::E,
            Constant::Tau => std::f64::consts::TAU,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Constant::Pi => "pi",
            Constant::E => "e",
            Constant::Tau => "tau",
        }
    }

    pub fn latex(self) -> &'static str {
        match self {
            Constant::Pi => "\\pi",
            Constant::E => "e",
            Constant::Tau => "\\tau",
        }
    }
}

/// Reserved words with special syntax.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Keyword {
    /// `int_a^b f dx`
    Int,
    /// `sum_{n=a}^{b} f`
    Sum,
    /// `prod_{n=a}^{b} f`
    Prod,
    /// `diff(f, x)`
    Diff,
    /// `grad f`, `∇f`
    Grad,
    /// `slice <plane>`
    Slice,
    /// `integrate <f> over <region>`
    Integrate,
    /// `div(F)`: divergence ∇·F
    Div,
    /// `curl(F)`: curl ∇×F
    Curl,
    /// the `over` of `integrate … over …`
    Over,
    /// the `along` of `integrate … along …` (D-86)
    Along,
    /// `from P to Q` in a line integral's path
    From,
    To,
    /// the `across` of `integrate … across <surface>` (D-89)
    Across,
    /// `boundary of <region>`
    Boundary,
    Of,
    /// LaTeX `\frac`
    Frac,
    /// `∂`, LaTeX `\partial`
    Partial,
}

/// Greek letters usable as variable names: (ASCII name, Unicode lowercase).
/// Short names that would hijack common letter pairs (mu, nu, xi) are only reachable via Unicode/LaTeX.
pub const GREEK: &[(&str, char)] = &[
    ("alpha", 'α'),
    ("beta", 'β'),
    ("gamma", 'γ'),
    ("delta", 'δ'),
    ("epsilon", 'ε'),
    ("zeta", 'ζ'),
    ("eta", 'η'),
    ("theta", 'θ'),
    ("iota", 'ι'),
    ("kappa", 'κ'),
    ("lambda", 'λ'),
    ("mu", 'μ'),
    ("nu", 'ν'),
    ("xi", 'ξ'),
    ("rho", 'ρ'),
    ("sigma", 'σ'),
    ("upsilon", 'υ'),
    ("phi", 'φ'),
    ("chi", 'χ'),
    ("psi", 'ψ'),
    ("omega", 'ω'),
];

/// Greek names recognised when typed as plain letters.
fn greek_typable(name: &str) -> bool {
    !matches!(name, "mu" | "nu" | "xi")
}

/// Canonical ASCII name for a Greek letter given its Unicode character (also accepts variants ϑ, ϕ).
pub fn greek_from_char(c: char) -> Option<&'static str> {
    match c {
        'ϑ' => Some("theta"),
        'ϕ' => Some("phi"),
        _ => GREEK.iter().find(|(_, g)| *g == c).map(|(n, _)| *n),
    }
}

/// Unicode character for a Greek variable name, if it is one.
pub fn greek_char(name: &str) -> Option<char> {
    GREEK.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// A word recognised by the letter-run splitter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Word {
    Func(Func),
    Const(Constant),
    Keyword(Keyword),
    Greek(&'static str),
}

/// Look up a whole word (used for greedy splitting and `\operatorname{…}`).
pub fn lookup_word(word: &str) -> Option<Word> {
    use Func::*;
    let f = |f| Some(Word::Func(f));
    match word {
        "sin" => f(Sin),
        "cos" => f(Cos),
        "tan" => f(Tan),
        "sec" => f(Sec),
        "csc" | "cosec" => f(Csc),
        "cot" => f(Cot),
        "asin" | "arcsin" => f(Asin),
        "acos" | "arccos" => f(Acos),
        "atan" | "arctan" => f(Atan),
        "asec" | "arcsec" => f(Asec),
        "acsc" | "arccsc" => f(Acsc),
        "acot" | "arccot" => f(Acot),
        "sinh" => f(Sinh),
        "cosh" => f(Cosh),
        "tanh" => f(Tanh),
        "sech" => f(Sech),
        "csch" => f(Csch),
        "coth" => f(Coth),
        "asinh" | "arcsinh" | "arsinh" => f(Asinh),
        "acosh" | "arccosh" | "arcosh" => f(Acosh),
        "atanh" | "arctanh" | "artanh" => f(Atanh),
        "exp" => f(Exp),
        "ln" => f(Ln),
        "log" => f(Log),
        "sqrt" => f(Sqrt),
        "root" | "nthroot" => f(Root),
        "abs" => f(Abs),
        "sign" | "sgn" => f(Sign),
        "floor" => f(Floor),
        "ceil" => f(Ceil),
        "round" => f(Round),
        "min" => f(Min),
        "max" => f(Max),
        "mod" => f(Mod),
        "atan2" => f(Atan2),
        "pi" => Some(Word::Const(Constant::Pi)),
        "tau" => Some(Word::Const(Constant::Tau)),
        "e" => Some(Word::Const(Constant::E)),
        "int" => Some(Word::Keyword(Keyword::Int)),
        "sum" => Some(Word::Keyword(Keyword::Sum)),
        "prod" => Some(Word::Keyword(Keyword::Prod)),
        "diff" => Some(Word::Keyword(Keyword::Diff)),
        "grad" => Some(Word::Keyword(Keyword::Grad)),
        "slice" => Some(Word::Keyword(Keyword::Slice)),
        "integrate" => Some(Word::Keyword(Keyword::Integrate)),
        "div" => Some(Word::Keyword(Keyword::Div)),
        "curl" => Some(Word::Keyword(Keyword::Curl)),
        "over" => Some(Word::Keyword(Keyword::Over)),
        "along" => Some(Word::Keyword(Keyword::Along)),
        "from" => Some(Word::Keyword(Keyword::From)),
        "to" => Some(Word::Keyword(Keyword::To)),
        "across" => Some(Word::Keyword(Keyword::Across)),
        "boundary" => Some(Word::Keyword(Keyword::Boundary)),
        "of" => Some(Word::Keyword(Keyword::Of)),
        _ => GREEK
            .iter()
            .find(|(n, _)| *n == word)
            .map(|(n, _)| Word::Greek(n)),
    }
}

/// Words the plain-text splitter tries (longest match first). `e` is matched as a single letter.
pub fn splittable_words() -> Vec<&'static str> {
    let mut words: Vec<&'static str> = vec![
        "sin",
        "cos",
        "tan",
        "sec",
        "csc",
        "cosec",
        "cot",
        "asin",
        "arcsin",
        "acos",
        "arccos",
        "atan",
        "arctan",
        "asec",
        "arcsec",
        "acsc",
        "arccsc",
        "acot",
        "arccot",
        "sinh",
        "cosh",
        "tanh",
        "sech",
        "csch",
        "coth",
        "asinh",
        "arcsinh",
        "arsinh",
        "acosh",
        "arccosh",
        "arcosh",
        "atanh",
        "arctanh",
        "artanh",
        "exp",
        "ln",
        "log",
        "sqrt",
        "root",
        "nthroot",
        "abs",
        "sign",
        "sgn",
        "floor",
        "ceil",
        "round",
        "min",
        "max",
        "mod",
        "pi",
        "tau",
        "int",
        "sum",
        "prod",
        "diff",
        "grad",
        "slice",
        "integrate",
        "over",
        "along",
        "from",
        "to",
        "across",
        "boundary",
        "of",
        "div",
        "curl",
    ];
    words.extend(GREEK.iter().map(|(n, _)| *n).filter(|n| greek_typable(n)));
    words.sort_by_key(|w| std::cmp::Reverse(w.len()));
    words
}
