//! The 3D view (REQ: UI-1): mouse interaction, decorations (box, grid, origin axes, ticks, labels, gizmo) and the
//! GPU paint callback.
//!
//! Controls (§7, D-69): left-drag rotates; right/middle-drag or Shift+left-drag pans (shifts the axis ranges);
//! scroll or pinch zooms the view toward its centre (the box grows on screen); Ctrl/Cmd+scroll too (a trackpad pinch
//! on the web); Alt/Option+scroll zooms the axis ranges about the point under the cursor;
//! double-click resets the camera; clicking a gizmo axis looks along it. Keyboard (D-56): see [`keyboard`].

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use eframe::egui_wgpu;
use glam::{DVec2, DVec3};

use crate::camera::{Camera, CameraFrame, ViewDir};
use crate::ranges::{self, AxisRange, ViewBox};
use crate::render::{LineInstance, SceneFrame, SceneObject, ViewCallback};
use crate::state::Display;

/// Scroll distance (points) that zooms by a factor of e.
const ZOOM_SCROLL_SCALE: f64 = 1.0 / 600.0;
/// Keyboard steps (D-56): an arrow press rotates like a drag of this many points, Shift+arrow pans this far, and
/// + / − zoom by this factor.
const KEY_ORBIT_POINTS: f32 = 20.0;
const KEY_PAN_POINTS: f32 = 40.0;
const KEY_ZOOM: f64 = 0.8;
/// Approximate points of edge length per tick label.
const POINTS_PER_TICK: f64 = 75.0;
const AXIS_NAMES: [&str; 3] = ["x", "y", "z"];

/// Per-view state (several views share the document's axis ranges, each has its own camera).
#[derive(Clone, Debug)]
pub struct View3d {
    pub id: u64,
    pub camera: Camera,
}

impl View3d {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            camera: Camera::default(),
        }
    }
}

/// What a frame of interaction changed (useful for tests and for re-meshing later).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Interaction {
    pub orbited: bool,
    pub panned: bool,
    pub zoomed_ranges: bool,
    pub dollied: bool,
    pub reset: bool,
    pub snapped: Option<ViewDir>,
    /// Pointer position (view-local points) while hovering without any button down.
    pub hover: Option<Pos2>,
    /// A plain click that did nothing else (not the gizmo, not a drag): view-local position.
    pub click: Option<Pos2>,
}

/// Draws the view into `rect` and handles its input.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    view: &mut View3d,
    view_box: &mut ViewBox,
    display: Display,
    objects: Vec<SceneObject>,
) -> Interaction {
    let response = ui.interact(
        rect,
        ui.scope_id().with(("view3d", view.id)),
        Sense::click_and_drag(),
    );
    let mut act = Interaction::default();
    let size = [rect.width(), rect.height()];

    // ---- input
    let shift = ui.input(|i| i.modifiers.shift);
    // Two fingers (D-94): pinch zooms the view like scrolling, dragging together pans; no rotation meanwhile.
    let multi = ui
        .input(|i| i.multi_touch())
        .filter(|m| rect.contains(m.start_pos));
    if let Some(m) = multi {
        let frame = view.camera.frame(view_box.box_radius(), size);
        if m.translation_delta != Vec2::ZERO {
            pan(view_box, &frame, m.translation_delta);
            act.panned = true;
        }
        let factor = 1.0 / f64::from(m.zoom_delta);
        if factor.is_finite() && (factor - 1.0).abs() > 1e-9 {
            view.camera.dolly(factor);
            act.dollied = true;
        }
    } else if response.dragged_by(egui::PointerButton::Primary) && !shift {
        let d = response.drag_delta();
        if d != Vec2::ZERO {
            view.camera.orbit(f64::from(d.x), f64::from(d.y));
            act.orbited = true;
        }
    } else if response.dragged_by(egui::PointerButton::Secondary)
        || response.dragged_by(egui::PointerButton::Middle)
        || (response.dragged_by(egui::PointerButton::Primary) && shift)
    {
        let d = response.drag_delta();
        if d != Vec2::ZERO {
            let frame = view.camera.frame(view_box.box_radius(), size);
            pan(view_box, &frame, d);
            act.panned = true;
        }
    }

    if response.hovered() {
        let (wheel, pinch) = ui.input(|i| {
            let mut wheel_ranges = 0.0f64;
            let mut wheel_camera = 0.0f64;
            let mut pinch = 1.0f64;
            for e in &i.events {
                match e {
                    egui::Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        ..
                    } => {
                        let dy = f64::from(match unit {
                            egui::MouseWheelUnit::Point => delta.y,
                            egui::MouseWheelUnit::Line => delta.y * 40.0,
                            egui::MouseWheelUnit::Page => delta.y * rect.height(),
                        });
                        // D-69: Alt/⌥+scroll zooms the ranges; plain and Ctrl/⌘+scroll (a trackpad pinch on the
                        // web) zoom the view.
                        if modifiers.alt {
                            wheel_ranges += dy;
                        } else {
                            wheel_camera += dy;
                        }
                    }
                    egui::Event::Zoom(f) => pinch *= f64::from(*f),
                    _ => {}
                }
            }
            ((wheel_ranges, wheel_camera), pinch)
        });
        let (wheel_ranges, wheel_camera) = wheel;
        // Scrolling up/away (positive delta) zooms in.
        let factor = (-wheel_ranges * ZOOM_SCROLL_SCALE).exp();
        if (factor - 1.0).abs() > 1e-12 {
            let pointer = response.hover_pos().unwrap_or(rect.center()) - rect.min;
            let frame = view.camera.frame(view_box.box_radius(), size);
            zoom_at(
                view_box,
                &frame,
                DVec2::new(f64::from(pointer.x), f64::from(pointer.y)),
                factor,
            );
            act.zoomed_ranges = true;
        }
        let factor = (-wheel_camera * ZOOM_SCROLL_SCALE).exp() / pinch;
        if (factor - 1.0).abs() > 1e-12 {
            view.camera.dolly(factor);
            act.dollied = true;
        }
    }

    keyboard(ui, &response, rect, view, view_box, &mut act);

    let frame = view.camera.frame(view_box.box_radius(), size);
    let gizmo_center = rect.left_bottom() + Vec2::new(46.0, -46.0);
    if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
        && let Some(dir) = gizmo_hit(&frame, gizmo_center, p)
    {
        view.camera.snap(dir);
        act.snapped = Some(dir);
    } else if response.double_clicked() {
        view.camera.reset();
        act.reset = true;
    } else if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        act.click = Some(Pos2::ZERO + (p - rect.min));
    }
    // Touch and hold (D-94): the coordinates under the finger, without pinning, for as long as it stays down.
    let holding = response.id.with("long_press");
    if response.long_touched() {
        ui.data_mut(|d| d.insert_temp(holding, true));
    }
    if ui.input(|i| i.any_touches()) {
        // Keep frames coming so a touch held still turns into a long press.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    let held = ui.data(|d| d.get_temp::<bool>(holding).unwrap_or(false));
    if held {
        match ui.input(|i| {
            i.pointer
                .primary_down()
                .then(|| i.pointer.latest_pos())
                .flatten()
        }) {
            Some(p) if multi.is_none() => act.hover = Some(Pos2::ZERO + (p - rect.min)),
            _ => ui.data_mut(|d| d.remove::<bool>(holding)),
        }
    } else if !ui.input(|i| i.pointer.any_down() || i.any_touches())
        && let Some(p) = response.hover_pos()
    {
        act.hover = Some(Pos2::ZERO + (p - rect.min));
    }

    // ---- drawing
    let frame = view.camera.frame(view_box.box_radius(), size);
    let style = DecorationStyle::new(ui.visuals(), display.high_contrast);
    let ppp = ui.ctx().pixels_per_point();
    let ticks = axis_ticks(view_box, &frame);
    let deco = decorations(view_box, display, &ticks, &style);
    let size_px = [
        (rect.width() * ppp).round().max(1.0) as u32,
        (rect.height() * ppp).round().max(1.0) as u32,
    ];
    let light = (frame.back * 0.75 + frame.up * 0.55 + frame.right * 0.35).normalize();
    let scene = SceneFrame {
        view_id: view.id,
        size_px,
        pixels_per_point: ppp,
        view_proj: frame.view_proj_f32(),
        box_scale: view_box.box_scale().map(|v| v as f32),
        light: light.to_array().map(|v| v as f32),
        decorations: deco,
        objects,
    };
    let painter = ui.painter_at(rect);
    painter.add(egui_wgpu::Callback::new_paint_callback(
        rect,
        ViewCallback(scene),
    ));

    if display.show_labels {
        for l in labels(view_box, display, &frame, &ticks) {
            let pos = rect.min + Vec2::new(l.pos.x as f32, l.pos.y as f32);
            let (font, color) = if l.is_axis_name {
                (FontId::proportional(15.0), style.axis_name)
            } else {
                (FontId::proportional(11.5), style.label)
            };
            painter.text(pos, Align2::CENTER_CENTER, &l.text, font, color);
        }
    }
    draw_gizmo(
        &painter,
        &frame,
        gizmo_center,
        ui.visuals().dark_mode,
        display.scheme.axis_colors(),
    );

    if response.has_focus() {
        let stroke = Stroke::new(2.0, ui.visuals().selection.stroke.color);
        painter.rect_stroke(rect.shrink(1.0), 0.0, stroke, egui::StrokeKind::Inside);
    }

    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "3D view"));
    act
}

/// Keyboard control of a focused view (D-56, D-69): arrows rotate, Shift+arrows pan, + / − zoom the view, Alt+ + / −
/// zoom the ranges, Home resets the camera, X / Y / Z look along an axis (Shift: from the other side).
/// The view takes focus when clicked or reached with Tab.
fn keyboard(
    ui: &Ui,
    response: &egui::Response,
    rect: Rect,
    view: &mut View3d,
    view_box: &mut ViewBox,
    act: &mut Interaction,
) {
    use egui::Key;
    if response.clicked() || response.drag_started() {
        response.request_focus();
    }
    if !response.has_focus() {
        return;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        );
    });
    let keys: Vec<(Key, egui::Modifiers)> = ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect()
    });
    let size = [rect.width(), rect.height()];
    for (key, mods) in keys {
        let arrow = match key {
            Key::ArrowLeft => Some(Vec2::new(-1.0, 0.0)),
            Key::ArrowRight => Some(Vec2::new(1.0, 0.0)),
            Key::ArrowUp => Some(Vec2::new(0.0, -1.0)),
            Key::ArrowDown => Some(Vec2::new(0.0, 1.0)),
            _ => None,
        };
        if let Some(dir) = arrow {
            if mods.shift {
                let frame = view.camera.frame(view_box.box_radius(), size);
                pan(view_box, &frame, dir * KEY_PAN_POINTS);
                act.panned = true;
            } else {
                // Like dragging the scene that way.
                let d = dir * KEY_ORBIT_POINTS;
                view.camera.orbit(f64::from(d.x), f64::from(d.y));
                act.orbited = true;
            }
            continue;
        }
        let zoom = match key {
            Key::Plus | Key::Equals => Some(KEY_ZOOM),
            Key::Minus => Some(1.0 / KEY_ZOOM),
            _ => None,
        };
        if let Some(f) = zoom {
            if !mods.alt {
                view.camera.dolly(f);
                act.dollied = true;
            } else {
                let frame = view.camera.frame(view_box.box_radius(), size);
                let centre = DVec2::new(f64::from(rect.width()), f64::from(rect.height())) * 0.5;
                zoom_at(view_box, &frame, centre, f);
                act.zoomed_ranges = true;
            }
            continue;
        }
        let snap = match (key, mods.shift) {
            (Key::X, false) => Some(ViewDir::PosX),
            (Key::X, true) => Some(ViewDir::NegX),
            (Key::Y, false) => Some(ViewDir::PosY),
            (Key::Y, true) => Some(ViewDir::NegY),
            (Key::Z, false) => Some(ViewDir::PosZ),
            (Key::Z, true) => Some(ViewDir::NegZ),
            _ => None,
        };
        if let Some(dir) = snap
            && !mods.command
        {
            view.camera.snap(dir);
            act.snapped = Some(dir);
        } else if key == Key::Home {
            view.camera.reset();
            act.reset = true;
        }
    }
}

/// Pans by a screen drag: the graph follows the mouse, so the ranges move the opposite way.
pub fn pan(view_box: &mut ViewBox, frame: &CameraFrame, drag: Vec2) {
    let d = frame.drag_to_box(f64::from(drag.x), f64::from(drag.y));
    let w = view_box.box_delta_to_world([d.x, d.y, d.z]);
    view_box.translate([-w[0], -w[1], -w[2]]);
}

/// Zooms the ranges by `factor` about the point under `screen` (projected onto the focal plane and clamped to
/// the box so zooming over empty space still feels anchored).
pub fn zoom_at(view_box: &mut ViewBox, frame: &CameraFrame, screen: DVec2, factor: f64) {
    let s = view_box.box_scale();
    let p = frame.focal_point(screen);
    let b = [
        p.x.clamp(-s[0], s[0]),
        p.y.clamp(-s[1], s[1]),
        p.z.clamp(-s[2], s[2]),
    ];
    let anchor = view_box.from_box(b);
    view_box.zoom_about(anchor, factor);
}

/// Colours for the decorations, derived from the egui theme.
#[derive(Clone, Copy, Debug)]
pub struct DecorationStyle {
    pub box_edge: Color32,
    pub grid: Color32,
    pub axis: Color32,
    pub label: Color32,
    pub axis_name: Color32,
}

impl DecorationStyle {
    /// Colours for the current theme; `high_contrast` draws the box, grid, axes and labels stronger (D-56).
    pub fn new(v: &egui::Visuals, high_contrast: bool) -> Self {
        let fg = if v.dark_mode {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let a = |alpha: f32| fg.gamma_multiply(alpha);
        if high_contrast {
            return Self {
                box_edge: a(0.75),
                grid: a(0.3),
                axis: fg,
                label: fg,
                axis_name: fg,
            };
        }
        Self {
            box_edge: a(0.32),
            grid: a(0.09),
            axis: a(0.7),
            label: v.weak_text_color(),
            axis_name: v.text_color(),
        }
    }
}

fn rgba(c: Color32) -> [f32; 4] {
    // Color32 is premultiplied; the shader wants straight alpha.
    let a = c.a();
    if a == 0 {
        return [0.0; 4];
    }
    let f = 255.0 / f32::from(a);
    [
        f32::from(c.r()) * f / 255.0,
        f32::from(c.g()) * f / 255.0,
        f32::from(c.b()) * f / 255.0,
        f32::from(a) / 255.0,
    ]
}

/// One axis's tick positions and the box edge that carries its labels.
#[derive(Clone, Debug)]
pub struct AxisTicks {
    pub step: f64,
    pub values: Vec<f64>,
    /// Box-space coordinates of the label edge on the other two axes (index = axis).
    pub edge: [f64; 3],
}

/// Chooses tick spacing per axis from the on-screen edge length and picks the edge for labels: the lowest edge on
/// screen for x and y, the leftmost vertical edge for z.
pub fn axis_ticks(view_box: &ViewBox, frame: &CameraFrame) -> [AxisTicks; 3] {
    let s = view_box.box_scale();
    let proj = |p: [f64; 3]| frame.project(DVec3::from_array(p)).map(|(q, _)| q);
    std::array::from_fn(|a| {
        let (b, c) = ((a + 1) % 3, (a + 2) % 3);
        let mut best: Option<([f64; 3], f64, f64)> = None; // (edge point, score, screen length)
        for (sb, sc) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            let mut p0 = [0.0; 3];
            p0[b] = sb * s[b];
            p0[c] = sc * s[c];
            let mut p1 = p0;
            p0[a] = -s[a];
            p1[a] = s[a];
            let (Some(q0), Some(q1)) = (proj(p0), proj(p1)) else {
                continue;
            };
            let mid = (q0 + q1) * 0.5;
            let score = if a == 2 { -mid.x } else { mid.y };
            let len = (q1 - q0).length();
            if best.is_none_or(|(_, s0, _)| score > s0 + 1e-6) {
                let mut e = [0.0; 3];
                e[b] = p0[b];
                e[c] = p0[c];
                best = Some((e, score, len));
            }
        }
        let (edge, _, len) = best.unwrap_or(([0.0; 3], 0.0, 300.0));
        let target = (len / POINTS_PER_TICK).round().clamp(2.0, 8.0) as usize;
        let (step, values) = ranges::ticks(view_box.ranges[a], target);
        AxisTicks { step, values, edge }
    })
}

/// All decoration line segments (box space) for one frame.
pub fn decorations(
    view_box: &ViewBox,
    display: Display,
    ticks: &[AxisTicks; 3],
    style: &DecorationStyle,
) -> Vec<LineInstance> {
    let s = view_box.box_scale();
    let mut out = Vec::new();
    let mut seg = |a: [f64; 3], b: [f64; 3], color: Color32, width_pt: f32| {
        out.push(LineInstance {
            a: a.map(|v| v as f32),
            b: b.map(|v| v as f32),
            color: rgba(color),
            width_pt,
        });
    };

    if display.show_axes {
        let o = view_box.to_box([0.0; 3]);
        for a in 0..3 {
            let (b, c) = ((a + 1) % 3, (a + 2) % 3);
            if view_box.ranges[b].contains(0.0) && view_box.ranges[c].contains(0.0) {
                let mut p = o;
                let mut q = o;
                p[a] = -s[a];
                q[a] = s[a];
                seg(p, q, style.axis, 1.6);
            }
        }
    }

    if display.show_box {
        for a in 0..3 {
            let (b, c) = ((a + 1) % 3, (a + 2) % 3);
            for (sb, sc) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                let mut p = [0.0; 3];
                p[b] = sb * s[b];
                p[c] = sc * s[c];
                let mut q = p;
                p[a] = -s[a];
                q[a] = s[a];
                seg(p, q, style.box_edge, 1.0);
            }
        }
    }

    if display.show_grid {
        // xy grid on z = 0 if visible, else on the floor of the box.
        let zr = view_box.ranges[2];
        let zb = if zr.contains(0.0) {
            view_box.to_box([0.0, 0.0, 0.0])[2]
        } else {
            -s[2]
        };
        let axes_on_grid = display.show_axes && zr.contains(0.0);
        for (a, other) in [(0usize, 1usize), (1, 0)] {
            for &v in &ticks[a].values {
                // The origin axis is drawn there instead.
                if axes_on_grid && v == 0.0 && view_box.ranges[other].contains(0.0) {
                    continue;
                }
                let mut w = [0.0; 3];
                w[a] = v;
                let ab = view_box.to_box(w)[a];
                let mut p = [0.0; 3];
                p[a] = ab;
                p[2] = zb;
                let mut q = p;
                p[other] = -s[other];
                q[other] = s[other];
                seg(p, q, style.grid, 1.0);
            }
        }
    }

    if display.show_labels {
        // Tick marks on the label edges, pointing away from the box.
        let len = 0.035;
        for (a, t) in ticks.iter().enumerate() {
            let mut out_dir = t.edge;
            out_dir[a] = 0.0;
            let n = DVec3::from_array(out_dir).normalize_or_zero();
            for &v in &t.values {
                let mut w = [0.0; 3];
                w[a] = v;
                let mut p = t.edge;
                p[a] = view_box.to_box(w)[a];
                let q = (DVec3::from_array(p) + n * len).to_array();
                seg(p, q, style.box_edge, 1.0);
            }
        }
    }
    out
}

/// A text label in screen points relative to the view's top-left.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub pos: DVec2,
    pub text: String,
    pub is_axis_name: bool,
}

/// Tick labels beside the label edges and axis names at the positive ends of the axes.
pub fn labels(
    view_box: &ViewBox,
    display: Display,
    frame: &CameraFrame,
    ticks: &[AxisTicks; 3],
) -> Vec<Label> {
    let mut out = Vec::new();
    let Some((centre, _)) = frame.project(DVec3::ZERO) else {
        return out;
    };
    let s = view_box.box_scale();
    for (a, t) in ticks.iter().enumerate() {
        // Screen direction away from the box centre, through the edge's midpoint.
        let Some((mid, _)) = frame.project(DVec3::from_array(t.edge)) else {
            continue;
        };
        let away = (mid - centre).normalize_or(DVec2::Y);
        for &v in &t.values {
            let mut w = [0.0; 3];
            w[a] = v;
            let mut p = t.edge;
            p[a] = view_box.to_box(w)[a];
            if let Some((q, _)) = frame.project(DVec3::from_array(p)) {
                out.push(Label {
                    pos: q + away * 18.0,
                    text: ranges::format_tick(v, t.step),
                    is_axis_name: false,
                });
            }
        }
        // Axis name: at the + end of the origin axis if drawn, else beyond the middle of the label edge.
        let axis_visible = display.show_axes
            && view_box.ranges[(a + 1) % 3].contains(0.0)
            && view_box.ranges[(a + 2) % 3].contains(0.0);
        let name_pos = if axis_visible {
            let mut p = view_box.to_box([0.0; 3]);
            p[a] = s[a];
            let tip = DVec3::from_array(p);
            let mut q = p;
            q[a] = s[a] * 0.9;
            match (frame.project(tip), frame.project(DVec3::from_array(q))) {
                (Some((t1, _)), Some((t0, _))) => {
                    Some(t1 + (t1 - t0).normalize_or(DVec2::NEG_Y) * 14.0)
                }
                _ => None,
            }
        } else {
            Some(mid + away * 40.0)
        };
        if let Some(pos) = name_pos {
            out.push(Label {
                pos,
                text: AXIS_NAMES[a].to_owned(),
                is_axis_name: true,
            });
        }
    }
    out
}

const GIZMO_LEN: f64 = 30.0;
const GIZMO_HIT: f64 = 10.0;

fn gizmo_ends(frame: &CameraFrame) -> Vec<(usize, bool, DVec2, f64)> {
    let mut ends = Vec::new();
    for a in 0..3 {
        for positive in [true, false] {
            let mut d = DVec3::ZERO;
            d[a] = if positive { 1.0 } else { -1.0 };
            let v = DVec2::new(d.dot(frame.right), -d.dot(frame.up)) * GIZMO_LEN;
            ends.push((a, positive, v, d.dot(frame.back)));
        }
    }
    ends.sort_by(|x, y| x.3.total_cmp(&y.3));
    ends
}

/// Which gizmo end (if any) is under `p`: front-most first.
pub fn gizmo_hit(frame: &CameraFrame, centre: Pos2, p: Pos2) -> Option<ViewDir> {
    let rel = DVec2::new(f64::from(p.x - centre.x), f64::from(p.y - centre.y));
    gizmo_ends(frame)
        .into_iter()
        .rev()
        .find(|(_, _, v, _)| (rel - *v).length() <= GIZMO_HIT)
        .map(|(a, pos, _, _)| match (a, pos) {
            (0, true) => ViewDir::PosX,
            (0, false) => ViewDir::NegX,
            (1, true) => ViewDir::PosY,
            (1, false) => ViewDir::NegY,
            (_, true) => ViewDir::PosZ,
            (_, false) => ViewDir::NegZ,
        })
}

fn draw_gizmo(
    painter: &egui::Painter,
    frame: &CameraFrame,
    centre: Pos2,
    dark: bool,
    colors: [Color32; 3],
) {
    let bg = if dark {
        Color32::from_black_alpha(90)
    } else {
        Color32::from_white_alpha(150)
    };
    painter.circle_filled(centre, (GIZMO_LEN + 12.0) as f32, bg);
    for (a, positive, v, _) in gizmo_ends(frame) {
        let end = centre + Vec2::new(v.x as f32, v.y as f32);
        let color = colors[a];
        if positive {
            painter.line_segment([centre, end], Stroke::new(2.0, color));
            painter.circle_filled(end, 8.0, color);
            painter.text(
                end,
                Align2::CENTER_CENTER,
                AXIS_NAMES[a],
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        } else {
            painter.circle_stroke(end, 6.0, Stroke::new(1.5, color.gamma_multiply(0.7)));
        }
    }
}

/// Formats a range limit for the settings fields: up to 6 significant digits, no trailing zeros.
pub fn format_limit(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let digits = (5.0 - v.abs().log10().floor()).clamp(0.0, 12.0) as usize;
    let s = format!("{v:.digits$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    if s == "-0" { "0".into() } else { s }
}

/// Parses a typed range limit; accepts constant expressions such as `2pi` or `-sqrt(2)`.
pub fn parse_limit(s: &str) -> Option<f64> {
    let e = nablab_math::parse_expr(s).ok()?;
    let v = nablab_math::Tape::compile(&e, &[]).ok()?.constant_value()?;
    v.is_finite().then_some(v)
}

/// Validates both limits of one axis from typed text.
pub fn parse_range(min: &str, max: &str) -> Result<AxisRange, String> {
    let lo = parse_limit(min).ok_or_else(|| format!("“{}” is not a number", min.trim()))?;
    let hi = parse_limit(max).ok_or_else(|| format!("“{}” is not a number", max.trim()))?;
    AxisRange::new(lo, hi).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    // REQ: UI-1, IN-6 (D-28, D-29, D-30)
    use super::*;

    fn frame(cam: &Camera, vb: &ViewBox) -> CameraFrame {
        cam.frame(vb.box_radius(), [800.0, 600.0])
    }

    #[test]
    fn pan_moves_graph_with_mouse() {
        let mut vb = ViewBox::default();
        let cam = Camera::default();
        let f = frame(&cam, &vb);
        // The world point at the centre of the box should end up 20 points right of the centre.
        pan(&mut vb, &f, Vec2::new(20.0, 0.0));
        let p = vb.to_box([0.0; 3]);
        let (q, _) = f.project(DVec3::from_array(p)).unwrap();
        let (c, _) = f.project(DVec3::ZERO).unwrap();
        assert!(
            ((q - c) - DVec2::new(20.0, 0.0)).length() < 1e-6,
            "{}",
            q - c
        );
    }

    #[test]
    fn scroll_zoom_keeps_point_under_cursor() {
        let mut vb = ViewBox::default();
        let cam = Camera::default();
        let f = frame(&cam, &vb);
        let cursor = DVec2::new(500.0, 250.0);
        let before = vb.from_box(f.focal_point(cursor).to_array());
        zoom_at(&mut vb, &f, cursor, 0.5);
        assert!((vb.ranges[0].width() - 10.0).abs() < 1e-9);
        let after = vb.from_box(f.focal_point(cursor).to_array());
        for i in 0..3 {
            assert!(
                (before[i] - after[i]).abs() < 1e-9,
                "{before:?} vs {after:?}"
            );
        }
    }

    #[test]
    fn decorations_respect_toggles() {
        let vb = ViewBox::default();
        let f = frame(&Camera::default(), &vb);
        let t = axis_ticks(&vb, &f);
        let st = DecorationStyle::new(&egui::Visuals::light(), false);
        let none = Display {
            show_box: false,
            show_labels: false,
            show_axes: false,
            show_grid: false,
            lit: false,
            ..Display::default()
        };
        assert!(decorations(&vb, none, &t, &st).is_empty());
        let only_box = Display {
            show_box: true,
            ..none
        };
        assert_eq!(decorations(&vb, only_box, &t, &st).len(), 12);
        let only_axes = Display {
            show_axes: true,
            ..none
        };
        assert_eq!(decorations(&vb, only_axes, &t, &st).len(), 3);
        // origin outside the ranges → no origin axes
        let mut far = vb;
        far.translate([100.0, 100.0, 100.0]);
        assert!(decorations(&far, only_axes, &t, &st).is_empty());
        let all = decorations(&vb, Display::default(), &t, &st);
        assert!(all.len() > 12 + 3);
        assert!(
            all.iter()
                .all(|l| l.a.iter().chain(&l.b).all(|v| v.abs() <= 1.1)),
            "inside the box"
        );
        assert!(all.iter().all(|l| l.width_pt >= 1.0));
    }

    #[test]
    fn tick_labels_and_axis_names() {
        let vb = ViewBox::default();
        let f = frame(&Camera::default(), &vb);
        let t = axis_ticks(&vb, &f);
        for a in &t {
            assert!(a.values.len() >= 3, "{a:?}");
        }
        let ls = labels(&vb, Display::default(), &f, &t);
        for name in ["x", "y", "z"] {
            assert_eq!(
                ls.iter()
                    .filter(|l| l.is_axis_name && l.text == name)
                    .count(),
                1
            );
        }
        assert!(ls.iter().any(|l| l.text == "\u{2212}10") && ls.iter().any(|l| l.text == "5"));
        // Labels sit outside the projected box centre region and inside a generous screen margin.
        for l in &ls {
            assert!(
                l.pos.x > -60.0 && l.pos.x < 860.0 && l.pos.y > -60.0 && l.pos.y < 660.0,
                "{l:?}"
            );
        }
        // x and y labels sit on bottom edges in the default (looking down) view
        assert_eq!(t[0].edge[2], -1.0);
        assert_eq!(t[1].edge[2], -1.0);
    }

    #[test]
    fn gizmo_hit_testing() {
        let mut cam = Camera::default();
        let f = cam.frame(3f64.sqrt(), [800.0, 600.0]);
        let c = Pos2::new(50.0, 550.0);
        let p = Pos2::new(50.0, 550.0 - GIZMO_LEN as f32 * f.up.z as f32);
        assert_eq!(gizmo_hit(&f, c, p), Some(ViewDir::PosZ));
        assert_eq!(gizmo_hit(&f, c, Pos2::new(200.0, 200.0)), None);
        cam.snap(ViewDir::PosZ);
        assert!((cam.back() - DVec3::Z).length() < 1e-12);
    }

    #[test]
    fn typed_limits() {
        // REQ: IN-6 — valid and invalid limits
        assert_eq!(parse_limit("10"), Some(10.0));
        assert_eq!(parse_limit("-500"), Some(-500.0));
        assert!((parse_limit("2pi").unwrap() - std::f64::consts::TAU).abs() < 1e-12);
        assert_eq!(parse_limit("x"), None);
        assert_eq!(parse_limit(""), None);
        assert_eq!(parse_limit("1/0"), None);
        assert!(parse_range("0", "10").is_ok());
        assert!(parse_range("-500", "500").is_ok());
        assert!(parse_range("5", "1").unwrap_err().contains("less than"));
        assert!(
            parse_range("abc", "1")
                .unwrap_err()
                .contains("not a number")
        );
        assert_eq!(format_limit(-10.0), "-10");
        assert_eq!(format_limit(2.5), "2.5");
        assert_eq!(format_limit(1.0 / 3.0), "0.333333");
        assert_eq!(format_limit(123456.789), "123457");
        assert_eq!(format_limit(-1e-13), "0");
    }
}
