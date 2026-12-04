//! Source spans and parse errors with user-facing messages.

use std::fmt;

/// Byte range `start..end` in the source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// Smallest span covering both.
    pub fn join(self, other: Span) -> Span {
        Span::new(self.start.min(other.start), self.end.max(other.end))
    }
}

/// A parse failure, with the location to highlight in the editor.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub kind: ParseErrorKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParseErrorKind {
    /// Nothing was typed.
    Empty,
    /// A character the language does not use (e.g. `$`).
    UnexpectedChar(char),
    /// An unsupported LaTeX command such as `\mathbb`.
    UnknownCommand(String),
    /// A token appeared where something else was required.
    UnexpectedToken {
        found: String,
        expected: &'static str,
    },
    /// The input ended early.
    UnexpectedEnd { expected: &'static str },
    /// A function name with nothing to apply it to (`sin` alone).
    MissingArgument(String),
    /// Wrong number of comma-separated arguments.
    WrongArgumentCount {
        func: String,
        expected: &'static str,
        found: usize,
    },
    /// Malformed subscript, e.g. `x_+`.
    InvalidSubscript,
    /// Syntax that is recognised but not supported (yet).
    Unsupported(&'static str),
}

impl ParseError {
    pub fn new(kind: ParseErrorKind, span: Span) -> Self {
        Self { kind, span }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ParseErrorKind as K;
        match &self.kind {
            K::Empty => write!(f, "Type an expression"),
            K::UnexpectedChar(c) => write!(f, "'{c}' is not allowed here"),
            K::UnknownCommand(c) => write!(f, "Unsupported LaTeX command '\\{c}'"),
            K::UnexpectedToken { found, expected } => {
                write!(f, "Expected {expected}, found '{found}'")
            }
            K::UnexpectedEnd { expected } => write!(f, "Expected {expected} at the end"),
            K::MissingArgument(name) => write!(f, "'{name}' needs an argument, e.g. {name}(x)"),
            K::WrongArgumentCount {
                func,
                expected,
                found,
            } => write!(f, "'{func}' takes {expected} argument(s), got {found}"),
            K::InvalidSubscript => write!(f, "Subscripts must be a number or letters, e.g. a_1"),
            K::Unsupported(what) => write!(f, "{what} is not supported yet"),
        }
    }
}

impl std::error::Error for ParseError {}
