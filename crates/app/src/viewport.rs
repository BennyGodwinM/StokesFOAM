//! The screens' 3D viewport (TOR-02-Yo3vqyT, TOR-05-jOrfkkV, TOR-05-z7SkUGs): a thin facade
//! over the full viewer in `crate::viewer`, keeping the API the Mesh Workspace and
//! Post-Processing were built against.
//!
//! Issue #121: the old viewport drew into egui's colour-only pass with no depth buffer, a light
//! fixed in world space, a fixed 0.01-1000 clip range, one uniform buffer shared by every
//! viewport, and it re-fitted the camera and re-uploaded the mesh every frame. Each viewport
//! now owns a `Viewer` (own off-screen colour + depth targets, camera-relative lighting, clip
//! range fitted to the bounds), and a mesh is only rebuilt when it actually changes.

use crate::viewer::{scene::MeshInput, Viewer};
use geometry::mesh::TriangleMesh;

/// The viewport's default on-screen height inside a scrolling screen.
pub const VIEWPORT_HEIGHT: f32 = 460.0;

/// A cheap identity for a mesh: where its buffers live, how long they are, and a hash of up to
/// 256 evenly spaced vertices and triangles. Meshes are replaced (import, repair, remesh), not
/// patched in place, so a changed mesh changes at least one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MeshKey {
    vertices_ptr: usize,
    vertices_len: usize,
    triangles_ptr: usize,
    triangles_len: usize,
    sample: u64,
}

fn mesh_key(mesh: &TriangleMesh) -> MeshKey {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |w: u64| hash = (hash ^ w).wrapping_mul(0x0000_0100_0000_01b3);
    let step = |len: usize| (len / 256).max(1);
    for v in mesh.vertices.iter().step_by(step(mesh.vertices.len())) {
        for c in v {
            mix(u64::from(c.to_bits()));
        }
    }
    for t in mesh.triangles.iter().step_by(step(mesh.triangles.len())) {
        for i in t {
            mix(u64::from(*i));
        }
    }
    if let Some(v) = mesh.vertices.last() {
        for c in v {
            mix(u64::from(c.to_bits()));
        }
    }
    MeshKey {
        vertices_ptr: mesh.vertices.as_ptr() as usize,
        vertices_len: mesh.vertices.len(),
        triangles_ptr: mesh.triangles.as_ptr() as usize,
        triangles_len: mesh.triangles.len(),
        sample: hash,
    }
}

/// One 3D viewport. `set_mesh`/`set_highlight_overlay` are cheap to call every frame: the
/// viewer only rebuilds when the mesh (or the overlay) actually changed.
pub struct MeshViewport {
    pub viewer: Viewer,
    mesh: Option<MeshKey>,
    overlay: Option<Option<MeshKey>>,
    colors: Vec<[f32; 3]>,
}

impl Default for MeshViewport {
    fn default() -> Self {
        Self::new()
    }
}

impl MeshViewport {
    pub fn new() -> Self {
        Self {
            viewer: Viewer::new(),
            mesh: None,
            overlay: None,
            colors: Vec::new(),
        }
    }

    /// Shows `mesh` and fits the camera to it — only when it differs from the mesh shown, so
    /// the user's view survives the per-frame call.
    pub fn set_mesh(&mut self, mesh: &TriangleMesh) {
        let key = mesh_key(mesh);
        if self.mesh == Some(key) {
            return;
        }
        self.mesh = Some(key);
        self.overlay = None;
        self.viewer
            .set_mesh(MeshInput::from_triangle_mesh(mesh), true);
    }

    /// TOR-05-jOrfkkV: draws `mesh` with one colour per triangle (`triangle_colors`, 0-1 sRGB —
    /// S-05 passes the selected field through `theme::colormap`). A triangle with no colour
    /// is drawn in the plain surface colour.
    pub fn set_colored_mesh(&mut self, mesh: &TriangleMesh, triangle_colors: &[[f32; 3]]) {
        self.set_mesh(mesh);
        let surface = crate::theme::rgb_f32(crate::theme::DARK.mesh_surface);
        self.colors = (0..mesh.triangles.len())
            .map(|i| triangle_colors.get(i).copied().unwrap_or(surface))
            .collect();
        let bytes = self
            .colors
            .iter()
            .map(|c| c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8))
            .collect();
        self.viewer.set_triangle_colors(bytes);
    }

    /// S-05: shows the case's boundary surface with its result fields, coloured by field
    /// `field` through the viewer's colour map (so its range, log, bands, legend and slice
    /// controls act on real values). The first scene starts on the viridis map S-05 has always
    /// used; later scenes keep the user's map and settings.
    pub fn set_post_scene(&mut self, scene: crate::screens::post_scene::PostScene, field: usize) {
        if self.mesh.is_none() && self.viewer.fields().is_empty() {
            self.viewer.settings.colormap = crate::viewer::colormap::ColorMap::Viridis;
        }
        // The key only marks that a mesh is shown; `set_mesh` with a `TriangleMesh` rebuilds.
        self.mesh = None;
        self.overlay = None;
        self.colors.clear();
        self.viewer.set_mesh(scene.surface, true);
        self.viewer.set_fields(scene.fields, false);
        self.viewer.select_field(field);
    }

    /// TOR-02-Yo3vqyT: draws `highlight` (the faces of exactly the cells that failed the
    /// selected Mesh Check row) on top of the mesh with a glow (MSH-33); `None` clears it.
    pub fn set_highlight_overlay(&mut self, mesh: &TriangleMesh, highlight: Option<&TriangleMesh>) {
        self.set_mesh(mesh);
        let key = highlight.map(mesh_key);
        if self.overlay == Some(key) {
            return;
        }
        self.overlay = Some(key);
        self.viewer
            .set_highlight(highlight.map(MeshInput::from_triangle_mesh));
    }

    /// How many triangles the viewport draws.
    pub fn triangle_count(&self) -> usize {
        self.viewer.source_triangle_count()
    }

    /// The colour of triangle `index` (0-1 sRGB), if it exists.
    pub fn triangle_color(&self, index: usize) -> Option<[f32; 3]> {
        if index >= self.triangle_count() {
            return None;
        }
        if let Some([r, g, b]) = self.viewer.field_color(index) {
            return Some([r, g, b].map(|c| f32::from(c) / 255.0));
        }
        Some(
            self.colors
                .get(index)
                .copied()
                .unwrap_or(crate::theme::rgb_f32(crate::theme::DARK.mesh_surface)),
        )
    }

    /// TOR-05-z7SkUGs: a world-space ray through `screen_pos` in `rect` (the canvas rect),
    /// through the same camera the mesh is drawn with.
    pub fn screen_to_ray(&self, screen_pos: egui::Pos2, rect: egui::Rect) -> ([f32; 3], [f32; 3]) {
        let (o, d) = self.viewer.camera.screen_to_ray(screen_pos, rect);
        (o.to_array(), d.to_array())
    }

    /// TOR-05-z7SkUGs: where world `point` appears in `rect`.
    pub fn world_to_screen(&self, point: [f32; 3], rect: egui::Rect) -> Option<egui::Pos2> {
        self.viewer
            .camera
            .world_to_screen(glam::Vec3::from(point), rect)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, render_state: Option<&egui_wgpu::RenderState>) {
        self.ui_with_response(ui, render_state);
    }

    /// Draws the viewer (toolbar + canvas) and returns the canvas' response (its rect is the
    /// canvas, which `screen_to_ray`/`world_to_screen` take).
    pub fn ui_with_response(
        &mut self,
        ui: &mut egui::Ui,
        render_state: Option<&egui_wgpu::RenderState>,
    ) -> egui::Response {
        let height = (ui.clip_rect().height() * 0.62).clamp(320.0, 720.0);
        let size = egui::vec2(ui.available_width(), height);
        self.viewer
            .show(ui, render_state, size, &mut |_, _| {})
            .response
    }
}

/// One drawn vertex of the plain mesh + overlay (kept for the Mesh Workspace's highlight test:
/// exactly the overlay's triangles carry the highlight colour).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub color: [f32; 3],
}

/// Every triangle corner of `mesh` in the plain surface colour, then of `overlay` in the
/// highlight colour (theme tokens, the same in both themes).
pub fn build_vertex_data_with_overlay(
    mesh: &TriangleMesh,
    overlay: Option<&TriangleMesh>,
) -> Vec<Vertex> {
    let surface = crate::theme::rgb_f32(crate::theme::DARK.mesh_surface);
    let highlight = crate::theme::rgb_f32(crate::theme::DARK.mesh_highlight);
    let mut out = Vec::new();
    for (source, color) in [(Some(mesh), surface), (overlay, highlight)] {
        let Some(source) = source else { continue };
        for tri in &source.triangles {
            for &i in tri {
                out.push(Vertex {
                    position: source.vertices[i as usize],
                    color,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tetra() -> TriangleMesh {
        TriangleMesh {
            vertices: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3], [0, 3, 1]],
        }
    }

    /// Issue #121: the per-frame `set_mesh` call no longer re-fits the camera (the user's
    /// orbit survives) or rebuilds the mesh.
    #[test]
    fn repeated_set_mesh_keeps_the_camera_and_the_prepared_mesh() {
        let mesh = tetra();
        let mut vp = MeshViewport::new();
        vp.set_mesh(&mesh);
        let id = vp.viewer.mesh().unwrap().id;
        vp.viewer.camera.rotate(egui::vec2(80.0, 20.0), 400.0);
        let pose = vp.viewer.camera.pose();
        for _ in 0..5 {
            vp.set_mesh(&mesh);
            vp.set_highlight_overlay(&mesh, None);
        }
        assert_eq!(vp.viewer.camera.pose(), pose);
        assert_eq!(vp.viewer.mesh().unwrap().id, id);
    }

    #[test]
    fn overlay_triangles_are_exactly_the_highlighted_ones() {
        let mesh = tetra();
        let overlay = TriangleMesh {
            vertices: vec![[5.0, 0.0, 0.0], [6.0, 0.0, 0.0], [5.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]],
        };
        let surface = crate::theme::rgb_f32(crate::theme::DARK.mesh_surface);
        let highlight = crate::theme::rgb_f32(crate::theme::DARK.mesh_highlight);
        let data = build_vertex_data_with_overlay(&mesh, Some(&overlay));
        assert_eq!(data.len(), 12);
        assert!(data[..9].iter().all(|v| v.color == surface));
        assert!(data[9..].iter().all(|v| v.color == highlight));
        let mut vp = MeshViewport::new();
        vp.set_highlight_overlay(&mesh, Some(&overlay));
        assert_eq!(vp.viewer.highlight_triangle_count(), 1);
        vp.set_highlight_overlay(&mesh, None);
        assert_eq!(vp.viewer.highlight_triangle_count(), 0);
    }

    /// Each triangle takes its own colour; a missing colour falls back to the surface token.
    #[test]
    fn set_colored_mesh_colours_each_triangle() {
        let mesh = tetra();
        let mut vp = MeshViewport::new();
        vp.set_colored_mesh(&mesh, &[[1.0, 0.0, 0.0]]);
        assert_eq!(vp.triangle_count(), 3);
        assert_eq!(vp.triangle_color(0), Some([1.0, 0.0, 0.0]));
        assert_eq!(
            vp.triangle_color(1),
            Some(crate::theme::rgb_f32(crate::theme::DARK.mesh_surface))
        );
        assert_eq!(vp.triangle_color(3), None);
    }

    /// TOR-05-z7SkUGs: `world_to_screen` and `screen_to_ray` are inverses.
    #[test]
    fn world_to_screen_round_trips_through_screen_to_ray() {
        let mut vp = MeshViewport::new();
        vp.set_mesh(&tetra());
        let rect = egui::Rect::from_min_size(egui::pos2(30.0, 200.0), egui::vec2(900.0, 280.0));
        let point = glam::Vec3::new(0.25, 0.3, 0.2);
        let screen = vp.world_to_screen(point.into(), rect).unwrap();
        let (o, d) = vp.screen_to_ray(screen, rect);
        let (o, d) = (glam::Vec3::from(o), glam::Vec3::from(d));
        let closest = o + d * (point - o).dot(d);
        assert!((closest - point).length() < 1e-4);
    }
}
