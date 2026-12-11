//! UX Baseline "Layout floor" / BAS-15: the dock keeps every panel at its minimum size while the
//! window has room for it, without rewriting the layout the user chose.
//!
//! Each frame, before the dock is drawn, every split is clamped so both sides get at least their
//! minimum extent (a leaf's minimum is its tools' minimum plus the tab bar; a split's is the sum
//! along its axis). Where the window is too small for both, the sides share what there is in
//! proportion to their minimums. After the dock is drawn, every split the user did not drag this
//! frame gets its own fraction back (`restore_untouched`), so a window shrunk to 1024 x 768 and
//! grown again shows exactly the layout it had: no drift, no jitter.

use super::tools;
use egui_dock::{DockState, Node, NodeIndex, Tree};

/// The tab bar's height (egui_dock's default) — part of every leaf's minimum height.
pub const TAB_BAR_HEIGHT: f32 = 24.0;

/// The smallest size (points) of `node`'s subtree: a leaf, the largest minimum of its tools
/// (unknown tools: a rail); a split, its sides along its axis plus the separator.
pub fn min_size(tree: &Tree<String>, node: NodeIndex, separator: f32) -> egui::Vec2 {
    match tree.iter().nth(node.0) {
        Some(Node::Leaf { tabs, .. }) => {
            let mut min = egui::vec2(tools::RAIL_SIZE, tools::RAIL_SIZE);
            for tab in tabs {
                if let Some(spec) = tools::spec_of(tab) {
                    min = min.max(spec.min);
                }
            }
            min + egui::vec2(0.0, TAB_BAR_HEIGHT)
        }
        Some(Node::Horizontal { .. }) => {
            let a = min_size(tree, node.left(), separator);
            let b = min_size(tree, node.right(), separator);
            egui::vec2(a.x + b.x + separator, a.y.max(b.y))
        }
        Some(Node::Vertical { .. }) => {
            let a = min_size(tree, node.left(), separator);
            let b = min_size(tree, node.right(), separator);
            egui::vec2(a.x.max(b.x), a.y + b.y + separator)
        }
        _ => egui::Vec2::ZERO,
    }
}

/// `fraction` clamped so the first side gets at least `min_a` and the second `min_b` of
/// `extent` (the separator already taken out); if both cannot fit, they share it in proportion.
pub fn clamp_fraction(fraction: f32, extent: f32, min_a: f32, min_b: f32) -> f32 {
    if extent <= 0.0 || !fraction.is_finite() {
        return fraction;
    }
    if min_a + min_b > extent {
        let total = (min_a + min_b).max(f32::EPSILON);
        return min_a / total;
    }
    let lo = min_a / extent;
    let hi = 1.0 - min_b / extent;
    fraction.clamp(lo, hi)
}

/// One split clamped this frame: its node, the user's own fraction, and the one drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clamped {
    pub node: NodeIndex,
    pub own: f32,
    pub drawn: f32,
}

/// Clamps every split of `dock`'s main surface laid out in `rect`; returns the splits changed.
pub fn clamp_to_minimums(
    dock: &mut DockState<String>,
    rect: egui::Rect,
    separator: f32,
) -> Vec<Clamped> {
    let mut out = Vec::new();
    let tree = dock.main_surface_mut();
    if tree.is_empty() {
        return out;
    }
    clamp_node(tree, NodeIndex::root(), rect, separator, &mut out);
    out
}

fn clamp_node(
    tree: &mut Tree<String>,
    node: NodeIndex,
    rect: egui::Rect,
    separator: f32,
    out: &mut Vec<Clamped>,
) {
    let (horizontal, fraction) = match tree.iter().nth(node.0) {
        Some(Node::Horizontal { fraction, .. }) => (true, *fraction),
        Some(Node::Vertical { fraction, .. }) => (false, *fraction),
        _ => return,
    };
    let a = min_size(tree, node.left(), separator);
    let b = min_size(tree, node.right(), separator);
    let (extent, min_a, min_b) = if horizontal {
        (rect.width() - separator, a.x, b.x)
    } else {
        (rect.height() - separator, a.y, b.y)
    };
    let drawn = clamp_fraction(fraction, extent, min_a, min_b);
    if (drawn - fraction).abs() > 1e-6 {
        if let Some(Node::Horizontal { fraction: f, .. } | Node::Vertical { fraction: f, .. }) =
            tree.iter_mut().nth(node.0)
        {
            *f = drawn;
        }
        out.push(Clamped {
            node,
            own: fraction,
            drawn,
        });
    }
    let split = extent.max(0.0) * drawn;
    let (first, second) = if horizontal {
        (
            egui::Rect::from_min_size(rect.min, egui::vec2(split, rect.height())),
            egui::Rect::from_min_max(
                egui::pos2(rect.min.x + split + separator, rect.min.y),
                rect.max,
            ),
        )
    } else {
        (
            egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), split)),
            egui::Rect::from_min_max(
                egui::pos2(rect.min.x, rect.min.y + split + separator),
                rect.max,
            ),
        )
    };
    clamp_node(tree, node.left(), first, separator, out);
    clamp_node(tree, node.right(), second, separator, out);
}

/// After the dock was drawn: every clamped split still at the clamped value gets the user's
/// fraction back; one the user dragged keeps where it was dragged to.
pub fn restore_untouched(dock: &mut DockState<String>, clamped: &[Clamped]) {
    let tree = dock.main_surface_mut();
    for c in clamped {
        if let Some(Node::Horizontal { fraction, .. } | Node::Vertical { fraction, .. }) =
            tree.iter_mut().nth(c.node.0)
        {
            if (*fraction - c.drawn).abs() <= 1e-6 {
                *fraction = c.own;
            }
        }
    }
}

/// Whether a leaf drawn at `size` should show `tool` as a rail: a side panel narrower than
/// `COLLAPSE_BELOW`, a bottom panel shorter than `COLLAPSE_BELOW_HEIGHT`.
pub fn shows_as_rail(tool: &str, size: egui::Vec2) -> bool {
    match tools::spec_of(tool).map(|t| t.edge) {
        Some(tools::Edge::Left | tools::Edge::Right) => size.x < tools::COLLAPSE_BELOW,
        Some(tools::Edge::Bottom) => size.y < tools::COLLAPSE_BELOW_HEIGHT,
        _ => false,
    }
}

/// The fraction that gives the leaf `node` its tool's preferred size inside its parent split
/// (laid out last frame at `parent_rect`), clamped to keep the other side's minimum: what
/// "Expand" on a rail sets. `None` if `node` is the root or not laid out.
pub fn expanded_fraction(
    tree: &Tree<String>,
    node: NodeIndex,
    tool: &str,
    separator: f32,
) -> Option<(NodeIndex, f32)> {
    let parent = node.parent()?;
    let rect = match tree.iter().nth(parent.0) {
        Some(Node::Horizontal { rect, .. }) | Some(Node::Vertical { rect, .. }) => *rect,
        _ => return None,
    };
    let horizontal = matches!(tree.iter().nth(parent.0), Some(Node::Horizontal { .. }));
    let spec = tools::spec_of(tool)?;
    let extent = if horizontal {
        rect.width()
    } else {
        rect.height()
    } - separator;
    if extent <= 1.0 {
        return None;
    }
    let wanted = if horizontal {
        spec.preferred.x
    } else {
        spec.preferred.y + TAB_BAR_HEIGHT
    };
    let other = if node.is_left() {
        node.parent()?.right()
    } else {
        node.parent()?.left()
    };
    let other_min = min_size(tree, other, separator);
    let other_min = if horizontal { other_min.x } else { other_min.y };
    let share = (wanted / extent).min(1.0 - other_min / extent).max(0.05);
    let fraction = if node.is_left() { share } else { 1.0 - share };
    Some((parent, fraction))
}

/// The fraction that shrinks the leaf `node` to a rail (the inverse of `expanded_fraction`).
pub fn collapsed_fraction(
    tree: &Tree<String>,
    node: NodeIndex,
    separator: f32,
) -> Option<(NodeIndex, f32)> {
    let parent = node.parent()?;
    let (rect, horizontal) = match tree.iter().nth(parent.0) {
        Some(Node::Horizontal { rect, .. }) => (*rect, true),
        Some(Node::Vertical { rect, .. }) => (*rect, false),
        _ => return None,
    };
    let extent = if horizontal {
        rect.width()
    } else {
        rect.height()
    } - separator;
    if extent <= 1.0 {
        return None;
    }
    let rail = if horizontal {
        tools::RAIL_SIZE
    } else {
        TAB_BAR_HEIGHT + 4.0
    };
    let share = (rail / extent).clamp(0.0, 0.5);
    Some((parent, if node.is_left() { share } else { 1.0 - share }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::dock;

    fn geometry(fractions: [f32; 3]) -> DockState<String> {
        let mut state = dock::new_dock(vec![tools::VIEWPORT.to_string()]);
        let surface = state.main_surface_mut();
        let [viewport, _] = surface.split_right(
            NodeIndex::root(),
            fractions[0],
            vec![tools::PROPERTIES.to_string()],
        );
        let [viewport, _] =
            surface.split_left(viewport, fractions[1], vec![tools::MODEL_TREE.to_string()]);
        surface.split_below(viewport, fractions[2], vec![tools::LOG.to_string()]);
        state
    }

    #[test]
    fn test_clamp_fraction() {
        assert_eq!(clamp_fraction(0.5, 1000.0, 100.0, 100.0), 0.5);
        assert_eq!(clamp_fraction(0.05, 1000.0, 100.0, 100.0), 0.1);
        assert_eq!(clamp_fraction(0.99, 1000.0, 100.0, 100.0), 0.9);
        // Too small for both: shared by their minimums.
        assert_eq!(clamp_fraction(0.9, 100.0, 300.0, 100.0), 0.75);
    }

    /// The layout floor: at 1024 x 768 the 3D Viewport keeps its minimum even if the user
    /// dragged the side panels wide — and the user's fractions come back afterwards.
    #[test]
    fn test_minimums_hold_and_the_users_fractions_come_back() {
        let separator = 5.0;
        let mut dock = geometry([0.55, 0.6, 0.8]);
        let own = dock::fractions(&dock);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 680.0));
        let clamped = clamp_to_minimums(&mut dock, rect, separator);
        assert!(!clamped.is_empty(), "the viewport would be too narrow");
        // The viewport leaf's width as drawn.
        let f = dock::fractions(&dock);
        let outer = (1024.0 - separator) * f[0].1;
        let viewport_w = (outer - separator) * (1.0 - f[1].1);
        assert!(viewport_w + 0.5 >= 320.0, "{viewport_w}");
        restore_untouched(&mut dock, &clamped);
        assert_eq!(dock::fractions(&dock), own);
    }

    /// A split the user dragged during the frame keeps the dragged value.
    #[test]
    fn test_a_dragged_split_keeps_its_new_fraction() {
        let mut dock = geometry([0.55, 0.6, 0.8]);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 680.0));
        let clamped = clamp_to_minimums(&mut dock, rect, 5.0);
        let first = clamped[0];
        dock::set_fraction(&mut dock, first.node, 0.42);
        restore_untouched(&mut dock, &clamped);
        let now: Vec<f32> = dock::fractions(&dock).into_iter().map(|(_, f)| f).collect();
        assert!(now.contains(&0.42));
    }

    /// No jitter: a sweep of window sizes leaves the stored layout exactly as it was, and at the
    /// sizes where nothing needs clamping nothing is touched.
    #[test]
    fn test_resizing_never_changes_the_stored_layout() {
        let mut dock = geometry([0.84, 0.17, 0.82]);
        let own = dock::fractions(&dock);
        for w in (1024..=3840).step_by(97) {
            for h in [700.0, 1000.0, 2000.0] {
                let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h));
                let clamped = clamp_to_minimums(&mut dock, rect, 5.0);
                if w >= 1280 {
                    assert!(clamped.is_empty(), "{w} x {h}: {clamped:?}");
                }
                restore_untouched(&mut dock, &clamped);
                assert_eq!(dock::fractions(&dock), own);
            }
        }
    }

    #[test]
    fn test_rails() {
        assert!(shows_as_rail(tools::MODEL_TREE, egui::vec2(60.0, 500.0)));
        assert!(!shows_as_rail(tools::MODEL_TREE, egui::vec2(200.0, 500.0)));
        assert!(shows_as_rail(tools::LOG, egui::vec2(900.0, 40.0)));
        assert!(!shows_as_rail(tools::VIEWPORT, egui::vec2(10.0, 10.0)));
    }
}
