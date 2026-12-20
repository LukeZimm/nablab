# Nablab guide

Nablab draws graphs in three dimensions and helps you explore multivariable calculus: surfaces, curves,
slices, derivatives, gradients, tangent planes, critical points and more. This guide starts from the very
beginning, so you don't need to have used a graphing calculator before.

> **Tip:** boxes like the one below hold expressions you can try. In the app, press **Add to graph** to add
> them to your graph. You can always undo by deleting the rows again (the **×** at the end of a row).

```nablab
z = x^2/10 - y^2/10
```

Want to see what Nablab can do first? Open **Help > Examples** for ready-made graphs (also on the
[examples page](examples.html)).

## Getting started

1. Click the empty row in the **Expressions** list on the left. It says *Type an expression*.
2. Type `z = x^2 + y^2` and watch the surface appear in the 3D view on the right.
3. Drag in the 3D view to turn it around. Scroll to zoom in and out.
4. Press **Enter** to start a new row and type another expression, for example `z = 5`.
5. Click a surface to see the coordinates of that point and the slopes there.

```nablab
z = x^2 + y^2
z = 5
```

That's all you need to begin. The rest of this guide explains each part in more detail.

## The screen

- **Expressions** (left): one row per thing to draw. Each row has a coloured dot, the expression and a short
  note under it saying what it draws (or what's wrong).
- **The 3D view** (right): a box with the x, y and z axes, showing everything in the list.
- **Menus** (top left): **File** (open, save, export a picture), **View** (more views, arranging them) and
  **Help** (this guide, examples, about).
- **The toolbar** under *Expressions*: buttons that insert things that are awkward to type, such as square
  roots, derivatives, integrals and sums.
- **⌂** and **⚙** (top right of the 3D view): reset the view, and open the graph settings.
- **On a phone** the expressions are below the graph instead; see [Phones and touch screens](#phones-and-touch-screens).

## Typing expressions

Type expressions the way you would write them on paper, using `^` for powers.

| You type | You get |
|---|---|
| `x^2 + 3x - 1` | x² + 3x − 1 |
| `2x y` or `2xy` | 2·x·y (no `*` needed) |
| `x^2y` | x²·y (the power is just the next number or letter) |
| `x^(2y)` | x to the power 2y (use brackets for longer powers) |
| `1/2x` | 1/(2x) |
| `(x + 1)/2` | half of x + 1 |
| `sqrt(x)`, `root(3, x)` | square root, cube root |
| `abs(x)` or `\|x\|` | absolute value |
| `sin x`, `sin(2x)`, `sin^2 x` | sine of x, sine of 2x, (sin x)² |
| `pi`, `e` | π and Euler's number e |
| `theta`, `phi`, `rho` | the Greek letters θ, φ, ρ |

A few things worth knowing:

- **Multiplication is automatic.** `2x`, `xy` and `(x + 1)(x - 1)` all multiply. Letters next to each other
  are separate variables (`xy` is x times y), except for names Nablab knows, like `sin`, `pi` or `theta`.
- **Functions without brackets** take what follows them: `sin 2x` is sin(2x) and `sin x cos y` is
  sin(x)·cos(y). Use brackets when in doubt.
- **Angles are in radians**: `sin(pi/2)` is 1.
- `e` always means the number e (about 2.718), so you can't write `2e3` for 2000.
- **LaTeX works too**, if you know it: `\frac{x}{2}`, `\sqrt{x}`, `\sin`, `\theta`, `\cdot`. Right-click a row's
  dot and choose **Copy as LaTeX** to get any expression back as LaTeX.

While you type, the row shows a typeset preview under the text field. When you click elsewhere, the row
shows the typeset expression; click anywhere on that line (on the expression or the empty space to its right)
to edit it again. Spaces at the start or end are removed when you finish editing.

## What you can graph

### Surfaces z = f(x, y)

The most common kind of graph: for every point (x, y) on the floor, the surface is at height z. If you leave
out `z =`, Nablab adds it for you.

```nablab
z = sin(x) cos(y)
x^2/10 - y^2/10
```

You can also solve for x or y instead: `x = ...` and `y = ...` work the same way, just sideways.

```nablab
x = y^2/10 - z^2/10
```

### Equations in x, y and z

Any equation in x, y and z draws the surface where it's true, like a sphere or a plane. These are sometimes
called *implicit* surfaces.

```nablab
x^2 + y^2 + z^2 = 25
x + y + z = 3
```

If an equation doesn't use one of the letters, the shape stretches along that axis. For example
`x^2 + y^2 = 16` is a cylinder around the z-axis: the circle x² + y² = 16 at every height.

```nablab
x^2 + y^2 = 16
```

### Cylindrical and spherical coordinates

Instead of x and y you can use the distance r from the z-axis and the angle θ (`theta`) around it, measured
from the x-axis. With z this is *cylindrical* coordinates.

```nablab
r = 4
z = 6 - r
```

For *spherical* coordinates use ρ (`rho`), the distance from the origin, and φ (`phi`), the angle down from
the top (the +z direction), together with θ.

```nablab
rho = 6
rho = 6 + sin(4theta) sin(4phi)
```

### Curves and parametric surfaces

A point written with a letter in it, like (x(t), y(t), z(t)), traces a curve as t changes. Under the row you
can change the range of t (it starts as 0 to 1).

```nablab
(6cos(8pi t), 6sin(8pi t), 20t - 10)
```

With two letters u and v you get a surface. Both go from 0 to 1 unless you change them.

```nablab
((6 + 2cos(2pi v)) cos(2pi u), (6 + 2cos(2pi v)) sin(2pi u), 2sin(2pi v))
```

### Points and lines

A point is three numbers in brackets. Nablab draws it as a dot and tells you which surfaces it lies on.

```nablab
(3, 4, 0)
```

A line parallel to an axis is written as two equations separated by a comma, like `x = 2, y = 3`. Nablab
marks and lists the places where the line crosses each surface.

```nablab
x^2 + y^2 + z^2 = 36
x = 2, y = 3
```

### Restrictions and pieces

A condition in curly braces at the end keeps only the part of the graph where the condition is true.

```nablab
z = x y / 10 {x > 0}
```

Curly braces with colons make a function in pieces: `{condition: value, otherwise}`.

```nablab
z = {x > 0: x^2/10, -x/2}
```

### Regions (inequalities)

Use `<`, `≤`, `>` or `≥` instead of `=` to fill a whole region of space. Nablab draws it as a see-through
solid: its outside surface, plus flat faces where the box cuts it off. Type `<=` for ≤ and `>=` for ≥.

```nablab
x^2 + y^2 + z^2 <= 16
```

- **Below or above a surface:** `z <= 4 - x^2 - y^2`, `z > x y / 5`.
- **Between two surfaces:** put the region in the middle, like the regions of double and triple integrals.

```nablab
0 <= z <= 9 - x^2 - y^2
```

- **Cylindrical and spherical:** `r <= 3` (a solid cylinder), `1 <= rho <= 2` (a thick shell).
- **Cut it further** with conditions in braces at the end; each cut gets a flat face:
  `x^2 + y^2 + z^2 <= 16 {x >= 0}{y >= 0}`.
- With `<` or `>` the edge itself isn't part of the region, so its surface is drawn without mesh lines.
- A [slice](#slices-and-2d-views) shows the region's cross-section as a filled area.
- Where another surface, region or curve meets the region's outside surface, the
  [intersection](#where-graphs-meet) is drawn there too.

## Sliders and your own functions

A letter that isn't x, y or z (or another name with a fixed meaning) can be a **parameter**: a number you
change with a slider. Try this, then drag the sliders:

```nablab
z = a x^2/10 + b y^2/10
a = 1
b = -1
```

- When a row uses a letter that has no value yet, the row says so and offers **add slider** buttons. Pressing
  **Enter** in that row adds a slider for every such letter at once.
- A row like `a = 1` shows a slider under it. Drag it, or click it and use the arrow keys. Every row that uses
  `a` changes as you move it.
- The small boxes at the two ends of the slider set its lowest and highest values (−10 and 10 unless you
  change them). The **three dots** button sets a **step** (for example `1`, so the slider only takes whole
  numbers) and the speed of the animation.
- The **play** button (the triangle) animates the slider: the value sweeps back and forth so you can watch the
  graph change. Press it again to pause.
- A parameter can also be worked out from others. `c = 2a + 1` shows its value under the row.
- You can use Greek letters (type `alpha` to get α) and subscripts (`a_1`).

Some letters always mean the same thing and can't be parameters: x, y and z; r, ρ (rho), θ (theta) and φ (phi)
([cylindrical and spherical coordinates](#cylindrical-and-spherical-coordinates)); and t, u and v
([curves and parametric surfaces](#curves-and-parametric-surfaces)). `e` and `π` are always the constants.

### Your own functions

Name a function and its inputs, then use it in other rows:

```nablab
f(x, y) = x^2/10 - y^2/10
z = f(x, y) + 4
z = f(y, x) - 4
```

- A function of `x` and `y` is also drawn as the surface z = f(x, y). Click its coloured dot to hide it if you
  only want to use it in other rows.
- A function of other inputs only defines it. After `g(t) = t^2/10` you can write `z = g(x) + g(y)` or `g(3)`.
- Functions can use parameters and other functions, and the rows can be in any order.
- `a(x + 1)` means "a times (x + 1)", unless you have defined a function called `a`.

```nablab
g(t) = t^2/10
z = g(x) - g(y) + k
k = 0
```

## Moving around the 3D view

| To | Do this |
|---|---|
| Turn the graph around | Drag with the left mouse button |
| Slide the graph | Drag with the right mouse button, or hold Shift and drag |
| Zoom in or out (the box gets bigger or smaller) | Scroll, or pinch on a trackpad |
| Zoom the axis ranges | Hold Alt (Option on a Mac) and scroll |
| Look straight along an axis | Click an axis end of the little x/y/z figure in the bottom-left corner |
| Go back to the starting camera and zoom | Double-click the view |
| Reset the axis ranges, zoom and camera | Click **⌂** in the top-right corner |

**Scrolling zooms the view**: the box gets bigger on screen, toward the middle of the view, and you can keep
going until you are looking closely at a small part of the graph. To zoom in on a particular spot, slide it to
the middle first (right-drag), then scroll.

**Alt + scroll zooms the axis ranges** instead: the box stays the same size and the numbers on the axes get
closer together, centred on the point under the mouse. Surfaces are drawn again in more detail when you zoom the
ranges in, so use this to see fine detail sharply.

To type exact ranges, click **⚙** (Graph settings) and fill in the smallest and largest value for each axis.
You can type expressions there too, such as `2pi`.

## Changing how things look

Right-click a row's coloured dot to change that row (with the keyboard: Tab to the dot, then Shift+F10):

- **Colour** and **Opacity** (how see-through the surface is).
- **Mesh lines**: the grid of lines drawn on a surface.
- **Shading**: *Flat* (one even colour), *Lit* (lit from one side, which shows the shape better) or *Default*
  (whatever the graph settings say).
- **Learning tools** (see [Learning tools](#learning-tools)), **Copy as LaTeX**, **Copy as text** and
  **Delete expression**.

Click a row's dot to hide or show it without deleting it.

The graph settings (**⚙**) control the whole graph: axis ranges, **Lock aspect ratio** (draw the axes to
the same scale instead of always as a cube), **Perspective** or **Orthographic** projection, the bounding
box, tick labels, axes, the grid, intersections and lit shading. Under **Appearance** are your own preferences, which Nablab
remembers next time: the **Theme** (system, light or dark), **Text size**, **High contrast** and
**Colours** (see [Accessibility](#accessibility)).

## Inspecting a point

- **Hover** over a surface to see the coordinates of the point under the mouse.
- **Click** a surface to pin that point. It's marked with an amber dot, drawn over everything else, and a card shows its coordinates, the slopes ∂z/∂x and ∂z/∂y (or the
  value of the equation and its gradient for equations in x, y and z) and the direction straight out of the
  surface (the *normal*).
- Press **Esc** or the **×** on the card to unpin the point.
- If a [slider](#sliders-and-your-own-functions) changes the surface, the pinned point moves with it: it keeps its
  x and y and goes up or down to stay on the surface.

The card can also show the [learning tools at a point](#at-a-point).

## Where graphs meet

Nablab finds intersections by itself. Where two surfaces meet, the curve is drawn as a thick white line (black
on the light theme). Where a curve crosses a surface or another curve, the point is marked with a dot. Parts
hidden behind a surface are drawn faded.

```nablab
z = (x^2 + y^2)/8 - 4
x^2 + y^2 + z^2 = 49
```

- **Hover** near an intersection to see its coordinates; **click** to pin that point. The card names both
  expressions, and if a [slider](#sliders-and-your-own-functions) moves either of them, the point slides
  along to stay where they meet.
- Where a typed line crosses a surface, the line's own row lists the points (see [Points and lines](#points-and-lines)).
- To hide all intersections, turn off **Intersections** in the graph settings (**⚙**).

## Slices and 2D views

A row starting with `slice` cuts everything with a plane. The cut shows up as darker curves in 3D and in its
own 2D view, opened as a new tab next to the 3D view.

```nablab
x^2 + y^2 + z^2 = 49
slice z = 2
```

- Under the row, drag the **offset** slider to move the plane (↺ goes back to the typed plane). Its ends are
  rounded, so after you pan the box it still runs from, say, −10 to 10; type a number to go further.
- Choose what the 2D view shows: **slice** (only the cut), **shadow** (the whole surface squashed flat onto
  the plane, like a shadow) or **contours** (cuts at several heights, like the contour lines on a map).
- In the 2D view, drag to slide, scroll to zoom and double-click to fit the drawing again.
- Hover near a curve in the 2D view to see the coordinates of that point; click to pin it, just like clicking a
  surface in 3D. Its card then shows in the 2D view.
- The plane can be tilted: `slice x + y = 0` or `slice x + 2y - z = 3`.

## Calculus

### Derivatives

Write `d/dx` in front of an expression in brackets, or use the **d/dx** and **∂/∂y** buttons. Nablab works
out the derivative exactly (not just as a number) and shows the result under the row.

```nablab
z = d/dx (x^2 y / 5)
z = d/dy (sin(x) cos(y))
```

When the expression has several variables the derivative is shown with ∂, the usual symbol for a *partial*
derivative: you differentiate with respect to one letter while treating the others as constants.

### Gradient

The gradient ∇f collects all the partial derivatives into a vector: (∂f/∂x, ∂f/∂y). Type `grad` or `∇`, or
use the **∇** button. A `∇f` row draws the gradient as a [vector field](#vector-fields). Gradient arrows on the
box floor are also one of the [learning tools](#for-a-whole-surface).

### Integrals, sums and products

Definite integrals are worked out numerically for every point. The variable after `d` is the one you
integrate over; the limits can depend on x and y.

```nablab
z = int_0^x sin(t) dt
z = sum_{n=1}^{5} sin(n x)/n
```

Use **∫**, **Σ** and **Π** in the toolbar to insert these. Sums and products need whole-number limits.

### Double and triple integrals

To integrate over a region, you don't need to work out the limits. Write the function, the word `over`, and the
region as inequalities, the same way as a [region](#regions-inequalities):

```nablab
integrate x^2 + y^2 over x^2 + y^2 <= 4
```

The row shows the integral (∬ or ∭, with the region under the sign) and its value, here 25.13274 (that's 8π).

- **Double or triple:** if neither the function nor the region uses z, it's a double integral ∬ f dA over a
  region of the xy-plane. Nablab draws the solid between the floor (z = 0) and the surface z = f, so the value
  is its volume. Where f is negative, the solid hangs below the floor in a second colour and counts as negative.
- Otherwise it's a triple integral ∭ f dV, and Nablab draws the region. `integrate 1 over …` gives its volume.
- **Several conditions:** separate them with commas, for example a triangle:

```nablab
integrate x y over 0 <= x <= 1, 0 <= y <= x
```

- **Easier ways to start one:** the **∬ Integrate** button at the top of the list adds `integrate 1 over`, ready for
  you to type the function in place of the 1. Or right-click a region's coloured dot and choose **∬ Integrate
  over this region**: the region is filled in for you.
- Cylindrical and spherical letters work too: `integrate z over rho <= 3 {z >= 0}` (half a ball).
- If the region goes past the edge of the box, the value is for the part inside the box, and the row says so.
  Make the box bigger (Alt+scroll, or type the axis ranges) to include all of it.

### Line integrals

A line integral adds something up along a curve. Write the function (or field), the word `along`, and the curve:

```nablab
integrate (-y, x, 0) along (cos t, sin t, 0), 0 <= t <= 2pi
```

The row shows ∮_C F · dr = 6.283185 (that's 2π), followed by the curve C.

- **Work or arc length:** when you integrate a vector field, it's the work ∫ F · dr. When you integrate a plain
  function, it's ∫ f ds, adding f up by length along the curve; `integrate 1 along …` gives the curve's length.
- **The curve:** a parametric curve with its range after a comma (`0 <= t <= 1` if you leave it out), or straight
  segments from point to point:

```nablab
integrate x y along from (0, 0, 0) to (2, 0, 0) to (2, 3, 1)
```

- A field defined in another row works by name: `F(x, y, z) = (-y, x, 0)`, then `integrate F along …`. So does
  `∇f`, which gives the same answer along any path between the same two points.
- **The picture:** the curve is drawn thick and coloured by how much each bit adds: red where F points along the
  curve (or f is positive), blue where it points against it, grey where it adds nothing. Small arrowheads show the
  curve's direction, and for a field, arrows show F along the curve. The key in the corner gives the range of F·T
  (or f).
- **Closed curves** (ending where they start) show ∮. If the curve also lies flat in a plane, the line under the
  row shows the double integral of curl F over the region it encloses, worked out separately, so you can check
  Green's theorem (in a plane z = c) or Stokes' theorem (in a tilted plane): the two numbers agree.
- **From a curve:** right-click a curve's coloured dot and choose **∫ Integrate along this curve**.

### Surface integrals

A surface integral adds something up over a surface. Write the function (or field), the word `across`, and the
surface:

```nablab
integrate (x, y, z) across boundary of x^2 + y^2 + z^2 <= 4
```

The row shows ∯_S F · n dS = 100.531 (that's 32π), followed by the surface S.

- **Flux or area:** when you integrate a vector field, it's the flux ∬ F · n dS: how much of F flows through the
  surface. When you integrate a plain function, it's ∬ f dS, adding f up by area; `integrate 1 across …` gives the
  surface's area.
- **Three ways to give the surface:**
  - a parametric surface with its two ranges: `(2 cos u sin v, 2 sin u sin v, 2 cos v), 0 <= u <= 2pi, 0 <= v <= pi`
    (`0 <= u <= 1` for a range you leave out);
  - a graph over a region: `z = 4 - x^2 - y^2 over x^2 + y^2 <= 4` (also `x = …` over a region in y and z, or
    `y = …`);
  - the whole surface of a solid: `boundary of` followed by inequalities, like a region row. Every face counts,
    so `boundary of 0 <= z <= 4 - x^2 - y^2` is the bowl plus its flat lid.

```nablab
integrate (0, 0, 1) across z = 4 - x^2 - y^2 over x^2 + y^2 <= 4
```

- **Which way is positive (the normal n):** outward for `boundary of`, upward (towards +z, or +x, +y) for a graph,
  and r_u × r_v for a parametric surface. To turn a parametric surface's normal round, swap the order of u and v
  in the brackets.
- **The picture:** the surface is coloured by how much each bit adds: red where F flows out through it (or f is
  positive), blue where it flows in, grey where it adds nothing. Arrows in the row's colour show the normal n,
  and for a flux, grey arrows show F. The key in the corner gives the range of F·n (or f).
- **From a row:** right-click the coloured dot of a parametric surface or a graph and choose **∬ Integrate across
  this surface**, or a region's dot and choose **∯ Integrate across its boundary**.
- If the surface goes past the edge of the box, the value is for the part inside, and the row says so. Make the box
  bigger (Alt+scroll) to include all of it.
- A solid's faces must be written with z = …, in cylindrical or spherical coordinates, or as equations that are
  at most squared in some variable (like a sphere or a cylinder); the row says when a face can't be used.

### Vector fields

A vector field gives an arrow at every point. Name it and give its three components in brackets:

```nablab
F(x, y, z) = (-y, x, z/3)
```

Nablab draws a grid of arrows through the box. Longer arrows mean a stronger field, and the colour goes from
blue (weak) to red (strong). The key in the bottom-right corner of the 3D view gives |F| at each end; a "+"
means a few arrows are even stronger and were cut to fit.

- **Two components** are fine: `G(x, y) = (y, -x)` has no z part.
- `∇f` and `curl(F)` rows draw fields too, and so does `∇(x^2 + y^2 + z^2)`.
- **Divergence and curl:** type `div(F)` and `curl(F)` (or `∇·F` and `∇×F`) in other rows, for example
  `d(x, y, z) = div(F)` or `curl(F)`.
- **Row menu** (right-click the coloured dot): **Arrows per side** sets how many arrows there are, and **Only on
  slices** puts them only on the slice planes, such as `slice z = 0`. A slice's 2D view always shows the part of
  each arrow that lies in its plane.

**At a point.** Pin a point on any surface (add `z = 0` if there's nothing to click on). The card shows F,
div F and curl F there. **Show the arrows at this point** draws F, and curl F in purple (the axis the field spins
around).

**Flow lines.** **Flow line from here** on the card draws the path a particle would follow through that point,
both forwards and backwards, with small arrowheads showing the direction. Add as many as you like; **Clear flow
lines** in the row menu removes them.

## Learning tools

### At a point

Click a surface written as z = f(x, y) to pin a point, then tick the boxes on its card:

- **Tangent plane**: the flat plane that just touches the surface at the point, with its equation, for example
  `z = 9 + 2(x − 1) + 8(y − 2)`.
- **Traces**: the curves you get by walking from the point in the x direction and in the y direction, with
  their tangent lines. Their slopes are the partial derivatives ∂z/∂x and ∂z/∂y.
- **Gradient**: an arrow showing ∇f, the direction in which the surface climbs fastest.
- **Directional derivative**: the slope in any direction you choose. Set the direction with the slider, or
  drag the tip of the orange arrow in the 3D view. The card shows the working: D_u f = ∇f · u.

The arrows are drawn level with the point, so the surface often rises in front of them. Wherever the surface
hides an arrow or a tangent line, that part shows faded instead of disappearing.

### For a whole surface

Right-click the coloured dot of a z = f(x, y) row and look under **Learning tools**:

- **Level curves below**: contour lines of the surface (where it has the same height) drawn on the floor of
  the box, like a map.
- **Gradient field**: arrows of ∇f on the floor. They point uphill and cross the level curves at right
  angles.
- **Critical points**: the places where the surface is flat (∇f = 0), labelled *max*, *min* or *saddle* using
  the second-derivative test.
- **Constrained extrema**: pick another row (an equation in x and y, like a circle) and Nablab finds the
  highest and lowest points of the surface along it, using Lagrange multipliers.

```nablab
z = x y / 5
x^2 + y^2 = 25
```

Try it: add the two rows above, right-click the first row's dot and choose *on expression 2* under
**Constrained extrema**.

## Several views

- **View > New 3D view** opens another 3D view with its own camera.
- Drag a view's tab to put views side by side, above each other, or out into a separate window.
- **View** also has ready-made arrangements: *Side by side*, *Stacked*, *Grid (2×2)* and *All in tabs*.
- The arrangement is saved with your graph.

## Saving, opening and exporting

- **File > Save** (Ctrl+S) saves your graph as a `.json` file, including the colours, ranges, camera and views.
  In the browser it downloads the file.
- **File > Open** (Ctrl+O) opens a saved graph. You can also drop a graph file onto the window.
- **File > Export view as PNG** (Ctrl+Shift+E) saves a picture of the 3D view at any size you choose, for
  example 1920 × 1080. To export another view (such as a 2D slice view), right-click its tab and choose
  **Export as PNG**.
- **Copy as LaTeX** and **Copy as text** (right-click a row's dot) copy one expression, for example to paste into
  a document.

### Sharing a link

**File > Share link** copies a link to your graph, exactly as you see it: the expressions, colours, sliders, box
and camera angle. Paste it in a message or an email; opening it shows the same graph on the Nablab website. On a
phone, the share button at the top (three joined dots) opens the phone's own share menu instead.

The graph is stored in the link itself, so nothing is uploaded anywhere. A long graph makes a long link: if one
doesn't open, check that all of it was copied.

### 3D printing and 3D programs

**File > Export 3D model…** saves the visible surfaces (not curves, points or arrows) as a 3D model, cut to the
box as you see it:

- **STL** for 3D printing (slicers like PrusaSlicer, Cura or Bambu Studio);
- **OBJ** for Blender and other 3D programs, with each surface in its colour (it comes with a second file, the
  `.mtl`, that holds the colours: keep them together);
- **glTF (.glb)**, one file with colours, which also opens in Windows' 3D Viewer and in web viewers.

**Detail** meshes the surfaces again more finely than on screen (*Fine* and *Very fine* take longer and make
bigger files). **Size** either makes the longest side of the box a given length (100 mm by default) or turns
each unit into a number of millimetres.

A printer needs solid shapes, and many graphs aren't: `z = x^2 - y^2` is a sheet with no thickness, and a sphere
cut by the box has holes where it's cut. Two settings fix that:

- **Give sheets a thickness** turns each open surface into a thin slab (0.5 to 5 mm).
- **Close cut surfaces into solids** fills the holes where the box cuts a surface: a cut sphere becomes a solid
  ball with flat sides, and a graph `z = f(x, y)` becomes the solid under it, down to the bottom of the box (like
  a landscape model). Regions are filled the same way.

```nablab
z = cos(x) + sin(y)
```

## Phones and touch screens

Nablab works on phones and tablets in the browser.

- **Phones** split the screen: the graph on top, the expressions below. Drag the bar between them to give either
  more room. Turned sideways, the expressions are on the left and the graph on the right.
- **Tablets** keep the computer layout, with touch gestures and the math keypad.

**Gestures in the 3D view**

| Gesture | Does |
|---|---|
| Drag with one finger | Rotate |
| Pinch with two fingers | Zoom the view in or out |
| Drag with two fingers | Pan (slide the graph through the box) |
| Tap a surface | Pin a point there |
| Touch and hold | Show the coordinates under your finger, without pinning |
| Double-tap | Reset the view |
| Touch and hold a row's coloured dot | Open the row's menu (colour, tools, integrals) |

In a 2D slice view, one or two fingers pan and pinching zooms.

**The math keypad.** When you tap a row to edit it, Nablab's own keypad comes up in place of the phone's keyboard.
It is laid out like other math keypads: the numbers in the middle (in lighter keys), x y z and the common operators
on their left, and the same column of controls on the right.

- **Main page:** x y z, π, brackets, ^, √, < >, the comma, x², t, θ, sin, cos, the numbers, + − × ÷ and =.
- **f(x):** more functions (tan, ln, log, exp, |x|, ∛, the inverse functions), the variables u v r φ ρ, the calculus
  templates (d/dx, ∂/∂y, ∇, ∫, Σ, Π, { : }) and the integral words (integrate, over, along, across, from, to).
- **abc:** the letters, laid out like a phone keyboard.
- **Controls:** the arrow keys move the cursor, the backspace key deletes, and the blue Enter key works like Enter
  (a new row). Holding backspace or an arrow repeats it.
- **Hold a key for more:** a key with a small symbol in its top corner has variants. Hold it, slide your finger to the
  one you want and let go. For example, hold < for ≤, > for ≥, π for e, t for u and v, θ for r, φ and ρ, √ for ∛ and
  |x|, ( for { and [, and a letter for its capital.
- **Hide the keypad:** the small key with a downward arrow in the bottom-left corner (on every page) finishes editing
  the row and hides the keypad, so the graph gets the room back. Tap a row to bring the keypad back.
- **Phone keyboard:** the keyboard key on the abc page switches to the phone's own keyboard. A **Math keypad**
  button above it switches back, and the down-arrow button next to it hides the keyboard.
- **Vibration:** keys vibrate briefly when pressed. Turn this off with **Vibrate on key presses** in the settings (⚙).
  On iPhones, Safari only allows a short tick, and only on recent versions.

With a physical keyboard attached, pressing any key switches to it, and the keypad stays away.

## Keyboard and mouse

| Key | Does |
|---|---|
| Enter | New row below the one you're typing in |
| Up / Down arrow | Move to the row above or below |
| Backspace in an empty row | Delete the row |
| Esc | Stop typing; unpin the pinned point |
| Left / Right arrow on a slider | Move the slider (click it first) |
| Ctrl+S, Ctrl+Shift+S | Save, save as |
| Ctrl+O | Open |
| Ctrl+Shift+E | Export the 3D view as a picture |
| F1 | This guide |
| Tab, Shift+Tab | Move between buttons, rows and views |
| Shift+F10 on a row's dot | The row's menu (colour, learning tools, …) |
| Ctrl + / Ctrl − | Larger or smaller text |

With a view selected (click it, or Tab to it; it gets a coloured outline):

| Key | 3D view | 2D slice view |
|---|---|---|
| Arrow keys | Turn the graph | Move around |
| Shift + arrow keys | Slide the graph | |
| + / − | Zoom in / out | Zoom in / out |
| Alt + / Alt − | Zoom the axis ranges in / out | |
| X, Y, Z | Look along that axis (Shift: from the other side) | |
| Home | Back to the starting view | Fit the slice again |

On a Mac, use Cmd instead of Ctrl and Option instead of Alt. The mouse controls for the 3D view are in
[Moving around the 3D view](#moving-around-the-3d-view).

## Accessibility

- **Keyboard:** everything can be reached with Tab, and the views can be turned, moved and zoomed with keys
  (see [Keyboard and mouse](#keyboard-and-mouse)).
- **Screen readers:** buttons, rows, sliders and fields have names a screen reader can read out.
- **Text size:** **⚙ > Appearance > Text size** (or Ctrl + and Ctrl −) makes all text and controls bigger.
- **High contrast:** **⚙ > Appearance > High contrast** uses black and white text, stronger outlines, and a
  darker box and grid in the 3D view. It works with the light and the dark theme.
- **Colour-blind-safe colours:** **⚙ > Appearance > Colours > Colour-blind safe** switches rows and the x, y, z
  axes to colours that stay distinct with the common kinds of colour blindness. Colours you picked yourself
  stay as they are.

Nablab remembers these settings on your computer (in the browser, for that website).

## When something goes wrong

- **Red text under a row** explains what Nablab didn't understand, for example a missing bracket or an unknown
  function name.
- **"no solutions in view"** or **"outside the visible range"**: the surface exists, just not inside the box.
  Zoom out or change the ranges in **⚙**.
- **"no real values in view"**: for example `sqrt(-1 - x^2)` has no real values anywhere.
- **"very detailed: shown simplified"**: the surface has more detail than Nablab draws at once. Zoom in to see
  a part of it more closely.
- **"'a' is not defined"**: the row uses a letter with no value. Press **Enter** in the row, or the **add
  slider** button, to give it a slider (see [Sliders and your own functions](#sliders-and-your-own-functions)).
- **"defined more than once"** or **"defined in terms of each other"**: two rows define the same name, or
  definitions go round in a circle (`a = b` and `b = a`). Change one of them.
- **"coming later"**: some things are planned but not done yet, such as arithmetic with points and vectors.
- **"Only an equation (=) works here"**: slices and lines need `=`, not `<` or `>`.
- If the graph looks odd, try **⌂** to reset the view.

## Function reference

| Kind | Functions |
|---|---|
| Roots and powers | `sqrt`, `root(n, x)`, `exp`, `^` |
| Logarithms | `ln` (base e), `log` (base 10), `log_2 x` (any base) |
| Trigonometry | `sin`, `cos`, `tan`, `sec`, `csc`, `cot` |
| Inverse trigonometry | `asin`, `acos`, `atan`, `atan2(y, x)` (also `arcsin` and so on), `asec`, `acsc`, `acot` |
| Hyperbolic | `sinh`, `cosh`, `tanh`, `sech`, `csch`, `coth`, `asinh`, `acosh`, `atanh` |
| Rounding and sign | `abs`, `floor`, `ceil`, `round`, `sign` |
| Other | `min(a, b)`, `max(a, b)`, `mod(a, b)`, `n!` (factorial) |
| Calculus | `d/dx (...)`, `diff(f, x)`, `grad f`, `int_a^b ... dt`, `sum_{n=1}^{N} ...`, `prod_{n=1}^{N} ...` |
| Constants | `pi` (π), `tau` (τ = 2π), `e` |
| Coordinates | `x`, `y`, `z`, `r`, `theta` (θ), `rho` (ρ), `phi` (φ) |
