//! Inequality regions (REQ: IN-10, D-75, D-76): shells, caps and filled areas against known areas.

#![allow(clippy::unwrap_used)]

use nablab_math::{Bound, Plot, classify, parse_statement};
use nablab_mesh::region::{PlaneConditions, boundary_piece, fill_region};
use nablab_mesh::{Domain, FillSettings, RegionSettings, mesh_region};
use std::f64::consts::PI;

fn bounds(src: &str) -> Vec<Bound> {
    match classify(&parse_statement(src).unwrap()).unwrap() {
        Plot::Region { bounds } => bounds,
        other => panic!("{src}: {other:?}"),
    }
}

fn cube(h: f64) -> Domain {
    Domain::new([[-h, h]; 3])
}

/// World-space area of the triangles whose vertices all satisfy `keep`.
fn area_where(m: &nablab_mesh::SurfaceMesh, keep: impl Fn([f64; 3]) -> bool) -> f64 {
    m.world_triangles()
        .filter(|t| t.iter().all(|p| keep(*p)))
        .map(|t| {
            let u: [f64; 3] = std::array::from_fn(|k| t[1][k] - t[0][k]);
            let v: [f64; 3] = std::array::from_fn(|k| t[2][k] - t[0][k]);
            let c = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
        })
        .sum()
}

#[test]
fn a_disk_is_filled_with_the_right_area() {
    // REQ: D-75 — the 2D filler: x² + y² ≤ 1 on the plane z = 0 has area π; with x ≥ 0 too, π/2.
    let levels = [nablab_math::parse_expr("x^2 + y^2 - 1").unwrap()];
    let mut c = PlaneConditions::new(&levels, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]).unwrap();
    let tris = fill_region(&mut c, [[-2.0, 2.0], [-2.0, 2.0]], FillSettings::default());
    let area = |tris: &[[[f64; 2]; 3]]| -> f64 {
        tris.iter()
            .map(|[a, b, c]| {
                0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs()
            })
            .sum()
    };
    assert!((area(&tris) - PI).abs() < 1e-3, "{}", area(&tris));
    let levels = [
        nablab_math::parse_expr("x^2 + y^2 - 1").unwrap(),
        nablab_math::parse_expr("-x").unwrap(),
    ];
    let mut c = PlaneConditions::new(&levels, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]).unwrap();
    let tris = fill_region(&mut c, [[-2.0, 2.0], [-2.0, 2.0]], FillSettings::default());
    assert!((area(&tris) - PI / 2.0).abs() < 1e-3);
}

#[test]
fn a_ball_is_its_sphere_without_caps() {
    // REQ: IN-10 — x² + y² + z² ≤ 4 inside the box: the shell is the sphere (area 16π), no caps.
    let lined = RegionSettings {
        line_spacing: [1.0; 3],
        ..RegionSettings::default()
    };
    let m = mesh_region(&bounds("x^2 + y^2 + z^2 <= 4"), cube(3.0), lined).unwrap();
    assert!(!m.is_empty());
    for i in 0..m.positions.len() {
        let p = m.world_position(i);
        assert!(((p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() - 2.0).abs() < 1e-2);
    }
    let a = area_where(&m, |_| true);
    assert!((a - 16.0 * PI).abs() < 0.02 * 16.0 * PI, "area {a}");
    assert!(!m.lines.is_empty(), "mesh lines on a ≤ boundary");
    // Strict: the same shell without mesh lines.
    let m = mesh_region(&bounds("x^2 + y^2 + z^2 < 4"), cube(3.0), lined).unwrap();
    assert!(m.lines.is_empty());
}

#[test]
fn a_half_space_is_closed_by_caps() {
    // REQ: IN-10, D-75 — z ≤ 0 in the box [−1, 1]³: the plane z = 0 (area 4) plus caps on the bottom (4) and the
    // lower halves of the four sides (4 × 2): 16 in all.
    let m = mesh_region(&bounds("z <= 0"), cube(1.0), RegionSettings::default()).unwrap();
    let a = area_where(&m, |_| true);
    assert!((a - 16.0).abs() < 1e-6, "area {a}");
    assert!(m.world_triangles().flatten().all(|p| p[2] <= 1e-9));
}

#[test]
fn a_region_between_two_surfaces() {
    // REQ: IN-10, D-75 — 0 ≤ z ≤ 4 − x² − y² in [−3, 3]³: the base disk of radius 2 (area 4π), the paraboloid
    // between z = 0 and the top of the box, and a cap of radius 1 where the box's top (z = 3) cuts it.
    let m = mesh_region(
        &bounds("0 <= z <= 4 - x^2 - y^2"),
        cube(3.0),
        RegionSettings::default(),
    )
    .unwrap();
    let base = area_where(&m, |p| p[2].abs() < 1e-9);
    assert!((base - 4.0 * PI).abs() < 0.02 * 4.0 * PI, "base {base}");
    let top = area_where(&m, |p| (p[2] - 3.0).abs() < 1e-9);
    assert!((top - PI).abs() < 0.02 * PI, "top {top}");
    // Nothing outside the region.
    for p in m.world_triangles().flatten() {
        assert!(
            p[2] >= -1e-6 && p[2] <= 4.0 - p[0] * p[0] - p[1] * p[1] + 1e-2,
            "{p:?}"
        );
    }
}

#[test]
fn a_spherical_shell_and_a_restricted_region() {
    // REQ: IN-10, D-75 — 1 ≤ ρ ≤ 2 (two parametric spheres): area 4π (1 + 4); a quarter of the solid paraboloid
    // with {x ≥ 0, y ≥ 0}: only points with x, y ≥ 0.
    let m = mesh_region(
        &bounds("1 <= rho <= 2"),
        cube(3.0),
        RegionSettings::default(),
    )
    .unwrap();
    let a = area_where(&m, |_| true);
    assert!((a - 20.0 * PI).abs() < 0.03 * 20.0 * PI, "area {a}");
    let b = bounds("0 <= z <= 4 - x^2 - y^2 {x >= 0}{y >= 0}");
    // Each boundary piece carries the other bounds as a restriction.
    assert!(matches!(boundary_piece(&b, 0), Plot::Explicit { .. }));
    let m = mesh_region(&b, cube(3.0), RegionSettings::default()).unwrap();
    assert!(!m.is_empty());
    for p in m.world_triangles().flatten() {
        assert!(p[0] >= -1e-2 && p[1] >= -1e-2, "{p:?}");
    }
}
