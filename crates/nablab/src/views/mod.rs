//! Views: 3D viewports and 2D slice views, arranged by the docking layout (D-04, D-37).

pub mod layout;
pub mod view2d;
pub mod viewport3d;

pub use layout::{Layout, Preset, Tab};
pub use view2d::View2d;
pub use viewport3d::View3d;
