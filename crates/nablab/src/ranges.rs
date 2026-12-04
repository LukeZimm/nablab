//! Axis ranges (the visible box), the world ⇄ box mapping, zoom/pan of ranges and tick generation.
//!
//! The scene is drawn in *box space*: the visible ranges map onto a cube `[-1, 1]³` (D-29), or onto a box with true
//! proportions when the aspect ratio is locked. Zooming changes the ranges, not the camera (D-28).

use std::fmt;

/// Smallest and largest allowed range widths. Beyond these, f32 GPU coordinates and tick labels break down.
pub const MIN_WIDTH: f64 = 1e-9;
pub const MAX_WIDTH: f64 = 1e12;

/// Default range on every axis (D-32).
pub const DEFAULT_HALF: f64 = 10.0;

/// Why a typed axis range was rejected (REQ: IN-6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeError {
    NotFinite,
    MinNotBelowMax,
    TooSmall,
    TooLarge,
}

impl fmt::Display for RangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotFinite => "limits must be finite numbers",
            Self::MinNotBelowMax => "the lower limit must be less than the upper limit",
            Self::TooSmall => "range is too small to display",
            Self::TooLarge => "range is too large to display",
        })
    }
}

/// A validated interval `min < max` for one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisRange {
    min: f64,
    max: f64,
}

impl AxisRange {
    pub fn new(min: f64, max: f64) -> Result<Self, RangeError> {
        if !min.is_finite() || !max.is_finite() {
            return Err(RangeError::NotFinite);
        }
        if min >= max {
            return Err(RangeError::MinNotBelowMax);
        }
        let w = max - min;
        if w < MIN_WIDTH {
            return Err(RangeError::TooSmall);
        }
        if w > MAX_WIDTH || !w.is_finite() {
            return Err(RangeError::TooLarge);
        }
        Ok(Self { min, max })
    }

    pub fn min(&self) -> f64 {
        self.min
    }
    pub fn max(&self) -> f64 {
        self.max
    }
    pub fn center(&self) -> f64 {
        0.5 * (self.min + self.max)
    }
    pub fn half(&self) -> f64 {
        0.5 * (self.max - self.min)
    }
    pub fn width(&self) -> f64 {
        self.max - self.min
    }
    pub fn contains(&self, v: f64) -> bool {
        self.min <= v && v <= self.max
    }
}

impl Default for AxisRange {
    fn default() -> Self {
        Self {
            min: -DEFAULT_HALF,
            max: DEFAULT_HALF,
        }
    }
}

/// The visible region: one range per axis plus the aspect-ratio lock (D-29).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ViewBox {
    pub ranges: [AxisRange; 3],
    /// When true the box has true proportions (largest axis spans `[-1, 1]`); otherwise it is always a cube.
    pub lock_aspect: bool,
}

impl ViewBox {
    /// Half-extents of the drawn box in box space.
    pub fn box_scale(&self) -> [f64; 3] {
        if !self.lock_aspect {
            return [1.0; 3];
        }
        let h = self.ranges.map(|r| r.half());
        let m = h[0].max(h[1]).max(h[2]);
        h.map(|v| v / m)
    }

    /// Radius of the sphere enclosing the drawn box (used to fit the camera).
    pub fn box_radius(&self) -> f64 {
        let s = self.box_scale();
        (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt()
    }

    /// World (math) coordinates → box space.
    pub fn to_box(&self, w: [f64; 3]) -> [f64; 3] {
        let s = self.box_scale();
        std::array::from_fn(|i| (w[i] - self.ranges[i].center()) / self.ranges[i].half() * s[i])
    }

    /// Box space → world coordinates.
    pub fn from_box(&self, b: [f64; 3]) -> [f64; 3] {
        let s = self.box_scale();
        std::array::from_fn(|i| self.ranges[i].center() + b[i] / s[i] * self.ranges[i].half())
    }

    /// A displacement in box space → the same displacement in world units.
    pub fn box_delta_to_world(&self, d: [f64; 3]) -> [f64; 3] {
        let s = self.box_scale();
        std::array::from_fn(|i| d[i] / s[i] * self.ranges[i].half())
    }

    /// Affine map world → box as per-axis `scale` and `offset` (`b = w * scale + offset`), for shaders.
    pub fn world_to_box_affine(&self) -> ([f64; 3], [f64; 3]) {
        let s = self.box_scale();
        let scale: [f64; 3] = std::array::from_fn(|i| s[i] / self.ranges[i].half());
        let offset: [f64; 3] = std::array::from_fn(|i| -self.ranges[i].center() * scale[i]);
        (scale, offset)
    }

    /// Affine map from the normalised frame of a mesh computed over `domain` (each axis of `domain` spans
    /// `[-1, 1]`) to the current box: `b = p * scale + offset`.
    pub fn frame_to_box(&self, domain: &[[f64; 2]; 3]) -> ([f64; 3], [f64; 3]) {
        let s = self.box_scale();
        let mut scale = [0.0; 3];
        let mut offset = [0.0; 3];
        for i in 0..3 {
            let (c_m, h_m) = (
                0.5 * (domain[i][0] + domain[i][1]),
                0.5 * (domain[i][1] - domain[i][0]),
            );
            let (c, h) = (self.ranges[i].center(), self.ranges[i].half());
            scale[i] = h_m / h * s[i];
            offset[i] = (c_m - c) / h * s[i];
        }
        (scale, offset)
    }

    /// The ranges as plain `[min, max]` pairs.
    pub fn as_array(&self) -> [[f64; 2]; 3] {
        self.ranges.map(|r| [r.min, r.max])
    }

    /// Scales every range by `factor` about the world point `anchor` (D-28). `factor < 1` zooms in.
    /// The factor is reduced if a range would leave the allowed width; returns the factor actually applied.
    pub fn zoom_about(&mut self, anchor: [f64; 3], factor: f64) -> f64 {
        if !factor.is_finite() || factor <= 0.0 || !anchor.iter().all(|a| a.is_finite()) {
            return 1.0;
        }
        let mut f = factor;
        for r in &self.ranges {
            let w = r.width();
            f = f.clamp(MIN_WIDTH * 1.0001 / w, MAX_WIDTH * 0.9999 / w);
        }
        let new: Option<[AxisRange; 3]> = (|| {
            let mut out = self.ranges;
            for (i, r) in self.ranges.iter().enumerate() {
                let a = anchor[i];
                out[i] = AxisRange::new(a + (r.min - a) * f, a + (r.max - a) * f).ok()?;
            }
            Some(out)
        })();
        match new {
            Some(r) => {
                self.ranges = r;
                f
            }
            None => 1.0,
        }
    }

    /// Shifts every range by `delta` (world units). Ignored if any result would be invalid.
    pub fn translate(&mut self, delta: [f64; 3]) {
        let mut out = self.ranges;
        for (i, r) in self.ranges.iter().enumerate() {
            match AxisRange::new(r.min + delta[i], r.max + delta[i]) {
                Ok(n) => out[i] = n,
                Err(_) => return,
            }
        }
        self.ranges = out;
    }
}

/// A "nice" step (1, 2 or 5 × 10ᵏ) giving about `target` intervals over `width`.
pub fn nice_step(width: f64, target: usize) -> f64 {
    let raw = width / target.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    let nice = if norm < 1.5 {
        1.0
    } else if norm < 3.5 {
        2.0
    } else if norm < 7.5 {
        5.0
    } else {
        10.0
    };
    nice * mag
}

/// Tick positions (multiples of a nice step) inside the range, and the step.
pub fn ticks(range: AxisRange, target: usize) -> (f64, Vec<f64>) {
    let step = nice_step(range.width(), target);
    let first = (range.min / step).ceil() as i64;
    let last = (range.max / step).floor() as i64;
    let vals = (first..=last)
        .map(|k| {
            let v = k as f64 * step;
            if v.abs() < step * 1e-9 { 0.0 } else { v }
        })
        .collect();
    (step, vals)
}

/// Formats a tick value with just enough decimals for its step (no `-0`).
pub fn format_tick(v: f64, step: f64) -> String {
    let decimals = (-step.log10().floor()).max(0.0) as usize;
    if v.abs() < step * 1e-9 {
        return "0".into();
    }
    if v.abs() >= 1e6 || (v != 0.0 && v.abs() < 1e-4) {
        // Mantissa digits follow the step relative to the value.
        let digits = ((v.abs().log10() - step.log10()).floor().max(0.0)) as usize;
        let s = format!("{v:.digits$e}");
        return s.replace('-', "\u{2212}");
    }
    format!("{v:.decimals$}").replace('-', "\u{2212}")
}

#[cfg(test)]
mod tests {
    // REQ: IN-6, UI-1 (D-28, D-29, D-32)
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * (1.0 + a.abs().max(b.abs()))
    }

    #[test]
    fn default_ranges_are_minus_ten_to_ten() {
        let v = ViewBox::default();
        for r in v.ranges {
            assert_eq!((r.min(), r.max()), (-10.0, 10.0));
        }
        assert!(!v.lock_aspect);
    }

    #[test]
    fn invalid_ranges_are_rejected() {
        assert_eq!(AxisRange::new(1.0, 1.0), Err(RangeError::MinNotBelowMax));
        assert_eq!(AxisRange::new(2.0, 1.0), Err(RangeError::MinNotBelowMax));
        assert_eq!(AxisRange::new(f64::NAN, 1.0), Err(RangeError::NotFinite));
        assert_eq!(
            AxisRange::new(0.0, f64::INFINITY),
            Err(RangeError::NotFinite)
        );
        assert_eq!(AxisRange::new(0.0, 1e-12), Err(RangeError::TooSmall));
        assert_eq!(AxisRange::new(-1e13, 1e13), Err(RangeError::TooLarge));
        assert!(AxisRange::new(0.0, 10.0).is_ok());
        assert!(AxisRange::new(-500.0, 500.0).is_ok());
        for e in [
            RangeError::NotFinite,
            RangeError::MinNotBelowMax,
            RangeError::TooSmall,
            RangeError::TooLarge,
        ] {
            assert!(!e.to_string().is_empty());
        }
    }

    #[test]
    fn box_mapping_round_trips() {
        let mut v = ViewBox {
            ranges: [
                AxisRange::new(0.0, 10.0).unwrap(),
                AxisRange::new(-500.0, 500.0).unwrap(),
                AxisRange::new(-1.0, 3.0).unwrap(),
            ],
            lock_aspect: false,
        };
        for lock in [false, true] {
            v.lock_aspect = lock;
            let w = [2.5, -100.0, 0.5];
            let back = v.from_box(v.to_box(w));
            assert!((0..3).all(|i| close(back[i], w[i])), "{back:?}");
            // corners map to the box corners
            let c = v.to_box([10.0, 500.0, 3.0]);
            assert!((0..3).all(|i| close(c[i], v.box_scale()[i])));
            // affine form agrees
            let (s, o) = v.world_to_box_affine();
            let b = v.to_box(w);
            assert!((0..3).all(|i| close(w[i] * s[i] + o[i], b[i])));
        }
    }

    #[test]
    fn cube_unless_aspect_locked() {
        let mut v = ViewBox {
            ranges: [
                AxisRange::new(-10.0, 10.0).unwrap(),
                AxisRange::new(-5.0, 5.0).unwrap(),
                AxisRange::new(0.0, 2.0).unwrap(),
            ],
            lock_aspect: false,
        };
        assert_eq!(v.box_scale(), [1.0, 1.0, 1.0]);
        v.lock_aspect = true;
        assert_eq!(v.box_scale(), [1.0, 0.5, 0.1]);
    }

    #[test]
    fn zoom_keeps_anchor_fixed_in_box_space() {
        let mut v = ViewBox::default();
        let anchor = [3.0, -2.0, 7.0];
        let before = v.to_box(anchor);
        let f = v.zoom_about(anchor, 0.5);
        assert_eq!(f, 0.5);
        let after = v.to_box(anchor);
        assert!((0..3).all(|i| close(before[i], after[i])));
        assert!(close(v.ranges[0].width(), 10.0));
        // zoom out again restores
        v.zoom_about(anchor, 2.0);
        assert!(close(v.ranges[0].min(), -10.0) && close(v.ranges[2].max(), 10.0));
    }

    #[test]
    fn zoom_is_clamped_and_rejects_garbage() {
        let mut v = ViewBox::default();
        assert_eq!(v.zoom_about([0.0; 3], f64::NAN), 1.0);
        assert_eq!(v.zoom_about([0.0; 3], -1.0), 1.0);
        assert_eq!(v.zoom_about([f64::INFINITY, 0.0, 0.0], 0.5), 1.0);
        for _ in 0..200 {
            v.zoom_about([0.0; 3], 0.01);
        }
        assert!(v.ranges.iter().all(|r| r.width() >= MIN_WIDTH));
        for _ in 0..400 {
            v.zoom_about([0.0; 3], 100.0);
        }
        assert!(v.ranges.iter().all(|r| r.width() <= MAX_WIDTH));
    }

    #[test]
    fn translate_shifts_ranges() {
        let mut v = ViewBox::default();
        v.translate([1.0, -2.0, 0.5]);
        assert_eq!(v.ranges[0].min(), -9.0);
        assert_eq!(v.ranges[1].max(), 8.0);
        let before = v;
        v.translate([f64::NAN, 0.0, 0.0]);
        assert_eq!(v, before);
    }

    #[test]
    fn mesh_frame_maps_onto_current_box() {
        // A mesh computed for the old ranges must land where the same world points are now.
        let mut v = ViewBox::default();
        let old = v.as_array();
        v.zoom_about([2.0, 1.0, -3.0], 0.5);
        v.translate([1.0, 0.0, 0.5]);
        for lock in [false, true] {
            v.lock_aspect = lock;
            let (scale, offset) = v.frame_to_box(&old);
            for w in [[0.0, 0.0, 0.0], [3.0, -4.0, 9.0]] {
                let p: [f64; 3] = std::array::from_fn(|i| {
                    (w[i] - 0.5 * (old[i][0] + old[i][1])) / (0.5 * (old[i][1] - old[i][0]))
                });
                let b: [f64; 3] = std::array::from_fn(|i| p[i] * scale[i] + offset[i]);
                let want = v.to_box(w);
                assert!((0..3).all(|i| close(b[i], want[i])), "{b:?} vs {want:?}");
            }
        }
    }

    #[test]
    fn nice_ticks() {
        let (step, t) = ticks(AxisRange::default(), 5);
        assert_eq!(step, 5.0);
        assert_eq!(t, vec![-10.0, -5.0, 0.0, 5.0, 10.0]);
        let (step, t) = ticks(AxisRange::new(0.0, 1.0).unwrap(), 5);
        assert!(close(step, 0.2));
        assert_eq!(t.len(), 6);
        let (step, _) = ticks(AxisRange::new(-500.0, 500.0).unwrap(), 5);
        assert_eq!(step, 200.0);
        let (_, t) = ticks(AxisRange::new(0.13, 0.17).unwrap(), 5);
        assert!(!t.is_empty() && t.iter().all(|v| (0.13..=0.17).contains(v)));
        for w in [1e-8, 3e-3, 0.7, 13.0, 4e4, 9e11] {
            let s = nice_step(w, 5);
            let n = w / s;
            assert!((2.0..=10.0).contains(&n), "width {w}: step {s}");
        }
    }

    #[test]
    fn tick_labels() {
        assert_eq!(format_tick(5.0, 5.0), "5");
        assert_eq!(format_tick(-10.0, 5.0), "\u{2212}10");
        assert_eq!(format_tick(0.2, 0.2), "0.2");
        assert_eq!(format_tick(-1e-17, 0.2), "0");
        assert_eq!(format_tick(0.25, 0.05), "0.25");
        assert_eq!(format_tick(2e6, 1e6), "2e6");
    }
}
