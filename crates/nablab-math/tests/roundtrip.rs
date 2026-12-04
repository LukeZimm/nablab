//! Property tests: printing any AST and parsing it back gives the same AST (REQ: IN-1, IN-7).

#![allow(clippy::unwrap_used)]

use nablab_math::ast::{BigOpKind, BinOp, Chain, Expr, Rel};
use nablab_math::names::{Constant, Func};
use nablab_math::{parse_expr, to_latex, to_text};
use proptest::prelude::*;

fn leaf() -> impl Strategy<Value = Expr> {
    prop_oneof![
        prop::sample::select(vec![0.0, 1.0, 2.0, 0.5, 3.25, 10.0, 100.0]).prop_map(Expr::Num),
        prop::sample::select(vec!["x", "y", "z", "t", "theta", "rho", "a_1"]).prop_map(Expr::var),
        prop::sample::select(vec![Constant::Pi, Constant::E, Constant::Tau]).prop_map(Expr::Const),
    ]
}

fn unary_func() -> impl Strategy<Value = Func> {
    use Func::*;
    prop::sample::select(vec![
        Sin, Cos, Tan, Sec, Csc, Cot, Asin, Acos, Atan, Asec, Sinh, Cosh, Tanh, Sech, Coth, Asinh,
        Acosh, Atanh, Exp, Ln, Log, Sqrt, Abs, Sign, Floor, Ceil, Round,
    ])
}

fn rel() -> impl Strategy<Value = Rel> {
    prop::sample::select(vec![Rel::Eq, Rel::Lt, Rel::Le, Rel::Gt, Rel::Ge])
}

fn expr() -> impl Strategy<Value = Expr> {
    leaf().prop_recursive(5, 48, 3, |inner| {
        let b = || inner.clone().prop_map(Box::new);
        prop_oneof![
            inner.clone().prop_map(Expr::neg),
            (
                prop::sample::select(vec![
                    BinOp::Add,
                    BinOp::Sub,
                    BinOp::Mul,
                    BinOp::Div,
                    BinOp::Pow
                ]),
                inner.clone(),
                inner.clone()
            )
                .prop_map(|(op, a, c)| Expr::bin(op, a, c)),
            (unary_func(), inner.clone()).prop_map(|(f, a)| Expr::call1(f, a)),
            (
                prop::sample::select(vec![
                    Func::Min,
                    Func::Max,
                    Func::Mod,
                    Func::Atan2,
                    Func::Root,
                    Func::LogBase
                ]),
                inner.clone(),
                inner.clone()
            )
                .prop_map(|(f, a, c)| Expr::Call(f, vec![a, c])),
            inner.clone().prop_map(|a| Expr::Factorial(Box::new(a))),
            (
                inner.clone(),
                rel(),
                inner.clone(),
                inner.clone(),
                prop::option::of(inner.clone())
            )
                .prop_map(|(l, r, rhs, v, o)| Expr::Piecewise {
                    cases: vec![(Chain::relation(l, r, rhs), v)],
                    otherwise: o.map(Box::new),
                }),
            (prop::sample::select(vec!["x", "y", "theta"]), b()).prop_map(|(v, body)| {
                Expr::Deriv {
                    var: v.into(),
                    body,
                }
            }),
            b().prop_map(Expr::Grad),
            (b(), b(), b()).prop_map(|(lo, hi, body)| Expr::Integral {
                var: "x".into(),
                lo,
                hi,
                body
            }),
            (
                prop::sample::select(vec![BigOpKind::Sum, BigOpKind::Prod]),
                b(),
                b(),
                b()
            )
                .prop_map(|(kind, lo, hi, body)| Expr::BigOp {
                    kind,
                    var: "n".into(),
                    lo,
                    hi,
                    body
                }),
            prop::collection::vec(inner.clone(), 2..=3).prop_map(Expr::Tuple),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn text_round_trip(e in expr()) {
        let text = to_text(&e);
        let back = parse_expr(&text);
        prop_assert_eq!(back.as_ref().ok(), Some(&e), "text: {}  err: {:?}", text, back.as_ref().err());
    }

    #[test]
    fn latex_round_trip(e in expr()) {
        let latex = to_latex(&e);
        let back = parse_expr(&latex);
        prop_assert_eq!(back.as_ref().ok(), Some(&e), "latex: {}  err: {:?}", latex, back.as_ref().err());
    }
}
