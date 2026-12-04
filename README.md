# Nablab ∇

A 3D graphing calculator for exploring surfaces and learning multivariable calculus.
It runs as a native desktop app and in the browser (WebAssembly). Built in Rust with egui and wgpu.

> **Status:** in development. Working: explicit, implicit, parametric and polar surfaces; curves and points;
> picking and intersections; slices with shadow/contour projections and a 2D view; docked views; symbolic
> derivatives and numeric integrals; learning tools (tangent plane, traces, gradient, directional derivative,
> level curves, critical points, Lagrange multipliers); open/save; PNG export at any size; light/dark theme. Next: docs, then the first
> release (v0.1.0). Try it at
> https://lukezimm.github.io/nablab/ (updated at milestones). See [`overview.md`](overview.md) for the full plan,
> requirements, design decisions and roadmap.

## What you can type

| Kind | Examples |
|---|---|
| Surface z = f(x, y) | `z = x^2 - y^2`, `sin(x) cos(y)` (no `=` means `z = …`), `x = y z` |
| Implicit surface | `x^2 + y^2 + z^2 = 25`, `sin(x) y = cos(z y)`, `x^2 + y^2 = 4` (a cylinder) |
| Cylindrical / spherical | `r = 2`, `z = r^2`, `ρ = 1 + 0.2 sin(5θ) sin(5φ)` |
| Parametric | `(cos t, sin t, t/5)` (edit `0 ≤ t ≤ 1` under the row), `(u cos v, u sin v, u)` |
| Point, line | `(1, 2, 3)`, `x = 1, y = 2` (lists where it meets each surface) |
| Slice | `slice z = 1`, `slice x + 2y - z = 3` (opens a 2D view; shadow and contour modes) |
| Restriction | `z = x y {x > 0}`, piecewise `{x > 0: x, -x}` |
| Calculus | `z = d/dx (x^2 y)`, `∇(x^2 + y^2)`, `int_0^x sin(t) dt`, `sum_{n=1}^{10} 1/n^2` |

LaTeX input works too (`\frac{1}{2}`, `\sqrt{x}`, `\int_0^1 x\,dx`). The toolbar above the list inserts √, ∫, Σ, d/dx, ∇ …
Right-click a row's colour dot for colour, opacity, shading, *Copy as LaTeX* and — for surfaces `z = f(x, y)` — the
learning tools: level curves, gradient field, critical points and extrema on a constraint curve.

**Learning at a point:** click a surface to pin a point; its card shows the coordinates and partial derivatives and
can turn on the tangent plane, traces, gradient arrow and directional derivative (drag the orange arrow's tip to turn
it), each with its formula.

**Views:** *View → New 3D view* and *Arrange views* (side by side, stacked, grid, tabs); slice rows open 2D views.
Tabs can be dragged into splits or out as windows; the layout is saved with the graph.

**Mouse:** drag = rotate, right-drag or Shift+drag = pan, scroll or pinch = zoom the axis ranges, Alt+scroll =
camera distance, double-click = reset, click a surface = inspect the point. **Keys:** Enter = new row, ↑/↓ = move between
rows, Esc = stop editing / unpin, Ctrl+S / Ctrl+O = save / open, Ctrl+Shift+E = export the view as a PNG of any size
(a view's tab menu exports that view).

## Build & run

Prerequisites: Rust via `rustup`. `rust-toolchain.toml` installs the right toolchain and the wasm target automatically.

```sh
cargo run -p nablab                 # desktop app
cargo test --workspace              # all tests
cargo build --release -p nablab     # single executable in target/release/
```

Web version (needs [trunk](https://trunkrs.dev): `cargo install --locked trunk`):

```sh
cd crates/nablab
trunk serve                         # http://127.0.0.1:8080, rebuilds on change
trunk build --release               # static site in crates/nablab/dist/
```

Linux build dependencies (Debian/Ubuntu): `libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev`.

## Licence

Source-available under the [PolyForm Strict License 1.0.0](LICENSE): you may use it for noncommercial purposes,
but not modify or redistribute it. This is not an open-source licence. The licence will be revisited before public
release. Contributions are not being accepted yet (see [CONTRIBUTING.md](CONTRIBUTING.md)).
