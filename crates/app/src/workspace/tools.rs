//! UIX-26 / UIX-29: every panel the workspace can dock, float, detach or hide — its name (the
//! tab title, also the dock's tab value, so layouts saved before this module still load), its
//! icon, the sizes the responsive layout keeps it at, and where it goes back to when re-docked.

/// A tool's dock tab value: its name.
pub type ToolId = &'static str;

/// The four regions of the Geometry Workspace's default layout (UIX-29).
pub const VIEWPORT: ToolId = "3D Viewport";
pub const MODEL_TREE: ToolId = "Model Tree";
pub const PROPERTIES: ToolId = "Properties";
pub const LOG: ToolId = "Log";

/// Tools that can be opened in any workflow stage's dock, or in a window of their own.
pub const RESIDUALS: ToolId = "Residuals";
pub const MESH_QUALITY: ToolId = "Mesh Quality";
/// A second, independent 3D view of the current mesh (its own camera) — beside the first, or
/// on another monitor.
pub const SECOND_VIEW: ToolId = "3D View 2";

/// What kind of panel a tool is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    /// One of the Geometry Workspace's four panels: always somewhere (docked, floating or
    /// detached); hiding one re-docks it at its home on Reset Layout.
    Core,
    /// A workflow stage's own screen (index into the workflow bar): the page that stage's dock
    /// is built around. Never detached or hidden.
    Screen(usize),
    /// Opened from View > Tools; at most once in the whole workspace.
    Optional,
}

/// Which edge a tool docks against and collapses to a rail along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Bottom,
    /// The centre: never collapses.
    Centre,
}

/// Everything the workspace knows about one tool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolSpec {
    pub id: ToolId,
    pub kind: ToolKind,
    /// A one-glyph icon (from egui's bundled fonts, so it renders at every scale).
    pub icon: &'static str,
    pub edge: Edge,
    /// The size (points) below which the panel stops being useful: the responsive layout never
    /// gives it less while the window has room, and below `collapse_below` it is drawn as a
    /// rail (icon + name) that expands it again.
    pub min: egui::Vec2,
    /// The size (points) it is given when expanded from a rail or re-docked.
    pub preferred: egui::Vec2,
    /// A detached window's smallest inner size (points).
    pub min_window: egui::Vec2,
}

/// The rail a collapsed side panel is drawn as (points across).
pub const RAIL_SIZE: f32 = 34.0;

/// A side panel narrower than this (points) — or a bottom panel shorter — is drawn as a rail.
pub const COLLAPSE_BELOW: f32 = 110.0;
pub const COLLAPSE_BELOW_HEIGHT: f32 = 64.0;

const fn spec(
    id: ToolId,
    kind: ToolKind,
    icon: &'static str,
    edge: Edge,
    min: (f32, f32),
    preferred: (f32, f32),
) -> ToolSpec {
    ToolSpec {
        id,
        kind,
        icon,
        edge,
        min: egui::vec2(min.0, min.1),
        preferred: egui::vec2(preferred.0, preferred.1),
        min_window: egui::vec2(260.0, 180.0),
    }
}

/// Every tool, in View > Tools order.
pub const TOOLS: [ToolSpec; 12] = [
    spec(
        VIEWPORT,
        ToolKind::Core,
        "⛶",
        Edge::Centre,
        (320.0, 220.0),
        (960.0, 640.0),
    ),
    spec(
        MODEL_TREE,
        ToolKind::Core,
        "☰",
        Edge::Left,
        (RAIL_SIZE, 120.0),
        (270.0, 400.0),
    ),
    spec(
        PROPERTIES,
        ToolKind::Core,
        "⚙",
        Edge::Right,
        (RAIL_SIZE, 120.0),
        (300.0, 400.0),
    ),
    spec(
        LOG,
        ToolKind::Core,
        "🗐",
        Edge::Bottom,
        // Tall enough for a few log lines (and below the default share at a 700 pt dock).
        (200.0, 100.0),
        (600.0, 200.0),
    ),
    spec(
        RESIDUALS,
        ToolKind::Optional,
        "📈",
        Edge::Right,
        (RAIL_SIZE, 140.0),
        (420.0, 300.0),
    ),
    spec(
        MESH_QUALITY,
        ToolKind::Optional,
        "⊞",
        Edge::Right,
        (RAIL_SIZE, 120.0),
        (380.0, 300.0),
    ),
    spec(
        SECOND_VIEW,
        ToolKind::Optional,
        "⛶",
        Edge::Centre,
        (240.0, 180.0),
        (640.0, 480.0),
    ),
    spec(
        "Mesh",
        ToolKind::Screen(1),
        "⊞",
        Edge::Centre,
        (320.0, 200.0),
        (960.0, 640.0),
    ),
    spec(
        "Case Setup",
        ToolKind::Screen(2),
        "⚙",
        Edge::Centre,
        (320.0, 200.0),
        (960.0, 640.0),
    ),
    spec(
        "Run & Monitor",
        ToolKind::Screen(3),
        "▶",
        Edge::Centre,
        (320.0, 200.0),
        (960.0, 640.0),
    ),
    spec(
        "Post-Processing",
        ToolKind::Screen(4),
        "⛶",
        Edge::Centre,
        (320.0, 200.0),
        (960.0, 640.0),
    ),
    spec(
        "History & Trust",
        ToolKind::Screen(5),
        "🕘",
        Edge::Centre,
        (320.0, 200.0),
        (960.0, 640.0),
    ),
];

/// The Geometry Workspace's core panels (each exactly once, wherever it is).
pub const CORE: [ToolId; 4] = [VIEWPORT, MODEL_TREE, PROPERTIES, LOG];

/// The tools View > Tools can open.
pub const OPENABLE: [ToolId; 7] = [
    VIEWPORT,
    MODEL_TREE,
    PROPERTIES,
    LOG,
    RESIDUALS,
    MESH_QUALITY,
    SECOND_VIEW,
];

/// The spec of the tool named `id`.
pub fn spec_of(id: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|t| t.id == id)
}

/// The screen tool of workflow stage `stage` (1..=5); the Geometry stage (0) is its dock.
pub fn screen_tool(stage: usize) -> Option<ToolId> {
    TOOLS
        .iter()
        .find(|t| t.kind == ToolKind::Screen(stage))
        .map(|t| t.id)
}

/// Whether `id` may be torn off into a window of its own (screens are the pages themselves).
pub fn detachable(id: &str) -> bool {
    spec_of(id).is_some_and(|t| !matches!(t.kind, ToolKind::Screen(_)))
}

/// Whether `id` may be in workflow stage `stage`'s dock: the Geometry dock holds the core panels
/// and the optional tools; every other stage holds its own screen, the Log and the optional tools.
pub fn allowed_in_stage(id: &str, stage: usize) -> bool {
    match spec_of(id).map(|t| t.kind) {
        Some(ToolKind::Core) => stage == 0 || id == LOG,
        Some(ToolKind::Screen(s)) => s == stage,
        Some(ToolKind::Optional) => true,
        None => false,
    }
}

/// The title of a tool's own window, e.g. "StokesFOAM — Residuals" (Navigation: every window
/// has a unique title).
pub fn window_title(id: &str) -> String {
    format!("StokesFOAM — {id}")
}

/// The tab label: icon and name (UIX-29: every tool has an icon and a text label).
pub fn tab_label(id: &str) -> String {
    match spec_of(id) {
        Some(t) => format!("{} {}", t.icon, t.id),
        None => id.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_every_tool_is_registered_once_with_an_icon() {
        let mut ids: Vec<&str> = TOOLS.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), TOOLS.len(), "a tool registered twice");
        for t in TOOLS {
            assert!(!t.icon.is_empty(), "{} has no icon", t.id);
            assert!(
                t.preferred.x >= t.min.x && t.preferred.y >= t.min.y,
                "{}",
                t.id
            );
        }
        for stage in 1..=5 {
            assert!(screen_tool(stage).is_some(), "stage {stage} has a screen");
        }
        assert_eq!(screen_tool(0), None, "Geometry is the dock itself");
    }

    #[test]
    fn test_what_may_go_where() {
        assert!(detachable(RESIDUALS) && detachable(VIEWPORT) && detachable(LOG));
        assert!(!detachable("Mesh") && !detachable("unknown"));
        assert!(allowed_in_stage(MODEL_TREE, 0));
        assert!(!allowed_in_stage(MODEL_TREE, 3));
        assert!(allowed_in_stage(LOG, 3));
        assert!(allowed_in_stage(RESIDUALS, 3));
        assert!(allowed_in_stage("Run & Monitor", 3));
        assert!(!allowed_in_stage("Run & Monitor", 1));
        assert!(!allowed_in_stage("anything else", 0));
        assert_eq!(window_title(RESIDUALS), "StokesFOAM — Residuals");
    }
}
