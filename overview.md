# Nablab — Project Overview

*Nablab* (∇ + lab) is a 3D graphing calculator for learning multivariable calculus.

> **Living document.** This is the single source of truth for anyone (human or agent) picking up this project.
> Read it fully before writing code. Update it in the same change as any code that alters features,
> decisions, structure, or status. The owner (Luke) has final say on all design decisions — agents
> **propose** (options + pros/cons + ★ recommendation) and record the owner's choice in §12 before implementing.

Last updated: 2026-12-20 · Phase: **share links and 3D model export (D-102, D-103) and the phone keyboard fix and hide key (D-101) done, released in v0.2.4 (D-104); phones and touch screens (D-94, D-95) done, released in v0.2.1 (D-96); keypad rework after the owner's phone test (D-97) done, released in v0.2.2 (D-98); fixes from the second phone test (D-99) released in v0.2.3 (D-100); surface (flux) integrals (D-89, D-90), line integrals with Green's/Stokes' check (D-86, D-87), vector fields with flow lines, div and curl (D-83…D-85), double & triple integrals over regions (D-80, D-81), owner feedback on intersections and rows (D-77), inequality regions (D-75, D-76), intersections (D-71, D-72) and 3D zoom (D-69, D-70) done and released as **v0.2.0** (D-93); v0.1.0 released (D-68): M10 done; sliders & user functions (D-55…D-60); accessibility pass (D-56, D-62); owner review of the defaults (D-66, D-67)**

---

## Table of contents
1. Vision & goals
2. Status snapshot
3. Requirements (numbered, traceable to tests)
4. Architecture
5. Expression language (input syntax spec)
6. Plotting pipeline & algorithms
7. Interaction & inspection tools
8. Multivariable-calculus learning tools
9. Testing strategy
10. Build, deployment & performance budgets
11. Roadmap / milestones
12. Decision log
13. Open questions
14. Risks
15. Conventions for contributors/agents
16. Glossary
- Appendix A — Original requirements (verbatim)
- Appendix B — Research: implicit-surface meshing

---

## 1. Vision & goals

A fast, lightweight, cross-platform **3D graphing calculator** in Rust + egui — "Desmos, but 3D" — focused on
**analysing surfaces/curves and learning multivariable calculus**.

Core goals
- Type almost any equation naturally (`x^2+y^2+z^2=1`, `sin(x)y = cos(zy)`, `z = xy`) — or paste LaTeX — and see it
  plotted correctly, including multi-valued / implicit shapes (spheres, tori, cylinders).
- Smooth, accurate meshes regardless of steepness, with automatic adaptive refinement.
- Rich inspection: click points, type points/lines/planes, see intersections, slices, projections.
- Multiple simultaneous views (free docking: 3D + 2D slice views, etc.).
- One codebase → single native executable (Windows/macOS/Linux) **and** a WebAssembly website (GitHub Pages).
- Minimal CPU (idle ≈ 0%) and memory.
- Every feature covered by Rust tests.

Non-goals (for now, unless owner changes them)
- Full computer-algebra system (symbolic integration, closed-form equation solving).
- Mobile layout and math keypad (done, D-94), sliders/user functions (done, D-55), share links & 3D model export (done, D-102).
- Accounts / collaboration / servers.

---

## 2. Status snapshot

| Area | Status |
|---|---|
| Requirements captured | ✅ (§3, Appendix A) |
| Design decisions | ✅ all v1 decisions made |
| Repo / workspace skeleton | ✅ https://github.com/LukeZimm/nablab (public), 3-crate workspace, CI + Pages workflows |
| Website | https://lukezimm.github.io/nablab/ (deployed at milestones: tag `mN`/`vX.Y.Z` or manual run, D-25) |
| App | ✅ M0 shell runs natively and in the browser (verified headless Chromium) |
| Math engine (M1) | ✅ lexer (natural + LaTeX), Pratt parser, text/LaTeX printers, tape compiler (fold + CSE), f64/Interval/Dual evaluation, classification. ~5.3k lines incl. tests; 50+ tests incl. property tests |
| 3D view + expression list (M2) | ✅ wgpu offscreen MSAA view (thick-line shader), turntable camera (perspective/ortho), cube box + aspect lock, grid, origin axes, tick labels, axis gizmo, scroll = zoom ranges, settings window (typed limits accepting `2pi` etc.), expression rows with typeset math (own typesetter + bundled STIX Two Math subset), live errors, kind/value line. 41 unit + 17 kittest UI tests. wasm 5.7 MB / 2.35 MB gzipped |
| Explicit surfaces (M3) | ✅ `z=f(x,y)` / `x=…` / `y=…`: incremental anisotropic adaptive quadtree (interval pruning, crack-free fans, NaN-rim bisection, jump/asymptote detection → no walls), mesh lines clipped to the box, background jobs (native thread per row, web time-slicing) that keep the old mesh until the new one is ready, surface pipeline (translucent flat fill, optional lit shading), row context menu (colour, opacity, mesh lines, shading). 123 tests. wasm 5.8 MB / 2.38 MB gzipped |
| Implicit surfaces (M4) | ✅ `F(x,y,z)=0` incl. extrusions (`x²+y²=1`) and cylindrical/spherical equations rewritten to Cartesian (`r = 2`, `ρ² = 2r²`, `θ = 1`): interval octree (breadth-first, budgeted) + surface nets on minimal edges + Newton snap; poles/jumps rejected; padded grid so surfaces reach the box faces; x/y/z contour mesh lines; "never true" proof via whole-space intervals; status notes (no solutions in view / no surface / shown simplified). 135 tests |
| Parametric (M5) | ✅ one (u,v) quadtree mesher for explicit **and** parametric surfaces (incl. polar forms `ρ = f(θ,φ)`, `r = f(θ,z)`, `z = f(r,θ)`); adaptive curve mesher (thick lines); points as round dots; editable `0 ≤ t ≤ 1` bounds under tuple rows (any constant expression, e.g. `2pi`); restrictions on tuples `(…){t < 3}`; translucent surfaces drawn back faces first, then front faces. 147 tests |
| Inspection (M6) | ✅ hover readout (x, y, z) next to the cursor; click pins a marker + card (point, F/∇F or ∂z/∂x, ∂z/∂y or u, v, normal) — picks refined onto the exact surface; points say on/off each surface (F when off); lines `x = a, y = b` are drawn and list/mark their intersections with each surface. BVH ray casting, interval root isolation along lines, Newton in (u, v, t) for parametric surfaces. 157 tests |
| Slices & docking (M7) | ✅ `slice <plane>` rows: translucent plane + darker slice curves in 3D, offset slider (↺ reset), 2D slice view (pan/zoom/double-click fit, grid, real axis names when axis-aligned) with projection modes *slice only* / *shadow* (projected triangles + silhouette; curves projected) / *contours* (~10 parallel slices, fainter with distance). Marching squares on an interval-pruned 2D lattice; parametric surfaces contoured in (u, v); curve–plane crossings as points. Docking (egui_dock, D-37): views are tabs that can be split, re-arranged or dragged out into floating windows; View menu: *New 3D view* (own camera) and presets *Side by side / Stacked / Grid (2×2) / All in tabs*; the layout and extra cameras are saved in the graph file. 208 tests |
| Intersections (D-71, D-72) | ✅ automatic: curves where every pair of visible surfaces meets, points where curves meet surfaces or each other; near-white/near-black, faded where hidden; hover readout + click to pin (card names both rows, follows sliders); switch in graph settings. `nablab-mesh` intersect tests (7) + app/UI tests |
| Inequality regions (IN-10, D-75, D-76) | ✅ `<`, `≤`, `>`, `≥` (and chains `a ≤ … ≤ b`): each link a bound `g ≤ 0` with its boundary surface; drawn as a lit, see-through shell (each boundary cut to where the other bounds hold, via restriction factors) + caps on the box faces (interval-pruned quadtree fill, edge cells clipped per condition); inequality restrictions `{x ≥ 0}` become bounds (closed cuts); boundaries pickable; 2D slices show a filled cross-section. `region.rs` tests (5) + classify, jobs, slicing, picking, UI tests |
| Line integrals (IN-13, D-86, D-87) | ✅ `integrate f along <curve>`: ∫ F·dr for a vector (a tuple, ∇f, curl(F) or a field's name), ∫ f ds for a function; curves `(x(t), y(t), z(t)), a <= t <= b` (default 0..1; two components lie in z = 0) or `from P to Q to …`. `line_integrals.rs`: adaptive Gauss–Kronrod (`nablab-mesh` `adaptive_1d`) with symbolic r′(t); the row shows ∫_C / ∮_C F · dr = value then `C: …`; the curve drawn 4 pt in 9 colours blue–grey–red by F·T (or f) with a key, direction cones, 16 F arrows; closed plane curves get Green's (z = c) or Stokes' (tilted plane) double integral of curl F · n̂ over the enclosed region (winding-weighted, computed as ∮ P dτ with P = ∫₀ˢ curl F · n̂ dσ, Gauss–Legendre inside); a curve row's menu adds one. ∮ added to the math font subset. line_integrals.rs tests (3), adaptive_1d test, classify test, UI test |
| Surface integrals (IN-14, D-89, D-90) | ✅ `integrate f across <surface>`: ∬ F·n dS (flux) for a vector, ∬ f dS for a function; surfaces: parametric `(x(u,v), y(u,v), z(u,v))` with ranges, graphs `z = f over <region>` (also x =, y =), `boundary of <inequalities>` (outward). `surface_integrals.rs` splits each into pieces (one per parametrisation; a solid's implicit faces solved as linear/quadratic sheets, each kept where its axis has the largest normal component so dS/dA ≤ √3), each a background double integral (D-80 engine) cut to the box and the solid's other bounds; the row shows ∬_S / ∯_S F · n dS = sum of the pieces, then `S: …`. Picture: 48×48 cells per piece clipped by the levels, 9 colours by F·n (or f), 16 normal arrows (row colour) and F's arrows (grey) spread by farthest-point sampling; key "F·n" / "f". Row menus: *∬ Integrate across this surface* (parametric tuples, graphs), *∯ Integrate across its boundary* (regions). Tests: values (sphere area/flux both ways, graphs, cylinder/paraboloid/ball boundaries), picture flags, classify, UI. |
| Published-value tests (IN-2, IN-11, IN-13, IN-14) | ✅ `crates/nablab/tests/published.rs`: every kind of integral typed as a row and computed by the app's own code, against textbook answers (Stewart ch. 15–16 examples), constants (OEIS) and classical results (Gauss's law, Pappus), each with its closed form. Double/triple to 1e-7, line to 1e-8, surface to 1e-6: all pass. They found a region-engine bug, now fixed: two changes of the cross-section between neighbouring samples (a kink just before the region's edge) were found as one, so Stewart §16.9's 184/35 was off by 6e-7 (now ~1e-15; regression test in `nablab-mesh/tests/integrate.rs`). Single integrals (fixed 64-point rule, D-08) were off by 1.2e-8 (narrow Gaussian), 7.7e-7 (∫₀¹ xˣ) and 1.6e-3 (∫ ln sin x, log singularity); since D-92 shown values are computed adaptively (`nablab-math/src/quad.rs`: `evaluate_constant_integrals`, used for value rows and definitions) and all pass to 1e-9, including integrals inside definitions and nested ones. |
| Phones and touch (UI-11, D-94, D-95, D-97, D-101) | ✅ Phones (short side < 600 pt): graph on top, expressions below with a draggable divider; sideways, expressions on the left. Tablets/desktop keep the desktop layout. Touch: one finger rotates, two pinch-zoom the view and pan, tap pins, touch-and-hold shows coordinates without pinning, double-tap resets; 2D views pan and pinch. Math keypad (`ui/keypad.rs`, pages 123 / f(x) / abc, ◀ ▶ ⇦ ↵, kbd) replaces the phone keyboard while a row is edited on a touch screen (IME output suppressed; keypad presses don't take focus from the row); a physical key press or *kbd* switches to the system keyboard, the *Math keypad* toggle back. Web page: `touch-action: none`, `100dvh`. Tests: `tests/mobile.rs` (split screen both ways, keypad typing/editing/Enter/physical key/mouse, pinch and two-finger pan without rotation, tap pins and hold doesn't), form factors, every keypad key parses. |
| Vector fields (IN-12, D-83…D-85) | ✅ `F(x, y, z) = (P, Q, R)` (or two components), `∇f` and `curl(F)` rows are fields; `div(F)`, `curl(F)`, `∇·F`, `∇×F` usable anywhere (diff.rs). `fields.rs`: a 3D grid of arrows (density 3–16 per side) laid out in box space, length ∝ |F| (95th percentile fits 85 % of a cell, longer ones cut), lit cone heads, 8 colour buckets blue→red with a key in the 3D view; *Only on slices*; slice views draw the in-plane parts; flow lines (RK4 in box space, both ways, stop at the wall / a zero / closing up) from the pinned point's card; the card shows F, div F, curl F and can draw F and curl F at the point. Options saved in the graph file. fields.rs tests (5), defs/classify/parse/LaTeX tests, file round trip, UI test |
| Integrals over regions (IN-11, D-80, D-81) | ✅ `integrate f over <inequalities>` (∬ button, or a region's menu): value computed in the background by iterated adaptive Gauss–Kronrod with exact interval ends, breakpoints where the cross-section changes and interval-arithmetic checks; ∭ draws the region, ∬ the solid between z = 0 and z = f (above in the row colour, below in the opposite hue). |
| Files & theme (M9, partial) | ✅ File menu (Open… Ctrl+O, Save Ctrl+S, Save as… Ctrl+Shift+S) + drag-and-drop: versioned JSON graph files (rows with colours/options/bounds/slice settings, ranges, camera, display toggles); native system dialogs (rfd), web download / browser file picker (verified in Chromium); clear messages for bad/newer files. Theme System/Light/Dark in Graph settings (D-16). File → *Share link* (the whole graph compressed after `#g=`; the phone's share sheet or the clipboard) and *Export 3D model…* (STL, OBJ + MTL, glTF; finer meshing, size, thickness, closing cut surfaces) (D-102, D-103). Row menu *Copy as LaTeX* / *Copy as text* (IN-7). PNG export at a chosen size (D-48): File → *Export view as PNG…* (Ctrl+Shift+E, the 3D view last used) or a tab's right-click menu → size dialog (width × height, presets) → the view is drawn again offscreen at that size and shape with its labels (verified natively and as a download in Chromium/WebGL). 211 tests |
| Accessibility (D-56, D-62) | ✅ Keyboard: Tab reaches every control including the views (focus outline); 3D view: arrows rotate, Shift+arrows pan, + / − zoom the ranges, Alt + / − camera, X/Y/Z look along an axis (Shift: opposite side), Home resets; 2D view: arrows pan, + / − zoom, Home fits; Shift+F10 / Menu key opens a row's menu. ⚙ > Appearance: theme, text size (75–200 %, also Ctrl + / −), high contrast (black/white text, stronger outlines and box/grid/labels, row notes in text colour), colour-blind-safe colours (Okabe–Ito rows and axes; palette colours swap, hand-picked ones stay). Preferences remembered (eframe persistence). Screen-reader names checked by kittest's accessibility check. 257 tests |
| Sliders & functions (IN-9, D-55…D-60) | ✅ `a = 2` defines a parameter: a slider under the row (editable ends, step, ▶ animation back and forth with a speed, all saved except playing); `b = 2a` shows its value; `f(x, y) = …` defines a function used as `f(…)` in any row and drawn as z = f(x, y) (functions of other inputs only define). Definitions work in any order (`nablab-math/src/defs.rs`: duplicates, cycles, undefined names and parameters that use x/y/z reported on their rows); rows using undefined letters show "add slider" buttons and Enter adds them all (D-57). Rows re-classify only when the definitions change (`Document::sync_env`); while a slider moves, slow meshes finish before the next starts (D-60). Guide section + 3 gallery examples. 249 tests |
| Docs (M10, D-52) | ✅ Beginner's guide `docs/guide.md` (built into the app: Help > Guide / F1, contents sidebar, ` ```nablab ` examples typeset with *Add to graph*; generated into the website's `guide.html`); examples gallery (Help > Examples: 18 example graphs in `docs/examples/` with a manifest and thumbnails drawn by the PNG export; website `examples.html`; `?example=<id>` opens one on the web); README expanded (links, what to know before launching, docs layout). Tests: every guide example parses and plots without errors, every internal link has a heading, every example opens cleanly. 234 tests |
| Calculus operators + learning tools (M8) | ✅ symbolic `d/dx`, `∂`, `∇` (diff.rs: all built-in functions, piecewise/restrictions, Leibniz rule for ∫, Σ/Π; polar bodies differentiated in Cartesian form) + simplifier (like terms/factors, small fractions); rows show the worked-out result (`z = d/dx(x²y)/5` → `z = 2xy/5`); ∇ rows show the vector and draw it as a vector field (D-83); numeric definite ∫ (composite Gauss–Legendre unrolled into the tape — works on f64/interval/dual, nested, variable limits); math toolbar (√ ∛ \|x\| d/dx ∂/∂y ∇ ∫ Σ Π piecewise) inserting templates at the cursor with the sample selected or wrapping the selection. Learning tools (D-41; calculus.rs engine + learn.rs): the pinned point's card toggles tangent plane (any surface), traces with tangent lines, gradient arrow and directional derivative (slider or drag the arrow's tip), each with its formula and numbers (`tangent plane: z = 9 + 2(x − 1) + 8(y − 2)`); an explicit surface's row menu adds level curves on the box floor, a gradient field, critical points (max/min/saddle/inconclusive via the Hessian, critical curves detected) and extrema on another row's curve (Lagrange, bordered Hessian); row tools are saved in the graph file (verified in Chromium). 219 tests |

Next action: the owner tries share links and 3D model export (D-102, D-103), and the keypad, hide key and divider on their phone (D-101; the phone check passes in Chrome and Firefox on the owner's Pixel 9a). Then the next item: theorem checks for surfaces (divergence, Stokes; not now per D-89), curve tools, vector arithmetic ((x, y, z)/r^3, F + G, F · G), textbook line-integral notation (D-86), share links + STL/OBJ, or meshing in a Web Worker; and the agent defaults since v0.1.0 (D-70, D-72, D-76, D-81, D-85, D-87, D-90, D-91, D-95).

---

## 3. Requirements

IDs are referenced from tests (`// REQ: IN-3`) so coverage can be traced. "Accept" = acceptance criteria.
Scope tags: **v1** = first full version, **later** = planned after v1.

### 3.1 Input (IN)
| ID | Requirement | Scope | Accept |
|---|---|---|---|
| IN-1 | Type any expression with natural commands: `^` power, `_` subscript, `sqrt`, trig/hyperbolic & inverses (`sin cos tan sec csc cot asin acos atan sinh cosh tanh asinh acosh atanh …`), `ln log exp abs`, etc. | v1 | Parser table of ≥100 inputs → expected AST; errors carry spans + friendly messages. |
| IN-2 | Hard-to-type operations (Σ, Π, ∫, d/dx, ∂, ∇, nth-root, piecewise, abs) have toolbar buttons **and** typed shortcuts (§5). | v1 | Each button inserts a template that parses; typed shortcut parses to same AST as the button. |
| IN-3 | 1-, 2-, 3-variable expressions. Cartesian `x,y,z`; cylindrical `r, θ, z`; spherical `ρ, θ, φ` (Desmos-3D convention, D-03). | v1 | Classification + meshing tests per coordinate system. |
| IN-4 | Variables in any order / either side: `x+y+z=1`, `sin(x)y=cos(zy)`. | v1 | Implicit equations mesh correctly. |
| IN-5 | Multi-valued shapes (sphere, circle, torus, cylinder) plot correctly. | v1 | Sphere mesh closed, vertices on surface, area ≈ 4πr². |
| IN-6 | Axis-limit inputs per axis, e.g. `0 < x < 10`, `-500 < y < 500`. | v1 | Geometry clipped to box; invalid limits rejected with message. |
| IN-7 | LaTeX math subset accepted as input (paste from Desmos/papers) and "Copy as LaTeX" output (D-17). | v1 | Round-trip tests: natural ⇄ LaTeX ⇄ AST. |
| IN-8 | Equations missing a variable are extruded surfaces in 3D (`x²+y²=1` → cylinder), curves in 2D views (D-05). | v1 | Classification test; cylinder mesh test. |
| IN-9 | Parameters/sliders (`a = 2`) and user functions (`f(x,y)=…`) — Desmos-style (D-12, D-55). | ✅ | defs.rs tests, state.rs tests, UI tests (sliders, add slider, Enter) |
| IN-11 | Double and triple integrals over a typed region, shown as the region (∭) or the solid under the function (∬) with the value (D-79, D-80). | ✅ | `integrate x^2 + y^2 over x^2 + y^2 <= 4` = 8π; ball volume, paraboloid solid, ∭ z² over a ball exact to ~1e-9; small regions between samples found (integrate.rs tests). |
| IN-13 | Line integrals ∫ F·dr and ∫ f ds along parametric curves and chains of segments, with ∮ and a Green's/Stokes' check for closed plane curves (D-86). | ✅ | ∮ (−y, x)·dr = 2π = Green's ∬ 2 dA; helix length 2π√2; ∇(xyz) gives 6 along a chain and a curve; tilted-circle Stokes check matches to 1e-7 (line_integrals.rs tests). |
| IN-14 | Surface integrals ∬ F·n dS and ∬ f dS across parametric surfaces, graphs over regions and the boundaries of solids, with ∯ for closed surfaces (D-89). | ✅ | sphere area 16π and flux ∓32π (parametric and as `boundary of`, implicit and spherical); cylinder flux 9π; paraboloid solid flux 24π and area; cone area 2√2·2π via the menu (surface_integrals.rs tests, UI test). |
| IN-12 | Vector fields `F(x,y,z) = (P, Q, R)`: arrows coloured by |F| with a key, arrows only on slices, flow lines, div F and curl F at a point (D-82…D-84). | ✅ | curl(y, −x, z) = (0, 0, −2), div = 1; arrows fit their cells; flow line of (−y, x, 0) is a closed circle to 1e-3; options saved (fields.rs, defs.rs, file.rs tests; UI test). |
| IN-10 | Inequalities as shaded solid regions (D-11, D-75). | ✅ | `0 ≤ z ≤ 4 − x² − y²` → shell + base disk + top cap; ball, half-space and spherical-shell areas exact to mesh accuracy. |

### 3.2 Interface (UI)
| ID | Requirement | Scope | Accept |
|---|---|---|---|
| UI-1 | Intuitive pan / rotate / zoom in 3D (mouse + trackpad; touch later, D-18). | v1 | Camera math tests; kittest drag/scroll tests. |
| UI-2 | Click a surface → coordinates, F value, gradient, normal. | v1 | Ray-pick test hits expected point within tolerance. |
| UI-3 | Typed points `(x,y,z)` plotted; inspector says on/off each surface. | v1 | Point classification test. |
| UI-4 | Typed line (`x=1, y=1` or parametric) → all intersection points with each surface. | v1 | Sphere ∩ `x=0,y=0` → z = ±1. |
| UI-5 | Desmos-like UX: expression list, colour swatch, show/hide, live errors, rendered-math preview. | v1 | kittest flows. |
| UI-6 | Slice any surface with a typed plane → 2D curve in a 2D view + overlay in 3D. **Projection mode setting** (D-10): *Shadow* (orthogonal projection of curves / surface silhouettes) **or** *Contour stack* (family of parallel slices projected onto the plane), toggleable. | v1 | Sphere ∩ `z=0` → unit circle; helix shadow on `z=0` → circle; contour stack of paraboloid → concentric circles at √c. |
| UI-7 | Multiple simultaneous views with free docking (tabs/splits) + preset layouts; layout saved with graph (D-04). | v1 | Layout state serialises/restores. |
| UI-8 | Smooth display regardless of steepness/shape; automatic mesh refinement. | v1 | Geometric error below tolerance; no "walls" across asymptotes. |
| UI-9 | Save/load graph as `.json`; export any view as PNG (D-15). | v1 | Save→load round trip equality; PNG of given size produced. |
| UI-10 | Share links (web), STL/OBJ export (D-15, D-102, D-103). | ✅ | `share.rs` tests (round trip, damaged links, length); `model_export.rs` and `nablab-mesh` `model.rs` tests (watertight closed and thickened solids with the right volumes, cut to the box, sizes, STL/OBJ/GLB structure); `tests/ui.rs` share link round trip and export from the File menu. |
| UI-11 | Full mobile layout + on-screen math keyboard (D-18, D-94, D-97, D-101). | ✅ | `tests/mobile.rs`; `mobile.rs`, `keypad.rs` unit tests; `tools/phone-check.mjs` on a real phone (D-101). |

### 3.3 Tests (T)
| ID | Requirement |
|---|---|
| T-1 | Every feature has Rust tests validating its full functionality, incl. negative cases ("impossible to plot" → no mesh + diagnostic). |

### 3.4 Deployment (DEP)
| ID | Requirement |
|---|---|
| DEP-1 | Single self-contained executable for Windows, macOS, Linux (GitHub Actions release builds). |
| DEP-2 | WebAssembly website hosted on GitHub Pages. |
| DEP-3 | Minimal CPU & memory (budgets §10.3). |

### 3.5 Documentation (DOC)
| ID | Requirement |
|---|---|
| DOC-1 | This overview is kept current for hand-off between agents. |
| DOC-2 | Owner decides all design questions; agents recommend with pros/cons. |

---

## 4. Architecture

### 4.1 Workspace layout (D-13)
```
nablab/
├─ Cargo.toml                 # workspace, shared profiles
├─ overview.md                # THIS FILE
├─ CLAUDE.md                  # pointer for agents → read overview.md first
├─ README.md / CONTRIBUTING.md / LICENSE (PolyForm Strict 1.0.0)
├─ rust-toolchain.toml        # stable + clippy/rustfmt + wasm32 target
├─ deny.toml                  # cargo-deny licence/source policy (no copyleft deps)
├─ about.toml, about.hbs      # cargo-about config + HTML template for third-party notices (generated in CI)
├─ docs/                      # guide.md (user guide, D-52) + examples/ (graph files, examples.json manifest, thumbs/)
├─ crates/
│  ├─ nablab-math/           # NO UI deps. Pure, heavily unit-tested.
│  │   ├─ error.rs            # Span, ParseError (+ friendly Display messages)
│  │   ├─ names.rs            # Func / Constant / Keyword tables, Greek letters, letter-run word list
│  │   ├─ lexer.rs            # text → tokens; natural syntax AND the LaTeX subset (\frac, \left( …)
│  │   ├─ parser.rs           # Pratt parser → Statement / Expr (implicit multiplication rules)
│  │   ├─ ast.rs              # Expr, Chain (a = b < c), Statement; free_vars, substitute
│  │   ├─ print.rs            # Expr → canonical text and → LaTeX (both re-parse to the same AST)
│  │   ├─ classify.rs         # Statement → Plot | Diagnostic; to_cartesian (r, ρ, θ, φ); planes/lines
│  │   ├─ defs.rs             # parameters + user functions (IN-9): definitions, Env (dependency order, cycles,
│  │   │                      #   duplicates), resolve (inline f(…), work out derivatives, substitute values)
│  │   ├─ tape.rs             # Expr → flat SSA ops (constant folding, CSE, Σ/Π unrolling); eval<T: Num>
│  │   ├─ quad.rs             # adaptive Gauss–Kronrod (shared); shown single integrals computed adaptively (D-92)
│  │   ├─ num/                # Num trait + f64 impl; interval.rs (outward rounding); dual.rs (gradients)
│  │   ├─ special.rs          # gamma / factorial / digamma
│  │   ├─ diff.rs             # symbolic d/dx, ∂, ∇ (expanded before classify/compile; coordinate rules)
│  │   ├─ simplify.rs         # tidy results: constant folding, like terms/factors, rationals, restrictions
│  │   └─ tests/              # parse_table (100+), latex, roundtrip (proptest), eval, numbers (interval
│  │                          #   soundness + dual vs finite differences, proptest), classify
│  ├─ nablab-mesh/           # depends on nablab-math. No UI deps.
│  │   ├─ mesh.rs             # Domain (world ⇄ normalised [-1,1]³ frame), SurfaceMesh (f32 positions/normals in the
│  │   │                      #   normalised frame, u32 indices, mesh-line segments, stats, EmptyReason)
│  │   ├─ model.rs            # 3D model export (D-102, D-103): solids as one implicit max(…) = 0, cut to the box,
│  │   │                      #   welded, wound consistently, thickened; STL / OBJ + MTL / glTF binary writers
│  │   ├─ quadtree.rs         # (u,v) ↦ (x,y,z) surfaces: explicit z=f(x,y) (and x=…, y=…) as (a, b, f(a,b)),
│  │   │                      #   parametric and polar surfaces; incremental anisotropic adaptive quadtree
│  │   ├─ curve.rs            # parametric curves r(t): adaptive subdivision, breaks, clipping (line segments)
│  │   ├─ query.rs            # BVH ray/line casts on meshes; roots of F along a line (interval isolation + Newton)
│  │   ├─ intersect.rs        # where plots meet (D-71): surface × surface curves, curve × surface/curve points
│  │   ├─ integrate.rs        # ∬/∭ over regions (D-80): iterated adaptive Gauss–Kronrod, exact interval ends,
│  │   │                      #   cross-section breakpoints, smoothstep-mapped pieces; stepped for time-slicing
│  │   ├─ region.rs           # inequality regions (D-75): boundary pieces (restricted meshers) + box caps;
│  │   │                      #   fill_region (interval quadtree + per-condition clipping) for caps and 2D slices
│  │   ├─ tests/              # explicit.rs / implicit.rs / parametric.rs: accuracy, cracks/watertightness, area, walls, rims,
│  │   │                      #   empty-with-reason, budgets, incremental = one-shot, mesh lines
│  │   ├─ implicit.rs         # F(x,y,z)=0 (D-06 stage 1): interval octree + surface nets + Newton snap, incremental
│  │   ├─ fxhash.rs           # fast hasher for the meshers' lattice-keyed caches
│  │   ├─ slice.rs            # Plane + Basis (plane-local axes), zero sets on a plane (interval-pruned marching
│  │   │                      #   squares), parametric slices in (u,v), curve crossings, shadows (projected
│  │   │                      #   triangles/lines + silhouette); contour stacks are repeated slices
│  │   ├─ calculus.rs         # linearisation (tangent plane, directional derivative), critical points + Hessian
│  │   │                      #   test, Lagrange extrema (bordered Hessian); 2×2 solver: interval subdivision + Newton
│  └─ nablab/                 # eframe binary (native + wasm)
│      ├─ index.html          # trunk entry for the web build (wasm-opt feature flags live here)
│      ├─ build.rs            # bundles docs/examples/*.json + thumbnails (examples_gen.rs) — no code per example
│      ├─ examples/           # timing.rs (mesher timings), site.rs (website guide.html + examples.html from docs/)
│      ├─ tests/              # egui_kittest end-to-end UI tests
│      ├─ main.rs             # native entry (run_native) + wasm entry (WebRunner on #nablab_canvas)
│      ├─ lib.rs / app.rs     # NablabApp; `show(ui)` is the testable UI entry point
│      ├─ state.rs            # document model (rows + cached parse/classify, ranges, display)
│      ├─ file.rs             # saved-graph JSON format (versioned, decoupled from state types; serde)
│      ├─ examples.rs         # example manifest + bundled graphs/thumbnails, PNG decode, `?example=` on the web
│      ├─ export.rs           # PNG export (D-48): size dialog; view redrawn in its own egui context → temporary
│      │                      #   egui_wgpu renderer (scene renderer lent to it) → texture → buffer read-back → png
│      ├─ learn.rs            # learning tools (D-41): row tools (contours, gradient field, critical points,
│      │                      #   constrained extrema; cached per row) + point tools (tangent plane, traces,
│      │                      #   gradient, directional derivative) → overlay objects, 3D labels, card lines
│      ├─ mathview/           # typesetter: mod.rs AST→display tree, layout.rs boxes (TeX-like, testable with a
│      │                      #   fake font), widget.rs egui painting + font registration (reused by future WYSIWYG)
│      ├─ views/              # viewport3d.rs: input, box/grid/axes/ticks/labels/gizmo; view2d.rs: 2D slice view
│      │                      #   (egui painter: pan/zoom, grid, layers); layout.rs: egui_dock tabs, presets,
│      │                      #   saved layout (compact tree in the graph file)
│      ├─ render/             # wgpu: per-view offscreen MSAA target, lines.wgsl (screen-space thick lines),
│      │                      #   surface.wgsl (fill, lit shading, box clip), blit.wgsl (copy into egui's pass); (M9) PNG export
│      ├─ camera.rs           # turntable camera, projection math, project/unproject/rays
│      ├─ ranges.rs           # axis ranges (ViewBox), world⇄box mapping, zoom/pan of ranges, nice ticks
│      ├─ ui/                 # expr_list.rs (rows, keyboard, bounds), settings.rs (graph settings window),
│      │                      #   inspector.rs (pinned-point card, hover readout), file_menu.rs (open/save:
│      │                      #   rfd dialogs natively, download/file picker on the web, drag-and-drop),
│      │                      #   toolbar.rs (math templates, IN-2), about.rs (About window + notices link),
│      │                      #   help.rs (Help menu: guide + examples windows), markdown.rs (pulldown-cmark →
│      │                      #   blocks → egui; ```nablab try-blocks), keypad.rs (math keypad for touch
│      │                      #   screens, D-94)
│      ├─ assets/fonts/       # NablabMath-Regular.ttf (STIX Two Math subset, OFL-1.1) + OFL.txt
│      ├─ scene.rs            # document → mesh inputs (wanted) and finished meshes → draw objects (style, frame→box)
│      ├─ inspect.rs          # picking (probes), point membership, line intersections (cached), marker objects
│      ├─ slicing.rs          # slice rows → SliceView (cached per plane/mode/view/meshes) + 3D plane/curve overlays
│      ├─ intersections.rs    # every pair of visible plots → intersection curves/points (cached per pair),
│      │                      #   drawing, hover/pin lookup, pinned point following its intersection
│      ├─ integrals.rs        # integral rows' values (D-80), computed like meshes (thread / time-sliced)
│      ├─ line_integrals.rs   # line integral rows (D-86): value, Green/Stokes check, coloured curve + arrows
│      ├─ surface_integrals.rs # surface integral rows (D-89): pieces → background double integrals, coloured surface + normals
│      ├─ share.rs            # share links (D-102): graph JSON → deflate → base64url after `#g=`; read at start;
│      │                      #   the phone's share sheet or the clipboard
│      ├─ model_export.rs     # 3D model export dialog (D-102): visible surfaces meshed again (finer) in the background
│      ├─ mobile.rs           # phones and touch (D-94): form factor by screen size, touch/mouse detection, keypad vs
│      │                      #   system keyboard, the phone split's divider
│      ├─ fields.rs           # vector-field rows (D-83): arrow grid / slice arrows, colour key, flow lines,
│      │                      #   F / div F / curl F at the pinned point
│      └─ jobs.rs             # meshing jobs per row (D-07): native threads + cancel flag, web time-slicing
├─ tools/subset-math-font.sh  # regenerates the bundled math font subset (pyftsubset)
├─ tools/phone-check.mjs     # taps through the web build on an Android phone (adb) or headless Chromium; fails if the phone keyboard comes up (D-101)
└─ .github/workflows/         # ci.yml (fmt, clippy, deny, tests on Linux/Windows/macOS, web build),
                               #   pages.yml (deploy + notices.html), release.yml (v* tag → archives + GitHub release)
```
Why split: math/mesh crates compile and test fast without GPU/UI, are deterministic, and hold most tests.

### 4.2 Data flow
```
 text (natural or LaTeX) ─lexer/parser─▶ AST ─resolve─▶ Statement ─classify─▶ PlotKind
                                                          │
                                                          └─compile─▶ Tape (runs on f64 | Interval | Dual)
 PlotKind + Tape + domain box + view/quality ─▶ [job: thread (native) / time-sliced (web)] ─▶ Mesh/Polylines (cached)
 Mesh ─upload─▶ GPU buffers (shared) ─▶ each docked viewport renders with its own camera into its own texture
 Mouse ray / typed point/line/plane ─▶ query.rs (uses Tape) ─▶ inspector + overlay geometry
```

### 4.3 Key design ideas
- **One tape, three number types.** Expressions compile once to a flat SSA instruction list evaluated generically over
  `f64` (plotting), `Interval` (prove regions empty, robust root finding, asymptote detection), `Dual` (exact gradients
  for normals, Newton projection, tangent planes). Faster than AST walking; gradients for free.
- **Reactive & cached.** egui repaints only on input; meshes recompute only when expression, domain or required
  quality changes. Jobs carry a generation number so stale results are dropped.
- **Render to texture per viewport** (wgpu): each docked view has its own colour+depth (MSAA) target shown as an egui
  image → independent sizes, easy PNG export.
- **f64 for math, f32 for GPU.**
- **Display tree shared** between the plain-text preview (v1) and the future WYSIWYG editor (D-01).

---

## 5. Expression language (draft spec)

Each row in the expression list is one *statement*. Natural syntax is primary; a LaTeX subset is also accepted (D-17).

| Kind | Examples | Result |
|---|---|---|
| Explicit surface | `z = x^2 - y^2`, `x = sin(y z)`, `x^2+y^2` (no `=` → `z = …`) | surface (fast quadtree path) |
| Implicit surface | `x^2+y^2+z^2 = 1`, `sin(x)y = cos(zy)`, `x+y+z=1` | surface (implicit path, D-06) |
| Missing variable | `y = x^2`, `x^2+y^2=1` | extruded surface in 3D; curve in 2D views (D-05) |
| Cylindrical | `r = 2`, `z = r^2`, `r = 1 + cos(θ)` | `r = √(x²+y²)`, `θ` = angle around z from +x. `r = f(θ,z)` and `z = f(r,θ)` become seam-free parametric surfaces |
| Spherical | `ρ = 1`, `ρ = 1 + 0.2 sin(5θ) sin(5φ)` | `ρ = √(x²+y²+z²)`, `φ` = angle from +z. `ρ = f(θ,φ)` becomes a parametric surface (θ∈[0,2π], φ∈[0,π]) |
| Parametric curve | `(cos t, sin t, t/5)`; default `0 ≤ t ≤ 1` (editable range, M5) | 3D curve |
| Parametric surface | `(u cos v, u sin v, u)` | surface |
| Point | `(1, 2, 3)` | point + on-surface check |
| Line query | `x=1, y=1` or `(1,1,0) + t(0,0,1)` | intersection markers |
| Plane (slice) | `slice z = 0`, `slice x + 2y - z = 3` (typed, D-19) | 2D view + 3D overlay |
| Restriction | `z = x y {x > 0}` | clip by condition |
| Parameter / function def | `a = 2`, `b = 2a`, `f(x,y) = …`, `g(t) = t^2` | parameter (slider when the value is a number) or function; `f(x, y)` also drawn as z = f(x, y) (D-55…D-59). `a(x+1)` is a product unless `a` is a function |
| Inequality / region | `x^2+y^2+z^2 < 1`, `0 ≤ z ≤ 4 − x² − y²`, `1 ≤ ρ ≤ 2`, `… {x ≥ 0}` | ✅ region (D-75): each inequality a bound `g ≤ 0`; shell + caps |

Lexical rules (natural syntax):
- **Implicit multiplication:** `2x`, `xy`, `sin(x)y`, `(x+1)(x-1)`, `2πr`. Unknown letter runs split into single-letter
  variables (`xy` → `x·y`); known names (functions, `pi`, `theta`, `phi`, `rho`, `alpha`…) are recognised first.
- `^` power (right-assoc), `_` subscript in names (`a_1`, `x_{10}`), `!` factorial, `|x|` absolute value.
- `sin x` applies to the next factor, `sin^2 x` = `(sin x)^2`, `sin^-1 x` = `asin x`.
- `pi`/`π`, `e`, `theta`/`θ`, `phi`/`φ`, `rho`/`ρ` shown as symbols in the rendered preview.
- Hard-to-type ops (toolbar buttons insert these):
  - derivative `d/dx (expr)` (shown as ∂ when multivariable), `diff(expr, x)`; gradient `grad f` / `∇f` — **symbolic** (D-08)
  - integral `int_a^b expr dx` / `int(expr, x, a, b)` — **numeric** definite: composite Gauss–Legendre (8 panels × 8
    nodes; 2 panels inside another integral) unrolled into the tape, ~1e-12 for smooth integrands; slow convergence
    for end-point singularities (`∫_0^1 1/√t dt`)
  - sum / product `sum_{n=1}^{10} expr`, `prod_{n=1}^{10} expr` — numeric
  - roots `sqrt(x)`, `root(n, x)` (index first, like `\sqrt[n]{x}`); logs `ln x`, `log x` (base 10), `log_2 x`
  - piecewise `{x > 0: x, -x}`; misc `abs floor ceil round sign min max mod exp`
- LaTeX subset (D-17): `\frac{a}{b}`, `\sqrt{x}`, `\sqrt[3]{x}`, `\sin`… , `\theta \phi \rho \pi`, `\cdot \times`,
  `\left( \right)`, `\int_a^b … dx`, `\sum_{n=1}^{N}`, `\prod`, `\frac{\partial}{\partial x}`, `\nabla`, `\operatorname{…}`,
  `x^{…}`, `x_{…}`. No macros/environments. Unsupported commands → clear error naming the command.
- Precedence: `+ -` < `* /` < implicit multiplication < unary minus operand < `^` (right-assoc) < `!`.
  So `1/2x` = 1/(2x), `-x^2` = −(x²), `2^3^2` = 2^9, `x^2y` = x²·y (exponent is one term unless `{}`/`()`).
- Functions without parentheses take the following implicit product: `sin 2x` = sin(2x), `sin xy` = sin(xy),
  `sin x cos y` = sin(x)·cos(y), `sin x/2` = sin(x)/2, `sin(x)y` = sin(x)·y.
- `{cond}` alone is a restriction (value 1 where true, undefined elsewhere), so `z = xy {x > 0}` clips the surface.
  A restriction at the very end of a statement applies to the whole last expression (D-43): `z = x y / 10 {x > 0}`
  = `z = (x y / 10)·{x > 0}`, displayed after it.
- `e` is always Euler's number; no scientific notation (`2e3` = 2·e·3). Greek `mu`, `nu`, `xi` only via Unicode/LaTeX
  (typed letters `xi` = x·i).
- Σ/Π need constant limits (rounded to integers), at most 10 000 terms.
- Angles in radians by default; degree toggle in settings.
- Undefined real results (`sqrt(-1)`, `ln 0`) are NaN → not plotted (real numbers only).

---

## 6. Plotting pipeline & algorithms

### 6.1 Classification (`classify.rs`)
1. Tuple of constants → Point; tuple with 1 free param → curve; 2 params → parametric surface.
2. Equation `v = g(…)` with `v ∈ {x,y,z}` not occurring in `g` → Explicit (fast path).
3. Any other equation → Implicit `F = lhs − rhs = 0` (cylindrical/spherical rewritten to Cartesian).
4. Bare expression in `x,y` → `z = expr`.
5. Equations missing a variable → extruded (the missing variable is free).
6. Diagnostics: unknown variables, wrong arity, `1=2` ("never true"), `1=1` ("always true"), not-yet-supported kinds.

### 6.2 Explicit surfaces `z = f(x,y)` (`quadtree.rs`)
As built (M3; since M5 the same code meshes every (u,v) surface — explicit is the map (a, b) ↦ (a, b, f(a, b)),
and a test checks both routes give identical meshes):
- Meshes live in the normalised frame of their domain (the view ranges when the job started); the renderer maps that
  frame onto the current box, so an old mesh stays correctly placed while a re-mesh for new ranges runs.
- 32×32 base cells on a lattice of 32·2⁵ points per axis; each cell is first tested with **interval arithmetic** and
  skipped if undefined everywhere or entirely above/below the visible range.
- **Anisotropic refinement:** 9 samples per cell (values + dual-number gradients); a cell splits along a only, b only,
  or both, depending on which direction's midpoint error (tolerance 0.2 % of the dependent half-range) or corner
  normal angle (> 0.35 rad) is too large. Undefined samples or an unbounded interval split both ways. Caps: depth 5,
  120 000 cells (`budget_hit` noted in stats).
- **Jumps/asymptotes** (`tan x`, `floor x`, `1/x`): a finest-level cell that still wants refining is dropped when an
  edge's secant slope is inconsistent with its end-point derivatives, or the interval is unbounded while the samples
  differ a lot ⇒ no vertical "walls" and no bridges across steps.
- **Crack-free without balancing:** every leaf is triangulated as a fan over all lattice corners on its boundary that
  belong to any leaf (T-junctions become fan vertices). Partly defined leaves get a rim polygon whose rim points are
  found by bisection on the leaf edges, so a hemisphere's edge is smooth and on the circle.
- **Mesh lines** (D-34): sampled per constant-coordinate line at a nice spacing (~16 per axis), split where undefined,
  clipped where the surface leaves the box (|d| ≤ 1.02 in the frame) so `tan x` shows no bars.
- Box clipping of the fill is exact in the fragment shader (discard outside the box).

### 6.3 Implicit surfaces `F(x,y,z) = 0` (`implicit.rs`) — D-06
Own implementation, staged (Appendix B explains the method and alternatives):
1. **Stage 1 (M4):** interval-arithmetic octree pruning → refine by curvature/screen-space error → surface-nets vertex
   per crossed leaf cell → Newton snap onto F=0 → quads from sign-changing edges → normals from ∇F (dual numbers).
   Whole-domain interval test proves "no real solutions".
   As built (M4):
   - Base grid 8³, every cell that may contain the surface split to depth 3 (64 cells per axis), then further (max
     depth 5 → 256 per axis) where corner gradients differ by > 0.5 rad, the domain of F ends inside the cell, or the
     centre's sign differs from the corners'. Breadth-first with a 400 000-cell budget, so a budget cut is uniform.
   - The meshed grid is the view box padded by 1/64 of each range, so surfaces reach the box faces and are clipped
     exactly by the fragment shader.
   - Crossings: only on *minimal* edges (no smaller leaf around them); 12 bisection steps; rejected unless |F|
     shrinks to ≤ 5 % of the end values on both sides of the bracket (poles like `1/x`, jumps like `floor`, branch
     cuts of `θ`). Each quad (triangle at a size change) joins the vertices of the leaves around a crossed edge.
   - Vertex = mean of the crossings attributed to the leaf, Newton-snapped (≤ 4 steps, clamped to the leaf); dropped
     if still farther than ¼ of the leaf diagonal from F = 0 (a jump between two pieces) — leaves a gap, never a wall.
   - Mesh lines: contours x, y, z = multiples of the spacing (~16 per axis) cut from the triangles.
   - Empty reasons: `NoSolutions` (F over all of ℝ³ excludes 0: "never true"), `OutsideView` (all cells pruned),
     `NoRealValues` (F undefined in view), `NoSurface` (only points/curves or touching zeros, e.g. `x²+y²=0`,
     `(x²+y²+z²−1)² = 0` — a known limit of sign-change meshing).
   - Typical timings (native, release, view ±10): sphere 15 ms, torus 15 ms, `xyz=1` 40 ms,
     `sin x + sin y + sin z = 0` 200 ms, `sin(x)y = cos(zy)` ~0.6 s (budget hit, "shown simplified").
2. **Stage 2 (later, only if testing shows need):** QEF dual-contouring vertex placement (sharp features) + manifold
   clustering test (MDC).

### 6.4 Parametric curves & surfaces (`curve.rs`, `quadtree.rs`) — as built (M5)
- **Surfaces** use the §6.2 quadtree with samples that are 3D points (normalised frame) plus ∂/∂u, ∂/∂v: midpoint
  deviation and normal angle in 3D, jump test per coordinate, interval pruning when any coordinate's enclosure is
  outside the view, rim bisection where the map is undefined. Normals = ∂p/∂u × ∂p/∂v; where that vanishes (a
  sphere's poles) the vertex takes its triangles' (or, if all are degenerate, its neighbours') normal.
- Parameter ranges: tuples default to `0 ≤ t, u, v ≤ 1`, editable under the row; polar forms use their natural
  ranges (θ ∈ [0, 2π], φ ∈ [0, π]) and open ends follow the view (`z` spans the visible z range, `r` reaches the
  farthest visible corner of the xy range). Mesh lines: constant u and v at a nice spacing of each parameter range.
- **Curves:** 128 equal pieces, each split while the midpoint deviates from the chord by > 0.1 % of the box or the
  curve turns > 0.08 rad (max 12 halvings, 400 000 evaluations); undefined stretches break the curve (end found by
  bisection); a piece still long at the finest level although |r′| is small is a jump and is skipped. Pieces
  outside the box are dropped, the rest clipped to it. Drawn 2.5 pt wide in the row colour.
- **Points:** round dots 9 pt across (line shader, zero-length segment cut to a disc).
- **Restrictions** `{cond}` evaluate to 1 or undefined, so they clip every kind of plot; a restriction after a tuple
  is moved into each component.

### 6.5 Coordinates (D-03)
Right-handed, **z up**. Cylindrical `(r, θ, z)`, spherical `(ρ, θ, φ)` with `θ` azimuth from +x around z and `φ`
polar angle from +z (Desmos 3D / math-textbook convention).

### 6.6 Adaptive refinement (UI-8)
- Tolerances in **screen space** → zooming in re-meshes visible region finer; zooming out reuses coarse cache.
- Triangle budget per object (default ~300k, setting).
- Progressive display: coarse mesh < 50 ms, refinement follows.

### 6.7 Threading (D-07)
- Native: one background thread per job, cancelled via an atomic flag checked between 4 000-evaluation steps when
  the job is superseded (drop); the UI thread never blocks.
- Web (v1): the same incremental job is stepped on the main thread for ≤ 10 ms per frame (`web_time`).
- A row's finished mesh stays on screen until its replacement is ready (zooming never blanks a surface).
- Web (later, if needed): Web Workers with wasm threads — the job API must not assume a single thread.

---

## 7. Interaction & inspection tools

| Tool | Behaviour | Implementation |
|---|---|---|
| Camera | Turntable (z stays up): left-drag rotate, right/middle-drag or Shift+drag pan, scroll / pinch / Ctrl+scroll = zoom the view toward its centre, into the box if wanted (D-69), Alt+scroll = zoom the axis ranges about the cursor (D-28, D-69), double-click reset; keyboard when the view has focus (arrows, Shift+arrows, + / −, X/Y/Z, Home; D-62); perspective (default) ↔ orthographic; cube box with aspect lock (D-29); axis gizmo click-to-snap views. Touch later. | `camera.rs` |
| Hover/click inspect ✅ M6 | Hover: (x, y, z) next to the cursor. Click a surface → pinned amber marker drawn on top (D-77) + card in the view's top-left: point, then ∂z/∂x, ∂z/∂y (explicit) / F, ∇F (implicit) / u, v (parametric), and the unit normal; × or Esc unpins; clicking empty space unpins; the pin is dropped when its row's text changes, and follows its surface when a slider changes it (D-66). 2D slice views: hover/click near a slice curve (D-67). | Ray → each visible mesh's BVH (built once per mesh, in the mesh frame; only hits inside the box count) → nearest → refined: roots of F (explicit: dep − f) along the ray within ±3 % of the view, or Newton in (u, v, t) from the barycentric (u, v) for parametric surfaces. In 2D views, the same refinement along a line across the curve, in the plane (`Inspector::pick_near`). Following a slider: `Inspector::follow`. |
| Typed point ✅ M6 | `(1,2,3)` plotted (9 pt dot); the row says "on N" / "off N (F = …)" for each visible explicit/implicit surface (N = row number). | Exact test: \|F\| ≤ 1e-9·(1 + \|∇F\|·size). Parametric surfaces are not tested yet. |
| Typed line ✅ M6 | `x = a, y = b` (two planes) drawn 2 pt wide across the box; the row lists "meets N at (…), (…)" (count only beyond 3) and the points are marked with dots in the line's colour. | `query::line_roots`: interval isolation of F(p + s·d) over the part of the line inside the box, bisection + Newton, poles/jumps rejected, tangential zeros accepted; parametric surfaces via BVH line hits + Newton in (u, v, s). Cached per line row until the line, view or surfaces change. Lines `p + t·d` (vector arithmetic): later; curve intersections: D-71. |
| Intersections ✅ (D-71, D-72) | Automatic: every pair of visible surfaces → the curve where they meet; a curve and a surface, or two curves → points; drawn near-white/near-black, faded where hidden; hover readout and click to pin (the card names both rows; the point follows sliders); switch in graph settings. Typed lines × surfaces stay with the line rows. | `nablab-mesh/intersect.rs`: F(p(a, b)) = 0 contoured over p's rectangle (slice contourer) when one side has a parametrisation and the other an equation; implicit × implicit: marching triangles on the first mesh + Newton onto both; parametric × parametric: mesh triangle pairs (BVH) + Newton in (u, v, s, t); curve × surface: roots of F(r(t)) or polyline × mesh + Newton; curve × curve: polyline grid + Gauss–Newton. `intersections.rs` caches per pair. |
| Slice plane ✅ M7 | `slice z = 1`, `slice x + 2y - z = 3` → curves in a 2D view (plane-local axes; real axis names when axis-aligned; otherwise t̂ = in-plane direction closest to +z, ŝ = t̂ × n̂) + drawn darker in 3D on a translucent plane; offset slider under the row (↺ resets). | `slice.rs`: G(s,t) = F(p₀ + s·ŝ + t·t̂); marching squares on a 64×64 lattice refined 3 levels where the interval of G contains 0; parametric surfaces contoured in (u, v) by the signed distance to the plane; curves → crossing points. `slicing.rs` caches per row. |
| Projection (setting) ✅ M7 | Buttons under the slice row: *slice* / *shadow* / *contours*. **Shadow**: curves projected orthogonally; surfaces show shadow region bounded by silhouette (where ∇F ⟂ plane normal). **Contour stack**: N parallel slices at spacing Δ projected onto the plane (contour map along any direction; levels at a nice step, ~10 across the box, fainter with distance). | `slice.rs`: shadow = mesh triangles projected + silhouette (zero set of n·N̂ on the mesh, where the surface turns edge-on); curves projected segment by segment. |
| Axis limits | Per-axis `min < x < max`; zoom-to-fit; lock aspect ratio. | |
| Display options | Per-expression colour, opacity, mesh lines (on by default), lit shading (off by default, D-34), colour-by-height, show/hide; global axes/grid/labels; theme (D-16). | |
| Save / export | Save/load `.json` ✅ M9 (File menu, Ctrl+S/O, drag-and-drop; format below); PNG export of any view at a chosen size ✅ (offscreen, D-48). | `file.rs`, `ui/file_menu.rs`, `export.rs` |

---

## 8. Multivariable-calculus learning tools (D-09)

**v1** (✅ M8; UI per D-41, defaults D-46):
- **Derivatives:** partial-derivative traces at a point (x- and y-slices with tangent lines + slopes), tangent plane,
  linear approximation, gradient vector, directional derivative with draggable direction.
- **Optimisation:** contour/level-curve map (2D view and projected under the surface), gradient field over contours,
  critical-point finder with Hessian classification (max/min/saddle), Lagrange multipliers (constraint + level-set
  tangency visualised).

**Later:**
- **Integration:** ✅ double/triple integrals over typed regions (D-80); Riemann boxes declined (D-80).
- **Vector calculus:** ✅ vector fields, flow lines, div/curl (D-83…D-85); ✅ line integrals with Green/Stokes check (D-86); next surface (flux) integrals, textbook line-integral notation (D-86), TNB frame, curvature.

---

## 9. Testing strategy (T-1)

Principle: **every feature gets tests in the same change**; tests cite requirement IDs (`// REQ: IN-5`).

| Layer | What | Tools |
|---|---|---|
| Lexer/parser | Table-driven valid inputs → expected AST; invalid → error kind + span; `parse(pretty(ast)) == ast`; LaTeX ⇄ natural equivalence. | `#[test]`, `proptest` |
| Evaluation | Known values; NaN domains; **interval soundness** (random p in box ⇒ f(p) ∈ F(box)); dual gradients vs finite differences. | `proptest` |
| Symbolic diff | d/dx evaluated vs central finite difference at random points; simplification sanity. | `proptest` |
| Classification | Input → PlotKind / diagnostic table. | |
| Meshing | Sphere watertight (every edge shared by 2 triangles), vertices `|F| < ε`, area ≈ 4πr² (±1%). Plane clipped to box. Paraboloid. Cylinder from `x²+y²=1`. `x²+y²+z²=−1` ⇒ empty + "no real solutions". `z = tan x` ⇒ no triangles spanning asymptotes. Error < tolerance after refinement. Budget respected. | |
| Queries | Sphere ∩ `x=0,y=0` ⇒ z=±1; slice sphere at z=0 ⇒ unit circle; shadow of helix ⇒ circle; contour stack; ray pick. | |
| Calculus tools | Tangent plane of paraboloid at known point; critical points of `x²−y²` ⇒ saddle at origin; Lagrange on known problem. | |
| Camera | project/unproject round trip; turntable keeps z up. | |
| UI end-to-end | Type expression → listed, no error, mesh produced; bad input → error; toolbar inserts template; docking layout save/restore; save/load JSON round trip; PNG export size (on a real or software GPU via kittest's wgpu renderer; skipped where wgpu finds no adapter). | `egui_kittest` |
| Rendering | Optional image snapshots of views. | `egui_kittest` snapshots |
| Web | wasm32 build in CI; optional `wasm-bindgen-test` for core crates. | |
| Performance | Benchmarks for parser, tape eval, reference meshes; regression alerts. | `criterion` |

Commands (created in M0): `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo fmt --check`,
`trunk build --release`.

---

## 10. Build, deployment & performance

### 10.1 Native (DEP-1)
- `cargo build --release -p nablab` → one executable. Release profile: `lto = "fat"`, `codegen-units = 1`, `strip = true`.
- GitHub Actions release matrix: Linux x86_64 (+aarch64 optional), Windows x86_64 (MSVC, static CRT), macOS universal
  (x86_64 + aarch64 via `lipo`). Linux binary dynamically loads system X11/Wayland/Vulkan libs (standard).
- `.github/workflows/release.yml`: a `v*` tag builds all three and publishes a GitHub release with the archives;
  a manual run only builds them (workflow artifacts). Archives (D-47): `nablab-linux-x86_64.tar.gz` (built on Ubuntu
  22.04 for an older glibc), `nablab-windows-x86_64.zip`, `nablab-macos-universal.tar.gz` (unsigned: macOS asks to
  confirm on first open), each holding the executable, `LICENSE`, `README.md`, `THIRD_PARTY_NOTICES.html`, `OFL.txt`.

### 10.2 Web (DEP-2)
- `trunk build --release` → static `dist/`; wasm profile `opt-level = "s"` + `wasm-opt`.
- Deployed to **GitHub Pages** by Actions at milestones: push a tag (`git tag m1 && git push origin m1`) or run the workflow manually (D-25). wgpu uses WebGPU, falling back to WebGL2.

### 10.3 Performance budgets (proposed — owner may adjust)
| Metric | Target |
|---|---|
| Idle CPU | ~0% (no repaint without input/animation) |
| Typical memory (5 surfaces) | < 150 MB native |
| First coarse mesh after keystroke | < 50 ms |
| Fully refined typical surface | < 500 ms native, < 2 s web |
| Frame time while orbiting | < 8 ms on integrated GPU |
| wasm download (gzipped) | < 6 MB |

Measured 2026-12-04 (owner's machine, native release, `cargo run --release -p nablab --example timing`, default
ranges): typical explicit/implicit/polar/parametric surfaces 2–25 ms; `z = tan(xy/10)` 84 ms (cell budget reached);
`z = ∫_0^x sin(ty/5) dt` 156 ms (64-node quadrature per evaluation); stress case `sin(x) y = cos(zy)` 577 ms (over
budget; 400k-cell cap reached, shown simplified) — candidates if needed: parallel octree, lower cap on the web.
wasm 2.4 MB gzipped; 3.2 MB after M10 (the 18 example thumbnails are ~0.5 MB of already-compressed PNG, plus the
guide and pulldown-cmark), within the 6 MB budget.

### 10.4 Licences of dependencies
- egui/eframe/wgpu and most of the Rust ecosystem are MIT/Apache-2.0: compatible with any project licence, but every
  distributed binary/website must include their copyright + licence notices.
- Project is source-available, not open source, for now (D-21, PolyForm Strict): **no GPL/AGPL/LGPL dependencies** (would force the app open). MPL-2.0 deps
  only if unmodified. Permissive (MIT/Apache/BSD/Zlib) preferred.
- Bundled font (D-33): `crates/nablab/assets/fonts/NablabMath-Regular.ttf` is a subset of **STIX Two Math 2.13**
  (SIL OFL-1.1). A subset is a "Modified Version", so it is renamed "Nablab Math" and ships with `OFL.txt`; the
  M10 notices dialog must list it. Regenerate with `tools/subset-math-font.sh` (add code points there when new
  symbols/icons are needed — egui 0.38's default fonts have no emoji/icon glyphs, so UI icons ⌂ ⚙ ⚠ ↺ live in it).
- M11 turned on eframe's `persistence` feature (adds `ron`, MIT/Apache) to remember preferences (D-62).
- M10 added `pulldown-cmark` (MIT; Markdown for the guide, `html` feature only for the website page) and, for tests
  only, egui_kittest's `wgpu`/`eframe` features and `pollster` (MIT/Apache).
- M9 added `serde`/`serde_json` (MIT/Apache), `rfd` (MIT; Linux uses the XDG desktop portal, no GTK) and `png`
  (MIT/Apache); M7 added `egui_dock` (MIT).
- Notices are generated in CI with `cargo-about` (`about.toml` = accepted licences and targets, `about.hbs` = HTML
  template): shipped in every release archive as `THIRD_PARTY_NOTICES.html`, and on the website as `notices.html`
  (+ `OFL.txt`) since the next Pages deploy. Installing `cargo-about` locally was blocked by this environment's
  permission rules on 2026-12-04, so the template is only checked by CI; the in-app About window links to the generated
  file instead of embedding it, so local builds don't need `cargo-about`.
- `cargo-deny` (in CI since M0) rejects licences outside the allowlist in `deny.toml`. M10 adds `cargo-about`
  (generates a third-party notices file shown in an in-app "About → Licences" dialog and shipped with releases).

---

## 11. Roadmap / milestones

| M | Scope | Exit criteria |
|---|---|---|
| M0 ✅ | git init + public GitHub repo, PolyForm Strict LICENSE + CONTRIBUTING note, workspace skeleton (3 crates), CI (test/clippy/fmt/wasm + licence check), Pages deploy, eframe+wgpu window native & web, CLAUDE.md | Empty app runs on desktop & in browser via Pages; CI green |
| M1 ✅ | Expression engine: natural lexer, LaTeX-subset lexer, Pratt parser, AST, errors, LaTeX emitter, tape, f64/Interval/Dual eval, classification | ≥100-case parser table; LaTeX round trip; property tests |
| M2 ✅ | 3D viewport: wgpu render-to-texture, turntable camera, axes/grid/labels, bounding box, axis-limit inputs, expression list UI with plain-text editor + rendered preview | Orbit/pan/zoom works; kittest camera & UI tests |
| M3 ✅ | Explicit surfaces: adaptive quadtree, discontinuity handling, colours, lighting, job system (threads + time-slicing) | `z=x²−y²`, `z=tan x`, hemisphere render correctly |
| M4 ✅ | Implicit surfaces (per D-06), impossible-plot diagnostics, extrusion, cylindrical/spherical | Sphere/torus/cylinder/`sin(x)y=cos(zy)`; §9 meshing tests |
| M5 ✅ | Parametric curves & surfaces, points, restrictions `{}` | Helix, torus, ρ-sphere, `r = f(θ)` surfaces, points; bounds editing |
| M6 ✅ | Inspection: picking, typed points, line intersections, inspector panel | Sphere pick exact; sphere ∩ `x=0, y=0` → z = ±1; points on/off |
| M7 ✅ | Slice + projection modes (shadow / contour stack), 2D view, free docking layout | Sphere ∩ `z=0` → circle, shadows, contour stacks, 2D view; docked views, presets, layout saved/restored with the graph |
| M8 ✅ | Calculus operators (symbolic d/dx, ∂, ∇; numeric ∫, Σ, Π) + toolbar; learning tools: Derivatives + Optimisation (§8) | Derivatives agree with dual numbers for every function; templates parse and match typed forms; `z = x² + 2y²` at (1, 2, 9): tangent plane `z = 9 + 2(x − 1) + 8(y − 2)`, D_u f along +x = 2; critical points classified max/min/saddle (many-point and critical-curve cases); Lagrange: `x² + y²` on `x + y = 1` and `xy` on `x² + y² = 2` |
| M9 ◐ | Save/load JSON, PNG export, theme, polish | ✅ save→open round trip, bad files refused with reasons, theme, PNG; polish ongoing |
| M10 ◐ | Release packaging, performance tuning, docs | Binaries + website published · ✅ release workflow (dry run 2026-12-04: Linux/Windows/macOS-universal archives built, 5.8–10 MB) + notices in CI and at `notices.html` on the site (m8), About window linking them; ✅ first `v*` tag v0.1.0 released 2026-12-12 (D-49, D-54, D-68); ✅ PNG at a chosen size (D-48); ✅ docs: guide + examples (D-52); ✅ deployed at m10 (2026-12-04) |
| M11 ✅ | Sliders & user functions (D-55…D-60); accessibility pass (D-56) | Parameters with animated sliders, user functions, add-slider buttons; keyboard control of views and menus, text size, high contrast, colour-blind-safe colours; guide + examples updated |
| Later | ✅ inequality regions (D-75), integrals over regions (D-80), vector fields (D-83), line integrals (D-86), surface integrals (D-89), released in v0.2.0 (D-93); textbook notation, curve tools; WYSIWYG editor (D-01); ✅ share links, STL/OBJ/glTF (D-102); Web Workers (D-07); full mobile layout (D-18); optional GPU ray-marched "exact" render mode (Appendix B) | |

---

## 12. Decision log

Never silently change a decided item; if it must change, ask the owner and record the new entry with date.

### Decided (2026-12-03, by owner)
| ID | Topic | Decision | Notes |
|---|---|---|---|
| D-01 | Expression editor | **Plain text + rendered preview now; WYSIWYG later.** | Display tree/typesetter built to be reused by WYSIWYG. |
| D-02 | Renderer | **wgpu** | WebGPU + WebGL2 fallback on web. |
| D-03 | Coordinates | **Desmos 3D style**: `r` cylindrical radius, `ρ` spherical radius, `θ` azimuth from +x, `φ` polar from +z. z up, right-handed. | |
| D-04 | Multi-view | **Free docking** (tabs/splits) + preset layouts. | Crate choice (egui_dock vs egui_tiles) made at M7, compare then. |
| D-05 | Missing variable | **Extruded surface** in 3D, curve in 2D views. | |
| D-07 | Web threading | **Time-sliced now, Web Workers later** if web perf falls short. | |
| D-08 | Calculus symbolic level | **Symbolic derivatives, numeric integrals/sums/products.** | |
| D-09 | Learning tools v1 | **Derivatives + Optimisation**; Integration & Vector calculus later. | |
| D-10 | Projection meaning | **Both, as a toggleable setting**: Shadow projection or Contour stack (plus plain slicing always). | |
| D-11 | Inequalities/regions | **Yes, later milestone.** | v1 shows "not supported yet". |
| D-12 | Sliders & user functions | **Not yet** (later). | v1 shows "not supported yet". |
| D-13 | Workspace split | 3 crates as §4.1 (proposed default, not objected to). | |
| D-14 | Repo/CI/hosting | **git + GitHub + Actions + GitHub Pages.** | Repo name/visibility asked at M0. |
| D-15 | Save/export | **v1: JSON save/load + PNG export.** Share links, STL/OBJ later. | |
| D-16 | Theme | Follow system + light/dark toggle (proposed default, not objected to). | |
| D-17 | LaTeX | **LaTeX subset in + out, own math renderer.** | No macros/environments. |
| D-18 | Touch/mobile | **Desktop only for v1; full mobile layout later.** | Keep input handling abstracted so touch can be added. |
| D-06 | Implicit meshing | **Own implementation, staged**: interval octree + surface nets + Newton snap (M4); QEF/manifold DC upgrade later if needed. | Research: Appendix B. GPU ray marching = possible future "exact mode". |
| D-19 | Slice syntax | **Typed** `slice <plane>` row. | |
| D-20 | Points/lines/planes | **Ordinary rows in the expression list** (for now). | |
| D-21 | Licence | **Public GitHub repo under PolyForm Strict 1.0.0** (noncommercial use only; no modification, no redistribution). Revisit (loosen) when ready to publish. `CONTRIBUTING.md`: not accepting contributions yet. | Options analysed with owner: MIT/Apache, MPL-2.0, GPL-3.0/AGPL-3.0, PolyForm Noncommercial, PolyForm Shield (lean: Shield or Noncommercial + trademark policy for the name; contributor terms if accepting code). |
| D-24 | Name | **Nablab** (∇ nabla + lab). Repo `nablab`; crates `nablab-math`, `nablab-mesh`, `nablab` (app). | Quick web search found no conflict; do a USPTO/app-store trademark check before publishing. Alternatives researched: Gradiform, Quadriform, Gradica. |
| D-23 | Web hosting | **GitHub Pages** (free, repo is public). | |
| D-25 | Dev workflow | **Iterate by compiling/testing locally on the owner's machine; deploy Pages only at larger milestones** (tag push `mN`/`vX.Y.Z` or manual `workflow_dispatch`). CI still runs on push to main. | Owner request 2026-12-03: Pages/CI round-trips are slow. |
| D-26 | Syntax details (M1) | **Confirmed by owner 2026-12-03:** `1/2x` = 1/(2x); `x^2y` = x²·y; parameters default to t, u, v ∈ [0, 1]; a function without parentheses takes the following implicit product (`sin 2x` = sin(2x), `sin x cos y` = sin x · cos y). | See §5 lexical rules. |
| D-28 | Zoom | ~~Scroll/pinch~~ (now Alt+scroll, D-69) **changes the axis ranges** (box stays the same size on screen; finer meshing when zoomed in; axis-limit fields update live). ~~Ctrl+scroll moves the camera~~ → Alt+scroll, see D-50. | Owner 2026-12-03 |
| D-29 | Axis scaling | **Box is always drawn as a cube** (axes scaled independently) **+ "lock aspect ratio" toggle** for true proportions. | |
| D-30 | Axes style | **Light bounding box with tick labels on its edges + x/y/z axis lines through the origin** (each toggleable). | |
| D-31 | Expression preview | **Rows show typeset math unless being edited**; click to edit plain text, with a small live preview under the field. | |
| D-32 | Default view | **Axis ranges −10..10 on all axes; perspective projection** (orthographic toggle). | |
| D-33 | Math font | **Bundle a subset of a free OFL math font** (STIX Two Math or Noto Sans Math) for ∫ ∑ ∂ ∇ √ θ φ …; ~100–300 KB budget. | |
| D-34 | Surface style default | **Mesh lines over a flat, unlit, slightly translucent fill in the expression's colour; lit shading is a toggle** (global + per expression). | Owner chose this over the shaded default. |
| D-22 | Project folder | Stay in `~/Sync/…` for now (owner accepted). | Revisit if sync of `target/` becomes a problem. |
| D-37 | Docking crate (2026-12-04) | **egui_dock** (MIT): IDE-style tabs/splits, tabs can be dragged out into floating windows. | Considered egui_tiles (grid containers, Rerun); owner chose egui_dock. |
| D-39 | PNG export (2026-12-04) | **Screenshot of the view now, offscreen render at a chosen size later** (M10). | Offscreen = re-render the view at 1×/2×/4× or W×H incl. labels. Second part done as D-48. |
| D-41 | Learning tools UI (2026-12-04) | **From the picked point and the row menu**: the pinned-point card toggles tangent plane, x/y traces with tangent lines + slopes, gradient arrow, directional derivative (draggable direction), with formulas and numbers; the row menu offers contours below the surface, gradient field, critical points (max/min/saddle via Hessian) and constrained extrema (pick the constraint row). | Alternatives were typed tool rows or a Learn panel. |
| D-43 | Trailing restrictions (2026-12-04) | **A `{…}` at the very end of a statement restricts the whole statement** and is displayed after it (Desmos-style): `z = x y / 10 {x > 0}`. | |
| D-48 | PNG at a chosen size (2026-12-04) | **Any width × height**: the view is drawn again offscreen at that size and shape, with its labels (completes D-39). | Alternatives were a 1×/2×/4× multiplier or the GPU scene without text. |
| D-49 | First public release (2026-12-04) | **Publish v0.1.0 (first `v*` tag) once M10 is done.** | Alternatives: publish now, or after revisiting the licence (D-21). |
| D-50 | Zoom modifiers (2026-12-04) | (Superseded in 3D views by D-69.) **Ctrl/⌘+scroll and pinch zoom the axis ranges everywhere (like plain scroll); Alt/⌥+scroll moves the camera.** Supersedes D-28's "Ctrl+scroll moves the camera" so a trackpad pinch on the web (sent by browsers as Ctrl+wheel) zooms the ranges. | Alternatives: web-only remap, or keep as is. |
| D-52 | User documentation (2026-12-04) | **An examples gallery like Desmos's + a detailed, beginner-friendly user guide, both reachable from inside the app.** The guide's text lives in an easy-to-edit document (Markdown in the repo), not in code, and the app shows the copy it was built with, so it is always current. The README is expanded to point to both and to say what to know before launching. | Owner's own answer to "in-app Help window / website guide page / both / README only". Details: D-53. |
| D-54 | v0.1.0 timing (2026-12-04) | **Hold the v0.1.0 tag until the owner has reviewed the live site and the agent defaults** (D-40, D-42, D-44, D-46, D-47, D-51, D-53). Refines D-49. | Alternatives: tag now, or revisit the licence (D-21) first. Work continues on `main` meanwhile; the tag can point at the reviewed commit. |
| D-55 | Next feature (2026-12-04) | **Sliders & user functions** (IN-9) come next, after M10. Replaces D-12's "not yet". | Alternatives: integration & vector tools, share links + STL/OBJ, inequality regions (D-11). Details to be decided before implementing. |
| D-56 | Accessibility (2026-12-04) | **Full accessibility pass, without spoken descriptions**: every control reachable and usable by keyboard (Tab order, arrow keys rotate/pan the 3D view, +/− zoom), screen-reader names on all widgets (AccessKit), a high-contrast theme, adjustable text size and colour-blind-safe palettes. | Answers the §13 question. Alternatives: basic keyboard nav only; not a priority yet; full pass with spoken descriptions of surfaces/points. |
| D-57 | Undefined letters (2026-12-04) | **A row using an undefined letter shows an "add slider" button under its message, and pressing Enter on that row creates sliders for all its undefined letters.** | Owner's own answer to "offer a button / create automatically / error only". |
| D-58 | Slider rows (2026-12-04) | **Slider under the row with editable min/max (default −10..10) and step, plus a ▶ button that animates the value back and forth with a speed setting.** | Alternatives: no play button; fixed-range slider only. |
| D-59 | User functions (2026-12-04) | **Define and plot**: `f(x, y) = …` can be used in other rows (`z = f(x, y) + 1`, `f(1, 2)`) and is drawn as z = f(x, y) when its inputs are x and y (hidden with the dot like any row); functions of other inputs only define. | Like Desmos 3D. Alternative: define only. |
| D-60 | Live re-meshing (2026-12-04) | **Full detail while a slider moves** (rows may update less often than every frame); the owner will judge the performance. | Alternative: coarse while moving, refine when it stops. Revisit after trying it. |
| D-63 | Deploy M11 (2026-12-04) | **Tag `m11` now** (once CI is green) so sliders, functions and the accessibility pass are on the live site for the owner's review. | Alternative: wait for the owner's local review. |
| D-64 | Before the next feature (2026-12-04) | **Owner review first**: the agent lists every current feature for the owner to test and bug-hunt, and walks the owner through each agent default (§12 agent defaults) one by one. The next Later item is picked after that. | Owner's own answer to "which Later item next"; also answers "v0.1.0: walk me through the defaults". |
| D-65 | Hidden arrows (2026-12-12) | **Point-tool arrows (gradient, directional derivative) and the traces' tangent lines are drawn solid where visible and faded (≈35 %) where the surface hides them.** | Owner report: the gradient arrow was hidden under the surface. Alternatives: always on top; move the arrows to the box floor. ✅ Implemented: `SceneObject::x_ray` + a second line pass with depth test *greater* at `X_RAY_ALPHA`. |
| D-66 | Review of the agent defaults (2026-12-12) | **All kept** (D-27, D-35, D-36, D-38, D-40, D-42, D-44, D-45, D-46, D-47, D-51, D-53, D-61, D-62) **with four changes**: the box drawn slightly larger (D-35); a pinned point follows its surface in z (keeping x and y) when a slider changes it (D-36); points can be picked in 2D slice views (D-38); opening an example over a non-empty graph asks in a dialog instead of a line at the top of the gallery (D-53). | Owner's notes in the walkthrough (D-64). Details: D-67. |
| D-68 | v0.1.0 (2026-12-12) | **Release v0.1.0 now**: push `main`, tag `v0.1.0`; the release workflow publishes the Linux/Windows/macOS archives as a GitHub release and the Pages workflow deploys the site. | Owner's go after the review (D-54, D-64, D-66). |
| D-69 | 3D zoom (2026-12-18) | **Scroll, pinch and Ctrl/⌘+scroll zoom the 3D view itself** (the box grows or shrinks on screen; the axis ranges stay); **Alt/⌥+scroll zooms the ranges about the cursor** (swapped with D-50). Keyboard: + / − zoom the view, Alt+ + / − the ranges. Zoom goes toward the **centre of the view**; panning still slides the graph through the box, so pan to a spot and zoom in on it and the pan is kept. Zooming in is allowed **into the box** (well past the box filling the screen). 2D views are unchanged. Supersedes D-28's and D-50's scroll behaviour. | Owner: "zooming is very unintuitive". Alternatives: camera zoom only (ranges by typing), a setting to choose; zoom toward the cursor; stop when the box fills the screen. Details: D-70. |
| D-71 | Intersections (2026-12-18) | **Nablab finds intersections automatically**: every pair of visible surfaces is drawn with the curve where they meet, and points are marked where a space curve meets a surface or another curve. **Hovering an intersection curve shows its (x, y, z), and a click pins a point on it** like on a surface. | Owner's answers. Alternatives: surfaces only; a row-menu action that adds an `intersect 1, 2` row, or a row-menu toggle; extras in 2D slice views and a "meets in N curves" label. Details: D-72. |
| D-73 | Next feature (2026-12-18) | **Inequality regions** (IN-10, D-11) come next. Details to be decided before implementing. | Alternatives: integration & vector tools, share links + STL/OBJ, smoother web (Web Workers) + mobile. |
| D-74 | Releases (2026-12-18) | **No release or site deploy for each feature: keep pushing to `main` on GitHub, and tag only at a larger milestone** (owner's go). The zoom (D-69) and intersections (D-71) wait for it. | Owner's own answer to "release v0.1.1 now / website only / not yet". Refines D-25. |
| D-75 | Inequality regions (2026-12-18) | **Shell + caps**: a region is drawn as its boundary surface(s) plus flat caps where the box cuts it, all translucent in the row's colour (a block of see-through material). **Forms:** single inequalities (`z ≤ f(x, y)`, `F(x, y, z) < 0`, `x² + y² ≤ 1`, cylindrical/spherical like `ρ ≤ 2`), chains between two surfaces (`0 ≤ z ≤ 4 − x² − y²`, `1 ≤ ρ ≤ 2`), and both cut further by restrictions in braces. **2D slice views:** the cross-section is a filled area with its outline. | Alternatives: a fog-like ray-marched volume, or the boundary only with hatching; outline only in 2D. Details: D-76. |
| D-77 | Feedback on intersections and rows (2026-12-18) | Owner asked: **regions show intersection curves**; the **pinned point gets a new colour/shape and is drawn on top** of intersection curves; **clicking the empty part of a row's line edits it**; **text is trimmed** when editing ends; the **slice offset slider runs over round numbers** (−10 to 10, not −9.269 to 10.731). | Details chosen by the agent: D-77 notes. |
| D-78 | Next feature (2026-12-18) | **Integration & vector tools** come next, in stages. Details and stage order to be decided before implementing. | Alternatives: share links + STL/OBJ, smoother web (Web Workers) + mobile. |
| D-79 | Integration & vector stages (2026-12-18) | **First stage: double & triple integrals** (details to be decided). For the vector-field stage: a field is typed **`F(x,y,z) = (P, Q, R)`** (named, usable later in div/curl/integrals), and **flow lines come with the arrows** in that stage. | Alternatives for the first stage: vector fields, curve tools (TNB, curvature, arc length). Field input: a `field (…)` keyword, or both. Flow lines: a later stage, or not at all. |
| D-80 | Integrals: look (2026-12-18) | A double integral ∬_D f dA is drawn as **D shaded on the floor plus the solid between z = 0 and z = f over D** (parts with f < 0 in a second colour), so the value reads as a signed volume. **No Riemann sums.** Polar/cylindrical/spherical pieces: owner chose curved wedges, moot without Riemann sums. **Entering (owner, 2026-12-18): a ∫ Integrate button + a plain row** `integrate f over <region>` (button in the + menu and on a region row's ⋯ menu; the row can also be typed), shown typeset as ∬_D f dA = value / ∭_E f dV = value, dA or dV chosen automatically. **Region (owner, 2026-12-18): the row holds its own copy** of the region's inequalities after `over` (typed, or filled in by the ∫ button on a region row); it doesn't follow later edits of that row. | Region on the floor only; Riemann boxes with n slider (and sample point choice). |
| D-81 | Integrals: details (2026-12-18) | Chosen by the agent, implemented, owner to review: see the D-81 notes (syntax with comma-separated pieces, ∬/∭ rule, value display and warnings, box clipping, colours, ∬ Integrate button next to +, numerics). | — |
| D-82 | Next stage (2026-12-18) | **Vector fields** (with flow lines, typed `F(x,y,z) = (P, Q, R)`, D-79) come next; line integrals after them. Details to be decided before implementing. | Alternatives: line integrals first (scalar ∫ f ds needs no field), curve tools. |
| D-83 | Vector fields (2026-12-18) | Arrows: **3D grid with a density slider by default, plus a toggle for arrows only on a plane**. Strength: **length ∝ |F| scaled so the longest fits its cell, coloured cool→warm by |F| with a legend**. Flow lines: **started by clicking** (forwards and backwards). **div F and curl F at a point** (curl drawn as an arrow), and `div(F)`, `curl(F)` usable in rows. Further details to be decided. | Arrows only on a plane; equal-length or true-length arrows; automatic flow-line sets and animated particles (not now); div/curl later. |
| D-84 | Vector fields: interaction (2026-12-18) | Flow lines **start from the pinned point**: its card gets a 'Flow line from here' button (no new click rules). The plane-only arrows go **on the slice planes** (toggle 'only on slices'; the slice's 2D view shows the in-plane part). **F, div F and curl F appear on the pinned-point card** when a field row exists, with a toggle to draw F and curl F as arrows there. | Shift+click or a flow-line mode; the field's own plane; a draggable probe. |
| D-85 | Vector fields: details (2026-12-18) | Chosen by the agent, implemented, owner to review: see the D-85 notes (arrow sizing and colour key, heads, flow-line rules, point arrows, slice views, card wording, where a field can be pinned). | — |
| D-86 | Line integrals (2026-12-19) | Typed **`integrate … along <curve>`** (∫ F·dr when the function is a vector field, ∫ f ds when it's a plain function); the row keeps its own copy of the curve, and a curve row's menu fills it in. Textbook notation (`int_C F · dr` with C picked from a list) **later**. Curves: **parametric curves** (with a t range), **straight segments** `from P to Q`, and **chains** `from P to Q to R …`. Picture: the curve drawn thick and **coloured by how much each bit adds** (warm positive, cool negative), F's arrows along it for ∫ F·dr, arrowheads for the curve's direction. Closed curves show **∮**, plus a **Green's/Stokes' check** for closed plane curves: the matching double integral of curl F over the flat region the curve encloses, shown next to the value. | Separate keywords (`work F along …`); textbook notation now; curtain picture for ∫ f ds; curve only; ∮ only or nothing extra. |
| D-87 | Line integrals: details (2026-12-19) | Chosen by the agent, implemented, owner to review: see the D-87 notes (row layout ∮_C … = value, C: …; colours and key; arrows; when a curve counts as closed and flat; how the theorem check is computed and worded). | — |
| D-88 | Next stage (2026-12-19) | **Surface (flux) integrals** next: ∬ F·n dS and ∬ f dS, with Stokes' check for non-flat closed curves and the divergence theorem for closed surfaces. Details to be decided before implementing. | Textbook line-integral notation; curve tools (TNB, curvature); release v0.2.0. |
| D-89 | Surface integrals (2026-12-19) | Typed **`integrate … across <surface>`**: ∬ F·n dS (flux) for a vector field, ∬ f dS for a function; a surface row's menu fills it in. Surfaces: **parametric** `(x(u,v), y(u,v), z(u,v)), a <= u <= b, c <= v <= d`; **graphs over a region** `z = f(x, y) over <inequalities in x, y>` (also `x = g(y, z)`, `y = h(x, z)`); **closed surfaces** as **`boundary of <region>`** (every face of the solid, outward normal). Normal: **natural only** — r_u × r_v for parametric surfaces, towards +z (+x, +y) for graphs, outward for boundaries; no flip control (swap u and v to reverse). Picture: the surface **coloured by how much each bit adds** (F·n or f; red positive, blue negative, grey zero) **with a few normal arrows** (and F's arrows for a flux). **No theorem checks for now**. | `on` / separate `flux … through`; closed implicit equations; flip control; graphs over the box; plain or arrow-only pictures; divergence/Stokes checks now. |
| D-90 | Surface integrals: details (2026-12-19) | Chosen by the agent, implemented, owner to review: see the D-90 notes (row layout, how faces are split and computed, picture, menus, what can't be integrated yet). | — |
| D-91 | Owner feedback (2026-12-19) | (1) A click **anywhere in a row** that no control takes opens its editor — right of the math or value, on or beside the status line — not only the empty space on the math line (D-77). (2) The surface integral picture is **more finely drawn**: each piece's grid fitted to where the surface actually is, finer, with more colour steps. Details chosen by the agent: see the D-91 notes. | — |
| D-92 | Accuracy of single integrals (2026-12-19) | **Adaptive for shown values**: a definite integral with number limits whose value is shown (a row like `int_0^1 x^x dx`, or inside a value or slider definition) is computed by adaptive Gauss–Kronrod with bent ends (as line integrals), to ~10 digits with an error check and an evaluation cap. Integrals inside graphs (variable limits, or x/y/z in the integrand) keep the fixed 64-point rule (D-08), which runs on intervals and dual numbers. | A better fixed rule everywhere (16 panels + end map; graphs ~2× slower, no error check); both; fewer digits shown. |
| D-93 | v0.2.0 (2026-12-19) | **Release v0.2.0 next**, after a review pass (bugs in the changes since v0.1.0, the guide, the web build): bump the version, tag `v0.2.0`; the release workflow publishes the archives and the Pages workflow deploys the site. Covers the 3D zoom, intersections, regions, ∬/∭ integrals, vector fields, line and surface integrals. The larger milestone D-74 waited for. Review pass done: fmt, clippy (native + wasm), all tests and the web build clean; four bugs found and fixed before tagging — a shown integral that never settles could block the UI for ~0.75 s on every slider change (now capped and cached, D-92), the surface menu on a definition row `f(x, y) = …` made a broken row (now copies `z = …`), graph integrals over exactly the box's limits said they were cut off, and a dead integral thread left 'computing…' forever. | Alternatives: theorem checks, curve tools or vector arithmetic first. |
| D-94 | Mobile support (2026-12-19) | **Phones: split screen** — graph on top, expression list below, with a draggable divider (side by side when the phone is sideways). **Own on-screen math keypad** instead of the phone keyboard (numbers, x y z, operators, ^, √, ( ), functions, π, θ, ≤ …, an ABC page for letters; a button switches to the phone keyboard). **Map-style gestures** in the 3D view: one finger rotates, two fingers pinch to zoom the view (as scroll, D-69) and drag to pan, tap pins a point, double-tap resets the view, long-press shows the coordinates without pinning. **Phones + tablets**: narrow screens get the phone layout; wide screens (tablets, desktop) keep the desktop layout but get the gestures, and the keypad when there's no physical keyboard; chosen by screen width. Supersedes D-18's 'desktop only'. | Layout: bottom sheet over a full-screen graph, or Graph/Expressions tabs. Input: phone keyboard + symbol bar. Gestures: tool modes. Devices: phones only, or touch layout everywhere. |
| D-95 | Mobile details chosen by the agent (2026-12-19; owner to review) | Phone = shorter screen side < 600 pt; the graph starts with 55% of an upright phone's height (15–85% by the divider); sideways the expressions take 45% of the width and the keypad sits under them (32 pt keys) so the graph keeps its full height; upright the keypad spans the bottom (40 pt keys). Keypad pages: **123** (x y z π 7 8 9 ÷ / ( ) ^ √ 4 5 6 × / < > ≤ ≥ 1 2 3 − / , = t θ 0 . x² +), **f(x)** (sin cos tan ln log exp / asin acos atan |x| ∛ e / r φ ρ u v {:} / d/dx ∂/∂y ∇ ∫ Σ integrate / over along across from to), **abc** (QWERTY + space); bottom row: the other two pages, ◀ ▶, ⇦ (backspace; ⌫ isn't in the fonts), ↵, **kbd** (system keyboard). The toolbar row is hidden while the keypad is up (f(x) has its buttons). The keypad appears only after the finger lifts (the layout doesn't move under a touch). Touch-and-hold = egui's long press (0.8 s). On phones, slice views open as tabs beside the graph. A *Math keypad* toggle appears above the expressions on touch screens. | Change any of these on request. |
| D-96 | v0.2.1 (2026-12-19) | **Release the phone support as v0.2.1**, a patch-level release, not v0.3.0, so the owner can test it on a phone: bump the version, tag `v0.2.1`; the release workflow builds the downloads and the Pages workflow deploys the site. | Owner's go ("don't make it a new top level release, make it a sub level release"). |
| D-97 | Keypad rework (2026-12-19) | **Owner's feedback on v0.2.1, to fix:** the phone keyboard kept coming up (tapping the row, switching pages, backspace); `kbd` had no way back; hold < for ≤ and > for ≥; research other math keyboards for a less confusing layout; vibrate on key presses; number keys in a different colour; keys as large as possible; the most used keys on the main page, holds only for less used ones. **Done:** the hidden browser text field is marked `inputmode="none"` while the keypad is in use (keeps the phone keyboard down even when the field has focus; replaces clearing egui's IME output); the keypad only comes up for a row whose edit began, or whose field was tapped, by touch, and ignores the touch that brought it up; layout after Desmos and GeoGebra: number block in the middle, x y z π ( ) ^ √ < > , x² t θ sin cos on the left, a fixed control column on the right (abc/f(x), ← →, backspace, Enter); numbers lighter, controls darker, Enter accent blue; four rows of keys 44–60 pt tall (6.6% of the screen height; 32–44 pt sideways); hold variants with a corner hint, slide to pick; backspace and arrows repeat when held; a **Math keypad** bar over the phone keyboard; `navigator.vibrate` (10 ms) on Android, Safari's switch-checkbox haptic on iPhones, setting **Vibrate on key presses** (on by default); the page fits itself above the phone keyboard (`interactive-widget`, `visualViewport`). | Owner's requests. Agent's choices (owner to review): which keys go where and which are holds (see `keypad.rs` `layout`), hold time 0.35 s, repeat after 0.45 s every 0.07 s, colours, key sizes, 10 ms vibration, the bar's wording. A web page can't read the phone keyboard's own vibration setting, so Nablab has its own. |
| D-98 | v0.2.2 (2026-12-19) | **Release the keypad rework as v0.2.2** (patch level, like D-96) so the owner can test it on a phone: bump the version, tag `v0.2.2`; the release workflow builds the downloads and the Pages workflow deploys the site. | Owner's go ("Tag it"). |
| D-99 | Second phone test (2026-12-20) | **Owner's report on v0.2.2 (Android, Chrome):** the phone keyboard still opened, and with it the layout switched to the sideways one (the keyboard made the window wider than tall). **Fixed:** phones and tablets (`pointer: coarse`) start in touch mode, so the hidden text field is `inputmode="none"` from the first frame (the row the app opens in edit mode no longer brings the keypad up by itself); to close an open keyboard the focus moves to the canvas and eframe gives it back to the field next frame (blurring and refocusing in one go left Chrome's keyboard open); the layout uses the tallest height seen at the current width, so the keyboard doesn't change it. | Owner's report; fixes chosen by the agent. |
| D-100 | v0.2.3 (2026-12-20) | **Release the D-99 fixes as v0.2.3** (patch level, like D-96 and D-98) so the owner can test them on a phone: bump the version, tag `v0.2.3`; the release workflow builds the downloads and the Pages workflow deploys the site. | Owner's go ("Tag it"). |
| D-101 | Phone keyboard still opened; hide key; phone check (2026-12-20) | Owner: v0.2.3 still opens the phone keyboard, asked how to test it properly and for a button to hide the keyboard. **Cause:** a tap's `pointerdown` comes before its `touchstart`, and eframe runs a frame for the `pointerdown`: with no touch event in it yet, `Touch::observe` took it for a mouse press whenever the last touch was over 1 s ago, left touch mode, and let the hidden field get the focus with `inputmode="text"` inside the tap, so Android opened its keyboard (on almost every tap). **Fix:** a capture-phase listener records the browser's `pointerType`, and `observe` trusts it over the guess on the web; index.html marks the field `inputmode="none"` on its first focus on touch screens (eframe focuses it before the app starts). **Hide key (owner's choice):** a small key in the bottom-left corner of every keypad page with a ⌄ (an upside-down ^); it ends the edit like tapping elsewhere, which hides the keypad; the bar over the phone keyboard gets the same ⌄ (agent default). **Testing (owner's choice: real-phone check over USB):** `tools/phone-check.mjs` serves the web build to the phone (`adb reverse`), drives Chrome through its DevTools port, taps with `adb shell input tap`, and after every step asks Android whether its keyboard is up (`dumpsys input_method`) and checks the page's focus log; `--chromium` runs the same walk in headless Chromium (focus log only). With `?test` in the address the app publishes where its controls are in `window.nablabTest`. The walk fails on the old touch guess and passes with the fix. **Second bug, found by the first run on the owner's Pixel 9a:** a quick tap (finger lifted before the next frame, as `adb` and real fingers do) on a key that doesn't type (abc, 123, f(x)) ended the edit: eframe runs the `pointerup` frame at once, so it holds the tap's second press (from `touchstart`) and its release, and the app's check whether a press landed on the row's field used `Context::read_response`, which runs egui's click-elsewhere check right there, before the keypad's press is exempted from it. The list now remembers where the field was drawn (`ListState::field_rect`). egui_kittest can't produce that frame (its frames came out the same, but egui didn't end the edit), so the regression check is the phone check: Chromium with instant taps (now its default) and the phone both fail without the fix. The check also compares the typed text, and on a failure prints the app's last frames (`window.nablabTrace` with `?test`). **Third bug, seen by the owner during the phone check: the phone keyboard flashed on and off for about a second.** With the phone keyboard up the page is shorter, and the row being edited could end up out of sight in the list; egui reports no text cursor (`PlatformOutput::ime`) for a field out of sight, so eframe took the focus off its hidden field, the keyboard closed, the page grew, the row came into sight, the keyboard opened, and so on. The list now reports the edited field whenever it has the focus and egui didn't, and scrolls it into sight (to the middle, and from the list rather than from inside the row's own sideways scroll area, either of which made the list bounce); the list's scroll area is also no longer taller than its panel (egui's 64-point minimum ran past a short panel's bottom edge). The phone check now also fails if the page height changes more than once in a step (a flash). **Also:** the keypad, held back on the frame a finger lifts, now asks for the next frame (it could stay hidden until the next touch); dragging the graph/list divider was slow (25 ms a frame on the Pixel, against 8 ms when rotating the graph) because the graph's offscreen images were remade at every new size, so they now only grow, in steps of 256 pixels, and draw into the part they need (agent default). The phone check runs in Firefox too (`--firefox`, through geckodriver). | A tab above the keypad; tab + swipe down; a key in the right-hand column. Testing: the Chromium check in CI; a `?debug` overlay. |
| D-102 | Next feature: share links + 3D model export (2026-12-20) | **Share links + STL/OBJ (UI-10, D-15) come next.** Link: **the whole graph** (everything a saved file holds: rows, colours, sliders, view box, camera) **compressed into the part after `#`** of the website's address; nothing is uploaded. Getting it: **a Share button** (File menu, and a share icon on phones): the phone's share sheet on a phone, 'Link copied' on a computer; the desktop app makes a link to the website too. Export: **'Export 3D model…'**: every visible surface, cut to the box as shown, **meshed again at a chosen resolution** (as shown / fine / very fine), 1 unit = 1 mm with a scale setting; curves and arrows left out. Formats: **all three: STL (binary), OBJ (+ .mtl colours) and glTF (.glb)**. | Next instead: vector arithmetic, theorem checks, curve tools. Link: readable rows only; both. Getting it: the address bar kept up to date; both. Export: exactly as drawn; per row. Formats: STL + OBJ; STL + .glb. |
| D-103 | 3D model export: printing (2026-12-20) | Two settings in the export dialog, **off by default: 'Give sheets a thickness'** (0.5–5 mm) **and 'Close cut surfaces'** (fill the holes where the box cuts a surface, so a cut sphere becomes a solid); off gives exactly the surfaces. Size: **both ways**: 'fit the longest side to … mm' (100 mm) or '1 unit = … mm' (agent default: fit is the default). OBJ on the website: **two downloads** (model.obj, then model.mtl); the desktop app saves both side by side. **Agent defaults (for owner review):** detail *Fine* by default (as shown / twice / four times as fine: one or two more halvings, tolerance ÷4 / ÷16); closing a graph `z = f(x, y)` gives the solid under it down to the box's floor (`x = …`, `y = …` alike); an implicit surface closes on the side holding fewer of the box's corners (a sphere's inside, a hyperboloid's waist); regions close as themselves; parametric surfaces can't be closed (thickness only); closed surfaces (a sphere inside the box) are not thickened; the model stands on z = 0, centred; the 'fit' size keeps the box's drawn proportions (a cube unless 'equal axes'), '1 unit = … mm' (10 mm by default) the true ones; STL in millimetres with z up, OBJ in millimetres and glTF in metres (its unit), both y up (their convention); opening a share link takes it out of the address, so reloading keeps your changes; the share icon on touch screens is painted (three joined dots). | Surfaces only; thickness only. Size: one way only. OBJ on web: a .zip; no colours on the web. |
| D-104 | v0.2.4 (2026-12-20) | **Release D-101 (phone keyboard fix, hide key, smooth divider) and D-102/D-103 (share links, 3D model export) as v0.2.4** (patch level, like D-96, D-98, D-100): bump the version, tag `v0.2.4`; the release workflow builds the downloads and the Pages workflow deploys the site. | Owner's go ("Tag it"). |

### Agent defaults (reviewed)
All of the agent's defaults below were reviewed with the owner on 2026-12-12 (D-66) and kept, with the changes listed
in D-66; D-67 records the details the agent chose for those changes (owner to review, change on request).

**D-76 — Details of D-75 (regions) chosen by the agent (implemented; owner to review, change on request)**
- Look: shell and caps at half the row's opacity (`REGION_OPACITY` 0.5 × 0.8 = 0.4) and **lit by default** — flat
  shading made a ball read as a disc; a row set to *Flat* stays flat. A strict inequality (`<`, `>`) draws its
  boundary without mesh lines (its edge isn't part of the region); caps never have mesh lines.
- Restrictions: an inequality in braces at the end (`{x ≥ 0}`) becomes one more bound, so the cut is closed by a
  flat face; other restrictions (`{x² = 1}`) stay plain restrictions.
- Picking: the boundary surfaces are pickable (refined onto the exact surface; explicit boundaries show ∂z/∂x,
  ∂z/∂y); the caps on the box faces are not. Intersections (D-71) include regions since D-77.
- 2D slices: the cross-section filled at 35 % of the row colour plus each boundary's slice where the other bounds
  hold; in 3D the slice draws only those curves.
- Caps: 32 × 32 base cells, 4 halvings at the region's edge (1/512 of a face); whole cells where interval
  arithmetic (and the corners, for restrictions) prove the region holds.
- Messages: `0 ≤ z = 1` → "A region uses only <, ≤, >, ≥ … not ="; `slice z < 1` and lines with `<` → "Only an
  equation (=) works here"; a region empty in the box → "region · empty in view".

**D-91 — Details of the owner's feedback chosen by the agent (implemented; owner to review, change on request)**
- Rows: a click area behind each row (the row's rectangle from the last frame, the list's full width), added
  before the row's contents so the swatch, ×, sliders, range fields and buttons keep their clicks; the row's plain
  text (value, status line, notes) is no longer selectable, so clicks on it reach the click area too. The
  "Edit expression" area right of the math (D-77) stays for keyboard and screen-reader users.
- Surface picture: see the D-90 picture bullet (96 × 96 fitted grid, 24 colours). Rebuilding takes about 5 ms
  for a parametric sphere and 30–40 ms for a solid's boundary (6 pieces, ~80 000 triangles) in a release build,
  only when the row, a slider it uses or the box changes. Faint seams can show where a face's parts meet (each
  part is clipped on its own grid).

**D-90 — Details of D-89 (surface integrals) chosen by the agent (implemented; owner to review, change on request)**
- Typing: `integrate f across <surface>`; `across`, `boundary` and `of` are keywords. A parametric surface is a
  tuple in two parameters (alphabetical order is u-then-v: the normal is r_first × r_second) with up to two
  comma ranges (each 0..1 when left out); a graph is `x|y|z = g over <inequalities in the other two>`; a closed
  surface is `boundary of <inequalities>` (the same chains as a region row). A vector integrand gives the flux,
  anything else ∬ f dS.
- Row: typeset `∬_S F · n dS` (or `f dS`; `∯_S` for `boundary of`), `= value` (7 significant digits), then
  `S: …` as typed. The line under it: "flux integral" or "surface integral (by area)", "closed, outward",
  "computing…", or "the surface reaches the edge of the box: this is the part inside". ∯ added to the math font.
- Value: the surface is split into pieces, each a map from a rectangle of a parameter plane, and each piece's
  integral (F·N or f·|N| per unit of plane area) is a background double integral by the D-80 engine, cut to the
  box and, for a face, to where the solid's other inequalities hold; the row adds them up. A face that is a graph
  or a polar (cylindrical/spherical) surface is one piece. An implicit face is solved as linear or quadratic in each
  of z, x, y it can be (two sheets for a quadratic, where the discriminant ≥ 0); each sheet keeps only the part
  where its axis has the largest normal component, so dS/dA ≤ √3 and no infinitely steep edge (without that
  split the ball's flux came out 0.3 % low). Ties go to z, then x, then y. Faces that are neither (x⁴ + y⁴ + z⁴ ≤ 1)
  give a message on the row. Levels proved ≤ 0 by interval arithmetic are dropped; a piece proved empty is
  skipped.
- Picture (finer since D-91): each piece drawn on 96 × 96 cells over the part of its rectangle the surface covers
  (found on a 64 × 64 pass, one cell of margin), corners evaluated once and shared, cells crossing a cut clipped
  with linear interpolation, each triangle coloured by its corners' mean; 24
  colours on the line integrals' blue–grey–red ramp by F·n (unit normal) or f, symmetric about 0 up to the largest
  value inside the box; lit, 80 % opaque so normals pointing inside a closed surface stay visible; no mesh lines;
  key "F·n" / "f" with the other keys. 16 normal arrows (row colour, 0.14 box units) and for a flux 16 arrows of
  F (light grey, longest 0.2 box units), at points spread over the whole surface (farthest-point sampling in box
  space).
- Menus: tuple surface rows get *∬ Integrate across this surface* (`integrate 1 across <surface>, a <= u <= b, c
  <= v <= d` from the row's ranges); graph rows without restrictions the same with `over` the view box's ranges of
  the other two axes (edit them for a smaller region); region rows *∯ Integrate across its boundary*. Surface
  integrals take no part in slices, intersections or picking.

**D-87 — Details of D-86 (line integrals) chosen by the agent (implemented; owner to review, change on request)**
- Typing: `integrate f along <curve>`. The curve is a tuple in one parameter (t, u or v) with an optional
  `, a <= t <= b` (also `b >= t >= a`; numbers or sliders at the ends; default 0 ≤ t ≤ 1 like curve rows), or
  `from P to Q [to R …]` with numeric points. Two components mean a curve (or field) in the xy-plane. `along`,
  `from` and `to` are keywords (so `to` is no longer t·o). A vector integrand (tuple, ∇f, curl(F), or the bare name
  of a field defined in another row) gives ∫ F·dr; anything else ∫ f ds.
- Row: typeset `∫_C F · dr` (or `∫_C f ds`, `∮_C` when closed), then `= value` (7 significant digits), then the curve
  as `C: (…), 0 ≤ t ≤ 2π` or `C: P → Q → R` — the curve comes last so the value stays in view when it is long
  (putting the curve under the sign made rows too wide). The line under it says "line integral of a field (work)"
  or "line integral (by arc length)", "closed", and the theorem check.
- Value: adaptive Gauss–Kronrod per piece (relative accuracy 1e-10, ≤ 200 000 evaluations), r′(t) symbolic (central
  differences if a derivative can't be taken). Computed right away on the UI thread (no background job): it takes
  well under a millisecond for ordinary curves.
- Closed: start and end within 1e-9 of the coordinates' size. Flat: all of 256 sample points per piece within 1e-7 of the
  curve's size from the best plane (Newell's normal; a curve enclosing no net area falls back to the plane of its
  spread). The check is the double integral of curl F · n̂ over the enclosed region counted with the curve's winding
  number (so figure-eights work), computed as ∮ P dτ with P(s, t) = ∫₀ˢ curl F · n̂ dσ (8-point Gauss–Legendre
  panels inside, adaptive outside) — a genuinely separate computation, so agreement is a real check. Shown as
  "Green's theorem: ∬ (∂Q/∂x − ∂P/∂y) dA = …" in a plane z = c, else "Stokes' theorem: ∬ curl F · n dS over the
  flat region inside = …"; a closed curve that isn't flat says Stokes' check needs a surface (comes with surface
  integrals); closed ∫ f ds just says "closed".
- Picture: the curve 4 pt wide (clipped to the box), 9 colours on a blue (negative) – grey (zero) – red (positive)
  ramp, symmetric about 0 up to the largest |F·T| (or |f|) inside the box; key "F·T" / "f" under any field keys.
  Six direction cones and, for ∫ F·dr, 16 arrows of F along the curve in the row colour (longest 0.22 box units),
  spread evenly by sample (inside the box).
- Curve rows typed as a tuple get "∫ Integrate along this curve" in their menu: `integrate 1 along <curve>, a <=
  t <= b` using the row's t range (0 and 1 when empty), with the 1 selected. Line integrals take no part in
  slices, intersections or picking.

**D-85 — Details of D-83/D-84 (vector fields) chosen by the agent (implemented; owner to review, change on request)**
- Typing: `F(x, y, z) = (P, Q, R)` — a function of x, y and/or z whose value is a vector — is a field (two
  components: R = 0). Bare `∇f` and `curl(F)` rows are fields too (a bare `(P, Q, R)` in x, y, z still isn't: it
  would clash with parametric tuples). `div(F)` / `curl(F)` (also `∇·F`, `∇×F`, `\nabla\cdot`, `\nabla\times`)
  work in any row; a field's name inside them stands for its components. The row says "vector field".
- Arrows: a grid of density³ cell centres (default 8, slider 3–16 "Arrows per side"), laid out in box space so
  arrows match the picture when axes have different scales. Each arrow is centred on its grid point. Length ∝ the
  drawn |F|, scaled so the 95th-percentile arrow fills 85 % of a cell; longer arrows are cut to that length (so one
  singularity doesn't shrink the rest). Lit cone heads (≤ 22 % of a cell, ≤ 35 % of the arrow), 1.6 pt shafts.
- Colour: 8 buckets on a blue → teal → yellow → red ramp by |F| from the smallest to the 95th-percentile value; a
  key in the 3D view's bottom-right corner shows "|F|" with both ends ("+" when some arrows are stronger). The row
  colour is used for flow lines only, so the row menu shows the field settings instead of opacity/mesh lines/
  shading.
- Only on slices: an N × N grid over each visible slice plane's footprint in the box (full 3D arrows on the
  plane); with no slice row the row says how to add one. Slice 2D views always draw every visible field's in-plane
  part (N × N over the footprint, same colours), whether or not "only on slices" is on.
- Flow lines: RK4 along F at unit speed in box space (step 0.01 box units), both ways from the seed, stopping at
  the box wall (ending on it), a zero of F (stalled or turning back), after 4000 steps, or when the line closes up
  (a loop is drawn once). Drawn in the row colour (2.2 pt) with small cone heads every 45 steps. At most 24 per
  field (the oldest goes); seeds are saved with the graph. "Clear flow lines (n)" in the row menu.
- Card: per visible field, "F (expression n)" with F, div F and curl F at the point, and a "Flow line from here"
  button; one checkbox "Show the arrows at this point" draws F (at the grid's scale, colour by |F|, at most 0.6
  box units) and curl F (purple, fixed 0.3 box units: direction only, the size is on the card), labelled.
- Points can only be pinned on surfaces/curves/slice curves (as before): to explore a field alone, add a surface
  such as `z = 0`. Fields take no part in intersections, picking or slicing curves.

**D-81 — Details of D-80 (integrals) chosen by the agent (implemented; owner to review, change on request)**
- Typing: `integrate f over <region>`; the region is one or more comma-separated inequality chains
  (`0 <= x <= 1, 0 <= y <= x`), with brace cuts as for regions. `integrate` and `over` are keywords.
- ∬ or ∭: a double integral when neither the function nor the region uses z (as written, also ρ or φ), over a
  region D of the xy-plane; otherwise triple. Polar, cylindrical and spherical forms are made Cartesian.
- Row: typeset as ∬ (or ∭) with the region under the sign, the function, dA (dV), then "= value" to 7 significant
  digits (faded while a newer value is computed; "…" before the first). The line under it says "double integral"
  / "triple integral", "computing…", or "the region reaches the edge of the box: this is the part inside";
  a function undefined somewhere in the region is a ⚠ warning. Values smaller than 1e-12 of ∫|f| show as 0.
- The value is for the part of the region inside the box (the box clips it, like the drawing).
- Drawing: a triple integral draws its region like a region row; a double integral the solid between z = 0 and
  z = f over D: where f ≥ 0 in the row colour, where f ≤ 0 in the opposite hue, both see-through like regions.
  Clicking the solid's surface pins a point as usual. Slices and intersections leave integral rows out.
- Buttons: the header has no "+" menu, so **∬ Integrate** is a button next to "+"; a region's dot menu has **∬
  Integrate over this region**. Both add `integrate 1 over …` with the 1 selected, so typing replaces it.
- Numerics: iterated integration, innermost z (y for ∬). Interval ends found exactly (sign changes refined;
  interval arithmetic rules out zeros between samples, so thin pieces aren't missed); on outer axes, breakpoints
  where the cross-section changes shape (bisected), smoothstep-mapped Gauss–Kronrod 15 between them (square-root
  edges become smooth); gaps proven empty by interval arithmetic or halved down to 1/4096 of the axis. Relative
  accuracy 1e-7 asked (typically ~1e-9 reached); runs like meshing (a thread natively, time-sliced on the web).

**D-77 — Owner feedback on intersections and rows (2026-12-18; owner asked for each item, details by the agent; owner tried them and approved, 2026-12-18)**
- Regions take part in intersections: each boundary surface is intersected on its own and the result kept where
  the region's other inequalities hold (segments cut where they leave), so the curve runs along the solid's
  surface. Two equation-only surfaces with no plain mesh between them march the region's mesh and keep only
  points on the boundary. A typed line meeting a region is marked (the line row lists only surfaces).
- Pinned point: drawn over everything (also over intersection curves) as an amber dot (#ffb000, radius 6 pt) with
  a dark outline (2 pt), in 3D and 2D views, instead of the dark GPU dot.
- Rows: the empty space right of a row's typeset math (up to ×) opens the editor too ("Edit expression" for
  screen readers); leading and trailing spaces are removed when editing ends.
- Slice offset slider: its ends are the box's extent along the normal rounded to the nearest multiple of a nice
  step (about a quarter of the extent), so a panned box (z from −9.27 to 10.73) still gives −10 to 10; typed
  values beyond the ends still work.

**D-72 — Details of D-71 (intersections) chosen by the agent (implemented; owner to review, change on request)**
- Look: curves 3 pt wide and points 9 pt across, near-white on the dark theme and near-black on the light one (so
  they stand out from every row colour and from the darker slice curves), faded where a surface hides them (as
  D-65).
- On by default, with an **Intersections** switch in the graph settings (saved in the graph file).
- Which rows take part: every visible surface (explicit, implicit, parametric), region (D-77), parametric curve and typed line.
  A typed line meeting a surface is not marked again: its row already lists and marks those points (UI-4). Slice
  planes aren't included (the slices are their intersections).
- Hover and pin: within 8 points of a curve or dot, where no surface is in front of it, the hover readout shows the
  point (with a ring) instead of the surface under the mouse; a click pins it on one of the two rows' surfaces,
  so the card and the learning tools work as usual, and the card's title names both rows ("Expressions 1 and 2";
  the interface font has no ∩). When either row changes (a slider), the point moves to the nearest point of the
  new intersection, or is unpinned when they no longer meet. Points where two curves cross show their
  coordinates on hover but can't be pinned (there is no surface for the card).
- Accuracy: when one surface has a parametrisation (explicit or parametric) and the other an equation, the curve
  is computed from the formulas (like slices, 512 cells across); two equations in x, y, z use the first surface's
  mesh and move each point onto both surfaces; two parametric surfaces cut each other's meshes and then move the
  end points onto both. Results are recomputed only when a row, the ranges or (for the mesh cases) a mesh changes.

**D-70 — Details of D-69 (3D zoom) chosen by the agent (implemented; owner to review, change on request)**
- Range: from the box 6× smaller than fitting the view to 200× larger (`MIN_DISTANCE` 0.005, `MAX_DISTANCE` 6).
- How "into the box" works in perspective: the camera moves in until the box roughly fills the view (`NEAREST_EYE`
  0.4, the old Alt+scroll limit, still outside the box); zooming further magnifies the picture about the view centre
  instead of moving the camera into the box. On screen this looks the same, but the near part of the graph is
  never cut off and the perspective stops getting stronger. Orthographic views just scale.
- Speed: the same wheel/pinch speed as before (e× per 600 points scrolled); + / − zoom by 0.8×.
- The mesh keeps its detail when the view is zoomed (it depends on the ranges), so very close views look faceted;
  the guide suggests Alt+scroll to see fine detail sharply. Tick labels on box edges that are off screen aren't
  shown.
- Double-click and Home reset the zoom with the camera; ⌂ also resets the ranges.

**D-67 — Details of the D-66 changes chosen by the agent (implemented; owner to review, change on request)**
- Larger box: the camera fits the box's bounding sphere with 5 % room for labels instead of 12 % (`FIT_MARGIN`
  1.12 → 1.05: the box is ≈ 7 % larger). More clips the corner tick labels when looking along a diagonal.
- Pinned point and sliders: `z = f(x, y)` (and `x = …`, `y = …`) keeps the two inputs and follows the surface along
  its own axis; an equation in x, y, z keeps x and y and moves to the nearest solution in z within the box; a
  parametric surface keeps (u, v). If there is no surface there any more, the point is unpinned (editing the row's
  text still unpins it too).
- 2D views: hovering within 10 points of a slice curve shows that point's (x, y, z) next to the pointer with a ring
  on the curve; a click there pins it (refined onto the exact surface, staying in the plane), a click elsewhere
  unpins. The card shows in that 2D view (top-left, as in 3D) and the learning tools it switches on draw in the 3D
  views; the pinned point is marked with a dark dot in every 2D view whose plane contains it. Crossing points of
  curves can't be pinned (they aren't surfaces).
- Examples: "Replace the current graph?" is a dialog over the app (dimmed backdrop) with the example's name,
  *Replace* (focused, so Enter replaces) and *Cancel* (or Esc); a click beside the dialog doesn't cancel it (so a
  double-click on a card leaves the question up). An empty graph is still replaced without asking.

**D-35 — M2 defaults chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- xy grid drawn on z = 0 (or the box floor if 0 is out of range), on by default; grid lines at the tick spacing.
- Row colour palette: red, blue, green, purple, orange, teal (cycled by row id).
- Row keys: Enter = new row below, ↑/↓ = move between rows, Backspace in an empty row = delete it, Esc = stop editing;
  clicking empty space under the list starts a new row; "+" button; "×" deletes (one empty row always remains).
- Swatch: click = show/hide, right-click = colour picker. Under each row: error (red) or what it draws / its value.
- Piecewise displayed as stacked cases with "if …" / "otherwise"; `d/dx` shown as ∂ when the body has several variables.
- Tick labels: x/y on the lowest box edges on screen, z on the leftmost vertical edge; axis names at the + ends.
- Camera: 30° vertical FOV, default view azimuth 30°, elevation 22°; double-click resets the camera; "⌂" resets ranges
  and camera; gizmo (bottom-left) click = look along that axis.
- (M3) Surface fill opacity 0.8 by default; mesh lines a darker shade of the row colour (×0.55, alpha 0.75), about 16
  per axis at nice spacings; mesh lines on by default. Lighting off globally by default (settings: "Lit shading");
  each row's Shading is Default / Flat / Lit. Lit = two-sided light from over the viewer's shoulder,
  brightness 0.45 + 0.55·|n·l|. Row swatch right-click menu: colour, opacity slider, mesh lines, shading.
- (M3) Row status line shows "meshing…", "no real values in view", or "outside the visible range" when relevant.
- (M4) Implicit surfaces get mesh lines of constant x, y and z (explicit ones: constant independent variables only).
- (M5) Curves 2.5 pt wide in the row colour (the "Mesh lines" toggle doesn't hide them); points are 9 pt round dots;
  the row's kind line shows a point's coordinates. Parameter bounds appear under tuple rows as `[0] ≤ t ≤ [1]`
  (empty = default, shown as the hint); invalid bounds show a ⚠ note and the row keeps its last drawing.
- (M5) Translucent surfaces: all back faces are drawn before all front faces (stable look for closed surfaces).
- (M4) Status notes for implicit rows: "no solutions in view", "no surface to draw (solutions are only points or
  curves)", "very detailed: shown simplified" (also explicit, when the cell budget is reached); "⚠ never true for
  real x, y, z: nothing to plot" in the error colour.

**D-36 — M6 inspection UI defaults chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- Hover readout: a small "(x, y, z)" box next to the cursor whenever a surface is under it.
- Click = pin one point (a new click replaces it; clicking empty space or Esc or × unpins). The "inspector panel" is a
  card in the 3D view's top-left corner (not a docked panel) titled "Expression N" with the row colour.
- Point and line results are shown in the row's status line, not in a separate panel; surfaces are referred to by
  their row number.
- Intersection markers: 8 pt dots in the line's colour; pinned marker: dark grey dot.

**D-38 — M7 slice UI defaults chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- Offset slider (range = where the plane crosses the box) and projection buttons *slice / shadow / contours* sit under
  the slice row; ↺ resets the offset. Default projection: *slice* only.
- In 3D: the plane is filled in the row colour at alpha 0.16 with an outline; slice curves are drawn in a darker shade
  of each surface's colour (also in 2D), crossing points as dots.
- 2D view: drag = pan, scroll = zoom about the cursor, double-click = fit the plane's footprint in the box (outlined);
  shadow fill at 12 % of the row colour; contour stack ≈ 10 levels at a nice step, alpha 0.85 → 0.25 with distance.

**D-40 — M9 file/theme defaults chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- "File" menu button at the right of the "Nablab vX" header: Open… (Ctrl+O), Save (Ctrl+S), Save as… (Ctrl+Shift+S).
  No "New graph" yet (there is no undo, so it would be easy to lose work). Dropping a `.json` file on the window opens it.
- Native: Save writes to the file last opened/saved without asking; Save as… always asks. Web: Save and Save as…
  both download `graph.json` (or the name of the file last opened).
- Opening replaces the graph immediately (no "unsaved changes?" prompt yet). Result shown under the header:
  "Opened x.json" / "Saved x.json", errors in red with ⚠; × dismisses.
- The file stores the camera of the 3D view (azimuth/elevation in degrees, distance, orthographic) but not panel
  sizes or window positions (layout joins it with D-37). File format:
  `{"format": "nablab", "version": 1, "expressions": [{"text", "color": "#rrggbb", "visible", "opacity", "mesh_lines",
  "shading", "bounds"?, "slice_offset"?, "projection"?, "tools"?}], "view": {"x": [lo, hi], "y", "z", "lock_aspect"}, "camera":
  {…}, "display": {"box", "labels", "axes", "grid", "lit"}}`. Unknown fields are ignored, missing ones default.
- Theme: "Theme: System / Light / Dark" in Graph settings; default System; the choice is not remembered between
  launches yet (it's a personal setting, not saved in graph files).
- "Copy as LaTeX" / "Copy as text" (IN-7) are buttons at the bottom of the row's right-click menu (shown when the row
  parses; hover shows what will be copied; the menu closes after copying).

**D-44 — M7 docking defaults chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- With a single view there is no tab bar (the app looks as before). The first slice row splits the area: 3D on the
  left (58 %), slice views as tabs on the right; further slices join that pane as tabs.
- Tab titles: "3D", "3D (2)", …, "Slice N: z = 1". The main 3D view can't be closed; closing a slice tab hides its row
  (showing the row brings the tab back); hiding/deleting the row closes the tab.
- "View" menu next to "File": *New 3D view* (copies the active view's camera) and *Arrange views*: Side by side,
  Stacked, Grid (2×2), All in tabs. Tabs can also be dragged anywhere or out into floating windows (egui_dock).
- Each 3D view has its own camera and ⌂/⚙ buttons; the settings window acts on the 3D view last used. A pinned point's
  card shows in the view where it was picked; markers show in all views.
- Saved layout (graph file, only when there's more than the main view): `"layout": {"root": {"split": "right" |
  "below", "fraction": 0.58, "first": {…}, "second": {"tabs": [{"view3d": 0}, {"slice": 2}], "active": 0}},
  "windows": [...], "cameras": [...]}` — slices by row position, extra 3D views by camera index.

**D-47 — Release packaging defaults chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- Archive names/contents as in §10.1; release title "Nablab vX.Y.Z" with GitHub's generated notes; no code signing or
  installers (macOS Gatekeeper / Windows SmartScreen will warn on first launch). Website notices at `notices.html`.
- File menu → *About Nablab…* opens a small window: version, one-line description, Website / Source links, copyright
  + licence line, the font credit and a "Third-party notices and licences" link (the `THIRD_PARTY_NOTICES.html` next
  to the executable if present, else the website's `notices.html`; on the web the site's own).

**D-46 — Learning-tool defaults chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- Point card (under the numbers): checkboxes *Tangent plane* (every surface; implicit/parametric use the normal), and
  for explicit surfaces *Traces*, *Gradient*, *Directional derivative*; result lines in small text under them. The
  direction starts at 30° from +a (the first input axis), set with a 0–360° slider or by dragging the orange arrow's
  tip (circle handle) in the 3D view. Tools stay on when another point is pinned; they're not saved in the file.
- Sizes: tangent-plane patch and traces span ±18 % of the box around the point; the gradient arrow is drawn in the
  input plane at the point's height, purple; the directional arrow orange with the section curve and its tangent line.
- Row menu (right-click the swatch, explicit surfaces only) → "Learning tools": *Level curves below* (~10 levels at
  a nice step, drawn on the box floor in the row colour, darker), *Gradient field* (14 × 14 arrows on the floor,
  scaled to the largest), *Critical points* (dots + "max"/"min"/"saddle" labels: red/blue/green), *Constrained
  extrema* (combo of rows that are curves in the same two inputs, e.g. `x^2 + y^2 = 4`; the constraint is lifted onto
  the surface and the extrema labelled). The row's status line adds "level curves every 2 · 1 critical point: 1 min".
  The menu stays open while toggling (closes on a click outside). Row tools are saved with the row
  (`"tools": {"contours": true, "constraint": 1}`, constraint by row position).
- Native builds draw egui's colour-picker 📋 icon with a small built-in glyph (no bundled font has it; browsers draw
  their own).

**D-45 — PNG export defaults chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- File → "Export view as PNG…" (Ctrl+Shift+E) exports the 3D view used last; any view's tab has "Export as PNG…" in
  its right-click menu. Native: save dialog; web: downloads `nablab-3d.png` / `nablab-slice-N.png`.
- (The interim screenshot export it described was replaced by D-48/D-51.)

**D-51 — PNG-at-a-chosen-size defaults chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- Exporting opens a small "Export PNG" dialog: Width / Height in pixels, starting at twice the view's size in points;
  presets *As on screen*, *2× view*, *1920 × 1080*, *3840 × 2160*; Export / Cancel.
- Layout: the tighter side of the image shows exactly what that side of the view shows, the other side gets more (or
  less) room; text and lines scale with it (the dialog says by how much, e.g. "200% of the view's pixel size").
- Limits: 8192 px a side and 16.8 megapixels (4096²; 4K UHD fits), so the 4× MSAA scene stays within GPU memory.
- Contents: as on screen with the current theme: scene, box/ticks/axis names, gizmo, labels (critical points etc.)
  and the pinned point's card; no ⌂/⚙ buttons, hover readout or direction handle. The views themselves don't change.
- Failures (no GPU, too large, GPU didn't answer in 15 s) are reported under the header.

**D-62 — Accessibility details chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- Keys for a focused view: one arrow press turns like a 20-point drag (≈9°); Shift+arrow pans 40 points; + / −
  zoom the ranges by 0.8× / 1.25× about the centre; Alt + / − move the camera; X / Y / Z look from the + side of
  that axis (Shift: the − side; Ctrl/Cmd combinations are left alone); Home resets the camera. 2D view: arrows move
  a tenth of the view, + / − zoom, Home fits. A view takes focus when clicked or tabbed to and shows a 2-point
  outline in the selection colour.
- The row menu opens with Shift+F10 or the Menu key on a focused colour dot, anchored to the dot (right-click menus
  are now anchored to the dot too).
- Settings live in the existing ⚙ window under "Appearance" (theme moved there): text size as A− / A+ steps (75, 90,
  100, 110, 125, 150, 175, 200 %; egui's zoom, so Ctrl + / − work too); "High contrast" checkbox; "Colours:
  Standard / Colour-blind safe".
- High contrast: text pure white/black, weak text 215/45 grey, window/panel backgrounds pure black/white, widget
  outlines in the text colour, 2-point selection strokes; in the views the box, grid, axes and labels are drawn
  stronger. Works with either theme.
- Colour-blind safe: Okabe–Ito (vermillion, blue, bluish green, reddish purple, orange, sky blue) for rows, axes
  x vermillion / y bluish green / z blue. A row whose colour is a palette colour switches with the setting (also
  rows of opened files); colours picked by hand stay.
- Preferences (text size, high contrast, colours) are saved with eframe's storage (`persistence` feature: a file in
  the system config folder natively, localStorage on the web); egui saves the theme choice the same way. Window
  size/position on the desktop is remembered as a side effect.
- Icons ▶ ⏸ ⋯ are drawn rather than font glyphs (they could later go into the bundled icon font subset instead).

**D-61 — Sliders & functions details chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- Names: a parameter or function name is any letter (or Greek letter, with an optional subscript `a_1`) except
  x, y, z, r, ρ, θ, φ, t, u, v; `e` and `π` are constants. `f(…)` right after such a letter is a call if `f` is a
  function, otherwise a product (`a(x + 1)`, and `a(x)^2` = a·x²).
- The slider row's text is the source of truth: moving the slider rewrites `a = 2.35` (rounded to 1/1000 of the
  range, or to the step's decimals); new sliders are `a = 1`, inserted right below the row that needs them.
- Slider layout: ▶/⏸, the lowest value field, the slider, the highest value field, and a ⋯ menu with step (empty =
  any value) and speed (0.25×–4×; 1× = one sweep in 4 s). Icons are drawn (the bundled fonts have no ▶ ⋯). A value
  outside the range widens it. Dragging the slider pauses the animation.
- Enter in a row with undefined letters adds their sliders and then a new empty row below them (as Enter normally
  does). Buttons: one per letter plus "all" when there are several.
- A parameter can't use x, y, z…; a parameter row whose value isn't a plain number (`b = 2a`) has no slider and
  shows `= value`; a function of other inputs shows "function g". Parameter rows keep their colour dot (it does
  nothing for them).
- Derivatives in a function body are worked out when it's defined; a row's worked-out derivative (D-42) writes
  functions out and keeps parameters as letters.

**D-53 — Docs details chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- Guide: one Markdown file, `docs/guide.md`, written for beginners (getting started, the screen, typing, each kind of
  graph, moving around, looks, inspecting, slices, calculus, learning tools, views, files, keys, troubleshooting,
  function reference). Built into the app (`include_str!`), so the app always shows its own version; the website's
  `guide.html` is generated from the same file at each Pages deploy; GitHub shows it as-is.
- In the app: a **Help** menu (Guide F1, Examples, About Nablab… — About moved here from File). The guide opens in a
  window with a contents sidebar; ` ```nablab ` code blocks show typeset expressions with an **Add to graph** button
  (fills the empty last row, then adds rows). Images aren't shown in the app (alt text instead), so the guide has none.
- Examples: 18 graphs in 6 categories (Surfaces; Equations in x, y and z; Cylindrical and spherical; Curves and
  parametric surfaces; Calculus; Slices and intersections) as ordinary graph files + `examples.json` (id, title,
  category, one-line description) + 352×264 light-theme thumbnails drawn by the PNG export (an `#[ignore]` test
  regenerates them). Gallery window: cards with thumbnail, title and description; opening one replaces the graph,
  asking first unless the graph is empty. Website `examples.html` links to `./?example=<id>`.
- README: links to the app, guide and examples at the top; "Before you start" (guide, examples, browser and desktop
  requirements, unsigned-app warnings, files); quick start; docs layout.

**D-42 — M8 operator defaults chosen by the agent (implemented; reviewed by the owner 2026-12-12, D-66)**
- Rows containing `d/dx`, `∂` or `∇` show the worked-out form typeset under the status line (`z = 2xy/5`; a bare
  expression gets `= …`). The result is simplified but not expanded or factored.
- `∇f` has components (∂/∂x, ∂/∂y), plus ∂/∂z when f uses z (or ρ, φ). Polar inputs are differentiated in Cartesian
  form for x/y (and z with ρ/φ); `d/dθ` needs a body in θ's own coordinates (else an error explains).
- Derivatives of floor/ceil/round/sign are 0; of `x!` "can't differentiate yet"; `min`/`max` give piecewise results.
- Toolbar under "Expressions": √ ∛ |x| d/dx ∂/∂y ∇ ∫ Σ Π {:}. Templates: `sqrt(x)`, `root(3, x)`, `abs(x)`,
  `d/dx (x^2)`, `d/dy (x y^2)`, `∇(x^2 + y^2)`, `int_0^1 t^2 dt`, `sum_{n=1}^{10} 1/n^2`, `prod_{n=1}^{5} n`,
  `{x > 0: x, -x}`; the sample is selected (typing replaces it) or a selection becomes the body. With no row being
  edited, the template goes into the empty last row (or a new one).

**D-27 — Remaining M1 syntax defaults (implemented; reviewed by the owner 2026-12-12, D-66)**
- `root(n, x)` argument order (index first) · no scientific notation, `e` always Euler's number · Σ/Π limit 10 000 terms.

---

## 13. Open questions
- (none)

---

## 14. Risks
| Risk | Mitigation |
|---|---|
| Project lives in a synced folder (`~/Sync/…`); Rust `target/` grows to several GB and would be synced | Owner accepted for now (D-22). If it becomes a problem: `CARGO_TARGET_DIR` outside the folder or sync-ignore `target/`. |
| WYSIWYG editor effort (later) | Text editor first; shared display tree. |
| Pathological functions (`sin(1/x)`) blow up refinement | Depth caps, triangle budgets, interval pruning, "too detailed" notice. |
| Singular points (cone apex, self-intersections) in implicit meshing | Newton fallback, depth cap, tests with known singular surfaces. |
| Interval overestimation ("dependency problem": `x−x` over [0,1] gives [−1,1]) | Only causes extra subdivision, never wrong answers; mitigate with tape simplification. |
| wasm size / WebGPU availability | WebGL2 fallback, size budget in CI, `opt-level="s"`, `wasm-opt`. |
| Math glyphs (∫ ∑ ∂ √ θ φ ρ ∇) missing from egui default fonts | Bundle a subsetted math font (e.g. STIX Two Math) — watch binary size. |
| egui/eframe API churn | Pin in Cargo.lock; upgrade deliberately. |

---

## 14b. Dev environment notes & gotchas
- Definitions (IN-9) are resolved before classification: `classify_with(stmt, env)` inlines functions, works out
  derivatives, then substitutes parameter values as numbers, so a `MeshKey` changes exactly when a row's meaning does
  (moving `a` re-meshes only rows that use it). `ExprRow` caches the parse by text and the classification by the
  `Arc<Env>` pointer; `Document::sync_env` (every frame, cheap) swaps the Arc only when the env actually changed.
- Debug builds: `[profile.dev.package.nablab-math]` / `nablab-mesh` use `opt-level = 2` (like third-party crates):
  unoptimised, meshing was ~10× slower and the debug app lagged while sliders animated.
- Row tools (`learn::Learn`) are cached by the resolved plot, not the row text (a slider changes `z = a x^2`'s meaning
  without changing its text).
- kittest: the bundled fonts lack ▶ ⏸ ⋯ (it panics on missing glyphs), so the slider's icons are painted.
- egui_dock's splitter widgets have no accessible name, which kittest's accessibility check rejects: UI tests with
  several docked views use `docked_harness()` (check off); single-view tests keep the check.
- Slice tabs follow the *rows* that are slices (not computed results), else a freshly loaded layout loses its slice
  tabs for a frame and they come back in the default place.
- Stack versions at M0: Rust 1.100 (edition 2024), eframe/egui/egui_kittest 0.38, trunk 0.22.2.
- egui 0.38 API: `eframe::App::ui(&mut self, ui, frame)`; panels are `egui::Panel::left(id).show(ui, …)` and
  `egui::CentralPanel::default().show(ui, …)`.
- Rust's wasm target emits bulk-memory/reference-types/etc.; trunk's bundled `wasm-opt` rejects them unless enabled,
  so `crates/nablab/index.html` passes `data-wasm-opt-params="--enable-…"`. Keep that list in sync if wasm-opt errors.
- Owner's machine: `~/.cargo/bin` is not on `PATH` (cargo comes from the system package), so `trunk` is at `~/.cargo/bin/trunk`.
- Web build size at M0: 5.3 MB wasm, 2.1 MB gzipped (budget 6 MB gzipped).
- Iterate locally (D-25): `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all`,
  `cargo run -p nablab`, `~/.cargo/bin/trunk serve` in `crates/nablab`. Don't wait on CI/Pages between small steps.
- **Testing gotchas (M2):** kittest panics on any glyph missing from the fonts (good: catches tofu) — add code points
  to the font subset script. Kittest's default frame step is 0.25 s, longer than egui's double-click window: use
  `with_step_dt(1/60)` for double-click tests. egui reports `lost_focus()` on two consecutive frames, so commit-on-blur
  logic must track focus itself (see `ui/settings.rs`). kittest's accessibility check requires every widget to have
  a name (TextEdits get one from `hint_text`).
- **Mesh/render gotchas (M3):** draw surfaces first (depth write), then lines without depth write but with a small
  depth bias — otherwise grid lines punch holes into translucent surfaces. Mesh lines must be clipped to the box
  separately (the fragment discard only clips at box faces, so near-vertical lines become bars).
- **Testing gotcha (M6):** kittest's missing-glyph panic also catches UI glyphs such as "●" — paint shapes instead of
  using symbol characters that aren't in the bundled fonts.
- **Rendering gotcha (M5):** depth-writing translucent triangles in mesh order made closed surfaces speckled (some
  back triangles blended, others hidden). Fixed by drawing back faces first, then front faces (two pipelines with
  opposite culling); meshes must keep a consistent winding.
- **Implicit meshing gotchas (M4):** surface-net vertices stop half a cell short of the grid edge — mesh a padded
  grid and let the shader clip. Refine breadth-first, or a budget cut leaves one corner fine and the rest coarse.
  The std `HashMap` (SipHash) was ~40 % of meshing time; `fxhash.rs` replaces it in the meshers.
- Web screenshots with typing: `playwright-core` + system `/usr/bin/chromium` (script kept outside the repo); typing
  works after clicking into the canvas.
- **Docs (D-52):** the guide is checked by tests: every ` ```nablab ` line must parse and classify without errors,
  and every `#anchor` link must match a heading. kittest panics on glyphs the fonts lack — the guide can't use
  arrows such as ↑ (write "Up arrow"). After changing examples, regenerate thumbnails:
  `cargo test -p nablab --test ui make_example_thumbnails -- --ignored` (needs a GPU).
- Mesh generations are global (a static counter in `jobs.rs`): fresh `MeshJobs` after opening a graph reuse row ids,
  and per-instance counters let the GPU cache show the previous graph's mesh.
- **PNG export (D-48):** the export draws its view in a fresh `egui::Context` (fonts installed, theme copied,
  animations off, 3 frames so Areas such as the point card are measured and shown) and renders it with a temporary
  `egui_wgpu::Renderer`; the `SceneRenderer` is moved into that renderer's callback resources for the export and moved
  back (view id `EXPORT_VIEW_ID`, whose target is dropped afterwards). `TexturesDelta`s must be applied then
  `clear()`ed or epaint panics in debug. WebGL finishes buffer maps lazily: the exporter polls the device every frame.
  To look at the GPU test's images: `NABLAB_TEST_OUT=<dir> cargo test --test ui export_png_on_the_gpu`.
- Headless check of the web build: serve `dist/` and run `chromium --headless=new --enable-unsafe-swiftshader --screenshot …`.

## 15. Conventions for contributors/agents
- Read this file first; update it (status, decisions, structure) in the same change as the code.
- Never implement an undecided option; ask the owner with options + pros/cons + ★ recommendation, record answer in §12.
- `nablab-math` and `nablab-mesh` must not depend on egui/eframe/wgpu.
- Tests accompany every feature and cite requirement IDs. CI must be green (`test`, `clippy -D warnings`, `fmt`, wasm build).
- No `unwrap()` on user-input paths — typed errors with spans.
- Prefer few, small dependencies; justify each new crate in the commit message and check its licence.

---

## 16. Glossary
- **Explicit surface:** one variable given as a function of the other two (`z = f(x,y)`).
- **Implicit surface:** zero set of `F(x,y,z)`; can be multi-valued (sphere).
- **Tape:** compiled flat list of operations for fast repeated evaluation.
- **Interval arithmetic:** evaluating over ranges to get guaranteed bounds of a function over a box.
- **Dual numbers:** values carrying derivatives (automatic differentiation).
- **Octree:** recursive subdivision of a box into 8 children, refined only where needed.
- **Surface nets / dual contouring:** methods placing one vertex per cell crossing the surface and connecting neighbours.
- **QEF:** quadratic error function — finds the point best fitting several tangent planes (keeps sharp edges).
- **Manifold / watertight:** every edge shared by exactly two triangles; no holes or fins.
- **Slice:** intersection of a surface with a plane. **Shadow projection:** orthogonal projection onto a plane.
  **Contour stack:** parallel slices projected onto one plane.

---

## Appendix A — Original requirements (verbatim, from owner)

I want to create a 3d graphing application using rust and egui.
The goal is to plot any 3d curve and be able to analyze it and learn multivariable calculus concepts.

# Requirements:
INPUTS
- enter any function using the keyboard and natural commands (^ to power, _ to subscript, sqrt to create a square root, trig (sin, cos, tan, asin, acos, cosh, sinh, acosh, asinh, etc)), any command not easily typed should have a button to add the function (summation, integral, derivative, etc) but should have intuitive commands if possible as well.
- functions will be of 1, 2 or 3 variables (x, y, z or r, theta, phi)
- functions can have variables in any order (not restricted to z = f(x,y), eg (x+y+z=1, sin(x)y = cos(zy), etc))
- functions need not be singular eg. (one z and y value can have multiple x values, spheres and circles are possible to plot)
- An input field for limits of each axis (eg 0 < x < 10, -500 < y < 500)

# INTERFACE
- An intuitive interface to pan, rotate and zoom in 3d space
- intuitive tools to interact with and inspect the 3d curve  (click on points to see value, type in (x,y,z) points, type in a x=1,y=1 line and see intersecting z values on the curve)
- similar functionality to desmos graphing calculator but 3d
- ability to slice/project a 3d curve onto a plane (any plane you can type in), see the resulting 2d curve on the plane
- able to see multiple views at once, a 3d view + a sliced view or any other combination
- The display should smoothly show the curves regardless of their steepness or shape and should refine the mesh if its not displaying smoothly

# TESTS
- Every feature should have rust test cases to validate its  entire functionality, eg (does a function plot, does an impossible to plot function not plot, etc)

# DEPLOYMENT
- this app should be deployable to a single executable for any operating system and also deployable to a website (webassembly)
minimal CPU and memory usage

# Communication & documentation
- Create an overview document to track features, decisions, open items, goals/ requirements, structure of code, etc. Everything you need to be familiar with the project and pick up development for handing off to different agents.
- Ask me any questions that you can think of to clarify requirements and determine how to implement features, I should have final say in all design decisions, recommend solutions (with pros and cons) but leave it up to me to decide

---

## Appendix B — Research: implicit-surface meshing (for D-06)

### B.1 The problem
For `F(x,y,z) = 0` (e.g. `x²+y²+z²−1 = 0`, `sin(x)y − cos(zy) = 0`) there is usually no formula giving z from x,y, and
there may be several z values (or none) per (x,y). All we can do is *evaluate* F: at points, over boxes (interval
arithmetic), and with gradients (dual numbers). The mesher must turn those evaluations into triangles that (1) find
every piece of the surface, (2) look smooth, (3) don't waste work on empty space, (4) can say "nothing here".

### B.2 How "interval octree + dual contouring" works (the recommendation)
1. **Interval test — "can the surface be in this box?"** Evaluate F over a whole box using interval arithmetic.
   Sphere example, box x∈[2,3], y∈[0,1], z∈[0,1]: x²∈[4,9], y²∈[0,1], z²∈[0,1] ⇒ F∈[3,10]. Zero is not in the range,
   so the surface is **guaranteed** absent → discard the box. Box [0,1]³ gives F∈[−1,2] ⇒ "maybe" → look closer.
   Intervals can over-estimate (extra "maybe"s → extra work) but never wrongly say "empty" — so no piece is missed.
   If the very first box (the whole domain) is "empty", we have *proved* the plot is impossible (`x²+y²+z² = −1`).
   Unbounded intervals (e.g. `tan` near π/2) flag asymptotes.
2. **Octree — only zoom in where needed.** Start with the domain box; split "maybe" boxes into 8 children, recursively.
   Empty space is thrown away in big chunks, so work grows with the surface's *area* (~N²) instead of the *volume*
   (~N³) a uniform grid pays. Refine deeper where the surface bends (normals from dual numbers disagree), where the
   camera is close, or where screen-space error is high.
3. **Find crossings.** In each smallest cell, evaluate F at the 8 corners. An edge whose ends have opposite signs is
   crossed by the surface.
4. **One vertex per cell ("dual").** Place a single vertex inside each crossed cell:
   - *Surface nets:* average of the edge-crossing points — simple, smooth, rounds off sharp creases.
   - *Dual contouring:* the point that best fits the tangent planes at the crossings (a QEF solve using ∇F) — keeps
     sharp edges/corners (e.g. `|x|+|y|+|z|=1` stays an octahedron).
   Then **Newton-snap** the vertex along ∇F until F ≈ 0 so it lies exactly on the true surface.
5. **Connect.** Every crossed edge is shared by 4 cells; their 4 vertices form a quad (2 triangles). Because vertices
   live *inside* cells, neighbouring cells of different sizes still connect cleanly — no cracks to patch, which is the
   big advantage over marching cubes on an adaptive tree.
6. **Shade.** Normals come from exact ∇F, so even a coarse mesh looks smooth.
7. **Manifold variant (MDC, Schaefer–Ju–Warren 2007)** adds a test so output is always manifold/watertight even when
   cells are merged, and allows several vertices per cell for thin features. Plain DC can occasionally produce
   non-manifold edges or self-intersections.

### B.3 Alternatives and how they compare
| Method | How it works | Quality | Robustness | CPU/memory | Effort | vs ★ |
|---|---|---|---|---|---|---|
| **Uniform marching cubes** | Fixed grid; 256-case lookup table puts triangles in each crossed cube | Dense meshes, rounds sharp features, ambiguous cases can leave holes | Misses features smaller than a cell; cannot prove emptiness | O(N³) evaluations — wasteful | Low | **Worse** (simple but heavy and lossy) |
| Marching tetrahedra | Cubes split into tetrahedra; no ambiguity | More, skinnier triangles | Same as MC | Worse than MC | Low | **Worse** |
| Adaptive MC on octree | MC on octree leaves | OK | Cracks between different-size cells need patching | Good | Medium-high | **Worse** (crack patching is fiddly) |
| **Surface nets** (on interval octree) | Dual vertex = average of crossings | Smooth; no sharp creases; can be non-manifold in rare cases | Good with interval pruning | Good | Medium | ★ stage 1 |
| **Dual contouring** | Dual vertex via QEF | Sharp features preserved | Can be non-manifold / self-intersect | Good | Medium-high | ★ stage 2 |
| **Manifold DC** | DC + manifold clustering test | Best mesh guarantees | Best | Good | High | ★ stage 2 (if needed) |
| Dual marching cubes (Schaefer–Warren 2004) | MC on the dual grid of an octree | Crack-free, adaptive, sharp features | Self-intersections when dual cells non-convex | Good | High | Similar quality, harder; no clear win |
| **GPU ray marching / ray casting** | No mesh: per pixel, march along the camera ray to the first root of F, in a shader generated from the expression (sphere tracing, or interval ray casting à la Knoll et al. / Keeter MPR 2020) | Pixel-perfect at any zoom | Sphere tracing assumes a distance bound arbitrary equations lack → can skip thin parts; interval casting is robust but heavy | Low CPU but **GPU work every frame** while orbiting (fans/battery); **f32 only** on web GPUs → precision artefacts far from origin | High (shader codegen per expression; numeric ∫/Σ in shaders is hard) | **Different trade-off:** better visuals, worse for picking/slicing reuse, mesh export, wireframes, budgets; good *optional* future "exact mode" |
| **`fidget` crate** (M. Keeter, MPL-2.0) | Ready-made Rust library: expression tape, interval pruning, JIT (interpreter on wasm), Manifold DC meshing | High | Author calls it experimental, meshing "less battle-tested" than his libfive | Very fast native (JIT) | Low to start | **Faster to start, worse long-term fit**: our own tape is needed anyway for picking, slicing, line intersections, 2D curves and symbolic d/dx, and must support Σ/∫/piecewise/factorial that may not map onto fidget's ops → two evaluators to keep consistent; less control over screen-space refinement & web time-slicing; MPL-2.0 file-level copyleft (fine for any project licence, modified fidget files stay MPL). Useful as a **reference/benchmark** in dev tests. |

### B.4 Recommendation
★ **Option A — own implementation, staged.** M4 ships interval-pruned octree + surface nets + Newton snap (robust,
smooth, provably finds/denies surfaces, moderate effort). Upgrade vertex placement to QEF dual contouring + manifold
test later if sharp-edged or thin surfaces look poor in testing. Keep GPU ray marching as a possible future
"exact render" toggle, and optionally benchmark against `fidget` in dev-only tests.

### B.5 Sources
- Fidget (Keeter): https://github.com/mkeeter/fidget · https://docs.rs/crate/fidget/latest · https://docs.rs/crate/fidget-mesh/0.4.1/source/README.md
- Keeter, *Massively Parallel Rendering of Complex Closed-Form Implicit Surfaces*, SIGGRAPH 2020: https://www.mattkeeter.com/research/mpr/keeter_mpr20.pdf
- Ju et al., *Dual Contouring of Hermite Data* (2002): https://people.engr.tamu.edu/schaefer/research/dualcontour.pdf
- Schaefer, Ju, Warren, *Manifold Dual Contouring* (TVCG 2007): https://people.engr.tamu.edu/schaefer/research/slides/manifoldDC.pdf
- Schaefer & Warren, *Dual Marching Cubes*: https://people.engr.tamu.edu/schaefer/research/dmc.pdf
- Knoll et al., interval ray tracing of implicits: https://www.sci.utah.edu/~knolla/cgrtia.pdf
- Ray-based math grapher example (Spirulae): https://harry7557558.github.io/spirulae
- Stanford CS164 notes comparing MC / DC / DMC: https://graphics.stanford.edu/courses/cs164-10-spring/Protected/10cs164-05-03.pdf
