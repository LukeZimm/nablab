//! Every kind of integral checked against published values: standard textbook examples (Stewart, *Calculus*,
//! chapters 15–16, whose answers are reproduced in most multivariable calculus courses), mathematical constants
//! (OEIS) and classical results (Gauss's law, Pappus). Each expected value is given in closed form with a one-line
//! derivation, so it can be checked by hand, and is computed here the way the app does it: a typed row in a
//! document, classified, then evaluated by the same code the app runs.

use nablab::line_integrals::LineIntegrals;
use nablab::state::Document;
use nablab::surface_integrals::SurfaceIntegrals;
use nablab_math::Plot;
use std::f64::consts::{E, PI, SQRT_2};

/// The value of the integral typed as the last row (after any definition rows), as the app computes it.
fn value(rows: &[&str]) -> f64 {
    let mut doc = Document::default();
    doc.rows[0].text = rows[0].to_owned();
    for r in &rows[1..] {
        doc.push_row(r);
    }
    doc.sync_env();
    let last = doc.rows.len() - 1;
    let id = doc.rows[last].id;
    let plot = doc.rows[last].analysis().plot().cloned();
    let error = doc.rows[last].analysis().error();
    match plot {
        // Single integrals are evaluated while the row is classified (D-08).
        Some(Plot::Value(v)) => v,
        Some(Plot::Integral { .. }) => {
            let (_, key) = nablab::scene::wanted_integrals(&mut doc)
                .into_iter()
                .find(|(k, _)| *k == id)
                .expect("an integral job");
            nablab_mesh::integrate::integrate(&key.integrand, &key.levels, key.double, key.ranges)
                .expect("compiles")
                .value
        }
        Some(Plot::LineIntegral { .. }) => {
            let mut lines = LineIntegrals::default();
            lines.update(&mut doc);
            lines.result(id).expect("computed").value
        }
        Some(Plot::SurfaceIntegral { .. }) => {
            let mut surfaces = SurfaceIntegrals::default();
            surfaces.update(&mut doc);
            let r = surfaces.result(id).expect("built");
            assert!(r.error.is_none(), "{rows:?}: {:?}", r.error);
            r.pieces
                .iter()
                .map(|p| {
                    nablab_mesh::integrate::integrate(
                        &p.key.integrand,
                        &p.key.levels,
                        p.key.double,
                        p.key.ranges,
                    )
                    .expect("compiles")
                    .value
                })
                .sum()
        }
        other => panic!("{rows:?}: not an integral: {other:?} ({error:?})"),
    }
}

/// Checks each case to a relative accuracy of `tol` (absolute near zero).
fn check(cases: &[(&[&str], f64, &str)], tol: f64) {
    let mut failures = Vec::new();
    for (rows, exact, source) in cases {
        let v = value(rows);
        let err = (v - exact).abs() / exact.abs().max(1.0);
        if err.is_nan() || err > tol {
            failures.push(format!(
                "{source}: {:?} = {v}, published {exact} (relative error {err:.1e})",
                rows.last().expect("a row")
            ));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn single_integrals() {
    // REQ: IN-2, D-08, D-92 — numeric definite integrals, computed adaptively when their value is shown.
    check(
        &[
            (&["int_0^pi sin(x) dx"], 2.0, "∫₀^π sin x dx = [−cos x] = 2"),
            (
                &["int_0^1 4/(1 + x^2) dx"],
                PI,
                "∫₀¹ 4/(1+x²) dx = 4 arctan 1 = π",
            ),
            (
                &["int_{-10}^{10} e^{-x^2} dx"],
                PI.sqrt(),
                "Gaussian integral √π (the tails beyond ±10 are below 1e-44)",
            ),
            (
                &["int_0^1 x^x dx"],
                0.783_430_510_712_134_4,
                "Sophomore's dream Σ (−1)^(n+1) n^(−n), OEIS A083648",
            ),
            (
                &["int_0^1 arctan(x)/x dx"],
                0.915_965_594_177_219,
                "Catalan's constant G, OEIS A006752",
            ),
            (
                &["int_1^e ln(x) dx"],
                1.0,
                "∫₁^e ln x dx = [x ln x − x] = 1",
            ),
        ],
        1e-9,
    );
}

#[test]
fn single_integrals_with_an_endpoint_singularity() {
    // REQ: IN-2, D-92 — ∫₀^{π/2} ln(sin x) dx = −(π/2) ln 2 (Euler): a logarithmic singularity at 0, which the
    // fixed rule (D-08) got wrong in the 3rd digit; shown values are computed adaptively.
    check(
        &[(
            &["int_0^{pi/2} ln(sin(x)) dx"],
            -PI / 2.0 * 2f64.ln(),
            "Euler: ∫₀^{π/2} ln sin x dx = −(π/2) ln 2",
        )],
        1e-9,
    );
}

#[test]
fn double_integrals() {
    // REQ: IN-11, D-80
    check(
        &[
            (
                &["integrate x - 3y^2 over 0 <= x <= 2, 1 <= y <= 2"],
                -12.0,
                "Stewart §15.1: ∬ (x − 3y²) dA over [0,2]×[1,2] = 2 − 14 = −12",
            ),
            (
                &["integrate x + 2y over 2x^2 <= y <= 1 + x^2"],
                32.0 / 15.0,
                "Stewart §15.2: ∬ (x + 2y) dA between y = 2x² and y = 1 + x² = ∫₋₁¹ (1 + 2x² − 3x⁴) dx = 32/15",
            ),
            (
                &["integrate 3x + 4y^2 over 1 <= x^2 + y^2 <= 4, y >= 0"],
                7.5 * PI,
                "Stewart §15.3: ∬ (3x + 4y²) dA over the upper half annulus 1 ≤ r ≤ 2 = 15 · π/2",
            ),
            (
                &["integrate 1 - x^2 - y^2 over x^2 + y^2 <= 1"],
                PI / 2.0,
                "Stewart §15.3: volume under z = 1 − x² − y² above z = 0, 2π ∫₀¹ (1 − r²) r dr = π/2",
            ),
            (
                &["integrate e^{-(x^2 + y^2)} over x^2 + y^2 <= 9"],
                PI * (1.0 - (-9f64).exp()),
                "Polar Gaussian: 2π ∫₀³ e^(−r²) r dr = π (1 − e⁻⁹)",
            ),
            (
                &["integrate 1 over r <= 2"],
                4.0 * PI,
                "Area of a disc of radius 2, typed in polar form",
            ),
        ],
        1e-7,
    );
}

#[test]
fn triple_integrals() {
    // REQ: IN-11, D-80
    check(
        &[
            (
                &["integrate x y z^2 over 0 <= x <= 1, -1 <= y <= 2, 0 <= z <= 3"],
                27.0 / 4.0,
                "Stewart §15.6: ∭ xyz² dV over [0,1]×[−1,2]×[0,3] = (1/2)(3/2)(9) = 27/4",
            ),
            (
                &["integrate z over x >= 0, y >= 0, z >= 0, x + y + z <= 1"],
                1.0 / 24.0,
                "Stewart §15.6: ∭ z dV over the tetrahedron x, y, z ≥ 0, x + y + z ≤ 1 = 1/24",
            ),
            (
                &["integrate sqrt(x^2 + y^2) over 1 - x^2 - y^2 <= z <= 4, x^2 + y^2 <= 1"],
                12.0 * PI / 5.0,
                "Stewart §15.7: ∭ √(x²+y²) dV between z = 1 − x² − y² and z = 4 = 2π ∫₀¹ (3r² + r⁴) dr = 12π/5",
            ),
            (
                &["integrate e^{(x^2 + y^2 + z^2)^{3/2}} over x^2 + y^2 + z^2 <= 1"],
                4.0 * PI / 3.0 * (E - 1.0),
                "Stewart §15.8: ∭ e^((x²+y²+z²)^(3/2)) dV over the unit ball = 4π ∫₀¹ ρ² e^(ρ³) dρ = (4π/3)(e − 1)",
            ),
            (
                &["integrate 1 over rho <= 2"],
                32.0 * PI / 3.0,
                "Volume of a ball of radius 2, (4/3)π · 8, typed in spherical form",
            ),
            (
                &["integrate 3y over 0 <= z <= 1 - x^2, y >= 0, y + z <= 2"],
                184.0 / 35.0,
                "Stewart §16.9: ∭ div F dV with div F = 3y = ∫₋₁¹ ½ (8 − (1 + x²)³) dx = 184/35",
            ),
        ],
        1e-7,
    );
}

#[test]
fn line_integrals() {
    // REQ: IN-13, D-86
    check(
        &[
            (
                &["integrate 2 + x^2 y along (cos t, sin t, 0), 0 <= t <= pi"],
                2.0 * PI + 2.0 / 3.0,
                "Stewart §16.2: ∫ (2 + x²y) ds over the upper half of the unit circle = 2π + 2/3",
            ),
            (
                &["integrate (x^2, -x y, 0) along (cos t, sin t, 0), 0 <= t <= pi/2"],
                -2.0 / 3.0,
                "Stewart §16.2: work of F = (x², −xy) along the quarter circle = −2∫ cos²t sin t dt = −2/3",
            ),
            (
                &["integrate (x y, y z, z x) along (t, t^2, t^3), 0 <= t <= 1"],
                27.0 / 28.0,
                "Stewart §16.2: work of F = (xy, yz, zx) along the twisted cubic = ∫₀¹ (t³ + 5t⁶) dt = 27/28",
            ),
            (
                &[
                    "integrate (x^4, x y, 0) along from (0, 0, 0) to (1, 0, 0) to (0, 1, 0) to (0, 0, 0)",
                ],
                1.0 / 6.0,
                "Stewart §16.4 (Green's theorem): ∮ x⁴ dx + xy dy round the triangle = ∬ y dA = 1/6",
            ),
            (
                &["integrate (-y^2, x, z^2) along (cos t, sin t, 2 - sin t), 0 <= t <= 2pi"],
                PI,
                "Stewart §16.8 (Stokes' theorem): ∮ F·dr round the ellipse where y + z = 2 meets x² + y² = 1 = π",
            ),
            (
                &[
                    "f(x, y, z) = x^2 y z",
                    "integrate ∇f along from (0, 0, 0) to (1, 2, 3)",
                ],
                6.0,
                "Fundamental theorem for line integrals: f(1, 2, 3) − f(0, 0, 0) = 6",
            ),
            (
                &["integrate 1 along (cos t, sin t, t), 0 <= t <= 2pi"],
                2.0 * PI * SQRT_2,
                "Arc length of one turn of the helix (cos t, sin t, t): 2π √2",
            ),
        ],
        1e-8,
    );
}

#[test]
fn surface_integrals() {
    // REQ: IN-14, D-89
    let sphere = "(cos u sin v, sin u sin v, cos v), 0 <= u <= 2pi, 0 <= v <= pi";
    let on_sphere = format!("integrate x^2 across {sphere}");
    check(
        &[
            (
                &[on_sphere.as_str()],
                4.0 * PI / 3.0,
                "Stewart §16.7: ∬ x² dS over the unit sphere = (1/3) · 4π (parametric)",
            ),
            (
                &["integrate x^2 across boundary of x^2 + y^2 + z^2 <= 1"],
                4.0 * PI / 3.0,
                "Stewart §16.7: the same, as the boundary of the unit ball",
            ),
            (
                &["integrate y across z = x + y^2 over 0 <= x <= 1, 0 <= y <= 2"],
                13.0 * SQRT_2 / 3.0,
                "Stewart §16.7: ∬ y dS on z = x + y² = ∫₀² y √(2 + 4y²) dy = 13√2/3",
            ),
            (
                &["integrate (z, y, x) across boundary of x^2 + y^2 + z^2 <= 1"],
                4.0 * PI / 3.0,
                "Stewart §16.7/16.9: outward flux of (z, y, x) across the unit sphere = 4π/3",
            ),
            (
                &[
                    "R(x, y, z) = (x^2 + y^2 + z^2)^{3/2}",
                    "integrate (x/R(x, y, z), y/R(x, y, z), z/R(x, y, z)) across boundary of x^2 + y^2 + z^2 <= 4",
                ],
                4.0 * PI,
                "Gauss's law: flux of the inverse-square field out of any sphere = 4π",
            ),
            (
                &[
                    "integrate (x y, y^2 + e^{x z^2}, sin(x y)) across boundary of 0 <= z <= 1 - x^2, y >= 0, y + z <= 2",
                ],
                184.0 / 35.0,
                "Stewart §16.9 (divergence theorem): flux out of the solid under z = 1 − x² cut by y = 0, y + z = 2 = 184/35",
            ),
            (
                &[
                    "integrate 1 across ((2 + cos v) cos u, (2 + cos v) sin u, sin v), 0 <= u <= 2pi, 0 <= v <= 2pi",
                ],
                8.0 * PI * PI,
                "Pappus: area of a torus with R = 2, r = 1, 4π² R r = 8π²",
            ),
            (
                &["integrate 1 across boundary of x^2 + y^2 <= 1, 0 <= z <= 3"],
                8.0 * PI,
                "Closed cylinder of radius 1, height 3: side 6π + two discs 2π",
            ),
        ],
        1e-6,
    );
}

#[test]
fn single_integrals_inside_values_and_definitions() {
    // REQ: IN-9, D-92 — a parameter defined by an integral, a value using one, and a nested integral whose inner
    // limit depends on the outer variable (the inner one keeps the fixed rule inside the adaptive outer one).
    check(
        &[
            (
                &["a = int_0^1 x^x dx", "2a"],
                2.0 * 0.783_430_510_712_134_4,
                "Twice the sophomore's dream, through a parameter",
            ),
            (
                &["int_0^{pi/2} ln(sin(x)) dx + int_0^{pi/2} ln(cos(x)) dx"],
                -PI * 2f64.ln(),
                "Euler: each is −(π/2) ln 2",
            ),
            (
                &["int_0^1 int_0^x x y dy dx"],
                1.0 / 8.0,
                "∫₀¹ ∫₀ˣ xy dy dx = ∫₀¹ x³/2 dx = 1/8",
            ),
        ],
        1e-9,
    );
}
