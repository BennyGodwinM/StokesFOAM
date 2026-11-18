//! A minimal real 3D mesh viewport (TOR-02-Yo3vqyT) — flat-shaded triangles, one directional
//! light, a basic orbit camera (drag to orbit, scroll to zoom), and per-triangle recoloring for
//! highlighted cells. No prior epic built any 3D mesh-rendering viewport (`mVeMcNZ` only wired
//! `wgpu` as `eframe`'s window backend); this epic's own scope decision was to build exactly
//! enough to satisfy the Then clause literally, not a polished viewport — later epics (e.g.
//! jNF7Dy7's cut-plane viewport) can extend this rather than duplicate it.
//!
//! Pixel-level rendering correctness has no automated check (there is no way to assert GPU
//! output in this test setup) — it is confirmed by the user's own manual `cargo run` per
//! `CLAUDE.md`'s established UI verification convention. The orbit-camera math and the
//! per-triangle highlight computation (the parts that can be asserted) have unit tests below.

use geometry::mesh::TriangleMesh;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Vertex {
    pub(crate) position: [f32; 3],
    pub(crate) normal: [f32; 3],
    pub(crate) highlighted: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
}

const SHADER_SOURCE: &str = r#"
struct CameraUniform {
    view_proj: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> camera: CameraUniform;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) highlighted: f32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) highlighted: f32,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(in.position, 1.0);
    out.normal = in.normal;
    out.highlighted = in.highlighted;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let light_dir = normalize(vec3<f32>(0.4, 0.8, 0.5));
    let brightness = max(dot(normalize(in.normal), light_dir), 0.15);
    let base_color = select(vec3<f32>(0.55, 0.58, 0.62), vec3<f32>(0.85, 0.25, 0.2), in.highlighted > 0.5);
    return vec4<f32>(base_color * brightness, 1.0);
}
"#;

struct GpuResources {
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    vertex_count: u32,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl GpuResources {
    fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh_viewport_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SOURCE.into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh_viewport_bind_group_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh_viewport_camera_uniform"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesh_viewport_bind_group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh_viewport_pipeline_layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32,
                },
            ],
        };

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh_viewport_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                compilation_options: Default::default(),
                buffers: &[vertex_layout],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            // No depth-stencil attachment: the paint callback draws into egui's own shared,
            // color-only render pass (there's no separate pass/attachment this callback could
            // give a depth buffer to), so depth testing isn't available here. Documented
            // simplification for this minimal viewport — a concave or self-occluding mesh may
            // show triangles in submission order rather than true visibility order.
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh_viewport_vertex_buffer"),
            size: 0,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            vertex_buffer,
            vertex_count: 0,
            uniform_buffer,
            bind_group,
        }
    }
}

/// The orbit camera's state: yaw/pitch around a fixed pivot (the mesh's center), and distance.
#[derive(Clone, Copy, Debug)]
pub struct OrbitCamera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub pivot: [f32; 3],
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            yaw: 0.6,
            pitch: 0.5,
            distance: 5.0,
            pivot: [0.0, 0.0, 0.0],
        }
    }
}

impl OrbitCamera {
    /// TOR-02-Yo3vqyT (camera math): a drag of `delta` (screen pixels) updates yaw/pitch,
    /// clamping pitch so the camera can't flip past straight up/down.
    pub fn orbit(&mut self, delta: egui::Vec2) {
        const SENSITIVITY: f32 = 0.01;
        self.yaw -= delta.x * SENSITIVITY;
        self.pitch = (self.pitch + delta.y * SENSITIVITY).clamp(-1.5, 1.5);
    }

    pub fn zoom(&mut self, scroll_delta: f32) {
        const SENSITIVITY: f32 = 0.002;
        self.distance = (self.distance * (1.0 - scroll_delta * SENSITIVITY)).max(0.01);
    }

    fn eye(&self) -> glam::Vec3 {
        let pivot = glam::Vec3::from(self.pivot);
        let offset = glam::Vec3::new(
            self.distance * self.pitch.cos() * self.yaw.sin(),
            self.distance * self.pitch.sin(),
            self.distance * self.pitch.cos() * self.yaw.cos(),
        );
        pivot + offset
    }

    fn view_proj(&self, aspect: f32) -> glam::Mat4 {
        let pivot = glam::Vec3::from(self.pivot);
        let view = glam::Mat4::look_at_rh(self.eye(), pivot, glam::Vec3::Y);
        let proj =
            glam::Mat4::perspective_rh(45.0_f32.to_radians(), aspect.max(0.01), 0.01, 1000.0);
        proj * view
    }

    /// TOR-05-z7SkUGs: unprojects a screen-space position (in `rect`'s own coordinates) into a
    /// world-space ray, via the inverse of the same `view_proj` matrix the renderer uses —
    /// Post-Processing intersects this ray with its analytic cut plane, never with mesh
    /// triangles directly.
    pub fn screen_to_ray(&self, screen_pos: egui::Pos2, rect: egui::Rect) -> ([f32; 3], [f32; 3]) {
        let aspect = rect.width() / rect.height().max(1.0);
        let inv_view_proj = self.view_proj(aspect).inverse();
        let ndc_x = ((screen_pos.x - rect.left()) / rect.width().max(1.0)) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((screen_pos.y - rect.top()) / rect.height().max(1.0)) * 2.0;
        let near = inv_view_proj.project_point3(glam::Vec3::new(ndc_x, ndc_y, -1.0));
        let far = inv_view_proj.project_point3(glam::Vec3::new(ndc_x, ndc_y, 1.0));
        let direction = (far - near).normalize();
        (self.eye().into(), direction.into())
    }
}

/// A minimal 3D mesh view. `set_mesh`/`set_highlighted_cells` are cheap to call every frame;
/// the GPU-side vertex buffer is only rebuilt when the mesh or the highlight set actually
/// changes, tracked via `dirty`.
pub struct MeshViewport {
    camera: OrbitCamera,
    vertex_data: Vec<Vertex>,
    dirty: bool,
}

impl MeshViewport {
    pub fn new() -> Self {
        Self {
            camera: OrbitCamera::default(),
            vertex_data: Vec::new(),
            dirty: false,
        }
    }

    pub fn set_mesh(&mut self, mesh: &TriangleMesh) {
        self.vertex_data = build_vertex_data_with_overlay(mesh, None);
        let bbox = mesh.bounding_box();
        self.camera.pivot = bbox.center();
        let extent = bbox.extent(0).max(bbox.extent(1)).max(bbox.extent(2));
        self.camera.distance = (extent * 2.0).max(1.0);
        self.dirty = true;
    }

    /// TOR-02-Yo3vqyT: draws `mesh` normally plus `highlight` (the faces of exactly the cells
    /// that failed the selected Mesh Check row, from `meshing::poly_topology`) highlighted on
    /// top. `None` clears the highlight. Does not move the camera.
    pub fn set_highlight_overlay(&mut self, mesh: &TriangleMesh, highlight: Option<&TriangleMesh>) {
        self.vertex_data = build_vertex_data_with_overlay(mesh, highlight);
        self.dirty = true;
    }

    /// TOR-05-z7SkUGs: passes through to the camera's own unprojection — Post-Processing turns
    /// a click into a world-space ray without needing access to the camera itself.
    pub fn screen_to_ray(&self, screen_pos: egui::Pos2, rect: egui::Rect) -> ([f32; 3], [f32; 3]) {
        self.camera.screen_to_ray(screen_pos, rect)
    }

    /// Allocates the viewport's screen space, updates the camera from drag/scroll input, and
    /// (when a real `wgpu` render state is available) registers the paint callback that
    /// actually draws the mesh.
    pub fn ui(&mut self, ui: &mut egui::Ui, render_state: Option<&egui_wgpu::RenderState>) {
        self.ui_with_response(ui, render_state);
    }

    /// TOR-05-z7SkUGs: the same rendering `ui` does, but senses clicks too and returns the
    /// `Response` so a caller (Post-Processing) can turn a click into a point-pick. `ui()` is
    /// an unchanged wrapper around this that discards the response — `MeshWorkspace`'s existing
    /// drag-to-orbit/scroll-to-zoom behavior is identical either way.
    pub fn ui_with_response(
        &mut self,
        ui: &mut egui::Ui,
        render_state: Option<&egui_wgpu::RenderState>,
    ) -> egui::Response {
        let desired_size = egui::vec2(ui.available_width(), 280.0);
        let (rect, response) = ui.allocate_exact_size(desired_size, egui::Sense::click_and_drag());

        if response.dragged() {
            self.camera.orbit(response.drag_delta());
        }
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 && response.hovered() {
            self.camera.zoom(scroll);
        }

        let Some(render_state) = render_state else {
            ui.painter()
                .rect_filled(rect, 0.0, egui::Color32::from_gray(40));
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "3D viewport (no GPU render state)",
                egui::FontId::default(),
                egui::Color32::from_gray(180),
            );
            return response;
        };

        let aspect = rect.width() / rect.height().max(1.0);
        let view_proj = self.camera.view_proj(aspect).to_cols_array_2d();
        let vertex_data = if self.dirty {
            self.dirty = false;
            Some(self.vertex_data.clone())
        } else {
            None
        };

        let callback = MeshPaintCallback {
            view_proj,
            vertex_data,
            target_format: render_state.target_format,
        };
        ui.painter()
            .add(egui_wgpu::Callback::new_paint_callback(rect, callback));
        response
    }
}

/// The per-frame data the paint callback needs. `prepare`/`paint` take `&self` (the trait is
/// `Send + Sync`), so GPU resources that must persist across frames (the pipeline, buffers) live
/// in `CallbackResources` instead, keyed by `GpuResources`'s type — inserted once, updated every
/// frame `vertex_data` is `Some`.
struct MeshPaintCallback {
    view_proj: [[f32; 4]; 4],
    vertex_data: Option<Vec<Vertex>>,
    target_format: wgpu::TextureFormat,
}

impl egui_wgpu::CallbackTrait for MeshPaintCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if !callback_resources.contains::<GpuResources>() {
            callback_resources.insert(GpuResources::new(device, self.target_format));
        }
        let resources: &mut GpuResources = callback_resources.get_mut().unwrap();
        queue.write_buffer(
            &resources.uniform_buffer,
            0,
            bytemuck::bytes_of(&CameraUniform {
                view_proj: self.view_proj,
            }),
        );
        if let Some(data) = &self.vertex_data {
            resources.vertex_buffer =
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("mesh_viewport_vertex_buffer"),
                    contents: bytemuck::cast_slice(data),
                    usage: wgpu::BufferUsages::VERTEX,
                });
            resources.vertex_count = data.len() as u32;
        }
        Vec::new()
    }

    fn paint<'a>(
        &'a self,
        _info: egui::epaint::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'a>,
        callback_resources: &'a egui_wgpu::CallbackResources,
    ) {
        let resources: &GpuResources = callback_resources.get().unwrap();
        render_pass.set_pipeline(&resources.pipeline);
        render_pass.set_bind_group(0, &resources.bind_group, &[]);
        render_pass.set_vertex_buffer(0, resources.vertex_buffer.slice(..));
        render_pass.draw(0..resources.vertex_count, 0..1);
    }
}

impl Default for MeshViewport {
    fn default() -> Self {
        Self::new()
    }
}

/// Builds a flat (non-indexed, 3 verts per triangle) vertex buffer with a per-triangle flat
/// normal: every triangle of `mesh` unflagged, then every triangle of `overlay` (if any) with
/// its highlight flag set.
pub(crate) fn build_vertex_data_with_overlay(
    mesh: &TriangleMesh,
    overlay: Option<&TriangleMesh>,
) -> Vec<Vertex> {
    let overlay_len = overlay.map_or(0, |o| o.triangles.len());
    let mut out = Vec::with_capacity((mesh.triangles.len() + overlay_len) * 3);
    for (source, flag) in [(Some(mesh), 0.0), (overlay, 1.0)] {
        let Some(source) = source else { continue };
        for tri in &source.triangles {
            let [a, b, c] = tri.map(|idx| source.vertices[idx as usize]);
            let normal = flat_normal(a, b, c);
            for v in [a, b, c] {
                out.push(Vertex {
                    position: v,
                    normal,
                    highlighted: flag,
                });
            }
        }
    }
    out
}

fn flat_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let ab = glam::Vec3::from(b) - glam::Vec3::from(a);
    let ac = glam::Vec3::from(c) - glam::Vec3::from(a);
    ab.cross(ac).normalize_or_zero().to_array()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-02-Yo3vqyT (camera math): a known drag delta produces the expected yaw/pitch change,
    /// with pitch clamped so the camera can't flip past straight up/down.
    #[test]
    fn test_orbit_updates_yaw_and_pitch_within_clamp() {
        let mut camera = OrbitCamera {
            yaw: 0.0,
            pitch: 0.0,
            distance: 5.0,
            pivot: [0.0, 0.0, 0.0],
        };
        camera.orbit(egui::vec2(100.0, 0.0));
        assert!(camera.yaw < 0.0, "dragging right should decrease yaw");

        camera.pitch = 1.49;
        camera.orbit(egui::vec2(0.0, 1000.0));
        assert!(camera.pitch <= 1.5, "pitch must stay clamped");
    }

    #[test]
    fn test_zoom_never_goes_non_positive() {
        let mut camera = OrbitCamera::default();
        for _ in 0..10_000 {
            camera.zoom(1000.0);
        }
        assert!(camera.distance > 0.0);
    }

    /// TOR-05-z7SkUGs: a click at the exact center of the viewport rect produces a ray pointing
    /// from the camera's eye straight at its pivot (the point the camera is looking at).
    #[test]
    fn test_screen_to_ray_through_a_known_point_hits_that_point_on_the_near_plane() {
        let camera = OrbitCamera {
            yaw: 0.0,
            pitch: 0.0,
            distance: 5.0,
            pivot: [0.0, 0.0, 0.0],
        };
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let (origin, direction) = camera.screen_to_ray(rect.center(), rect);

        let eye = camera.eye();
        assert!((origin[0] - eye.x).abs() < 1e-4);
        assert!((origin[1] - eye.y).abs() < 1e-4);
        assert!((origin[2] - eye.z).abs() < 1e-4);

        let expected_dir = (glam::Vec3::from(camera.pivot) - eye).normalize();
        let dot = direction[0] * expected_dir.x
            + direction[1] * expected_dir.y
            + direction[2] * expected_dir.z;
        assert!(
            dot > 0.999,
            "a center-screen ray should point almost exactly at the pivot, got dot={dot}"
        );
    }

    /// TOR-02-Yo3vqyT: the geometry's triangles are drawn unflagged and exactly the overlay's
    /// (failed-cell) triangles are flagged highlighted; no overlay flags nothing.
    #[test]
    fn test_overlay_triangles_are_exactly_the_highlighted_ones() {
        let mesh = TriangleMesh {
            vertices: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3], [0, 3, 1]],
        };
        let overlay = TriangleMesh {
            vertices: vec![[5.0, 0.0, 0.0], [6.0, 0.0, 0.0], [5.0, 1.0, 0.0]],
            triangles: vec![[0, 1, 2]],
        };
        let data = build_vertex_data_with_overlay(&mesh, Some(&overlay));
        assert_eq!(data.len(), 12);
        assert!(data[0..9].iter().all(|v| v.highlighted == 0.0));
        assert!(data[9..12].iter().all(|v| v.highlighted == 1.0));
        assert_eq!(data[9].position, [5.0, 0.0, 0.0]);

        let plain = build_vertex_data_with_overlay(&mesh, None);
        assert!(plain.iter().all(|v| v.highlighted == 0.0));
    }
}
