//! Adaptive 1D quadrature: 15-point Gauss–Kronrod with a smoothstep map at the ends (shared by the region
//! integrals in `nablab-mesh`, line integrals, and single integrals whose value is shown, D-92).

use crate::{Expr, Tape};

/// QUADPACK's error estimate from the Kronrod and Gauss results: `|K − G|` overstates the error of the (much
/// more accurate) Kronrod result, so it is scaled down when small.
pub fn error_estimate(k: f64, g: f64, size: f64) -> f64 {
    let d = (k - g).abs();
    if size > 0.0 && d > 0.0 {
        size * (200.0 * d / size).powf(1.5).min(1.0)
    } else {
        d
    }
}

// 15-point Gauss–Kronrod nodes on [-1, 1] (non-negative half) and weights; every other node is also a 7-point
// Gauss node.
const XGK: [f64; 8] = [
    0.991_455_371_120_812_6,
    0.949_107_912_342_758_5,
    0.864_864_423_359_769_1,
    0.741_531_185_599_394_4,
    0.586_087_235_467_691_1,
    0.405_845_151_377_397_2,
    0.207_784_955_007_898_5,
    0.0,
];
const WGK: [f64; 8] = [
    0.022_935_322_010_529_22,
    0.063_092_092_629_978_55,
    0.104_790_010_322_250_2,
    0.140_653_259_715_525_9,
    0.169_004_726_639_267_9,
    0.190_350_578_064_785_4,
    0.204_432_940_075_298_9,
    0.209_482_141_084_727_8,
];
const WG: [f64; 4] = [
    0.129_484_966_168_869_7,
    0.279_705_391_489_276_7,
    0.381_830_050_505_118_9,
    0.417_959_183_673_469_4,
];

/// The 15 nodes of `[a, b]` mapped by smoothstep `a + (b − a)(3s² − 2s³)`, with their Kronrod and Gauss weights
/// (times the map's derivative). Square-root behaviour at either end becomes smooth.
pub fn mapped_nodes(a: f64, b: f64, map: bool) -> [(f64, f64, f64); 15] {
    let mut out = [(0.0, 0.0, 0.0); 15];
    let h = b - a;
    for (i, slot) in out.iter_mut().enumerate() {
        let (k, sign) = if i < 8 { (i, -1.0) } else { (14 - i, 1.0) };
        let t = sign * XGK[k];
        let s = 0.5 * (t + 1.0);
        let (u, du) = if map {
            (s * s * (3.0 - 2.0 * s), 6.0 * s * (1.0 - s))
        } else {
            (s, 1.0)
        };
        let wk = WGK[k];
        let wg = if k % 2 == 1 {
            WG[k / 2]
        } else if k == 7 {
            WG[3]
        } else {
            0.0
        };
        let j = 0.5 * h * du;
        *slot = (a + h * u, wk * j, wg * j);
    }
    out
}

/// A 1D integral by globally adaptive 15-point Gauss–Kronrod (QUADPACK-style error estimate): the piece with the
/// largest error is halved until the total error is below `rel_tol` × ∫|f| (or `abs_tol`), or `max_evals` is
/// reached. Square-root ends are handled by the smoothstep map. Returns the value and its error estimate; a NaN
/// anywhere makes the value NaN. (Line integrals D-86, single integral values D-92.)
pub fn adaptive_1d(
    f: &mut dyn FnMut(f64) -> f64,
    a: f64,
    b: f64,
    rel_tol: f64,
    abs_tol: f64,
    max_evals: usize,
) -> (f64, f64) {
    struct Piece {
        a: f64,
        b: f64,
        value: f64,
        abs: f64,
        error: f64,
    }
    let evals = std::cell::Cell::new(0usize);
    let piece = |a: f64, b: f64, f: &mut dyn FnMut(f64) -> f64| -> Piece {
        let (mut k, mut g, mut abs) = (0.0, 0.0, 0.0);
        for (x, wk, wg) in mapped_nodes(a, b, true) {
            let v = f(x);
            k += wk * v;
            g += wg * v;
            abs += wk * v.abs();
        }
        evals.set(evals.get() + 15);
        Piece {
            a,
            b,
            value: k,
            abs,
            error: error_estimate(k, g, abs),
        }
    };
    if !(a.is_finite() && b.is_finite()) || a == b {
        return (0.0, 0.0);
    }
    // Start from a few pieces so features between the first nodes are seen.
    let n0 = 8;
    let mut pieces: Vec<Piece> = (0..n0)
        .map(|i| {
            let (x0, x1) = (
                a + (b - a) * i as f64 / n0 as f64,
                a + (b - a) * (i + 1) as f64 / n0 as f64,
            );
            piece(x0, x1, f)
        })
        .collect();
    loop {
        let value: f64 = pieces.iter().map(|p| p.value).sum();
        let error: f64 = pieces.iter().map(|p| p.error).sum();
        let abs: f64 = pieces.iter().map(|p| p.abs).sum();
        if value.is_nan() {
            return (f64::NAN, f64::NAN);
        }
        if error <= (rel_tol * abs).max(abs_tol) || evals.get() >= max_evals {
            return (value, error);
        }
        let Some((i, _)) = pieces
            .iter()
            .enumerate()
            .max_by(|x, y| x.1.error.total_cmp(&y.1.error))
        else {
            return (value, error);
        };
        let p = pieces.swap_remove(i);
        let m = 0.5 * (p.a + p.b);
        if !(m > p.a && m < p.b) {
            // Can't split further: keep it as it is.
            pieces.push(Piece { error: 0.0, ..p });
            continue;
        }
        pieces.push(piece(p.a, m, f));
        pieces.push(piece(m, p.b, f));
    }
}

/// Relative accuracy asked of a single integral whose value is shown (D-92).
const VALUE_REL_TOL: f64 = 1e-12;
/// Most integrand evaluations for one such integral. Classifying runs on the UI thread, so this bounds the work
/// (~25 ms for an integrand that never settles, like sin(1/x)).
const VALUE_MAX_EVALS: usize = 50_000;
/// The same for an integral with another integral inside: each evaluation runs the inner 64-point rule, which is
/// itself only accurate to ~1e-9, so asking for more digits only costs time.
const NESTED_REL_TOL: f64 = 1e-10;
const NESTED_MAX_EVALS: usize = 4_000;
/// Values already computed, by expression (they're constants): a row is classified again whenever any definition or
/// slider changes, and the same integral shouldn't be recomputed every frame.
const CACHE_SIZE: usize = 256;

thread_local! {
    static CACHE: std::cell::RefCell<std::collections::HashMap<String, f64>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn has_integral(e: &Expr) -> bool {
    let mut found = matches!(e, Expr::Integral { .. });
    if !found {
        e.visit_children(&mut |c| found |= has_integral(c));
    }
    found
}

/// `e` with every definite integral that has number limits and no other free variable replaced by its value,
/// computed adaptively (D-92): innermost first, so an integral whose limits depend on an outer one's variable stays
/// a fixed-rule integral inside the outer one's integrand. Anything that can't be compiled is left as it is.
pub fn evaluate_constant_integrals(e: &Expr) -> Expr {
    let e = match e.try_map_children::<()>(&mut |c| Ok(evaluate_constant_integrals(c))) {
        Ok(e) => e,
        Err(()) => e.clone(),
    };
    let Expr::Integral { var, lo, hi, body } = &e else {
        return e;
    };
    if !lo.free_vars().is_empty()
        || !hi.free_vars().is_empty()
        || body.free_vars().iter().any(|v| v != var)
    {
        return e;
    }
    let key = format!("{e:?}");
    if let Some(v) = CACHE.with(|c| c.borrow().get(&key).copied()) {
        return Expr::num(v);
    }
    let number = |x: &Expr| Tape::compile(x, &[]).map(|t| t.eval::<f64>(&[]));
    let (Ok(a), Ok(b), Ok(tape)) = (number(lo), number(hi), Tape::compile(body, &[var.as_str()]))
    else {
        return e;
    };
    if !(a.is_finite() && b.is_finite()) {
        return e;
    }
    let (sign, a, b) = if a <= b { (1.0, a, b) } else { (-1.0, b, a) };
    let (tol, max_evals) = if has_integral(body) {
        (NESTED_REL_TOL, NESTED_MAX_EVALS)
    } else {
        (VALUE_REL_TOL, VALUE_MAX_EVALS)
    };
    let (v, _) = adaptive_1d(&mut |x| tape.eval::<f64>(&[x]), a, b, tol, 0.0, max_evals);
    let v = sign * v;
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= CACHE_SIZE {
            c.clear();
        }
        c.insert(key, v);
    });
    Expr::num(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_integrals_that_never_settle_stay_quick() {
        // REQ: D-92 (review for D-93) — classifying runs on the UI thread on every slider change, so an outer integral
        // whose inner one never converges is cut off after a bounded amount of work, and a repeat is cached.
        let e = crate::parse_expr("int_0^1 int_0^x sin(1/(x y)) dy dx").expect("parses");
        let start = std::time::Instant::now();
        let a = evaluate_constant_integrals(&e);
        let first = start.elapsed();
        assert!(matches!(a, Expr::Num(v) if v.is_finite()), "{a:?}");
        // 755 ms in a release build before the cap (seconds in a debug build); ~15 ms now.
        assert!(first.as_secs_f64() < 2.0, "{first:?}");
        let start = std::time::Instant::now();
        assert_eq!(evaluate_constant_integrals(&e), a);
        assert!(start.elapsed().as_secs_f64() < 0.01, "cached");
    }
}
