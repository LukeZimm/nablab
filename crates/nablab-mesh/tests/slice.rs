//! Slices and projections (REQ: UI-6; D-10, D-19).

#![allow(clippy::unwrap_used)]

use std::f64::consts::{PI, TAU};

use nablab_math::{Plot, Tape, classify, parse_statement};
use nablab_mesh::slice::{
    curve_crossings, project_lines, project_triangles, silhouette, slice_parametric, slice_zero_set,
};
use nablab_mesh::{
    CurveSettings, Domain, ImplicitSettings, Plane, SliceSettings, mesh_curve, mesh_implicit,
};

fn zero_set(src: &str) -> Tape {
    let f = match classify(&parse_statement(src).unwrap()).unwrap() {
        Plot::Implicit { f } => f,
        Plot::Explicit { dep, expr } => nablab_math::Expr::bin(
            nablab_math::BinOp::Sub,
            nablab_math::Expr::var(dep.name()),
            expr,
        ),
        p => panic!("{p:?}"),
    };
    Tape::compile(&f, &["x", "y", "z"]).unwrap()
}

fn length(segs: &[[[f64; 2]; 2]]) -> f64 {
    segs.iter()
        .map(|[a, b]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt())
        .sum()
}

#[test]
fn plane_bases() {
    let z = Plane::new([0.0, 0.0, 2.0], 4.0).unwrap();
    assert_eq!(z.offset, 2.0);
    let b = z.basis();
    assert_eq!(b.names, Some(["x", "y"]));
    assert_eq!(b.to_plane([3.0, 4.0, 2.0]), [3.0, 4.0]);
    assert_eq!(
        Plane::new([1.0, 0.0, 0.0], 1.0).unwrap().basis().names,
        Some(["y", "z"])
    );
    assert_eq!(
        Plane::new([0.0, -1.0, 0.0], 1.0).unwrap().basis().names,
        Some(["x", "z"])
    );
    // A slanted plane: orthonormal, right-handed, t̂ points as far "up" as possible, round trip.
    let p = Plane::new([1.0, 2.0, -1.0], 3.0).unwrap();
    let b = p.basis();
    assert!(b.names.is_none());
    let dot = |a: [f64; 3], c: [f64; 3]| a[0] * c[0] + a[1] * c[1] + a[2] * c[2];
    assert!(dot(b.s, b.t).abs() < 1e-12 && (dot(b.s, b.s) - 1.0).abs() < 1e-12);
    assert!(dot(b.s, p.normal).abs() < 1e-12 && b.t[2] > 0.0);
    let q = b.from_plane([0.7, -1.3]);
    assert!(p.distance(q).abs() < 1e-12);
    let back = b.to_plane(q);
    assert!((back[0] - 0.7).abs() < 1e-12 && (back[1] + 1.3).abs() < 1e-12);
    assert!(Plane::new([0.0; 3], 1.0).is_none());
    // The plane's footprint in a box.
    let r = z
        .basis()
        .rect_in_box(&z, &[[-3.0, 3.0], [-1.0, 1.0], [0.0, 5.0]])
        .unwrap();
    assert_eq!(r, [[-3.0, 3.0], [-1.0, 1.0]]);
    assert!(
        z.basis()
            .rect_in_box(&z, &[[-3.0, 3.0], [-1.0, 1.0], [3.0, 5.0]])
            .is_none()
    );
}

#[test]
fn sphere_sliced_by_z0_is_the_unit_circle() {
    // REQ: UI-6 — sphere ∩ z = 0 → unit circle.
    let plane = Plane::new([0.0, 0.0, 1.0], 0.0).unwrap();
    let segs = slice_zero_set(
        &zero_set("x^2 + y^2 + z^2 = 1"),
        &plane,
        [[-2.0, 2.0], [-2.0, 2.0]],
        SliceSettings::default(),
    );
    assert!(!segs.is_empty());
    for p in segs.iter().flatten() {
        assert!(
            ((p[0] * p[0] + p[1] * p[1]).sqrt() - 1.0).abs() < 1e-9,
            "{p:?}"
        );
    }
    assert!(
        (length(&segs) - TAU).abs() / TAU < 1e-3,
        "{}",
        length(&segs)
    );
    // Slanted plane through the centre: still a great circle of radius 1.
    let plane = Plane::new([1.0, 1.0, 1.0], 0.0).unwrap();
    let segs = slice_zero_set(
        &zero_set("x^2 + y^2 + z^2 = 1"),
        &plane,
        [[-2.0, 2.0], [-2.0, 2.0]],
        SliceSettings::default(),
    );
    assert!((length(&segs) - TAU).abs() / TAU < 1e-3);
    // Misses: nothing.
    let plane = Plane::new([0.0, 0.0, 1.0], 3.0).unwrap();
    assert!(
        slice_zero_set(
            &zero_set("x^2 + y^2 + z^2 = 1"),
            &plane,
            [[-2.0, 2.0], [-2.0, 2.0]],
            SliceSettings::default()
        )
        .is_empty()
    );
}

#[test]
fn explicit_surfaces_and_jumps() {
    // z = x² − y² sliced by x = 1 gives z = 1 − y² in the (y, z) plane.
    let plane = Plane::new([1.0, 0.0, 0.0], 1.0).unwrap();
    let segs = slice_zero_set(
        &zero_set("z = x^2 - y^2"),
        &plane,
        [[-3.0, 3.0], [-9.0, 2.0]],
        SliceSettings::default(),
    );
    assert!(!segs.is_empty());
    for p in segs.iter().flatten() {
        assert!((p[1] - (1.0 - p[0] * p[0])).abs() < 1e-8, "{p:?}");
    }
    // floor: the slice of z = floor(x) by y = 0 has steps but no vertical bridges.
    let plane = Plane::new([0.0, 1.0, 0.0], 0.0).unwrap();
    let segs = slice_zero_set(
        &zero_set("z = floor(x)"),
        &plane,
        [[-3.0, 3.0], [-4.0, 4.0]],
        SliceSettings::default(),
    );
    for [a, b] in &segs {
        assert!((a[1] - b[1]).abs() < 1e-9, "step bridged: {a:?} {b:?}");
    }
}

#[test]
fn parametric_surface_and_curve_slices() {
    // ρ = 1 sliced by z = 0.5: circle of radius √0.75.
    let Plot::ParametricSurface {
        params,
        comps,
        ranges,
    } = classify(&parse_statement("rho = 1").unwrap()).unwrap()
    else {
        panic!()
    };
    let names = [params[0].as_str(), params[1].as_str()];
    let tapes = comps.map(|c| Tape::compile(&c, &names).unwrap());
    let uv = ranges.map(|(a, b)| [a.unwrap(), b.unwrap()]);
    let plane = Plane::new([0.0, 0.0, 1.0], 0.5).unwrap();
    let segs = slice_parametric(&tapes, uv, &plane, SliceSettings::default());
    let r = 0.75f64.sqrt();
    for p in segs.iter().flatten() {
        assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - r).abs() < 1e-8);
    }
    assert!((length(&segs) - TAU * r).abs() / (TAU * r) < 1e-3);

    // The helix (cos t, sin t, t) crosses z = 1 once for t in [0, 4π]: at (cos 1, sin 1).
    let Plot::ParametricCurve { param, comps, .. } =
        classify(&parse_statement("(cos(t), sin(t), t)").unwrap()).unwrap()
    else {
        panic!()
    };
    let tapes = comps.map(|c| Tape::compile(&c, &[param.as_str()]).unwrap());
    let pts = curve_crossings(
        &tapes,
        [0.0, 4.0 * PI],
        &Plane::new([0.0, 0.0, 1.0], 1.0).unwrap(),
    );
    assert_eq!(pts.len(), 1);
    assert!((pts[0][0] - 1f64.cos()).abs() < 1e-9 && (pts[0][1] - 1f64.sin()).abs() < 1e-9);
}

#[test]
fn shadows_and_contour_stacks() {
    // REQ: UI-6 — helix shadow on z = 0 → circle; sphere's shadow outline is its equator; paraboloid contours.
    let Plot::ParametricCurve { param, comps, .. } =
        classify(&parse_statement("(cos(t), sin(t), t/5)").unwrap()).unwrap()
    else {
        panic!()
    };
    let helix = mesh_curve(
        &comps,
        &param,
        [0.0, TAU],
        Domain::new([[-2.0, 2.0]; 3]),
        CurveSettings::default(),
    )
    .unwrap();
    let z0 = Plane::new([0.0, 0.0, 1.0], 0.0).unwrap();
    let shadow = project_lines(&helix, &z0);
    for p in shadow.iter().flatten() {
        assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - 1.0).abs() < 2e-3);
    }
    assert!((length(&shadow) - TAU).abs() / TAU < 5e-3);

    let Plot::Implicit { f } = classify(&parse_statement("x^2 + y^2 + z^2 = 1").unwrap()).unwrap()
    else {
        panic!()
    };
    let sphere = mesh_implicit(
        &f,
        Domain::new([[-2.0, 2.0]; 3]),
        ImplicitSettings::default(),
    )
    .unwrap();
    let outline = silhouette(&sphere, &z0);
    for p in outline.iter().flatten() {
        assert!(
            ((p[0] * p[0] + p[1] * p[1]).sqrt() - 1.0).abs() < 5e-3,
            "{p:?}"
        );
    }
    assert!(
        (length(&outline) - TAU).abs() / TAU < 0.01,
        "{}",
        length(&outline)
    );
    // The projected triangles cover the unit disc twice (front and back).
    let area: f64 = project_triangles(&sphere, &z0)
        .iter()
        .map(|t| {
            0.5 * ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1])
                - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]))
                .abs()
        })
        .sum();
    assert!((area - 2.0 * PI).abs() / (2.0 * PI) < 0.01, "{area}");

    // Contour stack of z = x² + y² on z = 0 at c = 1..4: circles of radius √c.
    let tape = zero_set("z = x^2 + y^2");
    for c in 1..=4 {
        let segs = slice_zero_set(
            &tape,
            &z0.shifted(f64::from(c)),
            [[-3.0, 3.0], [-3.0, 3.0]],
            SliceSettings::default(),
        );
        let r = f64::from(c).sqrt();
        assert!(!segs.is_empty());
        for p in segs.iter().flatten() {
            assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - r).abs() < 1e-8);
        }
    }
}
