//! 3D model export (REQ: UI-10, D-102, D-103): surfaces cut to the box, welded into indexed meshes, optionally
//! closed into solids or given a thickness, and written as STL, OBJ (+ MTL) or glTF binary (.glb).
//!
//! The pipeline for one surface: its mesh's triangles in world coordinates, wound the way its normals point
//! ([`world_triangles`]) → cut to the box ([`clip_to_box`]) → mapped to millimetres ([`Size`]) → [`Part::new`]
//! (welded, a closed part turned outward, an open one thickened on request). Closing a cut surface into a solid
//! is done before meshing: [`closed_plot`] gives the solid's whole boundary as one implicit surface.

use std::collections::HashMap;
use std::fmt::Write as _;

use nablab_math::names::Func;
use nablab_math::{BinOp, Expr, Plot, Tape};

use crate::SurfaceMesh;

type V3 = [f64; 3];
type Tri = [V3; 3];

/// The solid a surface closes up with the box, as one implicit surface `max(…) = 0` (D-103 'Close cut surfaces'):
/// the region's conditions `level ≤ 0` and the box's six faces, so it is meshed watertight in one go.
///
/// - a graph `z = f(x, y)`: the solid between it and the box's floor (below it; `x = …`, `y = …` alike);
/// - an implicit surface `F = 0`: the side of it that holds fewer of the box's corners (a sphere's inside, a
///   paraboloid's cup);
/// - a region: itself.
///
/// `None` for anything else (parametric surfaces have no inside).
pub fn closed_plot(plot: &Plot, ranges: [[f64; 2]; 3]) -> Option<Plot> {
    let levels = match plot {
        Plot::Explicit { dep, expr } => vec![sub(Expr::Var(dep.name().into()), expr.clone())],
        Plot::Implicit { f } => {
            let tape = Tape::compile(f, &["x", "y", "z"]).ok()?;
            let mut positive = 0;
            let mut negative = 0;
            for c in 0..8 {
                let p: [f64; 3] = std::array::from_fn(|k| ranges[k][(c >> k) & 1]);
                let v: f64 = tape.eval(&p);
                if v > 0.0 {
                    positive += 1;
                } else if v < 0.0 {
                    negative += 1;
                }
            }
            if negative > positive {
                vec![Expr::Neg(Box::new(f.clone()))]
            } else {
                vec![f.clone()]
            }
        }
        Plot::Region { bounds } => bounds.iter().map(|b| b.level.clone()).collect(),
        _ => return None,
    };
    let mut args = levels;
    for (k, name) in ["x", "y", "z"].into_iter().enumerate() {
        let v = || Expr::Var(name.into());
        args.push(sub(num(ranges[k][0]), v()));
        args.push(sub(v(), num(ranges[k][1])));
    }
    Some(Plot::Implicit {
        f: Expr::Call(Func::Max, args),
    })
}

fn sub(a: Expr, b: Expr) -> Expr {
    Expr::Bin(BinOp::Sub, Box::new(a), Box::new(b))
}

fn num(v: f64) -> Expr {
    if v < 0.0 {
        Expr::Neg(Box::new(Expr::Num(-v)))
    } else {
        Expr::Num(v)
    }
}

/// The mesh's triangles in world coordinates, each wound counter-clockwise seen from the side its vertex normals
/// point to (the meshers don't promise a winding, and a file needs one).
pub fn world_triangles(mesh: &SurfaceMesh) -> Vec<Tri> {
    let n = mesh.positions.len();
    mesh.indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| t.iter().all(|&i| (i as usize) < n))
        .map(|t| {
            let [a, b, c] = t.map(|i| i as usize);
            let p = |i: usize| mesh.positions[i].map(f64::from);
            let g = cross(sub3(p(b), p(a)), sub3(p(c), p(a)));
            let normal = |i: usize| mesh.normals.get(i).map_or([0.0; 3], |v| v.map(f64::from));
            let avg = add3(add3(normal(a), normal(b)), normal(c));
            let [a, b, c] = if dot(g, avg) < 0.0 {
                [a, c, b]
            } else {
                [a, b, c]
            };
            [a, b, c].map(|i| mesh.world_position(i))
        })
        .collect()
}

/// Cuts triangles to the box `ranges` (what's outside is dropped, triangles across a face are cut along it). A
/// point made on an edge depends only on the edge, not on the triangle, so neighbours still share it.
pub fn clip_to_box(tris: &[Tri], ranges: [[f64; 2]; 3]) -> Vec<Tri> {
    let mut out = Vec::with_capacity(tris.len());
    let inside_box = |p: &V3| (0..3).all(|k| p[k] >= ranges[k][0] && p[k] <= ranges[k][1]);
    for t in tris {
        if t.iter().all(inside_box) {
            out.push(*t);
            continue;
        }
        let mut poly: Vec<V3> = t.to_vec();
        for k in 0..3 {
            for (side, limit) in ranges[k].into_iter().enumerate() {
                // Keep p[k] >= limit on the low side, p[k] <= limit on the high side.
                let keep = |p: &V3| {
                    if side == 0 {
                        p[k] >= limit
                    } else {
                        p[k] <= limit
                    }
                };
                poly = clip_polygon(&poly, keep, |p, q| cut(p, q, k, limit));
                if poly.len() < 3 {
                    break;
                }
            }
            if poly.len() < 3 {
                break;
            }
        }
        for i in 1..poly.len().saturating_sub(1) {
            out.push([poly[0], poly[i], poly[i + 1]]);
        }
    }
    out
}

fn clip_polygon(poly: &[V3], keep: impl Fn(&V3) -> bool, cut: impl Fn(V3, V3) -> V3) -> Vec<V3> {
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let p = poly[i];
        let q = poly[(i + 1) % poly.len()];
        match (keep(&p), keep(&q)) {
            (true, true) => out.push(p),
            (true, false) => {
                out.push(p);
                out.push(cut(p, q));
            }
            (false, true) => out.push(cut(p, q)),
            (false, false) => {}
        }
    }
    out
}

/// Where the edge `p`–`q` crosses `p[k] = limit`, the same whichever way round the edge is given.
fn cut(p: V3, q: V3, k: usize, limit: f64) -> V3 {
    let (p, q) = if p < q { (p, q) } else { (q, p) };
    let t = (limit - p[k]) / (q[k] - p[k]);
    let mut r: V3 = std::array::from_fn(|i| p[i] + t * (q[i] - p[i]));
    r[k] = limit;
    r
}

/// How world coordinates become millimetres (D-103).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    /// The box as drawn (`box_scale`: its half-extents, largest 1; all 1 for a cube) with its longest side this
    /// long.
    Fit {
        longest_mm: f64,
        box_scale: [f64; 3],
    },
    /// True proportions, this many millimetres per unit.
    Unit { mm_per_unit: f64 },
}

impl Size {
    /// World point → millimetres, the box's centre at the origin.
    pub fn map(&self, ranges: [[f64; 2]; 3], p: V3) -> V3 {
        std::array::from_fn(|k| {
            let [lo, hi] = ranges[k];
            let centre = 0.5 * (lo + hi);
            match *self {
                Size::Fit {
                    longest_mm,
                    box_scale,
                } => {
                    let half = 0.5 * (hi - lo);
                    (p[k] - centre) / half * box_scale[k] * 0.5 * longest_mm
                }
                Size::Unit { mm_per_unit } => (p[k] - centre) * mm_per_unit,
            }
        })
    }
}

/// One surface of the model, in millimetres, as an indexed mesh with outward or consistent winding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub name: String,
    /// sRGB in 0..1 (as on screen; the glTF writer converts to linear).
    pub color: [f32; 3],
    pub positions: Vec<V3>,
    pub indices: Vec<u32>,
    /// Whether every edge has a triangle on both sides (a solid).
    pub closed: bool,
}

impl Part {
    /// Welds `tris` (already in millimetres) into one mesh; a closed one is turned outward, an open one is given
    /// `thickness` millimetres (half to each side) if asked.
    pub fn new(name: &str, color: [f32; 3], tris: &[Tri], thickness: Option<f64>) -> Self {
        let (positions, mut indices) = weld(tris);
        orient(&mut indices);
        let mut part = Part {
            name: name.into(),
            color,
            positions,
            indices,
            closed: false,
        };
        part.closed = boundary_edges(&part.indices).is_empty() && !part.indices.is_empty();
        if part.closed {
            if part.volume() < 0.0 {
                part.flip();
            }
        } else if let Some(t) = thickness.filter(|t| *t > 0.0) {
            part.thicken(t);
        }
        part
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    fn tri(&self, t: usize) -> Tri {
        std::array::from_fn(|i| self.positions[self.indices[3 * t + i] as usize])
    }

    /// Signed volume (positive when the triangles face outward); meaningful for closed parts.
    pub fn volume(&self) -> f64 {
        (0..self.triangle_count())
            .map(|t| {
                let [a, b, c] = self.tri(t);
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    }

    fn flip(&mut self) {
        for t in self.indices.as_chunks_mut::<3>().0 {
            t.swap(1, 2);
        }
    }

    /// Unit vertex normals, area-weighted.
    pub fn normals(&self) -> Vec<V3> {
        let mut n = vec![[0.0; 3]; self.positions.len()];
        for t in self.indices.as_chunks::<3>().0 {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| self.positions[i as usize]);
            let g = cross(sub3(b, a), sub3(c, a));
            for &i in t {
                n[i as usize] = add3(n[i as usize], g);
            }
        }
        n.into_iter().map(unit).collect()
    }

    /// A sheet becomes a slab `t` thick: copies moved half of `t` each way along the vertex normals, joined by
    /// walls along the sheet's edges, so it's closed (D-103).
    fn thicken(&mut self, t: f64) {
        let normals = self.normals();
        let n = self.positions.len() as u32;
        let edges = boundary_edges(&self.indices);
        let mut positions = Vec::with_capacity(2 * self.positions.len());
        for (p, d) in self.positions.iter().zip(&normals) {
            positions.push(add3(*p, scale(*d, 0.5 * t)));
        }
        for (p, d) in self.positions.iter().zip(&normals) {
            positions.push(add3(*p, scale(*d, -0.5 * t)));
        }
        let mut indices = self.indices.clone();
        for tri in self.indices.as_chunks::<3>().0 {
            indices.extend([tri[0] + n, tri[2] + n, tri[1] + n]);
        }
        for (a, b) in edges {
            indices.extend([a, a + n, b + n, a, b + n, b]);
        }
        self.positions = positions;
        self.indices = indices;
        self.closed = true;
    }
}

/// Indexed mesh from triangles: equal points become one vertex, triangles that lose an edge are dropped.
fn weld(tris: &[Tri]) -> (Vec<V3>, Vec<u32>) {
    let mut index: HashMap<[u64; 3], u32> = HashMap::new();
    let mut positions = Vec::new();
    let mut indices = Vec::with_capacity(tris.len() * 3);
    for t in tris {
        let ids = t.map(|p| {
            // -0.0 and 0.0 are the same point.
            let key = p.map(|v| (v + 0.0).to_bits());
            *index.entry(key).or_insert_with(|| {
                positions.push(p);
                (positions.len() - 1) as u32
            })
        });
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
            indices.extend(ids);
        }
    }
    (positions, indices)
}

/// Triangles by edge (smaller vertex first).
fn edge_map(indices: &[u32]) -> HashMap<(u32, u32), Vec<usize>> {
    let mut map: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (t, tri) in indices.as_chunks::<3>().0.iter().enumerate() {
        for i in 0..3 {
            let (a, b) = (tri[i], tri[(i + 1) % 3]);
            map.entry((a.min(b), a.max(b))).or_default().push(t);
        }
    }
    map
}

/// Makes neighbouring triangles wind the same way (each edge run in opposite directions by its two triangles),
/// keeping the direction most triangles had: the per-triangle guess from the normals is unreliable where a surface
/// has a sharp edge (a solid's rim at the box), where the normals of a triangle's corners disagree.
fn orient(indices: &mut [u32]) {
    let edges = edge_map(indices);
    let n = indices.len() / 3;
    let mut seen = vec![false; n];
    let mut flipped = vec![false; n];
    for seed in 0..n {
        if seen[seed] {
            continue;
        }
        seen[seed] = true;
        let mut part = vec![seed];
        let mut queue = vec![seed];
        while let Some(t) = queue.pop() {
            for i in 0..3 {
                let (a, b) = (indices[3 * t + i], indices[3 * t + (i + 1) % 3]);
                let Some(across) = edges.get(&(a.min(b), a.max(b))) else {
                    continue;
                };
                if across.len() != 2 {
                    continue; // an edge of the sheet, or where more than two triangles meet
                }
                let u = if across[0] == t { across[1] } else { across[0] };
                if seen[u] {
                    continue;
                }
                seen[u] = true;
                let same_way =
                    (0..3).any(|j| indices[3 * u + j] == a && indices[3 * u + (j + 1) % 3] == b);
                if same_way {
                    indices.swap(3 * u + 1, 3 * u + 2);
                    flipped[u] = true;
                }
                part.push(u);
                queue.push(u);
            }
        }
        if 2 * part.iter().filter(|&&t| flipped[t]).count() > part.len() {
            for t in part {
                indices.swap(3 * t + 1, 3 * t + 2);
            }
        }
    }
}

/// Edges `a → b` (in their triangle's winding) with no triangle across them.
fn boundary_edges(indices: &[u32]) -> Vec<(u32, u32)> {
    let mut edges: Vec<(u32, u32)> = edge_map(indices)
        .into_iter()
        .filter(|(_, ts)| ts.len() == 1)
        .map(|((lo, hi), ts)| {
            let tri = &indices[3 * ts[0]..3 * ts[0] + 3];
            if (0..3).any(|j| tri[j] == lo && tri[(j + 1) % 3] == hi) {
                (lo, hi)
            } else {
                (hi, lo)
            }
        })
        .collect();
    edges.sort_unstable();
    edges
}

// --- Files ----------------------------------------------------------------------------------------------------

/// Binary STL: every part's triangles as one solid, z up, millimetres.
pub fn stl(parts: &[Part]) -> Vec<u8> {
    let count: usize = parts.iter().map(Part::triangle_count).sum();
    let mut out = Vec::with_capacity(84 + 50 * count);
    let mut header = [b' '; 80];
    let title = b"Nablab model (millimetres)";
    header[..title.len()].copy_from_slice(title);
    out.extend(header);
    out.extend((count as u32).to_le_bytes());
    for part in parts {
        for t in 0..part.triangle_count() {
            let [a, b, c] = part.tri(t);
            let n = unit(cross(sub3(b, a), sub3(c, a)));
            for v in [n, a, b, c] {
                for x in v {
                    out.extend((x as f32).to_le_bytes());
                }
            }
            out.extend([0, 0]);
        }
    }
    out
}

/// glTF and OBJ have y up: (x, y, z) → (x, z, −y).
fn y_up(p: V3) -> V3 {
    [p[0], p[2], -p[1]]
}

/// OBJ text (one object per part, y up, millimetres) and its MTL colour file, which the OBJ names `mtl_name`.
pub fn obj(parts: &[Part], mtl_name: &str) -> (String, String) {
    let mut obj = format!("# Nablab model (millimetres, y up)\nmtllib {mtl_name}\n");
    let mut mtl = String::from("# Nablab model colours\n");
    let mut base = 1;
    for (i, part) in parts.iter().enumerate() {
        let name = object_name(&part.name, i);
        let _ = writeln!(obj, "o {name}\nusemtl color{i}");
        for p in &part.positions {
            let [x, y, z] = y_up(*p);
            let _ = writeln!(obj, "v {x:.6} {y:.6} {z:.6}");
        }
        for t in part.indices.as_chunks::<3>().0 {
            let _ = writeln!(
                obj,
                "f {} {} {}",
                t[0] as usize + base,
                t[1] as usize + base,
                t[2] as usize + base
            );
        }
        base += part.positions.len();
        let [r, g, b] = part.color;
        let _ = writeln!(
            mtl,
            "newmtl color{i}\nKd {r:.4} {g:.4} {b:.4}\nd 1.0\nillum 2\n"
        );
    }
    (obj, mtl)
}

/// A name usable in OBJ and glTF: the row's text without line breaks, or "surface n".
fn object_name(name: &str, i: usize) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .filter(|c| *c != '"' && *c != '\\')
        .take(60)
        .collect();
    if clean.is_empty() {
        format!("surface_{}", i + 1)
    } else {
        clean
    }
}

/// glTF binary: one mesh and node per part in its colour, with normals, y up, in metres (glTF's unit).
pub fn glb(parts: &[Part]) -> Vec<u8> {
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut meshes = Vec::new();
    let mut materials = Vec::new();
    let mut nodes = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if part.indices.is_empty() {
            continue;
        }
        let positions: Vec<[f32; 3]> = part
            .positions
            .iter()
            .map(|p| y_up(*p).map(|v| (v / 1000.0) as f32))
            .collect();
        let normals: Vec<[f32; 3]> = part
            .normals()
            .into_iter()
            .map(|n| y_up(n).map(|v| v as f32))
            .collect();
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in &positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let mut view = |bytes: Vec<u8>, target: u32| {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            let offset = bin.len();
            let len = bytes.len();
            bin.extend(bytes);
            views.push(format!(
                r#"{{"buffer":0,"byteOffset":{offset},"byteLength":{len},"target":{target}}}"#
            ));
            views.len() - 1
        };
        let floats = |v: &[[f32; 3]]| v.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
        let pos_view = view(floats(&positions), 34962);
        let nrm_view = view(floats(&normals), 34962);
        let idx_view = view(
            part.indices.iter().flat_map(|i| i.to_le_bytes()).collect(),
            34963,
        );
        let a = accessors.len();
        let f = |v: [f32; 3]| format!("[{},{},{}]", v[0], v[1], v[2]);
        accessors.push(format!(
            r#"{{"bufferView":{pos_view},"componentType":5126,"count":{},"type":"VEC3","min":{},"max":{}}}"#,
            positions.len(),
            f(lo),
            f(hi)
        ));
        accessors.push(format!(
            r#"{{"bufferView":{nrm_view},"componentType":5126,"count":{},"type":"VEC3"}}"#,
            normals.len()
        ));
        accessors.push(format!(
            r#"{{"bufferView":{idx_view},"componentType":5125,"count":{},"type":"SCALAR"}}"#,
            part.indices.len()
        ));
        let [r, g, b] = part.color.map(srgb_to_linear);
        materials.push(format!(
            r#"{{"pbrMetallicRoughness":{{"baseColorFactor":[{r},{g},{b},1],"metallicFactor":0,"roughnessFactor":0.7}},"doubleSided":true}}"#
        ));
        let m = meshes.len();
        meshes.push(format!(
            r#"{{"primitives":[{{"attributes":{{"POSITION":{a},"NORMAL":{}}},"indices":{},"material":{m}}}]}}"#,
            a + 1,
            a + 2
        ));
        nodes.push(format!(
            r#"{{"mesh":{m},"name":"{}"}}"#,
            object_name(&part.name, i)
        ));
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let node_list: Vec<String> = (0..nodes.len()).map(|i| i.to_string()).collect();
    let mut json = format!(
        r#"{{"asset":{{"version":"2.0","generator":"Nablab"}},"scene":0,"scenes":[{{"nodes":[{}]}}],"nodes":[{}],"meshes":[{}],"materials":[{}],"accessors":[{}],"bufferViews":[{}],"buffers":[{{"byteLength":{}}}]}}"#,
        node_list.join(","),
        nodes.join(","),
        meshes.join(","),
        materials.join(","),
        accessors.join(","),
        views.join(","),
        bin.len()
    )
    .into_bytes();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(json);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    out
}

/// Moves all parts so the model stands on z = 0 (a print bed), centred in x and y.
pub fn place_on_bed(parts: &mut [Part]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in parts.iter().flat_map(|p| &p.positions) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if !lo[0].is_finite() {
        return;
    }
    let shift = [-0.5 * (lo[0] + hi[0]), -0.5 * (lo[1] + hi[1]), -lo[2]];
    for p in parts.iter_mut().flat_map(|p| &mut p.positions) {
        *p = add3(*p, shift);
    }
}

/// glTF colours are linear.
fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add3(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: V3, s: f64) -> V3 {
    a.map(|v| v * s)
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 {
        scale(a, 1.0 / l)
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Domain, ImplicitSettings, SurfaceSettings, mesh_explicit, mesh_implicit};
    use nablab_math::{Statement, classify, parser::parse_statement};

    fn plot(src: &str) -> Plot {
        let st: Statement = parse_statement(src).unwrap();
        classify(&st).unwrap()
    }

    const BOX: [[f64; 2]; 3] = [[-2.0, 2.0]; 3];

    fn implicit_part(src: &str, close: bool, thickness: Option<f64>) -> Part {
        let p = plot(src);
        let p = if close {
            closed_plot(&p, BOX).unwrap()
        } else {
            p
        };
        // (closing turns graphs into implicit surfaces too)
        let Plot::Implicit { f } = p else {
            panic!("not implicit")
        };
        let mesh = mesh_implicit(&f, Domain::new(BOX), ImplicitSettings::default()).unwrap();
        // A closed solid ends at the box already (cutting it again would only shave off rounding).
        let tris = world_triangles(&mesh);
        let tris = if close { tris } else { clip_to_box(&tris, BOX) };
        Part::new(src, [1.0, 0.5, 0.0], &tris, thickness)
    }

    #[test]
    fn a_sphere_is_a_closed_outward_solid_of_the_right_volume() {
        // REQ: UI-10, D-103
        let part = implicit_part("x^2 + y^2 + z^2 = 1", false, None);
        assert!(part.closed);
        let v = part.volume();
        let exact = 4.0 / 3.0 * std::f64::consts::PI;
        assert!((v - exact).abs() / exact < 0.02, "volume {v}");
    }

    #[test]
    fn a_sphere_cut_by_the_box_is_open_until_closed() {
        // REQ: UI-10, D-103 — radius 2.5 in a box of half-width 2: six holes where the box cuts it.
        let open = implicit_part("x^2 + y^2 + z^2 = 6.25", false, None);
        assert!(!open.closed);
        assert!(open.positions.iter().flatten().all(|v| v.abs() <= 2.0));
        let solid = implicit_part("x^2 + y^2 + z^2 = 6.25", true, None);
        assert!(solid.closed, "closing gives a watertight solid");
        // The ball minus the six caps beyond the faces (height h = 0.5, each π h² (3r − h)/3; they don't meet, as
        // the box's edges are 2√2 > 2.5 from the centre).
        let (r, h): (f64, f64) = (2.5, 0.5);
        let pi = std::f64::consts::PI;
        let exact = 4.0 / 3.0 * pi * r.powi(3) - 6.0 * pi * h * h * (3.0 * r - h) / 3.0;
        let v = solid.volume();
        assert!(
            (v - exact).abs() / exact < 0.02,
            "volume {v}, exact {exact}"
        );
    }

    #[test]
    fn closing_takes_the_side_of_an_implicit_surface_without_the_corners() {
        // REQ: UI-10, D-103 — a hyperboloid of one sheet x² + y² − z² = 1: its inside (x² + y² ≤ 1 + z²) holds no
        // corner of the box, so that's the solid. Volume in |z| ≤ 2: ∫ π (1 + z²) dz = π (4 + 16/3).
        let solid = implicit_part("x^2 + y^2 - z^2 = 1", true, None);
        assert!(solid.closed);
        let exact = std::f64::consts::PI * (4.0 + 16.0 / 3.0);
        let v = solid.volume();
        assert!(
            (v - exact).abs() / exact < 0.02,
            "volume {v}, exact {exact}"
        );
    }

    #[test]
    fn closing_a_bowl_fills_below_it() {
        // REQ: UI-10, D-103 — the graph z = x² + y²: the solid under it down to the floor, the box (64) less the cup
        // above it (∫∫ (2 − r²) over r ≤ √2 = 2π).
        let solid = implicit_part("z = x^2 + y^2", true, None);
        assert!(solid.closed);
        let exact = 64.0 - 2.0 * std::f64::consts::PI;
        let v = solid.volume();
        assert!(
            (v - exact).abs() / exact < 0.01,
            "volume {v}, exact {exact}"
        );
    }

    #[test]
    fn closing_a_graph_gives_the_solid_down_to_the_floor() {
        // REQ: UI-10, D-103 — z = 1 over the box: a slab from z = −2 to 1, volume 4·4·3.
        let Some(Plot::Implicit { f }) = closed_plot(&plot("z = 1 + 0*x"), BOX) else {
            panic!()
        };
        let mesh = mesh_implicit(&f, Domain::new(BOX), ImplicitSettings::default()).unwrap();
        let part = Part::new(
            "",
            [1.0; 3],
            &clip_to_box(&world_triangles(&mesh), BOX),
            None,
        );
        assert!(part.closed);
        assert!((part.volume() - 48.0).abs() < 0.5, "{}", part.volume());
    }

    #[test]
    fn a_thickened_sheet_is_a_closed_slab() {
        // REQ: UI-10, D-103 — the plane z = 0 over the box, 0.2 thick: volume 4·4·0.2.
        let p = plot("z = 0*x");
        let Plot::Explicit { dep, expr } = p else {
            panic!()
        };
        let mesh = mesh_explicit(dep, &expr, Domain::new(BOX), SurfaceSettings::default()).unwrap();
        let tris = clip_to_box(&world_triangles(&mesh), BOX);
        let sheet = Part::new("", [1.0; 3], &tris, None);
        assert!(!sheet.closed);
        let slab = Part::new("", [1.0; 3], &tris, Some(0.2));
        assert!(slab.closed);
        assert!(
            (slab.volume().abs() - 3.2).abs() < 1e-6,
            "{}",
            slab.volume()
        );
    }

    #[test]
    fn a_curved_sheet_thickens_into_a_watertight_shell() {
        // REQ: UI-10, D-103
        let part = implicit_part("x^2 + y^2 + z^2 = 6.25", false, Some(0.1));
        assert!(part.closed);
        assert!(boundary_edges(&part.indices).is_empty());
        assert!(part.volume().abs() > 0.0);
    }

    #[test]
    fn clipping_keeps_neighbours_joined() {
        // REQ: UI-10 — two triangles sharing an edge that crosses the box face: the cut points are one vertex.
        let a = [[-3.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let b = [[1.0, 0.0, 0.0], [-3.0, 0.0, 0.0], [0.0, -1.0, 0.0]];
        let tris = clip_to_box(&[a, b], BOX);
        let (pos, idx) = weld(&tris);
        assert!(idx.len() >= 6);
        let on_face = pos.iter().filter(|p| p[0] == -2.0 && p[1] == 0.0).count();
        assert_eq!(on_face, 1, "{pos:?}");
    }

    #[test]
    fn sizes_map_the_box_to_millimetres() {
        // REQ: UI-10, D-103
        let ranges = [[0.0, 10.0], [-1.0, 1.0], [-1.0, 1.0]];
        let fit = Size::Fit {
            longest_mm: 100.0,
            box_scale: [1.0, 0.1, 0.1],
        };
        assert_eq!(fit.map(ranges, [10.0, 1.0, 0.0]), [50.0, 5.0, 0.0]);
        let unit = Size::Unit { mm_per_unit: 2.0 };
        assert_eq!(unit.map(ranges, [10.0, 1.0, 0.0]), [10.0, 2.0, 0.0]);
    }

    fn cube() -> Part {
        let p = plot("max(abs(x), abs(y), abs(z)) = 1");
        let Plot::Implicit { f } = p else { panic!() };
        let mesh = mesh_implicit(&f, Domain::new(BOX), ImplicitSettings::default()).unwrap();
        Part::new("cube", [0.2, 0.4, 0.6], &world_triangles(&mesh), None)
    }

    #[test]
    fn stl_has_a_header_a_count_and_fifty_bytes_a_triangle() {
        // REQ: UI-10, D-102
        let part = cube();
        let bytes = stl(std::slice::from_ref(&part));
        let n = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
        assert_eq!(n, part.triangle_count());
        assert_eq!(bytes.len(), 84 + 50 * n);
    }

    #[test]
    fn obj_lists_vertices_faces_and_colours() {
        // REQ: UI-10, D-102
        let part = cube();
        let (obj, mtl) = obj(&[part.clone(), part.clone()], "model.mtl");
        assert!(obj.starts_with("# Nablab"));
        assert!(obj.contains("mtllib model.mtl\n"));
        assert_eq!(
            obj.lines().filter(|l| l.starts_with("v ")).count(),
            2 * part.positions.len()
        );
        assert_eq!(
            obj.lines().filter(|l| l.starts_with("f ")).count(),
            2 * part.triangle_count()
        );
        // The second object's faces count on from the first's vertices (OBJ indices are global, from 1).
        let last = obj.lines().rfind(|l| l.starts_with("f ")).unwrap();
        let max: usize = last[2..]
            .split(' ')
            .map(|v| v.parse::<usize>().unwrap())
            .max()
            .unwrap();
        assert!(max > part.positions.len() && max <= 2 * part.positions.len());
        assert!(mtl.contains("newmtl color1\nKd 0.2000 0.4000 0.6000"));
    }

    #[test]
    fn glb_is_a_valid_container() {
        // REQ: UI-10, D-102
        let part = cube();
        let bytes = glb(std::slice::from_ref(&part));
        assert_eq!(&bytes[0..4], b"glTF");
        let u = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
        assert_eq!(u(4), 2);
        assert_eq!(u(8), bytes.len());
        let json_len = u(12);
        assert_eq!(&bytes[16..20], b"JSON");
        assert_eq!(json_len % 4, 0);
        let json = std::str::from_utf8(&bytes[20..20 + json_len]).unwrap();
        assert!(json.contains(r#""version":"2.0""#));
        let bin_at = 20 + json_len;
        assert_eq!(&bytes[bin_at + 4..bin_at + 8], b"BIN\0");
        let bin_len = u(bin_at);
        assert_eq!(bin_at + 8 + bin_len, bytes.len());
        assert!(json.contains(&format!(r#""buffers":[{{"byteLength":{bin_len}}}]"#)));
        // Positions + normals (12 bytes each) + indices (4 bytes each).
        let need = 24 * part.positions.len() + 4 * part.indices.len();
        assert!(bin_len >= need && bin_len < need + 12);
    }

    #[test]
    fn the_model_stands_on_the_bed() {
        // REQ: UI-10, D-103
        let mut parts = vec![cube()];
        place_on_bed(&mut parts);
        let zmin = parts[0]
            .positions
            .iter()
            .map(|p| p[2])
            .fold(f64::INFINITY, f64::min);
        assert!(zmin.abs() < 1e-12);
    }
}
