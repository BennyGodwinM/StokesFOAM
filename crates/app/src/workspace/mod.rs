//! The workspace (BAS-14, BAS-15, UIX-26, UIX-29): how the app's panels are arranged, scaled and
//! remembered.
//!
//! * Every workflow stage has a dock of its own (`egui_dock`): the Geometry stage's holds the
//!   four UIX-29 regions; every other stage's starts as its screen alone and can take tools
//!   beside it (the Log, Residuals, Mesh Quality, a second 3D view).
//! * Any tool can float in the main window (a tab dragged out of the dock) or be torn off into a
//!   native window of its own (dragged out of the main window, or "Detach to New Window" on its
//!   tab), moved to another monitor, kept on top, and docked back ("Dock Back", dragging its
//!   grip onto the main window, or closing the window — a tool is never lost).
//! * Built-in workspace presets per stage and up to `MAX_NAMED_LAYOUTS` named layouts.
//! * The UI zoom (independent of the OS scale) and full screen.
//!
//! Everything here is kept in the app's crash-safe state file, detached windows' monitor,
//! position, size and maximized state included (`WorkspaceState`).

pub mod detached;
pub mod displays;
pub mod dock;
pub mod layouts;
pub mod responsive;
pub mod runtime;
pub mod scaling;
pub mod tools;
pub mod views;
pub mod zoom_indicator;

pub use runtime::{Action, Workspace};

use serde::{Deserialize, Serialize};

/// How many named layouts can be saved (UIX-26 asks for 10).
pub const MAX_NAMED_LAYOUTS: usize = 20;
// UIX-26 asks for at least 10 named layouts.
const _: () = assert!(MAX_NAMED_LAYOUTS >= 10);

/// The workspace as the state file keeps it (the Geometry dock is kept beside it, in
/// `PersistedState::layout`, as it was before this existed).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct WorkspaceState {
    /// The docks of workflow stages 1..=5 (`stages[0]` is the Mesh stage's), each as
    /// `dock::to_json` writes it; `None` (or missing) is that stage's default.
    pub stages: Vec<Option<serde_json::Value>>,
    /// The tools torn off into windows of their own.
    pub detached: Vec<DetachedWindow>,
    /// Core panels the user hid (View > Tools shows them again).
    pub hidden: Vec<String>,
    /// The UI zoom (1.0 = 100 %), on top of the display's own scale.
    pub ui_zoom: f32,
    /// Whether the main window was in full screen.
    pub fullscreen: bool,
    /// Named layouts the user saved, in the order saved.
    pub named_layouts: Vec<NamedLayout>,
}

impl Default for WorkspaceState {
    fn default() -> Self {
        Self {
            stages: Vec::new(),
            detached: Vec::new(),
            hidden: Vec::new(),
            ui_zoom: 1.0,
            fullscreen: false,
            named_layouts: Vec::new(),
        }
    }
}

/// A tool in a native window of its own.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct DetachedWindow {
    pub tool: String,
    /// Where the window was (`None` until it has been on screen once: it opens at the place it
    /// was torn off, or the OS's default).
    #[serde(default)]
    pub placement: Option<WindowPlacementPx>,
    #[serde(default)]
    pub always_on_top: bool,
    /// The workflow stage whose dock it was torn off from — where it docks back.
    #[serde(default)]
    pub origin_stage: usize,
}

/// A detached window's placement in physical pixels, as Windows keeps placements: its outer
/// top-left corner and inner size, the native scale of the display it was on (1.0 = 100 %), and
/// whether it was maximized (the rectangle is then the one it un-maximizes to).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct WindowPlacementPx {
    pub outer_pos: [i32; 2],
    pub inner_size: [i32; 2],
    pub scale: f32,
    #[serde(default)]
    pub maximized: bool,
}

impl WindowPlacementPx {
    /// The rectangle (left, top, right, bottom) clamping works on: the outer corner and the inner
    /// size (the frame is a few pixels; the title bar is what must stay reachable).
    pub fn rect(&self) -> displays::PxRect {
        [
            self.outer_pos[0],
            self.outer_pos[1],
            self.outer_pos[0] + self.inner_size[0],
            self.outer_pos[1] + self.inner_size[1],
        ]
    }

    /// This placement moved (and if need be shrunk) onto a visible display; the scale becomes
    /// that display's, the size converted to keep the same apparent size (issue #65's rule for
    /// the main window).
    pub fn clamped(&self, displays: &[displays::Display]) -> Self {
        let Some(display) = displays::nearest_display(self.rect(), displays) else {
            return *self;
        };
        let mut placed = *self;
        if self.scale > 0.0 && (display.scale - self.scale).abs() > 1e-3 {
            let k = display.scale / self.scale;
            placed.inner_size = [
                (self.inner_size[0] as f32 * k).round() as i32,
                (self.inner_size[1] as f32 * k).round() as i32,
            ];
        }
        placed.scale = display.scale;
        let r = displays::clamp_to_displays(placed.rect(), std::slice::from_ref(display));
        placed.outer_pos = [r[0], r[1]];
        placed.inner_size = [r[2] - r[0], r[3] - r[1]];
        placed
    }
}

/// A layout the user saved under a name (UIX-26).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct NamedLayout {
    pub name: String,
    pub layout: LayoutSnapshot,
}

/// Everything a named layout recalls: every stage's dock, the detached windows and the hidden
/// panels.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct LayoutSnapshot {
    /// The Geometry stage's dock (`None`: the default).
    pub geometry: Option<serde_json::Value>,
    /// Stages 1..=5, as in `WorkspaceState::stages`.
    pub stages: Vec<Option<serde_json::Value>>,
    pub detached: Vec<DetachedWindow>,
    pub hidden: Vec<String>,
}

/// Helpers the workspace's egui tests share.
#[cfg(test)]
pub(crate) mod test_support {
    fn collect(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((
                t.galley.text().to_string(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }

    /// Every text painted in `output`, with where it was painted.
    pub(crate) fn texts(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
        let mut out = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use displays::Display;

    #[test]
    fn test_an_old_state_file_without_a_workspace_loads_the_defaults() {
        let state: WorkspaceState = serde_json::from_str("{}").unwrap();
        assert_eq!(state, WorkspaceState::default());
        assert_eq!(state.ui_zoom, 1.0);
        let window: DetachedWindow = serde_json::from_str(r#"{"tool":"Log"}"#).unwrap();
        assert_eq!(window.placement, None);
        assert!(!window.always_on_top);
    }

    /// A detached window saved on a 200 % monitor that is gone comes back on the 100 % one at
    /// the same apparent size (half the pixels), fully visible.
    #[test]
    fn test_a_detached_window_from_a_missing_monitor_is_clamped_and_rescaled() {
        let saved = WindowPlacementPx {
            outer_pos: [2500, 200],
            inner_size: [1200, 800],
            scale: 2.0,
            maximized: false,
        };
        let primary = [Display {
            bounds: [0, 0, 1920, 1080],
            work: [0, 0, 1920, 1040],
            scale: 1.0,
        }];
        let placed = saved.clamped(&primary);
        assert_eq!(placed.inner_size, [600, 400]);
        assert_eq!(placed.outer_pos, [1320, 200]);
        assert_eq!(placed.scale, 1.0);
        // On a display that is there, nothing changes.
        let both = [primary[0], Display::new([1920, 0, 5760, 2160], 2.0)];
        assert_eq!(saved.clamped(&both), saved);
        // No displays known (off Windows): unchanged.
        assert_eq!(saved.clamped(&[]), saved);
    }
}
