//! The workspace while the app runs: every stage's dock but the Geometry one (which the app
//! keeps as `dock_state`, as it always has), the detached windows, the hidden panels, zoom and
//! full screen, the named layouts and what the user asked of them this frame.

use super::detached::Detached;
use super::displays::Display;
use super::dock::{self, default_stage_dock};
use super::layouts::{self, LayoutsDialog};
use super::scaling::{self, ZoomCommand};
use super::tools::{self, ToolKind};
use super::{DetachedWindow, LayoutSnapshot, NamedLayout, WindowPlacementPx, WorkspaceState};
use egui_dock::{DockState, NodeIndex};

/// Workflow stages with a dock of their own besides Geometry (Mesh … History & Trust).
pub const OTHER_STAGES: usize = 5;

/// Something asked of the workspace this frame (by a tab's context menu, a rail, the native
/// menu, a shortcut or the Layouts window), carried out once the frame's docks are drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Tear `tool` off `stage`'s dock into a window of its own (at `at`, if known).
    Detach {
        stage: usize,
        tool: String,
        at: Option<WindowPlacementPx>,
    },
    /// Put a detached tool back into a dock.
    DockBack(String),
    /// Every detached tool back into its dock.
    DockAll,
    /// Show `tool` in the current stage (re-dock it, or bring its window forward).
    OpenTool(String),
    /// A core panel was hidden (its tab closed).
    Hidden(String),
    /// A rail's Expand, or "Collapse to Rail" on a tab.
    Expand {
        stage: usize,
        tool: String,
    },
    Collapse {
        stage: usize,
        tool: String,
    },
    Zoom(ZoomCommand),
    ToggleFullscreen,
    OpenLayouts,
    ApplyPreset(usize),
    Reset,
}

/// A layout switch in progress: split fractions eased from the old layout to the new one, or a
/// quick fade-in when the shapes differ. Zero long with reduced motion (UX Baseline).
#[derive(Clone, Debug)]
pub struct Transition {
    pub stage: usize,
    pub moves: Vec<(NodeIndex, f32, f32)>,
    pub started: f64,
    pub fade: bool,
}

/// How long a layout switch animates, at egui's default animation time (1/12 s): 2 of them.
pub const TRANSITION_FACTOR: f32 = 2.0;

pub struct Workspace {
    /// Stages 1..=5 (`stages[0]` is the Mesh stage's dock).
    pub stages: Vec<DockState<String>>,
    pub detached: Vec<Detached>,
    pub hidden: Vec<String>,
    pub ui_zoom: f32,
    /// The zoom last handed to egui (`None`: not yet — a zoom of 100 % is never handed over, so
    /// whatever the host set stays).
    pub zoom_applied: Option<f32>,
    /// Whether the main window is (or should be) in full screen.
    pub fullscreen: bool,
    /// A full-screen change sent to the window and not yet reported back by it.
    pub fullscreen_pending: Option<(bool, u32)>,
    pub named_layouts: Vec<NamedLayout>,
    pub dialog: LayoutsDialog,
    /// The second, independent 3D view (`tools::SECOND_VIEW`) and the mesh revision it shows.
    pub second_view: crate::viewport::MeshViewport,
    pub second_view_revision: Option<u64>,
    pub actions: Vec<Action>,
    pub transition: Option<Transition>,
    /// The tool whose detached window's grip is over the main window this frame.
    pub drop_hint: Option<String>,
    /// The first frame has run (full screen is restored on it).
    pub started: bool,
    /// The dock tab being dragged: (stage, tool, the pointer's last position outside the main
    /// window, if it is outside). Released outside, it is torn off into a window of its own.
    pub tab_drag: Option<(usize, String, Option<egui::Pos2>)>,
}

impl Default for Workspace {
    fn default() -> Self {
        Self::from_state(&WorkspaceState::default(), None)
    }
}

impl Workspace {
    /// The workspace the state file describes; unusable stage docks fall back to their
    /// defaults (said in the log), detached windows are clamped onto `displays`.
    pub fn from_state(state: &WorkspaceState, displays: Option<&[Display]>) -> Self {
        let stages = (1..=OTHER_STAGES)
            .map(|stage| restored_stage_dock(state.stages.get(stage - 1).cloned().flatten(), stage))
            .collect();
        let mut detached: Vec<Detached> = Vec::new();
        for w in &state.detached {
            let known = tools::detachable(&w.tool);
            let duplicate = detached.iter().any(|d| d.tool() == w.tool);
            if known && !duplicate {
                detached.push(Detached::new(w.clone(), displays));
            }
        }
        let mut hidden: Vec<String> = Vec::new();
        for h in &state.hidden {
            let core = tools::spec_of(h).is_some_and(|t| t.kind == ToolKind::Core);
            if core && !hidden.contains(h) && !detached.iter().any(|d| d.tool() == h) {
                hidden.push(h.clone());
            }
        }
        let mut workspace = Self {
            stages,
            detached,
            hidden,
            ui_zoom: scaling::sanitize_zoom(state.ui_zoom),
            zoom_applied: None,
            fullscreen: state.fullscreen,
            fullscreen_pending: None,
            named_layouts: state.named_layouts.clone(),
            dialog: LayoutsDialog::default(),
            second_view: crate::viewport::MeshViewport::new(),
            second_view_revision: None,
            actions: Vec::new(),
            transition: None,
            drop_hint: None,
            started: false,
            tab_drag: None,
        };
        // A detached tool is in no dock.
        for tool in workspace.detached_tools() {
            for dock in &mut workspace.stages {
                dock::remove_tool(dock, &tool);
            }
        }
        workspace
    }

    /// `dock` (stage `stage`'s) as it is once the running layout switch ends: what is saved, so
    /// quitting mid-animation never keeps an in-between layout.
    pub fn settled(&self, dock: &DockState<String>, stage: usize) -> DockState<String> {
        let mut out = dock.clone();
        if let Some(t) = self.transition.as_ref().filter(|t| t.stage == stage) {
            for (node, _, to) in &t.moves {
                dock::set_fraction(&mut out, *node, *to);
            }
        }
        out
    }

    /// The workspace as the state file keeps it.
    pub fn to_state(&self) -> WorkspaceState {
        let stages: Vec<Option<serde_json::Value>> = self
            .stages
            .iter()
            .enumerate()
            .map(|(i, d)| stage_dock_to_json(&self.settled(d, i + 1), i + 1))
            .collect();
        WorkspaceState {
            stages: if stages.iter().all(Option::is_none) {
                Vec::new()
            } else {
                stages
            },
            detached: self.detached.iter().map(|d| d.window.clone()).collect(),
            hidden: self.hidden.clone(),
            ui_zoom: self.ui_zoom,
            fullscreen: self.fullscreen,
            named_layouts: self.named_layouts.clone(),
        }
    }

    pub fn detached_tools(&self) -> Vec<String> {
        self.detached.iter().map(|d| d.tool().to_string()).collect()
    }

    pub fn is_detached(&self, tool: &str) -> bool {
        self.detached.iter().any(|d| d.tool() == tool)
    }

    /// The core panels not in the Geometry dock on purpose: detached or hidden.
    pub fn elsewhere(&self) -> Vec<String> {
        let mut out = self.detached_tools();
        out.extend(self.hidden.iter().cloned());
        out
    }

    /// Stage `stage`'s dock (1..=5).
    pub fn stage_dock(&mut self, stage: usize) -> Option<&mut DockState<String>> {
        stage.checked_sub(1).and_then(|i| self.stages.get_mut(i))
    }

    /// The dock of `stage`: the Geometry dock for 0, else the stage's own.
    pub fn dock_mut<'a>(
        &'a mut self,
        geometry: &'a mut DockState<String>,
        stage: usize,
    ) -> Option<&'a mut DockState<String>> {
        if stage == 0 {
            Some(geometry)
        } else {
            self.stage_dock(stage)
        }
    }

    /// Everything a named layout recalls.
    pub fn snapshot(&self, geometry: &DockState<String>) -> LayoutSnapshot {
        LayoutSnapshot {
            geometry: dock::to_json(geometry),
            stages: self
                .stages
                .iter()
                .enumerate()
                .map(|(i, d)| stage_dock_to_json(d, i + 1))
                .collect(),
            detached: self.detached.iter().map(|d| d.window.clone()).collect(),
            hidden: self.hidden.clone(),
        }
    }

    /// Recalls `snapshot`: every dock, detached window and hidden panel as it was saved (a dock
    /// that cannot be used falls back to its default). `displays` clamps detached windows.
    pub fn apply_snapshot(
        &mut self,
        geometry: &mut DockState<String>,
        snapshot: &LayoutSnapshot,
        displays: Option<&[Display]>,
        now: f64,
    ) {
        let state = WorkspaceState {
            stages: snapshot.stages.clone(),
            detached: snapshot.detached.clone(),
            hidden: snapshot.hidden.clone(),
            ui_zoom: self.ui_zoom,
            fullscreen: self.fullscreen,
            named_layouts: Vec::new(),
        };
        let fresh = Self::from_state(&state, displays);
        self.stages = fresh.stages;
        self.detached = fresh.detached;
        self.hidden = fresh.hidden;
        let elsewhere = self.elsewhere();
        let new_geometry = snapshot
            .geometry
            .as_ref()
            .and_then(|json| dock::from_json(json).ok())
            .filter(|d| dock::usable_geometry_dock(d, &elsewhere))
            .unwrap_or_else(|| {
                let mut d = layouts::geometry_default();
                for tool in &elsewhere {
                    dock::remove_tool(&mut d, tool);
                }
                d
            });
        self.switch_dock(geometry, 0, new_geometry, now);
    }

    /// Replaces `stage`'s dock with `new`, animating the change (`Transition`).
    pub fn switch_dock(
        &mut self,
        geometry: &mut DockState<String>,
        stage: usize,
        new: DockState<String>,
        now: f64,
    ) {
        let Some(old) = self.dock_mut(geometry, stage) else {
            return;
        };
        let same = dock::same_shape(old, &new);
        let from = dock::fractions(old);
        let to = dock::fractions(&new);
        *old = new;
        let moves = if same {
            from.iter()
                .zip(&to)
                .map(|((node, a), (_, b))| (*node, *a, *b))
                .filter(|(_, a, b)| (a - b).abs() > 1e-4)
                .collect()
        } else {
            Vec::new()
        };
        self.transition = Some(Transition {
            stage,
            moves,
            started: now,
            fade: !same,
        });
    }

    /// Advances the layout transition of `stage` to `now`: the dock's fractions eased towards
    /// the new layout. Returns the opacity to draw the dock at (1 when nothing is animating)
    /// and whether to repaint for the next step.
    pub fn step_transition(
        &mut self,
        geometry: &mut DockState<String>,
        stage: usize,
        now: f64,
        animation_time: f32,
    ) -> (f32, bool) {
        let Some(t) = self.transition.clone() else {
            return (1.0, false);
        };
        if t.stage != stage {
            return (1.0, false);
        }
        let duration = (animation_time * TRANSITION_FACTOR) as f64;
        let progress = if duration <= 0.0 {
            1.0
        } else {
            ((now - t.started) / duration).clamp(0.0, 1.0) as f32
        };
        let eased = 1.0 - (1.0 - progress).powi(3);
        if let Some(d) = self.dock_mut(geometry, stage) {
            for (node, from, to) in &t.moves {
                dock::set_fraction(d, *node, from + (to - from) * eased);
            }
        }
        if progress >= 1.0 {
            self.transition = None;
            (1.0, false)
        } else {
            (if t.fade { 0.35 + 0.65 * eased } else { 1.0 }, true)
        }
    }

    /// Tears `tool` off every dock into a window of its own. Nothing happens to a tool that
    /// cannot be detached, or is already.
    pub fn detach(
        &mut self,
        geometry: &mut DockState<String>,
        tool: &str,
        origin_stage: usize,
        at: Option<WindowPlacementPx>,
        displays: Option<&[Display]>,
    ) {
        if !tools::detachable(tool) || self.is_detached(tool) {
            return;
        }
        dock::remove_tool(geometry, tool);
        for d in &mut self.stages {
            dock::remove_tool(d, tool);
        }
        self.hidden.retain(|h| h != tool);
        let mut window = Detached::new(
            DetachedWindow {
                tool: tool.to_string(),
                placement: at,
                always_on_top: false,
                origin_stage,
            },
            displays,
        );
        window.cascade = self.detached.len();
        self.detached.push(window);
    }

    /// Puts a detached tool back: into the dock of the stage it came from (or `current`, if it
    /// cannot go there), at its home; a core panel is also back in the Geometry dock. The tool is
    /// never lost.
    pub fn dock_back(&mut self, geometry: &mut DockState<String>, tool: &str, current: usize) {
        let origin = match self.detached.iter().position(|d| d.tool() == tool) {
            Some(i) => self.detached.remove(i).window.origin_stage,
            None => current,
        };
        let stage = if tools::allowed_in_stage(tool, origin) {
            origin
        } else {
            current
        };
        self.place(geometry, tool, stage);
    }

    /// Shows `tool` in `stage`: re-docked from its window or from hiding, or added.
    pub fn open_tool(&mut self, geometry: &mut DockState<String>, tool: &str, stage: usize) {
        if self.is_detached(tool) {
            return; // its window is already showing it
        }
        self.hidden.retain(|h| h != tool);
        let stage = if tools::allowed_in_stage(tool, stage) {
            stage
        } else {
            0
        };
        self.place(geometry, tool, stage);
    }

    fn place(&mut self, geometry: &mut DockState<String>, tool: &str, stage: usize) {
        if let Some(d) = self.dock_mut(geometry, stage) {
            dock::dock_at_home(d, tool, stage);
        }
        let core = tools::spec_of(tool).is_some_and(|t| t.kind == ToolKind::Core);
        if core && !dock::contains(geometry, tool) {
            dock::dock_at_home(geometry, tool, 0);
        }
        self.hidden.retain(|h| h != tool);
    }

    /// A core panel's tab was closed: it is hidden until View > Tools shows it again.
    pub fn hide(&mut self, geometry: &DockState<String>, tool: &str) {
        let core = tools::spec_of(tool).is_some_and(|t| t.kind == ToolKind::Core);
        // Hidden only when it is gone from the Geometry dock (closing a Log tab in another
        // stage's dock just takes it out of that stage).
        if core && !self.hidden.iter().any(|h| h == tool) && !dock::contains(geometry, tool) {
            self.hidden.push(tool.to_string());
        }
    }

    /// Reset Layout: every stage's default dock, every detached tool docked back, nothing
    /// hidden.
    pub fn reset(&mut self, geometry: &mut DockState<String>, now: f64) {
        self.detached.clear();
        self.hidden.clear();
        for (i, d) in self.stages.iter_mut().enumerate() {
            *d = default_stage_dock(i + 1);
        }
        self.switch_dock(geometry, 0, layouts::geometry_default(), now);
    }
}

/// A stage's dock from the state file, or its default (a dock that is unreadable or not usable
/// for the stage is said so in the log).
fn restored_stage_dock(saved: Option<serde_json::Value>, stage: usize) -> DockState<String> {
    let Some(saved) = saved else {
        return default_stage_dock(stage);
    };
    match dock::from_json(&saved) {
        Ok(d) if dock::usable_stage_dock(&d, stage) => d,
        Ok(_) => {
            tracing::warn!(
                "the saved layout of workflow stage {stage} is not usable; using its default"
            );
            default_stage_dock(stage)
        }
        Err(e) => {
            tracing::warn!("the saved layout of workflow stage {stage} could not be read ({e}); using its default");
            default_stage_dock(stage)
        }
    }
}

/// A stage's dock as the state file keeps it (`None`: its default).
fn stage_dock_to_json(d: &DockState<String>, stage: usize) -> Option<serde_json::Value> {
    let json = dock::to_json(d)?;
    let default = dock::to_json(&default_stage_dock(stage));
    (default.as_ref() != Some(&json)).then_some(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry() -> DockState<String> {
        layouts::geometry_default()
    }

    /// Detach → close the window (dock back) keeps the tool, at home, in the dock it came from.
    #[test]
    fn test_detach_then_dock_back_keeps_the_tool() {
        let mut g = geometry();
        let mut w = Workspace::default();
        w.detach(&mut g, tools::LOG, 0, None, None);
        assert!(!dock::contains(&g, tools::LOG));
        assert!(w.is_detached(tools::LOG));
        assert!(dock::usable_geometry_dock(&g, &w.elsewhere()));
        // Detaching twice does nothing more.
        w.detach(&mut g, tools::LOG, 0, None, None);
        assert_eq!(w.detached.len(), 1);
        w.dock_back(&mut g, tools::LOG, 3);
        assert!(!w.is_detached(tools::LOG));
        assert!(dock::contains(&g, tools::LOG), "back in the Geometry dock");
        assert!(dock::usable_geometry_dock(&g, &w.elsewhere()));
        assert!(
            !dock::contains(&w.stages[2], tools::LOG),
            "not added to Run"
        );
    }

    /// An optional tool torn off the Run stage docks back into the Run stage even when the user
    /// is on another stage.
    #[test]
    fn test_an_optional_tool_docks_back_where_it_came_from() {
        let mut g = geometry();
        let mut w = Workspace::default();
        w.open_tool(&mut g, tools::RESIDUALS, 3);
        assert!(dock::contains(&w.stages[2], tools::RESIDUALS));
        w.detach(&mut g, tools::RESIDUALS, 3, None, None);
        assert!(!dock::contains(&w.stages[2], tools::RESIDUALS));
        w.dock_back(&mut g, tools::RESIDUALS, 0);
        assert!(dock::contains(&w.stages[2], tools::RESIDUALS));
        assert!(!dock::contains(&g, tools::RESIDUALS));
    }

    #[test]
    fn test_hidden_panels_come_back_from_view_tools_and_reset() {
        let mut g = geometry();
        let mut w = Workspace::default();
        dock::remove_tool(&mut g, tools::MODEL_TREE);
        w.hide(&g, tools::MODEL_TREE);
        assert_eq!(w.hidden, vec![tools::MODEL_TREE.to_string()]);
        assert!(dock::usable_geometry_dock(&g, &w.elsewhere()));
        w.open_tool(&mut g, tools::MODEL_TREE, 0);
        assert!(w.hidden.is_empty());
        assert!(dock::usable_geometry_dock(&g, &[]));
        dock::remove_tool(&mut g, tools::PROPERTIES);
        w.hide(&g, tools::PROPERTIES);
        w.detach(&mut g, tools::LOG, 0, None, None);
        w.reset(&mut g, 0.0);
        assert!(w.detached.is_empty() && w.hidden.is_empty());
        assert_eq!(
            dock::to_json(&g),
            dock::to_json(&layouts::geometry_default())
        );
    }

    /// The whole workspace round-trips through the state file: stage docks, detached windows
    /// (with their placement), hidden panels, zoom, full screen and named layouts.
    #[test]
    fn test_the_workspace_round_trips_through_its_state() {
        let mut g = geometry();
        let mut w = Workspace::default();
        w.open_tool(&mut g, tools::RESIDUALS, 3);
        w.open_tool(&mut g, tools::LOG, 3);
        let at = WindowPlacementPx {
            outer_pos: [2100, 140],
            inner_size: [800, 600],
            scale: 1.5,
            maximized: false,
        };
        w.detach(&mut g, tools::MESH_QUALITY, 1, Some(at), None);
        w.ui_zoom = 1.25;
        w.fullscreen = true;
        let snapshot = w.snapshot(&g);
        layouts::save_as(&mut w.named_layouts, "Monitoring", snapshot).unwrap();
        let state = w.to_state();
        let json = serde_json::to_string(&state).unwrap();
        let back: WorkspaceState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, state);
        let restored = Workspace::from_state(&back, None);
        assert_eq!(restored.to_state(), state);
        assert_eq!(restored.detached[0].window.placement, Some(at));
        assert_eq!(restored.ui_zoom, 1.25);
    }

    /// UIX-26: 10 named layouts, each recalled exactly as saved.
    #[test]
    fn test_ten_named_layouts_each_recall_exactly() {
        let mut g = geometry();
        let mut w = Workspace::default();
        let mut saved = Vec::new();
        for i in 0..10 {
            // A different arrangement each time.
            let fractions = dock::fractions(&g);
            let (node, _) = fractions[i % fractions.len()];
            dock::set_fraction(&mut g, node, 0.3 + 0.04 * i as f32);
            if i % 3 == 0 {
                w.open_tool(&mut g, tools::RESIDUALS, 3);
            } else {
                for d in &mut w.stages {
                    dock::remove_tool(d, tools::RESIDUALS);
                }
            }
            let snap = w.snapshot(&g);
            layouts::save_as(&mut w.named_layouts, &format!("Layout {i}"), snap.clone()).unwrap();
            saved.push(snap);
        }
        for (i, snap) in saved.iter().enumerate().rev() {
            let named = w.named_layouts[i].layout.clone();
            w.apply_snapshot(&mut g, &named, None, 0.0);
            // No animation pending: recalled at once.
            w.step_transition(&mut g, 0, 10.0, 0.0);
            assert_eq!(&w.snapshot(&g), snap, "layout {i}");
        }
    }

    #[test]
    fn test_a_transition_eases_and_ends_on_the_new_layout() {
        let mut g = geometry();
        let mut w = Workspace::default();
        let mut target = layouts::geometry_default();
        let (node, _) = dock::fractions(&target)[0];
        dock::set_fraction(&mut target, node, 0.5);
        w.switch_dock(&mut g, 0, target.clone(), 0.0);
        let (_, repaint) = w.step_transition(&mut g, 0, 0.05, 1.0 / 12.0);
        assert!(repaint);
        let mid = dock::fractions(&g)[0].1;
        assert!(mid > 0.5 && mid < 0.84, "{mid}");
        let (opacity, repaint) = w.step_transition(&mut g, 0, 1.0, 1.0 / 12.0);
        assert!(!repaint);
        assert_eq!(opacity, 1.0);
        assert_eq!(dock::fractions(&g), dock::fractions(&target));
        // Reduced motion (animation time 0): instant.
        w.switch_dock(&mut g, 0, layouts::geometry_default(), 2.0);
        let (_, repaint) = w.step_transition(&mut g, 0, 2.0, 0.0);
        assert!(!repaint);
        assert_eq!(
            dock::fractions(&g),
            dock::fractions(&layouts::geometry_default())
        );
    }

    #[test]
    fn test_unusable_saved_state_falls_back_per_item() {
        let state = WorkspaceState {
            stages: vec![Some(serde_json::json!(7)), None, None, None, None],
            detached: vec![
                DetachedWindow {
                    tool: "Mesh".to_string(), // a screen: not detachable
                    placement: None,
                    always_on_top: false,
                    origin_stage: 1,
                },
                DetachedWindow {
                    tool: tools::LOG.to_string(),
                    placement: None,
                    always_on_top: true,
                    origin_stage: 0,
                },
                DetachedWindow {
                    tool: tools::LOG.to_string(), // twice
                    placement: None,
                    always_on_top: false,
                    origin_stage: 0,
                },
            ],
            hidden: vec!["nonsense".to_string(), tools::LOG.to_string()],
            ui_zoom: f32::NAN,
            ..WorkspaceState::default()
        };
        let w = Workspace::from_state(&state, None);
        assert!(dock::is_bare(&w.stages[0], 1));
        assert_eq!(w.detached_tools(), vec![tools::LOG.to_string()]);
        assert!(w.detached[0].window.always_on_top);
        assert!(
            w.hidden.is_empty(),
            "unknown and detached panels are not hidden"
        );
        assert_eq!(w.ui_zoom, 1.0);
    }
}
