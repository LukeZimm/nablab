//! Docking layout of the views (REQ: UI-7; D-04, D-37): 3D views and 2D slice views as egui_dock tabs that can be
//! split, re-arranged and dragged out into floating windows, plus preset layouts. The layout is saved with the graph
//! (tabs refer to rows by position in the file, since row ids are reassigned on load).

use std::collections::HashMap;

use egui_dock::{DockState, NodeIndex, SurfaceIndex};
use serde::{Deserialize, Serialize};

use crate::camera::Camera;
use crate::views::{View2d, View3d};

/// One dockable view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tab {
    /// A 3D view (by view id; 0 is the main view, which can't be closed).
    View3d(u64),
    /// The 2D view of a slice row (by row id).
    Slice(u64),
}

/// Built-in arrangements (UI-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// 3D views on the left, slice views as tabs on the right.
    SideBySide,
    /// 3D views on top, slice views below.
    Stacked,
    /// Up to four panes in a 2×2 grid (further views become tabs in the last pane).
    Grid,
    /// Everything as tabs in one pane.
    Tabs,
}

impl Preset {
    pub const ALL: [Preset; 4] = [
        Preset::SideBySide,
        Preset::Stacked,
        Preset::Grid,
        Preset::Tabs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Preset::SideBySide => "Side by side",
            Preset::Stacked => "Stacked",
            Preset::Grid => "Grid (2×2)",
            Preset::Tabs => "All in tabs",
        }
    }
}

/// Share of the width/height given to the 3D side when a slice view is first opened.
const MAIN_SHARE: f32 = 0.58;

/// The dock state plus per-view state of the extra views.
pub struct Layout {
    pub dock: DockState<Tab>,
    /// Extra 3D views (the main one lives in the app as `view`), by view id.
    pub views3d: HashMap<u64, View3d>,
    /// Pan/zoom of each slice row's 2D view, by row id.
    pub views2d: HashMap<u64, View2d>,
    next_view: u64,
    /// The 3D view last interacted with (settings and keyboard shortcuts act on it).
    pub active3d: u64,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            dock: DockState::new(vec![Tab::View3d(0)]),
            views3d: HashMap::new(),
            views2d: HashMap::new(),
            next_view: 1,
            active3d: 0,
        }
    }
}

impl Layout {
    /// All tabs, in the dock's order.
    pub fn tabs(&self) -> Vec<Tab> {
        self.dock.iter_all_tabs().map(|(_, t)| *t).collect()
    }

    pub fn has(&self, tab: Tab) -> bool {
        self.dock.find_tab(&tab).is_some()
    }

    /// Opens another 3D view (copying the camera of the active one) next to the existing 3D views.
    pub fn add_view3d(&mut self, camera: Camera) -> u64 {
        let id = self.next_view;
        self.next_view += 1;
        let mut v = View3d::new(id);
        v.camera = camera;
        self.views3d.insert(id, v);
        let tab = Tab::View3d(id);
        match self.dock.find_main_surface_tab(&Tab::View3d(0)) {
            Some((node, _)) => {
                self.dock
                    .main_surface_mut()
                    .split_right(node, 0.5, vec![tab]);
            }
            None => self.dock.push_to_first_leaf(tab),
        }
        id
    }

    /// Makes the set of slice tabs match `slices` (the visible slice rows with a result): opens missing ones next to
    /// the existing slice views (or splits the main surface for the first), closes those whose rows are gone.
    /// `as_tabs`: new slice views open as tabs beside the main view (phones, D-94) instead of in a pane to its right.
    pub fn sync_slices(&mut self, slices: &[u64], as_tabs: bool) {
        self.dock
            .retain_tabs(|t| !matches!(t, Tab::Slice(id) if !slices.contains(id)));
        self.views2d.retain(|id, _| slices.contains(id));
        for &id in slices {
            let tab = Tab::Slice(id);
            if self.has(tab) {
                continue;
            }
            let sibling = self
                .dock
                .iter_all_tabs()
                .find(|(_, t)| matches!(t, Tab::Slice(_)))
                .map(|(path, _)| path);
            match sibling {
                Some(path) => {
                    if let Ok(leaf) = self.dock.leaf_mut(path.node_path()) {
                        leaf.append_tab(tab);
                    }
                }
                None => {
                    let tree = self.dock.main_surface_mut();
                    if tree.num_tabs() == 0 {
                        *tree = egui_dock::Tree::new(vec![tab]);
                    } else if as_tabs {
                        let main = self
                            .dock
                            .iter_all_tabs()
                            .find(|(_, t)| matches!(t, Tab::View3d(0)))
                            .map(|(path, _)| path);
                        match main.and_then(|p| self.dock.leaf_mut(p.node_path()).ok()) {
                            Some(leaf) => leaf.append_tab(tab),
                            None => self.dock.main_surface_mut().push_to_first_leaf(tab),
                        }
                    } else {
                        tree.split_right(NodeIndex::root(), MAIN_SHARE, vec![tab]);
                    }
                }
            }
        }
        self.ensure_main_view();
    }

    /// The main 3D view can't be closed; if it was lost (e.g. a broken saved layout), put it back.
    fn ensure_main_view(&mut self) {
        if !self.has(Tab::View3d(0)) {
            let tree = self.dock.main_surface_mut();
            if tree.num_tabs() == 0 {
                *tree = egui_dock::Tree::new(vec![Tab::View3d(0)]);
            } else {
                tree.split_left(NodeIndex::root(), 1.0 - MAIN_SHARE, vec![Tab::View3d(0)]);
            }
        }
    }

    /// Rebuilds the dock in a preset arrangement with the current tabs.
    pub fn apply(&mut self, preset: Preset) {
        let tabs = self.tabs();
        let (views, slices): (Vec<Tab>, Vec<Tab>) =
            tabs.into_iter().partition(|t| matches!(t, Tab::View3d(_)));
        let mut dock = DockState::new(views.clone());
        let tree = dock.main_surface_mut();
        match preset {
            Preset::Tabs => {
                for t in slices {
                    tree.push_to_first_leaf(t);
                }
            }
            Preset::SideBySide | Preset::Stacked => {
                if !slices.is_empty() {
                    if preset == Preset::SideBySide {
                        tree.split_right(NodeIndex::root(), MAIN_SHARE, slices);
                    } else {
                        tree.split_below(NodeIndex::root(), MAIN_SHARE, slices);
                    }
                }
            }
            Preset::Grid => {
                let all: Vec<Tab> = views.into_iter().chain(slices).collect();
                dock = grid(&all);
            }
        }
        self.dock = dock;
        self.ensure_main_view();
    }

    /// Removes extra 3D views whose tabs were closed.
    pub fn drop_closed_views(&mut self) {
        let open: Vec<u64> = self
            .tabs()
            .into_iter()
            .filter_map(|t| match t {
                Tab::View3d(id) => Some(id),
                Tab::Slice(_) => None,
            })
            .collect();
        self.views3d.retain(|id, _| open.contains(id));
        if !open.contains(&self.active3d) {
            self.active3d = 0;
        }
    }

    /// Whether any tab is in a floating window.
    pub fn has_windows(&self) -> bool {
        self.dock
            .iter_surfaces_indexed()
            .any(|(i, s)| i != SurfaceIndex::main() && !s.is_empty())
    }

    // ---- saving ----

    /// The layout as saved in a graph file, or `None` when it is just the main 3D view. Tabs refer to rows by index
    /// (`row_index`) and to extra 3D views by position in the saved camera list.
    pub fn to_saved(&self, row_index: impl Fn(u64) -> Option<usize>) -> Option<SavedLayout> {
        if self.tabs() == [Tab::View3d(0)] {
            return None;
        }
        let mut ids: Vec<u64> = self.views3d.keys().copied().collect();
        ids.sort_unstable();
        let map = |t: &Tab| match *t {
            Tab::View3d(0) => Some(SavedTab::View3d(0)),
            Tab::View3d(id) => ids
                .iter()
                .position(|&v| v == id)
                .map(|k| SavedTab::View3d(k + 1)),
            Tab::Slice(id) => row_index(id).map(SavedTab::Slice),
        };
        let mut windows = Vec::new();
        let mut root = None;
        for (i, surface) in self.dock.iter_surfaces_indexed() {
            let Some(tree) = surface.node_tree() else {
                continue;
            };
            let node = save_node(tree, NodeIndex::root(), &map);
            if i == SurfaceIndex::main() {
                root = node;
            } else if let Some(n) = node {
                windows.push(n);
            }
        }
        Some(SavedLayout {
            root,
            windows,
            cameras: ids.iter().map(|id| self.views3d[id].camera).collect(),
        })
    }

    /// Restores a saved layout; `row_id` maps a row index to the loaded row's id. Tabs that no longer exist are
    /// dropped; the main 3D view is always present.
    pub fn from_saved(saved: &SavedLayout, row_id: impl Fn(usize) -> Option<u64>) -> Self {
        let mut layout = Layout::default();
        for camera in &saved.cameras {
            let id = layout.next_view;
            layout.next_view += 1;
            let mut v = View3d::new(id);
            v.camera = *camera;
            layout.views3d.insert(id, v);
        }
        let n = saved.cameras.len();
        let map = |t: &SavedTab| match *t {
            SavedTab::View3d(k) if k <= n => Some(Tab::View3d(k as u64)),
            SavedTab::View3d(_) => None,
            SavedTab::Slice(i) => row_id(i).map(Tab::Slice),
        };
        if let Some(root) = saved.root.as_ref().and_then(|r| r.map(&map)) {
            let mut dock = DockState::new(vec![Tab::View3d(0)]);
            build_node(dock.main_surface_mut(), NodeIndex::root(), &root);
            layout.dock = dock;
        }
        for w in &saved.windows {
            if let Some(w) = w.map(&map) {
                let tabs = w.tabs();
                if !tabs.is_empty() {
                    layout.dock.add_window(tabs);
                }
            }
        }
        // A tab listed twice (hand-edited file) would confuse the dock: keep the first.
        let mut seen = Vec::new();
        layout.dock.retain_tabs(|t| {
            let new = !seen.contains(t);
            seen.push(*t);
            new
        });
        layout.drop_closed_views();
        layout.ensure_main_view();
        layout
    }
}

fn save_node(
    tree: &egui_dock::Tree<Tab>,
    index: NodeIndex,
    map: &impl Fn(&Tab) -> Option<SavedTab>,
) -> Option<LayoutNode<SavedTab>> {
    if index.0 >= tree.len() {
        return None;
    }
    match &tree[index] {
        egui_dock::Node::Empty => None,
        egui_dock::Node::Leaf(leaf) => {
            let tabs: Vec<SavedTab> = leaf.tabs().iter().filter_map(map).collect();
            (!tabs.is_empty()).then(|| LayoutNode::Tabs {
                active: leaf.active.0.min(tabs.len() - 1),
                tabs,
            })
        }
        egui_dock::Node::Horizontal(s) | egui_dock::Node::Vertical(s) => {
            let dir = if matches!(tree[index], egui_dock::Node::Horizontal(_)) {
                SplitDir::Right
            } else {
                SplitDir::Below
            };
            let first = save_node(tree, index.left(), map);
            let second = save_node(tree, index.right(), map);
            match (first, second) {
                (Some(a), Some(b)) => Some(LayoutNode::Split {
                    split: dir,
                    fraction: s.fraction.clamp(0.05, 0.95),
                    first: Box::new(a),
                    second: Box::new(b),
                }),
                (a, b) => a.or(b),
            }
        }
    }
}

/// Turns the leaf at `index` into `node` (splitting it as needed).
fn build_node(tree: &mut egui_dock::Tree<Tab>, index: NodeIndex, node: &LayoutNode<Tab>) {
    match node {
        LayoutNode::Tabs { tabs, active } => {
            tree[index] = egui_dock::Node::leaf_with(tabs.clone());
            if let Ok(leaf) = tree.leaf_mut(index) {
                leaf.active = egui_dock::TabIndex((*active).min(tabs.len().saturating_sub(1)));
            }
        }
        LayoutNode::Split {
            split,
            fraction,
            first,
            second,
        } => {
            let dir = match split {
                SplitDir::Right => egui_dock::Split::Right,
                SplitDir::Below => egui_dock::Split::Below,
            };
            let placeholder = egui_dock::Node::leaf_with(second.tabs());
            let [a, b] = tree.split(index, dir, fraction.clamp(0.05, 0.95), placeholder);
            build_node(tree, a, first);
            build_node(tree, b, second);
        }
    }
}

/// A node of a saved layout: a pane of tabs, or a split into two parts (`fraction` = share of the first part).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LayoutNode<T> {
    Split {
        split: SplitDir,
        fraction: f32,
        first: Box<LayoutNode<T>>,
        second: Box<LayoutNode<T>>,
    },
    Tabs {
        tabs: Vec<T>,
        #[serde(default)]
        active: usize,
    },
}

impl<T: Copy> LayoutNode<T> {
    /// All tabs, first part before second.
    pub fn tabs(&self) -> Vec<T> {
        match self {
            LayoutNode::Tabs { tabs, .. } => tabs.clone(),
            LayoutNode::Split { first, second, .. } => {
                let mut v = first.tabs();
                v.extend(second.tabs());
                v
            }
        }
    }

    /// Maps tabs, dropping unmapped ones and collapsing parts left empty.
    pub fn map<U: Copy>(&self, f: &impl Fn(&T) -> Option<U>) -> Option<LayoutNode<U>> {
        match self {
            LayoutNode::Tabs { tabs, active } => {
                let mapped: Vec<U> = tabs.iter().filter_map(f).collect();
                (!mapped.is_empty()).then(|| LayoutNode::Tabs {
                    active: (*active).min(mapped.len() - 1),
                    tabs: mapped,
                })
            }
            LayoutNode::Split {
                split,
                fraction,
                first,
                second,
            } => match (first.map(f), second.map(f)) {
                (Some(a), Some(b)) => Some(LayoutNode::Split {
                    split: *split,
                    fraction: *fraction,
                    first: Box::new(a),
                    second: Box::new(b),
                }),
                (a, b) => a.or(b),
            },
        }
    }
}

/// Split direction of a saved layout node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitDir {
    /// Side by side (second part on the right).
    Right,
    /// One above the other (second part below).
    Below,
}

/// A 2×2 grid of the first four tabs; further tabs join the last pane.
fn grid(tabs: &[Tab]) -> DockState<Tab> {
    let mut dock = DockState::new(tabs.first().copied().into_iter().collect());
    let tree = dock.main_surface_mut();
    match tabs.len() {
        0 | 1 => {}
        2 => {
            tree.split_right(NodeIndex::root(), 0.5, vec![tabs[1]]);
        }
        _ => {
            let [top, bottom] = tree.split_below(NodeIndex::root(), 0.5, vec![tabs[2]]);
            tree.split_right(top, 0.5, vec![tabs[1]]);
            if tabs.len() >= 4 {
                tree.split_right(bottom, 0.5, tabs[3..].to_vec());
            }
        }
    }
    dock
}

/// A tab as stored in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SavedTab {
    /// 0 = main view; k ≥ 1 = `cameras[k − 1]`.
    View3d(usize),
    /// Row index in the file.
    Slice(usize),
}

/// The saved layout (UI-7): the main area's tree of panes, floating windows' panes, and the cameras of extra 3D
/// views.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedLayout {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<LayoutNode<SavedTab>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<LayoutNode<SavedTab>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cameras: Vec<Camera>,
}

#[cfg(test)]
mod tests {
    // REQ: UI-7, D-37
    use super::*;

    #[test]
    fn slice_tabs_follow_the_slice_rows() {
        let mut l = Layout::default();
        l.sync_slices(&[5], false);
        assert_eq!(l.tabs(), vec![Tab::View3d(0), Tab::Slice(5)]);
        // A second slice joins the first one's pane as a tab.
        l.sync_slices(&[5, 7], false);
        let (n5, _) = l.dock.find_main_surface_tab(&Tab::Slice(5)).unwrap();
        let (n7, _) = l.dock.find_main_surface_tab(&Tab::Slice(7)).unwrap();
        assert_eq!(n5, n7);
        l.sync_slices(&[7], false);
        assert!(!l.has(Tab::Slice(5)));
        l.sync_slices(&[], false);
        assert_eq!(l.tabs(), vec![Tab::View3d(0)]);
    }

    #[test]
    fn presets_keep_every_tab() {
        let mut l = Layout::default();
        l.add_view3d(Camera::default());
        l.sync_slices(&[1, 2, 3], false);
        for p in Preset::ALL {
            l.apply(p);
            let mut tabs = l.tabs();
            tabs.sort_by_key(|t| format!("{t:?}"));
            assert_eq!(tabs.len(), 5, "{p:?}: {tabs:?}");
            assert!(l.has(Tab::View3d(0)) && l.has(Tab::View3d(1)));
        }
        l.apply(Preset::Tabs);
        assert_eq!(l.dock.main_surface().num_tabs(), 5);
        assert_eq!(l.dock.iter_leaves().count(), 1);
        l.apply(Preset::Grid);
        assert_eq!(l.dock.iter_leaves().count(), 4);
    }

    #[test]
    fn closed_views_are_dropped_but_the_main_view_stays() {
        let mut l = Layout::default();
        let id = l.add_view3d(Camera::default());
        l.active3d = id;
        l.dock.retain_tabs(|t| *t != Tab::View3d(id));
        l.drop_closed_views();
        assert!(l.views3d.is_empty());
        assert_eq!(l.active3d, 0);
        l.dock.retain_tabs(|_| false);
        l.sync_slices(&[], false);
        assert!(l.has(Tab::View3d(0)));
    }

    #[test]
    fn layout_round_trips_through_its_saved_form() {
        let mut l = Layout::default();
        assert!(
            l.to_saved(|_| None).is_none(),
            "the default layout isn't saved"
        );
        let cam = Camera {
            yaw: 0.3,
            ..Camera::default()
        };
        l.add_view3d(cam);
        l.sync_slices(&[10, 12], false);
        l.apply(Preset::Grid);
        // Rows 10 and 12 are at positions 1 and 3 in the file.
        let index = |id: u64| match id {
            10 => Some(1),
            12 => Some(3),
            _ => None,
        };
        let saved = l.to_saved(index).unwrap();
        let json = serde_json::to_string(&saved).unwrap();
        assert!(
            json.contains(r#""split":"below""#) && json.contains(r#"{"slice":3}"#),
            "{json}"
        );
        let back: SavedLayout = serde_json::from_str(&json).unwrap();
        assert_eq!(back, saved);
        // After loading, rows get ids equal to their positions.
        let r = Layout::from_saved(&back, |i| Some(i as u64));
        let mut tabs = r.tabs();
        tabs.sort_by_key(|t| format!("{t:?}"));
        assert_eq!(
            tabs,
            vec![Tab::Slice(1), Tab::Slice(3), Tab::View3d(0), Tab::View3d(1)]
        );
        assert_eq!(r.dock.iter_leaves().count(), 4);
        assert_eq!(r.views3d[&1].camera.yaw, 0.3);
        // Saving the restored layout gives the same thing.
        assert_eq!(r.to_saved(|id| Some(id as usize)), Some(saved));
    }

    #[test]
    fn broken_or_stale_layouts_degrade_gracefully() {
        // A slice row that no longer exists and an unknown 3D view are dropped; the main view comes back.
        let saved: SavedLayout = serde_json::from_str(
            r#"{"root":{"split":"right","fraction":0.5,"first":{"tabs":[{"view3d":7}]},"second":{"tabs":[{"slice":9},{"slice":0}]}}}"#,
        )
        .unwrap();
        let r = Layout::from_saved(&saved, |i| (i == 0).then_some(42));
        let mut tabs = r.tabs();
        tabs.sort_by_key(|t| format!("{t:?}"));
        assert_eq!(tabs, vec![Tab::Slice(42), Tab::View3d(0)]);
        // Duplicates are removed.
        let saved: SavedLayout =
            serde_json::from_str(r#"{"root":{"tabs":[{"view3d":0},{"view3d":0}]}}"#).unwrap();
        assert_eq!(
            Layout::from_saved(&saved, |_| None).tabs(),
            vec![Tab::View3d(0)]
        );
    }
}
