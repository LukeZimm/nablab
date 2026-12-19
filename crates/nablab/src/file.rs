//! Saved graphs (REQ: UI-9, D-15): a versioned JSON format, kept separate from the runtime types so either can change
//! without breaking the other. Unknown fields are ignored and missing ones take their defaults, so older files keep
//! loading; a file from a newer format version is refused with a clear message.

use eframe::egui::Color32;
use serde::{Deserialize, Serialize};

use crate::camera::{Camera, Projection};
use crate::ranges::{AxisRange, ViewBox};
use crate::state::{DEFAULT_OPACITY, Display, Document, ExprRow, PALETTE, ProjectionMode, Shading};
use crate::views::layout::SavedLayout;

/// Value of the `format` field.
pub const FORMAT: &str = "nablab";
/// Current format version (bump on incompatible changes; add a migration in [`from_json`]).
pub const VERSION: u32 = 1;
/// Suggested file extension.
pub const EXTENSION: &str = "json";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct GraphFile {
    pub format: String,
    pub version: u32,
    pub expressions: Vec<ExprFile>,
    pub view: ViewFile,
    pub camera: CameraFile,
    pub display: DisplayFile,
    /// Docked views (D-37); absent = the main 3D view only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<SavedLayout>,
}

impl Default for GraphFile {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            expressions: Vec::new(),
            view: ViewFile::default(),
            camera: CameraFile::default(),
            display: DisplayFile::default(),
            layout: None,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct ExprFile {
    pub text: String,
    /// `#rrggbb`; empty or invalid = the palette colour for the row's position.
    pub color: String,
    pub visible: bool,
    pub opacity: f32,
    pub mesh_lines: bool,
    pub shading: ShadingFile,
    /// Parameter bounds `[[t_lo, t_hi], [u_lo, u_hi]]` as typed; empty = default.
    #[serde(skip_serializing_if = "is_default")]
    pub bounds: [[String; 2]; 2],
    /// Slice rows: offset of the plane along its normal.
    #[serde(skip_serializing_if = "is_default")]
    pub slice_offset: f64,
    #[serde(skip_serializing_if = "is_default")]
    pub projection: ProjectionFile,
    /// Learning tools turned on for the row (D-41).
    #[serde(skip_serializing_if = "is_default")]
    pub tools: ToolsFile,
    /// Parameter rows: the slider's range, step and speed (D-58); the value is in `text`.
    #[serde(skip_serializing_if = "is_default")]
    pub slider: SliderFile,
    /// Vector-field rows: arrow density, arrows only on slices, flow-line starts (D-83, D-84).
    #[serde(skip_serializing_if = "is_default")]
    pub field: FieldFile,
}

/// Saved [`FieldOptions`](crate::fields::FieldOptions).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct FieldFile {
    pub density: u32,
    #[serde(skip_serializing_if = "is_default")]
    pub only_on_slices: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flows: Vec<[f64; 3]>,
}

impl Default for FieldFile {
    fn default() -> Self {
        Self {
            density: crate::fields::DEFAULT_DENSITY,
            only_on_slices: false,
            flows: Vec::new(),
        }
    }
}

/// Saved [`Slider`](crate::state::Slider) settings (empty = default).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct SliderFile {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub min: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub max: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub step: String,
    pub speed: f64,
}

impl Default for SliderFile {
    fn default() -> Self {
        Self {
            min: String::new(),
            max: String::new(),
            step: String::new(),
            speed: 1.0,
        }
    }
}

/// Saved [`RowTools`](crate::learn::RowTools); the constraint row is stored by its position in the list.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(default)]
pub struct ToolsFile {
    #[serde(skip_serializing_if = "is_default")]
    pub contours: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub gradient_field: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub critical_points: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub constraint: Option<usize>,
}

impl Default for ExprFile {
    fn default() -> Self {
        Self {
            text: String::new(),
            color: String::new(),
            visible: true,
            opacity: DEFAULT_OPACITY,
            mesh_lines: true,
            shading: ShadingFile::Auto,
            bounds: Default::default(),
            slice_offset: 0.0,
            projection: ProjectionFile::None,
            tools: ToolsFile::default(),
            slider: SliderFile::default(),
            field: FieldFile::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ShadingFile {
    #[default]
    Auto,
    Flat,
    Lit,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProjectionFile {
    #[default]
    None,
    Shadow,
    Contours,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct ViewFile {
    pub x: [f64; 2],
    pub y: [f64; 2],
    pub z: [f64; 2],
    pub lock_aspect: bool,
}

impl Default for ViewFile {
    fn default() -> Self {
        Self::from(&ViewBox::default())
    }
}

impl From<&ViewBox> for ViewFile {
    fn from(v: &ViewBox) -> Self {
        let r = v.ranges.map(|r| [r.min(), r.max()]);
        Self {
            x: r[0],
            y: r[1],
            z: r[2],
            lock_aspect: v.lock_aspect,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct CameraFile {
    /// Azimuth in degrees, from +x towards +y.
    pub azimuth: f64,
    /// Elevation in degrees above the xy-plane.
    pub elevation: f64,
    /// 1 = the box just fits the view.
    pub distance: f64,
    pub orthographic: bool,
}

impl Default for CameraFile {
    fn default() -> Self {
        Self::from(&Camera::default())
    }
}

impl From<&Camera> for CameraFile {
    fn from(c: &Camera) -> Self {
        Self {
            azimuth: round(c.yaw.to_degrees()),
            elevation: round(c.pitch.to_degrees()),
            distance: round(c.distance),
            orthographic: c.projection == Projection::Orthographic,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct DisplayFile {
    #[serde(rename = "box")]
    pub show_box: bool,
    pub labels: bool,
    pub axes: bool,
    pub grid: bool,
    pub intersections: bool,
    pub lit: bool,
}

impl Default for DisplayFile {
    fn default() -> Self {
        Self::from(&Display::default())
    }
}

impl From<&Display> for DisplayFile {
    fn from(d: &Display) -> Self {
        Self {
            show_box: d.show_box,
            labels: d.show_labels,
            axes: d.show_axes,
            grid: d.show_grid,
            intersections: d.show_intersections,
            lit: d.lit,
        }
    }
}

/// Why a file could not be opened (shown to the user).
#[derive(Debug, Clone, PartialEq)]
pub enum LoadError {
    /// Not JSON, or JSON of the wrong shape.
    Syntax(String),
    /// JSON, but not a Nablab graph.
    NotAGraph,
    /// Saved by a newer Nablab.
    TooNew(u32),
    /// A value is out of range.
    Invalid(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Syntax(e) => write!(f, "not a readable graph file ({e})"),
            Self::NotAGraph => f.write_str("this JSON file is not a Nablab graph"),
            Self::TooNew(v) => write!(
                f,
                "this graph was saved by a newer version of Nablab (format {v}); please update"
            ),
            Self::Invalid(e) => write!(f, "the file has an invalid value: {e}"),
        }
    }
}

impl std::error::Error for LoadError {}

/// The saved form of a document, its main 3D view's camera and the view layout.
pub fn to_file(doc: &Document, camera: &Camera, layout: Option<&SavedLayout>) -> GraphFile {
    GraphFile {
        format: FORMAT.into(),
        version: VERSION,
        expressions: doc
            .rows
            .iter()
            .map(|r| ExprFile {
                text: r.text.clone(),
                color: hex(r.color),
                visible: r.visible,
                opacity: r.opacity,
                mesh_lines: r.show_lines,
                shading: match r.shading {
                    Shading::Auto => ShadingFile::Auto,
                    Shading::Flat => ShadingFile::Flat,
                    Shading::Lit => ShadingFile::Lit,
                },
                bounds: r.bounds.clone(),
                slice_offset: r.slice_shift,
                projection: match r.projection {
                    ProjectionMode::None => ProjectionFile::None,
                    ProjectionMode::Shadow => ProjectionFile::Shadow,
                    ProjectionMode::Contours => ProjectionFile::Contours,
                },
                tools: ToolsFile {
                    contours: r.tools.contours,
                    gradient_field: r.tools.gradient_field,
                    critical_points: r.tools.critical_points,
                    constraint: r
                        .tools
                        .constraint
                        .and_then(|c| doc.rows.iter().position(|o| o.id == c)),
                },
                slider: SliderFile {
                    min: r.slider.min.clone(),
                    max: r.slider.max.clone(),
                    step: r.slider.step.clone(),
                    speed: r.slider.speed,
                },
                field: FieldFile {
                    density: r.field.density,
                    only_on_slices: r.field.only_on_slices,
                    flows: r.field.flows.clone(),
                },
            })
            .collect(),
        view: ViewFile::from(&doc.view_box),
        camera: CameraFile::from(camera),
        display: DisplayFile::from(&doc.display),
        layout: layout.cloned(),
    }
}

/// Pretty-printed JSON of a document, camera and layout.
pub fn to_json(doc: &Document, camera: &Camera, layout: Option<&SavedLayout>) -> String {
    // Serialising plain data with string keys cannot fail.
    serde_json::to_string_pretty(&to_file(doc, camera, layout)).unwrap_or_default()
}

/// What a graph file holds once loaded.
pub type Loaded = (Document, Camera, Option<SavedLayout>);

/// Rebuilds a document, camera and layout from a saved file.
pub fn from_file(file: &GraphFile) -> Result<Loaded, LoadError> {
    if file.format != FORMAT {
        return Err(LoadError::NotAGraph);
    }
    if file.version > VERSION {
        return Err(LoadError::TooNew(file.version));
    }
    let range = |name: &str, r: [f64; 2]| {
        AxisRange::new(r[0], r[1]).map_err(|e| LoadError::Invalid(format!("{name} range: {e}")))
    };
    let view_box = ViewBox {
        ranges: [
            range("x", file.view.x)?,
            range("y", file.view.y)?,
            range("z", file.view.z)?,
        ],
        lock_aspect: file.view.lock_aspect,
    };
    let rows = file
        .expressions
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let mut r = ExprRow::new(i as u64, &e.text);
            r.color = parse_hex(&e.color).unwrap_or(PALETTE[i % PALETTE.len()]);
            r.visible = e.visible;
            r.opacity = if e.opacity.is_finite() {
                e.opacity.clamp(0.0, 1.0)
            } else {
                DEFAULT_OPACITY
            };
            r.show_lines = e.mesh_lines;
            r.shading = match e.shading {
                ShadingFile::Auto => Shading::Auto,
                ShadingFile::Flat => Shading::Flat,
                ShadingFile::Lit => Shading::Lit,
            };
            r.bounds = e.bounds.clone();
            r.slice_shift = if e.slice_offset.is_finite() {
                e.slice_offset
            } else {
                0.0
            };
            r.projection = match e.projection {
                ProjectionFile::None => ProjectionMode::None,
                ProjectionFile::Shadow => ProjectionMode::Shadow,
                ProjectionFile::Contours => ProjectionMode::Contours,
            };
            // Loaded rows' ids are their positions.
            let n = file.expressions.len();
            r.tools = crate::learn::RowTools {
                contours: e.tools.contours,
                gradient_field: e.tools.gradient_field,
                critical_points: e.tools.critical_points,
                constraint: e
                    .tools
                    .constraint
                    .filter(|&c| c < n && c != i)
                    .map(|c| c as u64),
            };
            r.slider = crate::state::Slider {
                min: e.slider.min.clone(),
                max: e.slider.max.clone(),
                step: e.slider.step.clone(),
                speed: if e.slider.speed.is_finite() && e.slider.speed > 0.0 {
                    e.slider.speed.min(16.0)
                } else {
                    1.0
                },
                ..Default::default()
            };
            let range = crate::fields::DENSITY_RANGE;
            r.field = crate::fields::FieldOptions {
                density: e.field.density.clamp(*range.start(), *range.end()),
                only_on_slices: e.field.only_on_slices,
                flows: e
                    .field
                    .flows
                    .iter()
                    .copied()
                    .filter(|p| p.iter().all(|c| c.is_finite()))
                    .take(crate::fields::MAX_FLOWS)
                    .collect(),
            };
            r
        })
        .collect();
    let d = &file.display;
    let display = Display {
        show_box: d.show_box,
        show_labels: d.labels,
        show_axes: d.axes,
        show_grid: d.grid,
        show_intersections: d.intersections,
        lit: d.lit,
        ..Display::default()
    };
    let c = &file.camera;
    let defaults = Camera::default();
    let finite = |v: f64, default: f64| if v.is_finite() { v } else { default };
    let camera = Camera {
        yaw: finite(c.azimuth, defaults.yaw.to_degrees()).to_radians(),
        pitch: finite(c.elevation, defaults.pitch.to_degrees())
            .clamp(-90.0, 90.0)
            .to_radians(),
        distance: if c.distance.is_finite() && c.distance > 0.0 {
            c.distance.clamp(0.05, 50.0)
        } else {
            1.0
        },
        projection: if c.orthographic {
            Projection::Orthographic
        } else {
            Projection::Perspective
        },
    };
    Ok((
        Document::from_parts(rows, view_box, display),
        camera,
        file.layout.clone(),
    ))
}

/// Parses a saved graph.
pub fn from_json(text: &str) -> Result<Loaded, LoadError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| LoadError::Syntax(e.to_string()))?;
    if value.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
        return Err(LoadError::NotAGraph);
    }
    let file: GraphFile =
        serde_json::from_value(value).map_err(|e| LoadError::Syntax(e.to_string()))?;
    from_file(&file)
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// Rounds to 6 decimals so saved files stay readable.
fn round(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn parse_hex(s: &str) -> Option<Color32> {
    let h = s.trim().strip_prefix('#')?;
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some(Color32::from_rgb(byte(0)?, byte(2)?, byte(4)?))
}

#[cfg(test)]
mod tests {
    // REQ: UI-9, D-41 (row tools are saved), D-58 (slider settings are saved), D-84 (field options are saved)
    use super::*;

    fn sample() -> (Document, Camera) {
        let mut doc = Document::default();
        doc.rows[0].text = "z = x^2 - y^2".into();
        let id = doc.push_row("(cos t, sin t, t/5)");
        let r = doc.row_mut(id).unwrap();
        r.bounds[0] = ["0".into(), "4pi".into()];
        r.color = Color32::from_rgb(1, 2, 3);
        r.visible = false;
        let id = doc.push_row("slice z = 1");
        let r = doc.row_mut(id).unwrap();
        r.slice_shift = 0.5;
        r.projection = ProjectionMode::Contours;
        r.shading = Shading::Lit;
        r.opacity = 0.4;
        r.show_lines = false;
        doc.rows[0].tools.critical_points = true;
        doc.rows[0].tools.constraint = Some(id);
        let id = doc.push_row("a = 2");
        let r = doc.row_mut(id).unwrap();
        r.slider.min = "0".into();
        r.slider.max = "2pi".into();
        r.slider.step = "0.5".into();
        r.slider.speed = 2.0;
        let id = doc.push_row("F(x, y, z) = (-y, x, 1)");
        let r = doc.row_mut(id).unwrap();
        r.field.density = 5;
        r.field.only_on_slices = true;
        r.field.flows = vec![[1.0, 2.0, -0.5]];
        doc.view_box.ranges[2] = AxisRange::new(-3.0, 7.0).unwrap();
        doc.view_box.lock_aspect = true;
        doc.display.show_grid = false;
        doc.display.lit = true;
        let camera = Camera {
            yaw: 1.0,
            pitch: -0.3,
            distance: 1.5,
            projection: Projection::Orthographic,
        };
        (doc, camera)
    }

    fn same(a: &Document, b: &Document) {
        assert_eq!(a.rows.len(), b.rows.len());
        for (x, y) in a.rows.iter().zip(&b.rows) {
            assert_eq!(x.text, y.text);
            assert_eq!(x.color, y.color);
            assert_eq!(x.visible, y.visible);
            assert_eq!(x.opacity, y.opacity);
            assert_eq!(x.show_lines, y.show_lines);
            assert_eq!(x.shading, y.shading);
            assert_eq!(x.bounds, y.bounds);
            assert_eq!(x.slice_shift, y.slice_shift);
            assert_eq!(x.projection, y.projection);
            assert_eq!(x.field, y.field);
            assert_eq!(x.slider, y.slider);
            assert_eq!(x.tools.contours, y.tools.contours);
            assert_eq!(x.tools.critical_points, y.tools.critical_points);
            let pos = |d: &Document, c: Option<u64>| {
                c.and_then(|c| d.rows.iter().position(|r| r.id == c))
            };
            assert_eq!(pos(a, x.tools.constraint), pos(b, y.tools.constraint));
        }
        assert_eq!(a.view_box, b.view_box);
        assert_eq!(a.display, b.display);
    }

    #[test]
    fn save_then_load_round_trips() {
        let (doc, camera) = sample();
        let json = to_json(&doc, &camera, None);
        let (back, cam, layout) = from_json(&json).unwrap();
        assert!(layout.is_none());
        same(&doc, &back);
        assert!((cam.yaw - camera.yaw).abs() < 1e-6);
        assert!((cam.pitch - camera.pitch).abs() < 1e-6);
        assert!((cam.distance - camera.distance).abs() < 1e-6);
        assert_eq!(cam.projection, camera.projection);
        // Saving again gives the same text.
        assert_eq!(to_json(&back, &cam, None), json);
    }

    #[test]
    fn file_is_readable_json() {
        let (doc, camera) = sample();
        let json = to_json(&doc, &camera, None);
        assert!(json.contains("\"format\": \"nablab\""), "{json}");
        assert!(json.contains("\"text\": \"z = x^2 - y^2\""));
        assert!(json.contains("\"color\": \"#010203\""));
        assert!(json.contains("\"projection\": \"contours\""));
        assert!(json.contains("\"4pi\""));
        // Defaults are left out of rows that don't use them.
        let first = json.split("\"text\"").nth(1).unwrap();
        let first = first.split('}').next().unwrap();
        assert!(
            !first.contains("slice_offset") && !first.contains("bounds"),
            "{first}"
        );
    }

    #[test]
    fn missing_fields_take_defaults_and_unknown_ones_are_ignored() {
        let (doc, _, _) = from_json(
            r#"{"format":"nablab","version":1,"expressions":[{"text":"z = x"},{"text":"x^2+y^2+z^2=4","color":"bad","future":1}],"later":true}"#,
        )
        .unwrap();
        assert_eq!(doc.rows.len(), 2);
        assert_eq!(doc.rows[0].color, PALETTE[0]);
        assert_eq!(doc.rows[1].color, PALETTE[1]);
        assert!(doc.rows[1].visible && doc.rows[1].show_lines);
        assert_eq!(doc.view_box, ViewBox::default());
        assert_eq!(doc.display, Display::default());
        // An empty graph still has one row to type in.
        let (doc, _, _) = from_json(r#"{"format":"nablab"}"#).unwrap();
        assert_eq!(doc.rows.len(), 1);
    }

    #[test]
    fn bad_files_are_refused_with_reasons() {
        assert!(matches!(from_json("not json"), Err(LoadError::Syntax(_))));
        assert!(matches!(from_json(r#"{"a":1}"#), Err(LoadError::NotAGraph)));
        assert!(matches!(from_json("[1, 2]"), Err(LoadError::NotAGraph)));
        assert_eq!(
            from_json(r#"{"format":"nablab","version":99}"#).err(),
            Some(LoadError::TooNew(99))
        );
        let e = from_json(r#"{"format":"nablab","view":{"x":[5,1]}}"#).unwrap_err();
        assert!(e.to_string().contains("x range"), "{e}");
        assert!(matches!(
            from_json(r#"{"format":"nablab","expressions":[{"text":1}]}"#),
            Err(LoadError::Syntax(_))
        ));
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let (doc, cam, _) = from_json(
            r#"{"format":"nablab","expressions":[{"text":"z=x","opacity":7}],"camera":{"elevation":400,"distance":-1}}"#,
        )
        .unwrap();
        assert_eq!(doc.rows[0].opacity, 1.0);
        assert!((cam.pitch - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert_eq!(cam.distance, 1.0);
    }

    #[test]
    fn colours_round_trip_as_hex() {
        for c in PALETTE {
            assert_eq!(parse_hex(&hex(c)), Some(c));
        }
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("#gg0000"), None);
    }
}

#[cfg(test)]
mod tools_tests {
    // REQ: D-41
    use super::*;

    #[test]
    fn row_tools_round_trip_and_bad_constraints_are_dropped() {
        let json = r#"{"format":"nablab","version":1,"expressions":[
            {"text":"z = x^2 + y^2","tools":{"contours":true,"constraint":1}},
            {"text":"x^2 + y^2 = 1","tools":{"constraint":1}},
            {"text":"z = x","tools":{"constraint":9}}]}"#;
        let (doc, _, _) = from_json(json).unwrap();
        assert!(doc.rows[0].tools.contours);
        assert_eq!(doc.rows[0].tools.constraint, Some(doc.rows[1].id));
        assert_eq!(
            doc.rows[1].tools.constraint, None,
            "a row can't constrain itself"
        );
        assert_eq!(doc.rows[2].tools.constraint, None, "no such row");
        // Rows without tools write nothing extra.
        let saved = to_json(&doc, &Camera::default(), None);
        assert_eq!(saved.matches("\"tools\"").count(), 1);
    }
}
