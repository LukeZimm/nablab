//! Tokenizer for both natural syntax (`2xy + sin x`) and the supported LaTeX subset (`\frac{1}{2}`).
//!
//! Runs of ASCII letters are split greedily into known words (functions, constants, Greek names,
//! keywords) and otherwise single-letter variables: `xy` → `x y`, `sinx` → `sin x`, `2pir` → `2 pi r`.

use crate::ast::Rel;
use crate::error::{ParseError, ParseErrorKind, Span};
use crate::names::{self, Constant, Func, Keyword, Word};

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    /// Number literal with its source text (used for subscripts like `a_12`).
    Num {
        value: f64,
        text: String,
    },
    /// Variable name: a single letter or a Greek name such as `theta`.
    Ident(String),
    Func(Func),
    Const(Constant),
    Kw(Keyword),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Underscore,
    Bang,
    Comma,
    Colon,
    Pipe,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Rel(Rel),
}

impl Tok {
    /// Short description for error messages.
    pub fn describe(&self) -> String {
        match self {
            Tok::Num { text, .. } => text.clone(),
            Tok::Ident(s) => s.clone(),
            Tok::Func(f) => f.name().to_string(),
            Tok::Const(c) => c.name().to_string(),
            Tok::Kw(k) => format!("{k:?}").to_lowercase(),
            Tok::Plus => "+".into(),
            Tok::Minus => "-".into(),
            Tok::Star => "*".into(),
            Tok::Slash => "/".into(),
            Tok::Caret => "^".into(),
            Tok::Underscore => "_".into(),
            Tok::Bang => "!".into(),
            Tok::Comma => ",".into(),
            Tok::Colon => ":".into(),
            Tok::Pipe => "|".into(),
            Tok::LParen => "(".into(),
            Tok::RParen => ")".into(),
            Tok::LBracket => "[".into(),
            Tok::RBracket => "]".into(),
            Tok::LBrace => "{".into(),
            Tok::RBrace => "}".into(),
            Tok::Rel(r) => r.symbol().into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

/// Tokenizes `src`.
pub fn lex(src: &str) -> Result<Vec<Token>, ParseError> {
    Lexer {
        src,
        pos: 0,
        out: Vec::new(),
        words: names::splittable_words(),
    }
    .run()
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    out: Vec<Token>,
    words: Vec<&'static str>,
}

impl Lexer<'_> {
    fn run(mut self) -> Result<Vec<Token>, ParseError> {
        while let Some(c) = self.peek() {
            let start = self.pos;
            if c.is_whitespace() {
                self.bump();
            } else if c.is_ascii_digit()
                || (c == '.' && self.peek_at(1).is_some_and(|d| d.is_ascii_digit()))
            {
                self.number();
            } else if c.is_ascii_alphabetic() {
                self.letters();
            } else if c == '\\' {
                self.command()?;
            } else {
                self.bump();
                let tok = match c {
                    '+' => Tok::Plus,
                    '-' | '−' => Tok::Minus,
                    '*' | '·' | '×' | '⋅' => Tok::Star,
                    '/' | '÷' => Tok::Slash,
                    '^' => Tok::Caret,
                    '_' => Tok::Underscore,
                    '!' => Tok::Bang,
                    ',' => Tok::Comma,
                    ':' => Tok::Colon,
                    '|' => Tok::Pipe,
                    '(' => Tok::LParen,
                    ')' => Tok::RParen,
                    '[' => Tok::LBracket,
                    ']' => Tok::RBracket,
                    '{' => Tok::LBrace,
                    '}' => Tok::RBrace,
                    '=' => Tok::Rel(Rel::Eq),
                    '<' if self.eat('=') => Tok::Rel(Rel::Le),
                    '>' if self.eat('=') => Tok::Rel(Rel::Ge),
                    '<' => Tok::Rel(Rel::Lt),
                    '>' => Tok::Rel(Rel::Gt),
                    '≤' => Tok::Rel(Rel::Le),
                    '≥' => Tok::Rel(Rel::Ge),
                    '√' => Tok::Func(Func::Sqrt),
                    'π' => Tok::Const(Constant::Pi),
                    'τ' => Tok::Const(Constant::Tau),
                    '∂' => Tok::Kw(Keyword::Partial),
                    '∇' => self.nabla(),
                    '∫' => Tok::Kw(Keyword::Int),
                    'Σ' | '∑' => Tok::Kw(Keyword::Sum),
                    'Π' | '∏' => Tok::Kw(Keyword::Prod),
                    _ => match names::greek_from_char(c) {
                        Some(name) => Tok::Ident(name.to_string()),
                        None => {
                            return Err(ParseError::new(
                                ParseErrorKind::UnexpectedChar(c),
                                Span::new(start, self.pos),
                            ));
                        }
                    },
                };
                self.push(tok, start);
            }
        }
        Ok(self.out)
    }

    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.src[self.pos..].chars().nth(n)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn push(&mut self, tok: Tok, start: usize) {
        self.out.push(Token {
            tok,
            span: Span::new(start, self.pos),
        });
    }

    fn number(&mut self) {
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
        }
        if self.peek() == Some('.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.bump();
            }
        }
        let text = &self.src[start..self.pos];
        let value = text.parse::<f64>().unwrap_or(f64::NAN);
        self.push(
            Tok::Num {
                value,
                text: text.to_string(),
            },
            start,
        );
    }

    /// Splits a run of ASCII letters into words / single letters.
    fn letters(&mut self) {
        let run_start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.bump();
        }
        let run_end = self.pos;
        let run = &self.src[run_start..run_end];
        let mut i = 0;
        while i < run.len() {
            let rest = &run[i..];
            let start = run_start + i;
            let word = self.words.iter().find(|w| rest.starts_with(**w)).copied();
            let (text, len) = match word {
                Some(w) => (w, w.len()),
                None => (&rest[..1], 1),
            };
            i += len;
            // `atan2`: the digit belongs to the name.
            let tok = if text == "atan" && i == run.len() && self.src[run_end..].starts_with('2') {
                self.pos = run_end + 1;
                Tok::Func(Func::Atan2)
            } else {
                word_token(text)
            };
            let end = if matches!(tok, Tok::Func(Func::Atan2)) {
                self.pos
            } else {
                run_start + i
            };
            self.out.push(Token {
                tok,
                span: Span::new(start, end),
            });
        }
    }

    /// LaTeX command after `\`.
    fn command(&mut self) -> Result<(), ParseError> {
        let start = self.pos;
        self.bump(); // '\'
        let Some(c) = self.peek() else {
            return Err(ParseError::new(
                ParseErrorKind::UnknownCommand(String::new()),
                Span::new(start, self.pos),
            ));
        };
        if !c.is_ascii_alphabetic() {
            self.bump();
            match c {
                // spacing commands
                ',' | ';' | ':' | '!' | ' ' => {}
                '{' => self.push(Tok::LBrace, start),
                '}' => self.push(Tok::RBrace, start),
                '|' => self.push(Tok::Pipe, start),
                _ => {
                    return Err(ParseError::new(
                        ParseErrorKind::UnknownCommand(c.to_string()),
                        Span::new(start, self.pos),
                    ));
                }
            }
            return Ok(());
        }
        let name_start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.bump();
        }
        let name = self.src[name_start..self.pos].to_string();
        let tok = match name.as_str() {
            "left" | "right" | "big" | "Big" | "bigg" | "Bigg" => {
                // Sizing prefix: the next character is the delimiter; `\right.` is an invisible one.
                self.skip_spaces();
                if self.eat('.') {
                    return Ok(());
                }
                return Ok(());
            }
            "frac" | "dfrac" | "tfrac" => Tok::Kw(Keyword::Frac),
            "cdot" | "times" | "ast" => Tok::Star,
            "div" => Tok::Slash,
            "le" | "leq" | "leqslant" => Tok::Rel(Rel::Le),
            "ge" | "geq" | "geqslant" => Tok::Rel(Rel::Ge),
            "lt" => Tok::Rel(Rel::Lt),
            "gt" => Tok::Rel(Rel::Gt),
            "int" => Tok::Kw(Keyword::Int),
            "sum" => Tok::Kw(Keyword::Sum),
            "prod" => Tok::Kw(Keyword::Prod),
            "partial" => Tok::Kw(Keyword::Partial),
            "nabla" => self.nabla(),
            "pi" => Tok::Const(Constant::Pi),
            "tau" => Tok::Const(Constant::Tau),
            "varphi" => Tok::Ident("phi".into()),
            "vartheta" => Tok::Ident("theta".into()),
            "varepsilon" => Tok::Ident("epsilon".into()),
            "sqrt" => Tok::Func(Func::Sqrt),
            "operatorname" | "mathrm" | "text" | "operatorname*" => {
                return self.braced_word(start);
            }
            other => match names::lookup_word(other) {
                Some(Word::Func(f)) => Tok::Func(f),
                Some(Word::Const(c)) => Tok::Const(c),
                Some(Word::Greek(g)) => Tok::Ident(g.to_string()),
                _ => {
                    return Err(ParseError::new(
                        ParseErrorKind::UnknownCommand(name),
                        Span::new(start, self.pos),
                    ));
                }
            },
        };
        self.push(tok, start);
        Ok(())
    }

    /// `\operatorname{sech}` / `\mathrm{d}`: the braced text is treated as a word.
    fn braced_word(&mut self, start: usize) -> Result<(), ParseError> {
        self.skip_spaces();
        if !self.eat('{') {
            return Err(ParseError::new(
                ParseErrorKind::UnexpectedToken {
                    found: self.peek().map(String::from).unwrap_or_default(),
                    expected: "'{' after the command",
                },
                Span::new(start, self.pos),
            ));
        }
        let word_start = self.pos;
        while self.peek().is_some_and(|c| c != '}') {
            self.bump();
        }
        let word = self.src[word_start..self.pos].trim().to_string();
        if !self.eat('}') {
            return Err(ParseError::new(
                ParseErrorKind::UnexpectedEnd { expected: "'}'" },
                Span::new(start, self.pos),
            ));
        }
        let tok = match names::lookup_word(&word) {
            Some(w) => word_token_from(w),
            None if word.len() == 1 && word.chars().all(|c| c.is_ascii_alphabetic()) => {
                Tok::Ident(word)
            }
            None => {
                return Err(ParseError::new(
                    ParseErrorKind::UnknownCommand(format!("operatorname{{{word}}}")),
                    Span::new(start, self.pos),
                ));
            }
        };
        self.push(tok, start);
        Ok(())
    }

    /// After `∇` / `\nabla`: `∇·F` is div F and `∇×F` curl F (also `\nabla\cdot`, `\nabla\times`, D-83).
    fn nabla(&mut self) -> Tok {
        let save = self.pos;
        self.skip_spaces();
        let rest = &self.src[self.pos..];
        for (prefix, kw) in [
            ("·", Keyword::Div),
            ("⋅", Keyword::Div),
            ("\\cdot", Keyword::Div),
            ("×", Keyword::Curl),
            ("\\times", Keyword::Curl),
        ] {
            if rest.starts_with(prefix)
                && !rest[prefix.len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic() && prefix.starts_with('\\'))
            {
                self.pos += prefix.len();
                return Tok::Kw(kw);
            }
        }
        self.pos = save;
        Tok::Kw(Keyword::Grad)
    }

    fn skip_spaces(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.bump();
        }
    }
}

fn word_token(text: &str) -> Tok {
    match names::lookup_word(text) {
        Some(w) => word_token_from(w),
        None => Tok::Ident(text.to_string()),
    }
}

fn word_token_from(w: Word) -> Tok {
    match w {
        Word::Func(f) => Tok::Func(f),
        Word::Const(c) => Tok::Const(c),
        Word::Keyword(k) => Tok::Kw(k),
        Word::Greek(g) => Tok::Ident(g.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(src: &str) -> Vec<Tok> {
        lex(src).expect("lex").into_iter().map(|t| t.tok).collect()
    }

    fn id(s: &str) -> Tok {
        Tok::Ident(s.into())
    }

    #[test]
    fn splits_letter_runs() {
        assert_eq!(toks("xy"), vec![id("x"), id("y")]);
        assert_eq!(toks("sinx"), vec![Tok::Func(Func::Sin), id("x")]);
        assert_eq!(toks("sinhx"), vec![Tok::Func(Func::Sinh), id("x")]);
        assert_eq!(toks("pir"), vec![Tok::Const(Constant::Pi), id("r")]);
        assert_eq!(toks("theta"), vec![id("theta")]);
        assert_eq!(toks("ex"), vec![Tok::Const(Constant::E), id("x")]);
        assert_eq!(toks("sign"), vec![Tok::Func(Func::Sign)]);
        assert_eq!(toks("xi"), vec![id("x"), id("i")]);
    }

    #[test]
    fn atan2_keeps_digit() {
        assert_eq!(toks("atan2"), vec![Tok::Func(Func::Atan2)]);
        assert_eq!(
            toks("atan 2"),
            vec![
                Tok::Func(Func::Atan),
                Tok::Num {
                    value: 2.0,
                    text: "2".into()
                }
            ]
        );
    }

    #[test]
    fn numbers_and_operators() {
        assert_eq!(
            toks(".5<=x"),
            vec![
                Tok::Num {
                    value: 0.5,
                    text: ".5".into()
                },
                Tok::Rel(Rel::Le),
                id("x")
            ]
        );
    }

    #[test]
    fn unicode_symbols() {
        assert_eq!(
            toks("θ·π−√"),
            vec![
                id("theta"),
                Tok::Star,
                Tok::Const(Constant::Pi),
                Tok::Minus,
                Tok::Func(Func::Sqrt)
            ]
        );
    }

    #[test]
    fn latex_commands() {
        assert_eq!(
            toks("\\left(\\theta\\cdot\\pi\\right)\\le\\operatorname{sech}"),
            vec![
                Tok::LParen,
                id("theta"),
                Tok::Star,
                Tok::Const(Constant::Pi),
                Tok::RParen,
                Tok::Rel(Rel::Le),
                Tok::Func(Func::Sech)
            ]
        );
        assert_eq!(toks("\\left\\{\\right."), vec![Tok::LBrace]);
        assert_eq!(toks("a\\,b"), vec![id("a"), id("b")]);
    }

    #[test]
    fn errors_have_spans() {
        let e = lex("x + $").unwrap_err();
        assert_eq!(e.kind, ParseErrorKind::UnexpectedChar('$'));
        assert_eq!(e.span, Span::new(4, 5));
        let e = lex("\\mathbb{R}").unwrap_err();
        assert_eq!(e.kind, ParseErrorKind::UnknownCommand("mathbb".into()));
    }
}
