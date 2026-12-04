//! Output geometry shared by all meshers.
//!
//! Positions are stored in the *normalised frame* of the [`Domain`] they were meshed for: each world axis is mapped
//! so the domain spans `[-1, 1]`. This keeps `f32` precision independent of how far the user has zoomed or panned;
//! the renderer maps the frame onto the current view with a per-object affine transform.

use std::collections::HashMap;

/// The world-space box a mesh was computed for (x, y, z ranges).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Domain {
    pub ranges: [[f64; 2]; 3],
}

impl Domain {
    pub fn new(ranges: [[f64; 2]; 3]) -> Self {
        Self { ranges }
    }

    pub fn center(&self, axis: usize) -> f64 {
        0.5 * (self.ranges[axis][0] + self.ranges[axis][1])
    }

    pub fn half(&self, axis: usize) -> f64 {
        0.5 * (self.ranges[axis][1] - self.ranges[axis][0])
    }

    /// World coordinate → normalised `[-1, 1]` coordinate on `axis`.
    pub fn normalize(&self, axis: usize, w: f64) -> f64 {
        (w - self.center(axis)) / self.half(axis)
    }

    /// Normalised coordinate → world coordinate on `axis`.
    pub fn denormalize(&self, axis: usize, n: f64) -> f64 {
        self.center(axis) + n * self.half(axis)
    }
}

/// Progress of an incremental mesher step.
#[derive(Debug)]
pub enum Step {
    Working,
    Done(Box<SurfaceMesh>),
}

/// Why a mesher produced no triangles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmptyReason {
    /// The expression has no real values anywhere in the view (e.g. `z = sqrt(-1 - x^2)`).
    NoRealValues,
    /// It has values, but all of them lie outside the visible range of the dependent axis (explicit), or the
    /// equation has no solutions inside the view (implicit).
    OutsideView,
    /// Implicit: proved never true for any real point (e.g. `x^2 + y^2 + z^2 = -1`).
    NoSolutions,
    /// Implicit: solutions may exist in view but form no surface (isolated points or curves, e.g. `x^2 + y^2 = 0`,
    /// or a surface the equation only touches without crossing, e.g. `(x^2 + y^2 + z^2 - 1)^2 = 0`).
    NoSurface,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshStats {
    pub evaluations: usize,
    pub leaves: usize,
    /// Leaves dropped because they straddle a jump or asymptote.
    pub discontinuities: usize,
    /// Refinement stopped early because the cell budget was reached.
    pub budget_hit: bool,
}

/// A triangle mesh plus mesh lines (polyline segments lying on the surface), in the normalised frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceMesh {
    pub domain: Option<Domain>,
    pub positions: Vec<[f32; 3]>,
    /// Unit normals in the normalised frame (the renderer rescales them).
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    /// Parameters `(u, v)` of each vertex for (u,v)-surfaces (explicit: the two independent coordinates); empty for
    /// implicit surfaces. Used to refine picks onto the exact surface.
    pub uv: Vec<[f64; 2]>,
    /// Mesh-line segments (pairs of points) in the normalised frame.
    pub lines: Vec<[[f32; 3]; 2]>,
    pub stats: MeshStats,
    pub empty: Option<EmptyReason>,
}

impl SurfaceMesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Vertex `i` in world coordinates.
    pub fn world_position(&self, i: usize) -> [f64; 3] {
        let p = self.positions[i];
        match &self.domain {
            Some(d) => std::array::from_fn(|k| d.denormalize(k, f64::from(p[k]))),
            None => p.map(f64::from),
        }
    }

    /// Triangles as world-space vertex triples.
    pub fn world_triangles(&self) -> impl Iterator<Item = [[f64; 3]; 3]> + '_ {
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| [0, 1, 2].map(|k| self.world_position(t[k] as usize)))
    }

    /// Edges used by exactly one triangle (the mesh boundary); a crack shows up as extra boundary edges.
    pub fn boundary_edges(&self) -> Vec<[u32; 2]> {
        let mut count: HashMap<[u32; 2], u32> = HashMap::new();
        for t in self.indices.as_chunks::<3>().0 {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *count.entry([a.min(b), a.max(b)]).or_default() += 1;
            }
        }
        count
            .into_iter()
            .filter(|(_, c)| *c == 1)
            .map(|(e, _)| e)
            .collect()
    }

    /// Edges used by more than two triangles (non-manifold).
    pub fn non_manifold_edges(&self) -> usize {
        let mut count: HashMap<[u32; 2], u32> = HashMap::new();
        for t in self.indices.as_chunks::<3>().0 {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *count.entry([a.min(b), a.max(b)]).or_default() += 1;
            }
        }
        count.values().filter(|c| **c > 2).count()
    }

    /// Total world-space surface area.
    pub fn area(&self) -> f64 {
        self.world_triangles()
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

    /// Total world-space area projected onto the plane of axes `a` and `b`.
    pub fn projected_area(&self, a: usize, b: usize) -> f64 {
        self.world_triangles()
            .map(|t| {
                let (u1, v1) = (t[1][a] - t[0][a], t[1][b] - t[0][b]);
                let (u2, v2) = (t[2][a] - t[0][a], t[2][b] - t[0][b]);
                0.5 * (u1 * v2 - u2 * v1).abs()
            })
            .sum()
    }
}
