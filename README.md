# Nablab ∇

A 3D graphing calculator for exploring surfaces and learning multivariable calculus.
It runs in the browser and as a desktop app for Windows, macOS and Linux. Built in Rust with egui and wgpu.

**[Open Nablab in your browser](https://lukezimm.github.io/nablab/)** ·
**[Guide](https://lukezimm.github.io/nablab/guide.html)** ·
**[Examples](https://lukezimm.github.io/nablab/examples.html)**

> **Status:** in development, latest release v0.2.1. Working: explicit, implicit, parametric and polar
> surfaces; curves and points; picking; inequality regions; double and triple integrals over regions; line integrals; surface (flux) integrals; vector fields with flow lines, divergence and curl; automatic intersections (curves where surfaces meet); slices with shadow/contour projections and a 2D view;
> docked views; symbolic derivatives and numeric integrals; learning tools (tangent plane, traces, gradient,
> directional derivative, level curves, critical points, Lagrange multipliers); sliders (with animation) and your
> own functions; keyboard access, high contrast and colour-blind-safe colours; open/save; PNG export at any size;
> light/dark theme; a built-in guide and examples gallery. See [`overview.md`](overview.md) for the full plan,
> requirements, design decisions and roadmap.

## Before you start

- **New to Nablab?** Read the **[guide](docs/guide.md)**. It starts from the very beginning and explains every
  feature with examples you can add to your graph in one click. In the app it's under **Help > Guide** (F1), and
  it's also [on the website](https://lukezimm.github.io/nablab/guide.html).
- **Want to see what it can do?** Browse the **[examples](https://lukezimm.github.io/nablab/examples.html)**:
  saddles, spheres, tori, a gyroid, a Möbius strip, level curves, critical points, Lagrange multipliers and more.
  In the app they're under **Help > Examples**.
- **In the browser:** use a recent Chrome, Edge, Firefox or Safari, on a computer, tablet or phone. On a phone the
  graph sits above the expressions, and a math keypad replaces the phone keyboard. It uses WebGPU where available and WebGL 2 otherwise. Everything runs on your computer; nothing
  is uploaded. Saving downloads a `.json` file, and opening asks for one.
- **On the desktop:** download the archive for your system from the
  [releases page](https://github.com/LukeZimm/nablab/releases) (from v0.1.0), unpack it and run `nablab`
  (`nablab.exe` on Windows). It's a single file with nothing to install. You need a graphics card or driver with
  Vulkan, Metal, DirectX 12 or OpenGL support (any computer from the last ten years or so). The app isn't signed
  yet, so the first time you open it, macOS says the developer can't be verified (choose *Open Anyway* in
  System Settings > Privacy & Security) and Windows may show a SmartScreen warning (*More info > Run anyway*).
- **Your graphs** are plain `.json` files you can keep, share and open again. Pictures export as PNG at any size.

## Quick start

1. Click the empty row on the left and type `z = x^2 - y^2`.
2. Drag in the 3D view to turn it, scroll to zoom, right-drag to slide.
3. Press Enter for a new row and try `x^2 + y^2 + z^2 = 25`.
4. Click a surface to see the point's coordinates and slopes, and tick *Tangent plane* on its card.
5. Right-click a row's coloured dot for colours and the learning tools.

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
| Region (inequality) | `x^2 + y^2 + z^2 <= 16`, `0 <= z <= 9 - x^2 - y^2`, `1 <= rho <= 2`, `z < x {y > 0}` (see-through solids) |
| Vector field | `F(x, y, z) = (-y, x, z/3)`, `∇(x^2 + y^2 + z^2)`, `curl(F)`, `div(F)` (arrows coloured by size; flow lines and div/curl from a pinned point) |
| Line integral | `integrate (-y, x, 0) along (cos t, sin t, 0), 0 <= t <= 2pi`, `integrate x y along from (0, 0, 0) to (2, 0, 0) to (2, 3, 1)` (work or arc length, coloured curve, Green/Stokes check for closed plane curves) |
| Surface integral | `integrate (x, y, z) across boundary of x^2 + y^2 + z^2 <= 4`, `integrate 1 across z = 4 - x^2 - y^2 over x^2 + y^2 <= 4`, `integrate F across (u cos v, u sin v, u), 0 <= u <= 2, 0 <= v <= 2pi` (flux or area, coloured surface with normal arrows) |
| Double / triple integral | `integrate x^2 + y^2 over x^2 + y^2 <= 4`, `integrate z over rho <= 3 {z >= 0}` (value + the solid or region) |
| Calculus | `z = d/dx (x^2 y)`, `∇(x^2 + y^2)`, `int_0^x sin(t) dt`, `sum_{n=1}^{10} 1/n^2` |
| Slider | `a = 2` (any letter that isn't x, y, z, r, θ, φ, ρ, t, u, v); then `z = a x^2`. Enter in a row that uses an undefined letter adds its slider; ▶ animates it |
| Your own function | `f(x, y) = x y` (also drawn), `g(t) = t^2`, then `z = f(x, y) + g(y)` |

LaTeX input works too (`\frac{1}{2}`, `\sqrt{x}`, `\int_0^1 x\,dx`). The toolbar above the list inserts √, ∫, Σ, d/dx, ∇ …
Right-click a row's colour dot for colour, opacity, shading, *Copy as LaTeX* and, for surfaces `z = f(x, y)`, the
learning tools: level curves, gradient field, critical points and extrema on a constraint curve.

**Learning at a point:** click a surface to pin a point; its card shows the coordinates and partial derivatives and
can turn on the tangent plane, traces, gradient arrow and directional derivative (drag the orange arrow's tip to turn
it), each with its formula.

**Views:** *View > New 3D view* and *Arrange views* (side by side, stacked, grid, tabs); slice rows open 2D views.
Tabs can be dragged into splits or out as windows; the layout is saved with the graph.

**Mouse:** drag = rotate, right-drag or Shift+drag = pan, scroll or pinch = zoom the view, Alt+scroll =
zoom the axis ranges, double-click = reset, click a surface = inspect the point. **Keys:** Enter = new row, ↑/↓ = move between
rows, Esc = stop editing / unpin, Ctrl+S / Ctrl+O = save / open, Ctrl+Shift+E = export the view as a PNG of any size
(a view's tab menu exports that view), F1 = guide. A selected view also turns, slides and zooms with the arrow
keys, Shift+arrows and + / − (Alt+ + / − zooms the ranges).

**Accessibility:** keyboard access throughout, screen-reader names, adjustable text size, a high-contrast mode and
colour-blind-safe colours (⚙ > Appearance); see the guide's
[Accessibility](https://lukezimm.github.io/nablab/guide.html#accessibility) section.

## Documentation

- [`docs/guide.md`](docs/guide.md): the user guide. The app shows the copy it was built with (Help > Guide), and the
  website's `guide.html` is generated from it, so editing this one file updates all three.
- [`docs/examples/`](docs/examples): the example graphs, ordinary graph files listed in `examples.json` (title,
  category, description) with thumbnails in `thumbs/`. To add one: save a graph there, list it in `examples.json`
  and regenerate the thumbnails with `cargo test -p nablab --test ui make_example_thumbnails -- --ignored`.
- [`overview.md`](overview.md): requirements, architecture, design decisions and roadmap (for contributors and agents).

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
cargo run -p nablab --example site -- dist   # adds guide.html, examples.html and thumbnails
```

Linux build dependencies (Debian/Ubuntu): `libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev`.

## Licence

Source-available under the [PolyForm Strict License 1.0.0](LICENSE): you may use it for noncommercial purposes,
but not modify or redistribute it. This is not an open-source licence. The licence will be revisited before public
release. Contributions are not being accepted yet (see [CONTRIBUTING.md](CONTRIBUTING.md)). Third-party licences are
linked from the app (Help > About Nablab) and listed on the [notices page](https://lukezimm.github.io/nablab/notices.html).
