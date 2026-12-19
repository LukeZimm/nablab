//! Turntable camera (z always up) looking at the centre of the box, perspective or orthographic (D-32).
//!
//! The camera works in *box space* (see [`crate::ranges`]). Rotating moves the camera; scrolling zooms the view by
//! changing [`Camera::distance`] (D-69), and Alt+scroll changes the axis ranges instead (D-28, D-69).
//! Screen coordinates are egui points relative to the viewport's top-left corner, y down.

use glam::{DMat4, DVec2, DVec3, DVec4};

/// Vertical field of view for perspective projection.
pub const FOV_Y: f64 = 30.0 * std::f64::consts::PI / 180.0;
/// Extra room around the box so tick labels fit.
pub const FIT_MARGIN: f64 = 1.05;
/// Limits of the zoom (camera-distance multiplier): from the box 6× smaller than fitting the view down to 200× larger.
pub const MIN_DISTANCE: f64 = 0.005;
pub const MAX_DISTANCE: f64 = 6.0;
/// Closest the perspective camera actually moves (as a distance multiplier); this keeps it outside the box. Zooming
/// in further magnifies the picture instead (D-70), so the near part of the graph isn't cut off by the camera.
pub const NEAREST_EYE: f64 = 0.4;
/// Radians of rotation per point dragged.
pub const ORBIT_SPEED: f64 = 0.008;

const DEFAULT_YAW: f64 = 30.0 * std::f64::consts::PI / 180.0;
const DEFAULT_PITCH: f64 = 22.0 * std::f64::consts::PI / 180.0;
const HALF_PI: f64 = std::f64::consts::FRAC_PI_2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Projection {
    #[default]
    Perspective,
    Orthographic,
}

/// Orientation and distance of the camera. The target is always the box centre.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Camera {
    /// Azimuth of the camera position, from +x towards +y.
    pub yaw: f64,
    /// Elevation of the camera position above the xy-plane, in `[-π/2, π/2]`.
    pub pitch: f64,
    /// Zoom as a distance multiplier: 1 = the box just fits the view, smaller = closer (the box looks bigger).
    pub distance: f64,
    pub projection: Projection,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: DEFAULT_YAW,
            pitch: DEFAULT_PITCH,
            distance: 1.0,
            projection: Projection::Perspective,
        }
    }
}

/// The six axis directions, for snapping the view (gizmo clicks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewDir {
    PosX,
    NegX,
    PosY,
    NegY,
    PosZ,
    NegZ,
}

impl Camera {
    /// Unit vector from the target towards the camera.
    pub fn back(&self) -> DVec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        DVec3::new(cp * cy, cp * sy, sp)
    }

    /// Screen-right direction (always horizontal: the turntable never rolls).
    pub fn right(&self) -> DVec3 {
        let (sy, cy) = self.yaw.sin_cos();
        DVec3::new(-sy, cy, 0.0)
    }

    /// Screen-up direction.
    pub fn up(&self) -> DVec3 {
        self.back().cross(self.right())
    }

    /// Rotates by a mouse drag of `(dx, dy)` points: horizontal spins about z, vertical tilts.
    pub fn orbit(&mut self, dx: f64, dy: f64) {
        if !(dx.is_finite() && dy.is_finite()) {
            return;
        }
        self.yaw = (self.yaw - dx * ORBIT_SPEED).rem_euclid(std::f64::consts::TAU);
        self.pitch = (self.pitch + dy * ORBIT_SPEED).clamp(-HALF_PI, HALF_PI);
    }

    /// Multiplies the camera distance (scroll, pinch, + / −; D-69), clamped. Below 1 the box overflows the view.
    pub fn dolly(&mut self, factor: f64) {
        if factor.is_finite() && factor > 0.0 {
            self.distance = (self.distance * factor).clamp(MIN_DISTANCE, MAX_DISTANCE);
        }
    }

    /// Resets orientation and distance, keeping the projection.
    pub fn reset(&mut self) {
        *self = Self {
            projection: self.projection,
            ..Self::default()
        };
    }

    /// Looks at the target from the given axis direction (e.g. `PosZ` = top view).
    pub fn snap(&mut self, from: ViewDir) {
        let (yaw, pitch) = match from {
            ViewDir::PosX => (0.0, 0.0),
            ViewDir::NegX => (std::f64::consts::PI, 0.0),
            ViewDir::PosY => (HALF_PI, 0.0),
            ViewDir::NegY => (-HALF_PI, 0.0),
            // Top/bottom views keep x pointing right-ish: look from just "south" of the axis.
            ViewDir::PosZ => (-HALF_PI, HALF_PI),
            ViewDir::NegZ => (-HALF_PI, -HALF_PI),
        };
        self.yaw = f64::rem_euclid(yaw, std::f64::consts::TAU);
        self.pitch = pitch;
    }

    /// Builds the matrices for a viewport of `size` points showing a box of radius `box_radius`.
    pub fn frame(&self, box_radius: f64, size: [f32; 2]) -> CameraFrame {
        let w = f64::from(size[0].max(1.0));
        let h = f64::from(size[1].max(1.0));
        let aspect = w / h;
        let r = box_radius.max(1e-6) * FIT_MARGIN;
        let back = self.back();
        let right = self.right();
        let up = back.cross(right);

        let (proj, eye, units_per_point) = match self.projection {
            Projection::Perspective => {
                let half_min = ((FOV_Y * 0.5).tan() * aspect.min(1.0)).atan();
                // The eye stops at NEAREST_EYE; closer zoom magnifies the image about the view centre.
                let eye_distance = self.distance.max(NEAREST_EYE);
                let magnify = eye_distance / self.distance;
                let dist = r / half_min.sin() * eye_distance;
                let near = (dist - r * 1.5).max(dist * 0.02);
                let far = dist + r * 1.5;
                let proj = DMat4::from_scale(DVec3::new(magnify, magnify, 1.0))
                    * perspective_rh(FOV_Y, aspect, near, far);
                let upp = 2.0 * dist * (FOV_Y * 0.5).tan() / h / magnify;
                (proj, back * dist, upp)
            }
            Projection::Orthographic => {
                let half_h = r * self.distance / aspect.min(1.0);
                let half_w = half_h * aspect;
                let dist = r * 4.0;
                let proj = orthographic_rh(half_w, half_h, dist - r * 2.0, dist + r * 2.0);
                (proj, back * dist, 2.0 * half_h / h)
            }
        };
        let cam_to_world = DMat4::from_cols(
            right.extend(0.0),
            up.extend(0.0),
            back.extend(0.0),
            eye.extend(1.0),
        );
        let view = cam_to_world.inverse();
        let view_proj = proj * view;
        CameraFrame {
            view_proj,
            inv_view_proj: view_proj.inverse(),
            size: DVec2::new(w, h),
            eye,
            right,
            up,
            back,
            units_per_point,
            orthographic: self.projection == Projection::Orthographic,
        }
    }
}

/// Right-handed perspective projection with wgpu's 0..1 depth range.
fn perspective_rh(fov_y: f64, aspect: f64, near: f64, far: f64) -> DMat4 {
    let f = 1.0 / (fov_y * 0.5).tan();
    let r = far / (near - far);
    DMat4::from_cols(
        DVec4::new(f / aspect, 0.0, 0.0, 0.0),
        DVec4::new(0.0, f, 0.0, 0.0),
        DVec4::new(0.0, 0.0, r, -1.0),
        DVec4::new(0.0, 0.0, r * near, 0.0),
    )
}

/// Right-handed symmetric orthographic projection with wgpu's 0..1 depth range.
fn orthographic_rh(half_w: f64, half_h: f64, near: f64, far: f64) -> DMat4 {
    let r = 1.0 / (near - far);
    DMat4::from_cols(
        DVec4::new(1.0 / half_w, 0.0, 0.0, 0.0),
        DVec4::new(0.0, 1.0 / half_h, 0.0, 0.0),
        DVec4::new(0.0, 0.0, r, 0.0),
        DVec4::new(0.0, 0.0, r * near, 1.0),
    )
}

/// Matrices and helpers for one frame of one viewport.
#[derive(Clone, Copy, Debug)]
pub struct CameraFrame {
    /// Box space → clip space (wgpu conventions: depth 0..1).
    pub view_proj: DMat4,
    pub inv_view_proj: DMat4,
    /// Viewport size in points.
    pub size: DVec2,
    pub eye: DVec3,
    pub right: DVec3,
    pub up: DVec3,
    pub back: DVec3,
    /// Box-space length of one screen point at the target's depth (used for panning).
    pub units_per_point: f64,
    pub orthographic: bool,
}

impl CameraFrame {
    /// Box-space point → screen point (y down) and NDC depth, or `None` if behind the camera.
    pub fn project(&self, p: DVec3) -> Option<(DVec2, f64)> {
        let c = self.view_proj * p.extend(1.0);
        if c.w <= 1e-12 {
            return None;
        }
        let ndc = c.truncate() / c.w;
        Some((
            DVec2::new(
                (ndc.x + 1.0) * 0.5 * self.size.x,
                (1.0 - ndc.y) * 0.5 * self.size.y,
            ),
            ndc.z,
        ))
    }

    /// Screen point + NDC depth → box-space point.
    pub fn unproject(&self, screen: DVec2, depth: f64) -> DVec3 {
        let ndc = DVec4::new(
            screen.x / self.size.x * 2.0 - 1.0,
            1.0 - screen.y / self.size.y * 2.0,
            depth,
            1.0,
        );
        let p = self.inv_view_proj * ndc;
        p.truncate() / p.w
    }

    /// Ray through a screen point: origin on the near plane and unit direction, in box space.
    pub fn ray(&self, screen: DVec2) -> (DVec3, DVec3) {
        let a = self.unproject(screen, 0.0);
        let b = self.unproject(screen, 1.0);
        (a, (b - a).normalize())
    }

    /// Where the ray through `screen` meets the plane through the box centre facing the camera.
    pub fn focal_point(&self, screen: DVec2) -> DVec3 {
        let (o, d) = self.ray(screen);
        let denom = d.dot(self.back);
        if denom.abs() < 1e-12 {
            return DVec3::ZERO;
        }
        o - d * (o.dot(self.back) / denom)
    }

    /// A screen-space drag of `(dx, dy)` points as a box-space displacement in the focal plane.
    pub fn drag_to_box(&self, dx: f64, dy: f64) -> DVec3 {
        (self.right * dx - self.up * dy) * self.units_per_point
    }

    /// Box → clip matrix as `f32` column-major array for the GPU.
    pub fn view_proj_f32(&self) -> [[f32; 4]; 4] {
        self.view_proj.as_mat4().to_cols_array_2d()
    }
}

#[cfg(test)]
mod tests {
    // REQ: UI-1
    use super::*;

    fn frames() -> Vec<CameraFrame> {
        let mut out = Vec::new();
        for projection in [Projection::Perspective, Projection::Orthographic] {
            for (yaw, pitch) in [
                (0.3, 0.4),
                (2.0, -0.7),
                (4.0, HALF_PI),
                (5.5, -HALF_PI),
                (0.0, 0.0),
            ] {
                for size in [[800.0, 600.0], [300.0, 900.0]] {
                    let cam = Camera {
                        yaw,
                        pitch,
                        distance: 1.0,
                        projection,
                    };
                    out.push(cam.frame(3f64.sqrt(), size));
                }
            }
        }
        out
    }

    #[test]
    fn project_unproject_round_trip() {
        for f in frames() {
            for p in [
                DVec3::ZERO,
                DVec3::new(1.0, -1.0, 1.0),
                DVec3::new(-0.3, 0.8, -1.0),
            ] {
                let (s, depth) = f.project(p).expect("in front of camera");
                let q = f.unproject(s, depth);
                assert!((p - q).length() < 1e-9, "{p} -> {q}");
            }
        }
    }

    #[test]
    fn whole_box_is_visible_and_in_front() {
        for f in frames() {
            for i in 0..8 {
                let c = DVec3::new(
                    if i & 1 == 0 { -1.0 } else { 1.0 },
                    if i & 2 == 0 { -1.0 } else { 1.0 },
                    if i & 4 == 0 { -1.0 } else { 1.0 },
                );
                let (s, depth) = f.project(c).expect("corner in front");
                assert!((0.0..=1.0).contains(&depth), "depth {depth}");
                assert!(
                    s.x >= 0.0 && s.x <= f.size.x && s.y >= 0.0 && s.y <= f.size.y,
                    "corner {c} at {s}"
                );
            }
        }
    }

    #[test]
    fn centre_projects_to_viewport_centre() {
        for f in frames() {
            let (s, _) = f.project(DVec3::ZERO).unwrap();
            assert!((s - f.size * 0.5).length() < 1e-6);
        }
    }

    #[test]
    fn turntable_keeps_z_up() {
        // REQ: UI-1 — the z axis always projects to a vertical screen line pointing up (unless viewed end-on).
        let mut cam = Camera::default();
        for step in 0..50 {
            cam.orbit(37.0, if step % 2 == 0 { 11.0 } else { -13.0 });
            if cam.pitch.abs() > 1.5 {
                continue;
            }
            let f = cam.frame(3f64.sqrt(), [640.0, 480.0]);
            let (a, _) = f.project(DVec3::ZERO).unwrap();
            let (b, _) = f.project(DVec3::Z * 0.5).unwrap();
            assert!((a.x - b.x).abs() < 1e-6, "z axis not vertical: {a} {b}");
            assert!(b.y < a.y, "z axis points down");
            assert!(f.right.z.abs() < 1e-12);
        }
    }

    #[test]
    fn pitch_is_clamped_and_views_straight_down_are_valid() {
        let mut cam = Camera::default();
        cam.orbit(0.0, 1e6);
        assert_eq!(cam.pitch, HALF_PI);
        let f = cam.frame(1.0, [100.0, 100.0]);
        assert!(f.view_proj.is_finite());
        cam.orbit(0.0, -1e6);
        assert_eq!(cam.pitch, -HALF_PI);
        cam.orbit(f64::NAN, 1.0);
        assert_eq!(cam.pitch, -HALF_PI);
    }

    #[test]
    fn default_view_has_x_left_y_right() {
        let f = Camera::default().frame(3f64.sqrt(), [800.0, 600.0]);
        let (o, _) = f.project(DVec3::ZERO).unwrap();
        let (x, _) = f.project(DVec3::X).unwrap();
        let (y, _) = f.project(DVec3::Y).unwrap();
        assert!(x.x < o.x && y.x > o.x);
    }

    #[test]
    fn snapping_views_along_axes() {
        let mut cam = Camera::default();
        cam.snap(ViewDir::PosZ);
        assert!((cam.back() - DVec3::Z).length() < 1e-12);
        cam.snap(ViewDir::NegX);
        assert!((cam.back() + DVec3::X).length() < 1e-12);
        cam.snap(ViewDir::PosY);
        assert!((cam.back() - DVec3::Y).length() < 1e-12);
        cam.reset();
        assert_eq!(cam, Camera::default());
    }

    #[test]
    fn dolly_is_clamped() {
        let mut cam = Camera::default();
        cam.dolly(0.0);
        cam.dolly(f64::NAN);
        assert_eq!(cam.distance, 1.0);
        cam.dolly(1e-9);
        assert_eq!(cam.distance, MIN_DISTANCE);
        cam.dolly(1e9);
        assert_eq!(cam.distance, MAX_DISTANCE);
        // Even fully zoomed in, the camera stays outside the box, so the whole box is in front of it.
        cam.dolly(1e-9);
        let f = cam.frame(3f64.sqrt(), [500.0, 500.0]);
        assert!(f.project(DVec3::splat(1.0)).is_some());
        assert!(f.eye.length() > 3f64.sqrt());
    }

    #[test]
    fn zooming_in_grows_the_box_smoothly_past_filling_the_view() {
        // REQ: D-69, D-70 — the box's size on screen is inversely proportional to the zoom distance, with no jump
        // where the camera stops moving and the picture is magnified instead; the view centre stays put.
        for projection in [Projection::Perspective, Projection::Orthographic] {
            let edge = |distance: f64| {
                let cam = Camera {
                    distance,
                    projection,
                    ..Camera::default()
                };
                let f = cam.frame(3f64.sqrt(), [600.0, 400.0]);
                let (c, _) = f.project(DVec3::ZERO).unwrap();
                assert!(
                    (c - f.size * 0.5).length() < 1e-6,
                    "centre stays at the view centre"
                );
                // A small segment at the centre, so perspective foreshortening doesn't matter.
                let (a, _) = f.project(DVec3::new(0.0, 0.0, -0.01)).unwrap();
                let (b, _) = f.project(DVec3::new(0.0, 0.0, 0.01)).unwrap();
                // Panning by units_per_point must still follow the mouse exactly.
                let d = f.drag_to_box(0.0, -10.0);
                let (p, _) = f.project(d).unwrap();
                assert!(
                    ((c - p).length() - 10.0).abs() < 1e-3,
                    "{projection:?} {distance}"
                );
                (a - b).length()
            };
            let at_one = edge(1.0);
            for d in [
                2.0,
                0.5,
                NEAREST_EYE * 1.001,
                NEAREST_EYE,
                NEAREST_EYE * 0.999,
                0.1,
                MIN_DISTANCE,
            ] {
                let ratio = edge(d) * d / at_one;
                assert!((ratio - 1.0).abs() < 0.02, "{projection:?} at {d}: {ratio}");
            }
        }
    }

    #[test]
    fn ray_passes_through_projected_point_and_focal_plane() {
        for f in frames() {
            let p = DVec3::new(0.4, -0.2, 0.7);
            let (s, _) = f.project(p).unwrap();
            let (o, d) = f.ray(s);
            let t = (p - o).dot(d);
            assert!((o + d * t - p).length() < 1e-8);
            let q = f.focal_point(s);
            assert!(q.dot(f.back).abs() < 1e-9);
            let (sq, _) = f.project(q).unwrap();
            assert!((sq - s).length() < 1e-6);
        }
    }

    #[test]
    fn dragging_moves_points_with_the_mouse() {
        for f in frames() {
            let d = f.drag_to_box(10.0, -4.0);
            let (a, _) = f.project(DVec3::ZERO).unwrap();
            let (b, _) = f.project(d).unwrap();
            assert!(
                ((b - a) - DVec2::new(10.0, -4.0)).length() < 1e-6,
                "{}",
                b - a
            );
        }
    }
}
