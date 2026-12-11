//! Operations on one workflow stage's dock (`egui_dock::DockState<String>`, a tab being a tool's
//! name): what a usable layout is, where a tool goes back to when it is re-docked, and the
//! dock as the state file keeps it.

use super::tools::{self, Edge, ToolKind};
use egui_dock::{DockState, Node, NodeIndex, SurfaceIndex, TabIndex};

/// The tab context menu's egui_dock items, in the app's words: "Eject" floats the tab in a
/// window inside the main window; "Close" hides the panel (View > Tools shows it again).
pub fn translations() -> egui_dock::Translations {
    let mut t = egui_dock::Translations::english();
    t.tab_context_menu.eject_button = "Float in Main Window".to_string();
    t.tab_context_menu.close_button = "Hide Panel".to_string();
    t.window.close_button_tooltip = "This window holds a panel that cannot be hidden.".to_string();
    t
}

/// A dock holding `tabs` in one leaf, with the app's translations.
pub fn new_dock(tabs: Vec<String>) -> DockState<String> {
    DockState::new(tabs).with_translations(translations())
}

/// The dock of workflow stage `stage` (1..=5) as it starts: its screen alone — drawn exactly as
/// the screen is without a dock (`is_bare`).
pub fn default_stage_dock(stage: usize) -> DockState<String> {
    let screen = tools::screen_tool(stage).unwrap_or(tools::LOG);
    new_dock(vec![screen.to_string()])
}

/// Whether `dock` is its stage's screen alone, nothing docked or floating beside it: drawn as the
/// plain screen, with no tab bar.
pub fn is_bare(dock: &DockState<String>, stage: usize) -> bool {
    let Some(screen) = tools::screen_tool(stage) else {
        return false;
    };
    let tabs: Vec<&String> = dock.iter_all_tabs().map(|(_, t)| t).collect();
    window_surfaces(dock).is_empty() && tabs.len() == 1 && tabs[0] == screen
}

/// Every tool in `dock` (any surface).
pub fn tools_in(dock: &DockState<String>) -> Vec<String> {
    dock.iter_all_tabs().map(|(_, t)| t.clone()).collect()
}

pub fn contains(dock: &DockState<String>, tool: &str) -> bool {
    dock.find_tab(&tool.to_string()).is_some()
}

/// Every active-tab index is in range (a hand-edited or truncated file can break this).
fn active_tabs_in_range(dock: &DockState<String>) -> bool {
    dock.iter_all_nodes().all(|(_, node)| match node {
        Node::Leaf { tabs, active, .. } => active.0 < tabs.len(),
        _ => true,
    })
}

/// Whether `dock` is a usable layout for stage `stage`: only tools allowed there, none twice,
/// active tabs in range — and, for stages 1..=5, its screen present.
pub fn usable_stage_dock(dock: &DockState<String>, stage: usize) -> bool {
    let mut tabs = tools_in(dock);
    let n = tabs.len();
    tabs.sort_unstable();
    tabs.dedup();
    let screen_present = match tools::screen_tool(stage) {
        Some(screen) => tabs.iter().any(|t| t == screen),
        None => true,
    };
    tabs.len() == n
        && tabs.iter().all(|t| tools::allowed_in_stage(t, stage))
        && screen_present
        && active_tabs_in_range(dock)
}

/// Whether the Geometry dock holds each core panel exactly once counting `elsewhere` (the
/// detached and the hidden panels), and nothing it may not hold.
pub fn usable_geometry_dock(dock: &DockState<String>, elsewhere: &[String]) -> bool {
    if !usable_stage_dock(dock, 0) {
        return false;
    }
    let tabs = tools_in(dock);
    tools::CORE.iter().all(|core| {
        let docked = tabs.iter().filter(|t| t == core).count();
        let away = elsewhere.iter().filter(|t| t == core).count();
        docked + away == 1
    })
}

/// Removes `tool` from every surface of `dock` (leaves and windows emptied by it go too).
/// Returns whether it was there.
pub fn remove_tool(dock: &mut DockState<String>, tool: &str) -> bool {
    let mut removed = false;
    while let Some((surface, node, tab)) = dock.find_tab(&tool.to_string()) {
        remove_at(dock, (surface, node, tab));
        removed = true;
    }
    removed
}

/// Removes the tab at `at`, then the leaf (and window) it leaves empty.
pub fn remove_at(dock: &mut DockState<String>, at: (SurfaceIndex, NodeIndex, TabIndex)) {
    let (surface, node, tab) = at;
    dock[surface][node].remove_tab(tab);
    let empty_leaf = dock[surface][node].is_leaf() && dock[surface][node].tabs_count() == 0;
    if empty_leaf {
        // The main surface's last leaf stays (as an empty leaf) so the dock is never treeless.
        let leaves = dock[surface].iter().filter(|n| n.is_leaf()).count();
        if leaves > 1 {
            dock[surface].remove_leaf(node);
        } else if !surface.is_main() {
            dock.remove_surface(surface);
        }
    }
    if !surface.is_main() && dock.get_surface(surface).is_some_and(|s| s.is_empty()) {
        dock.remove_surface(surface);
    }
}

/// The leaf `tool` is in on the main surface.
fn leaf_of(dock: &DockState<String>, tool: &str) -> Option<NodeIndex> {
    dock.main_surface()
        .find_tab(&tool.to_string())
        .map(|(n, _)| n)
}

/// The tool a re-docked panel is placed against: the 3D Viewport in the Geometry dock, the
/// screen in every other stage's.
fn anchor(stage: usize) -> &'static str {
    tools::screen_tool(stage).unwrap_or(tools::VIEWPORT)
}

/// The share of `extent` points a panel of `preferred` points takes, kept between 10 % and 50 %
/// (the centre keeps at least half).
fn share(preferred: f32, extent: Option<f32>) -> f32 {
    match extent {
        Some(extent) if extent > 1.0 => (preferred / extent).clamp(0.1, 0.5),
        _ => 0.22,
    }
}

/// Puts `tool` back into `dock` at its home: against the anchor (the 3D Viewport, or the stage's
/// screen) on the tool's own edge, at its preferred size as a share of the anchor's last laid-out
/// size; a centre tool beside the anchor. With no anchor (a dock emptied by hand), in the first
/// leaf. Nothing happens if it is already there.
pub fn dock_at_home(dock: &mut DockState<String>, tool: &str, stage: usize) {
    if contains(dock, tool) {
        return;
    }
    let tab = vec![tool.to_string()];
    let Some(spec) = tools::spec_of(tool) else {
        dock.main_surface_mut().push_to_first_leaf(tool.to_string());
        return;
    };
    let Some(anchor_leaf) = leaf_of(dock, anchor(stage)) else {
        let surface = dock.main_surface_mut();
        if surface.is_empty() {
            *surface = egui_dock::Tree::new(tab);
        } else {
            surface.push_to_first_leaf(tool.to_string());
        }
        return;
    };
    let rect = dock.main_surface()[anchor_leaf].rect();
    let surface = dock.main_surface_mut();
    match spec.edge {
        Edge::Left => {
            let f = share(spec.preferred.x, rect.map(|r| r.width()));
            surface.split_left(anchor_leaf, f, tab);
        }
        Edge::Right => {
            let f = share(spec.preferred.x, rect.map(|r| r.width()));
            surface.split_right(anchor_leaf, 1.0 - f, tab);
        }
        Edge::Bottom => {
            let f = share(spec.preferred.y, rect.map(|r| r.height()));
            surface.split_below(anchor_leaf, 1.0 - f, tab);
        }
        Edge::Centre => {
            if spec.kind == ToolKind::Core {
                surface.push_to_first_leaf(tool.to_string());
            } else {
                surface.split_right(anchor_leaf, 0.5, tab);
            }
        }
    }
}

/// Every split fraction on the main surface, by node.
pub fn fractions(dock: &DockState<String>) -> Vec<(NodeIndex, f32)> {
    dock.main_surface()
        .iter()
        .enumerate()
        .filter_map(|(i, n)| match n {
            Node::Horizontal { fraction, .. } | Node::Vertical { fraction, .. } => {
                Some((NodeIndex(i), *fraction))
            }
            _ => None,
        })
        .collect()
}

/// Sets the split fraction of `node` (a no-op on a leaf).
pub fn set_fraction(dock: &mut DockState<String>, node: NodeIndex, value: f32) {
    if let Some(Node::Horizontal { fraction, .. } | Node::Vertical { fraction, .. }) =
        dock.main_surface_mut().iter_mut().nth(node.0)
    {
        *fraction = value;
    }
}

/// Whether two docks have the same tree (the same splits and tabs, any fractions) — a switch
/// between them can animate the fractions.
pub fn same_shape(a: &DockState<String>, b: &DockState<String>) -> bool {
    let shape = |d: &DockState<String>| -> Vec<String> {
        d.main_surface()
            .iter()
            .map(|n| match n {
                Node::Empty => "e".to_string(),
                Node::Leaf { tabs, .. } => format!("l{tabs:?}"),
                Node::Vertical { .. } => "v".to_string(),
                Node::Horizontal { .. } => "h".to_string(),
            })
            .collect()
    };
    window_surfaces(a).is_empty() && window_surfaces(b).is_empty() && shape(a) == shape(b)
}

/// The floating windows (surfaces other than the main one) of `dock`.
pub fn window_surfaces(dock: &DockState<String>) -> Vec<SurfaceIndex> {
    (1..dock.surfaces_count())
        .map(SurfaceIndex)
        .filter(|s| dock.is_surface_valid(*s))
        .collect()
}

/// Puts each floating window's last on-screen rectangle back as the place it opens next — what
/// keeps a floating panel where it was across a relaunch (egui_dock otherwise opens a restored
/// window at its default place).
pub fn reopen_windows_where_they_were(dock: &mut DockState<String>) {
    for surface in window_surfaces(dock) {
        if let Some(state) = dock.get_window_state_mut(surface) {
            let rect = state.rect();
            if rect.is_positive() && rect.is_finite() {
                state.set_position(rect.min);
                state.set_size(rect.size());
            }
        }
    }
}

/// The dock as the state file keeps it: split fractions, tabs, active tabs and floating
/// windows' rectangles. egui_dock also serialises what it measured last frame (each node's
/// rectangle, the tab bar scroll), which node has focus and per-frame window flags; those change
/// with every resize or click and are recomputed on the next frame, so they are blanked — a
/// resize then does not look like a changed layout.
pub fn to_json(dock: &DockState<String>) -> Option<serde_json::Value> {
    match serde_json::to_value(dock) {
        Ok(json) => Some(blank_measurements(json)),
        Err(e) => {
            tracing::error!("the dock layout could not be saved: {e}");
            None
        }
    }
}

pub fn blank_measurements(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, v)| {
                    let v = match key.as_str() {
                        "rect" | "viewport" => serde_json::json!(
                            {"min": {"x": 0.0, "y": 0.0}, "max": {"x": 0.0, "y": 0.0}}
                        ),
                        "scroll" => serde_json::json!(0.0),
                        "focused_node" | "focused_surface" | "next_position" | "next_size" => {
                            Value::Null
                        }
                        "dragged" => Value::Bool(false),
                        "new" => Value::Bool(true),
                        _ => blank_measurements(v),
                    };
                    (key, v)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(blank_measurements).collect()),
        other => other,
    }
}

/// A dock read back from the state file, with the app's translations (a file from before they
/// were set has egui_dock's) and floating windows reopened where they were. `None` if it is not
/// a dock at all.
pub fn from_json(value: &serde_json::Value) -> Result<DockState<String>, String> {
    let mut dock: DockState<String> =
        serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    dock.translations = translations();
    reopen_windows_where_they_were(&mut dock);
    Ok(dock)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry_default() -> DockState<String> {
        let mut state = new_dock(vec![tools::VIEWPORT.to_string()]);
        let surface = state.main_surface_mut();
        let [viewport, _] =
            surface.split_right(NodeIndex::root(), 0.8, vec![tools::PROPERTIES.to_string()]);
        let [viewport, _] = surface.split_left(viewport, 0.2, vec![tools::MODEL_TREE.to_string()]);
        surface.split_below(viewport, 0.8, vec![tools::LOG.to_string()]);
        state
    }

    #[test]
    fn test_usable_geometry_dock_counts_detached_and_hidden_panels() {
        let dock = geometry_default();
        assert!(usable_geometry_dock(&dock, &[]));
        let mut without_log = dock.clone();
        assert!(remove_tool(&mut without_log, tools::LOG));
        assert!(!usable_geometry_dock(&without_log, &[]), "Log is nowhere");
        assert!(usable_geometry_dock(&without_log, &["Log".to_string()]));
        assert!(
            !usable_geometry_dock(&dock, &["Log".to_string()]),
            "Log both docked and detached"
        );
        let mut with_residuals = dock.clone();
        with_residuals.push_to_first_leaf(tools::RESIDUALS.to_string());
        assert!(usable_geometry_dock(&with_residuals, &[]));
        let mut with_screen = dock.clone();
        with_screen.push_to_first_leaf("Mesh".to_string());
        assert!(!usable_geometry_dock(&with_screen, &[]));
    }

    #[test]
    fn test_stage_docks() {
        let dock = default_stage_dock(3);
        assert!(is_bare(&dock, 3));
        assert!(usable_stage_dock(&dock, 3));
        assert!(!usable_stage_dock(&dock, 1), "another stage's screen");
        let mut with_log = dock.clone();
        dock_at_home(&mut with_log, tools::LOG, 3);
        assert!(!is_bare(&with_log, 3));
        assert!(usable_stage_dock(&with_log, 3));
        let mut no_screen = with_log.clone();
        remove_tool(&mut no_screen, "Run & Monitor");
        assert!(!usable_stage_dock(&no_screen, 3), "the screen is missing");
    }

    /// A panel taken out and put back at home ends up on its own edge of the anchor.
    #[test]
    fn test_dock_at_home_puts_each_panel_on_its_edge() {
        for tool in tools::CORE.iter().filter(|t| **t != tools::VIEWPORT) {
            let mut dock = geometry_default();
            remove_tool(&mut dock, tool);
            assert!(!contains(&dock, tool));
            dock_at_home(&mut dock, tool, 0);
            assert!(contains(&dock, tool), "{tool}");
            assert!(usable_geometry_dock(&dock, &[]), "{tool}");
            // Exactly once, however often it is asked.
            dock_at_home(&mut dock, tool, 0);
            assert_eq!(tools_in(&dock).iter().filter(|t| t == tool).count(), 1);
        }
        let mut stage = default_stage_dock(3);
        dock_at_home(&mut stage, tools::RESIDUALS, 3);
        dock_at_home(&mut stage, tools::LOG, 3);
        let (_, node, _) = stage.find_tab(&"Run & Monitor".to_string()).unwrap();
        assert!(node.0 > 0, "the screen was split, not tabbed");
    }

    #[test]
    fn test_removing_the_last_tab_of_a_floating_window_removes_the_window() {
        let mut dock = geometry_default();
        let (s, n, t) = dock.find_tab(&tools::LOG.to_string()).unwrap();
        dock.detach_tab(
            (s, n, t),
            egui::Rect::from_min_size(egui::pos2(50.0, 60.0), egui::vec2(300.0, 200.0)),
        );
        assert_eq!(window_surfaces(&dock).len(), 1);
        remove_tool(&mut dock, tools::LOG);
        assert!(window_surfaces(&dock).is_empty());
        assert!(!contains(&dock, tools::LOG));
    }

    /// A floating window's rectangle survives the state file, and a restored dock opens it there.
    #[test]
    fn test_a_floating_window_round_trips_through_json() {
        let mut dock = geometry_default();
        let (s, n, t) = dock.find_tab(&tools::LOG.to_string()).unwrap();
        let surface = dock.detach_tab(
            (s, n, t),
            egui::Rect::from_min_size(egui::pos2(50.0, 60.0), egui::vec2(300.0, 200.0)),
        );
        let json = to_json(&dock).unwrap();
        let back = from_json(&json).unwrap();
        assert_eq!(to_json(&back), Some(json));
        assert_eq!(window_surfaces(&back), vec![surface]);
        assert_eq!(
            back.translations.tab_context_menu.close_button,
            "Hide Panel"
        );
    }

    #[test]
    fn test_same_shape_ignores_fractions() {
        let a = geometry_default();
        let mut b = a.clone();
        let (node, _) = fractions(&b)[0];
        set_fraction(&mut b, node, 0.33);
        assert!(same_shape(&a, &b));
        assert_eq!(fractions(&b)[0].1, 0.33);
        let mut c = a.clone();
        remove_tool(&mut c, tools::LOG);
        assert!(!same_shape(&a, &c));
    }
}
