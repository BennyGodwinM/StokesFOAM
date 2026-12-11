//! The viewer's GPU side (wgpu): pipelines, per-viewer off-screen targets (4x MSAA linear HDR
//! colour, a selection mask, reversed-Z depth, weighted-blended transparency targets) and the
//! composite into egui's pass. Geometry is vertex-pulled from storage buffers, so a mesh costs
//! positions + octahedral normals + indices + one attribute word and one scalar per triangle.
//!
//! Each viewer instance owns its targets and buffers (keyed by its id in `ViewerRenderer`,
//! which lives in egui-wgpu's `CallbackResources`) and frees them when the viewer is dropped,
//! so any number of viewers can be drawn in one frame, in any panel or OS window.

use super::colormap::{ColorMap, LUT_SIZE};
use super::scene::PreparedMesh;
use glam::{Mat4, Vec3, Vec4};
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use wgpu::util::DeviceExt;

pub const SAMPLES: u32 = 4;
pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub const MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg8Unorm;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub const ACCUM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub const REVEAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

const SHADER_SOURCE: &str = include_str!("shaders.wgsl");
const COMPOSITE_MARKER: &str = "// ---- Composite";

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FrameUniform {
    pub view_proj: [[f32; 4]; 4],
    pub eye: [f32; 4],
    pub forward: [f32; 4],
    pub right: [f32; 4],
    pub up: [f32; 4],
    pub world_up: [f32; 4],
    pub viewport: [f32; 4],
    pub clip_plane: [f32; 4],
    pub clip_box_min: [f32; 4],
    pub clip_box_max: [f32; 4],
    pub params: [f32; 4],
    pub scalar: [f32; 4],
    pub flags: [u32; 4],
    pub key_light: [f32; 4],
    pub fill_light: [f32; 4],
    pub sky: [f32; 4],
    pub ground: [f32; 4],
    pub edge_color: [f32; 4],
    pub select_color: [f32; 4],
    pub highlight_color: [f32; 4],
    pub nan_color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LayerUniform {
    pub color: [f32; 4],
    pub flags: [u32; 4],
    pub extra: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CompositeUniform {
    pub bg_top: [f32; 4],
    pub bg_bottom: [f32; 4],
    pub select_glow: [f32; 4],
    pub highlight_glow: [f32; 4],
    pub params: [f32; 4],
    pub size: [f32; 4],
}

/// Per-triangle display data in BVH order: `attrs` packs sRGB colour (low 24 bits) and flags
/// (high 8: 1 selected, 2 highlighted, 4 hidden); `scalars` is the field value (NaN = none).
#[derive(Debug, Default)]
pub struct AttrData {
    pub version: u64,
    pub attrs: Vec<u32>,
    pub scalars: Vec<f32>,
}

pub const FLAG_SELECTED: u32 = 1;
pub const FLAG_HIGHLIGHT: u32 = 2;
pub const FLAG_HIDDEN: u32 = 4;

pub fn pack_attr(rgb: [u8; 3], flags: u32) -> u32 {
    rgb[0] as u32 | (rgb[1] as u32) << 8 | (rgb[2] as u32) << 16 | flags << 24
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeSet {
    None,
    Feature,
    All,
}

/// One mesh layer to draw this frame.
pub struct LayerDraw {
    pub slot: u32,
    pub mesh: Arc<PreparedMesh>,
    pub attrs: Arc<AttrData>,
    pub uniform: LayerUniform,
    pub surface: bool,
    pub transparent: bool,
    pub edges: EdgeSet,
    pub points: bool,
    pub use_lod: bool,
}

/// Everything one viewer draws in one frame.
pub struct SceneDraw {
    pub frame: FrameUniform,
    pub composite: CompositeUniform,
    pub colormap: ColorMap,
    pub layers: Vec<LayerDraw>,
}

impl SceneDraw {
    fn any_transparent(&self) -> bool {
        self.layers.iter().any(|l| l.surface && l.transparent)
    }
}

struct Targets {
    size: [u32; 2],
    hdr_ms: wgpu::TextureView,
    hdr: wgpu::TextureView,
    mask_ms: wgpu::TextureView,
    mask: wgpu::TextureView,
    depth: wgpu::TextureView,
    accum_ms: wgpu::TextureView,
    accum: wgpu::TextureView,
    reveal_ms: wgpu::TextureView,
    reveal: wgpu::TextureView,
}

struct LodGpu {
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    triangles: u32,
    // Kept alive for the bind group.
    _buffers: Vec<wgpu::Buffer>,
}

struct LayerGpu {
    mesh_id: u64,
    attr_version: u64,
    triangles: u32,
    vertices: u32,
    feature_edges: u32,
    all_edges: u32,
    uniform: wgpu::Buffer,
    attrs: wgpu::Buffer,
    scalars: wgpu::Buffer,
    bind: wgpu::BindGroup,
    lod: Option<LodGpu>,
    _buffers: Vec<wgpu::Buffer>,
}

struct ViewerGpu {
    token: Weak<()>,
    frame_buf: wgpu::Buffer,
    frame_bind: wgpu::BindGroup,
    cmap_tex: wgpu::Texture,
    cmap: Option<ColorMap>,
    composite_buf: wgpu::Buffer,
    targets: Option<Targets>,
    composite_bind: Option<wgpu::BindGroup>,
    layers: HashMap<u32, LayerGpu>,
    ranges: Vec<(u32, u32)>,
    oit: bool,
}

/// Shared pipelines plus every live viewer's GPU state.
pub struct ViewerRenderer {
    surface: wgpu::RenderPipeline,
    oit: wgpu::RenderPipeline,
    edges: wgpu::RenderPipeline,
    points: wgpu::RenderPipeline,
    frame_layout: wgpu::BindGroupLayout,
    layer_layout: wgpu::BindGroupLayout,
    composite_layout: wgpu::BindGroupLayout,
    composite_module: wgpu::ShaderModule,
    composite_pipeline_layout: wgpu::PipelineLayout,
    composite: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
    viewers: HashMap<u64, ViewerGpu>,
    max_binding: u64,
}

fn storage_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture_entry(binding: u32, filterable: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

const OPAQUE_TARGETS: [Option<wgpu::ColorTargetState>; 2] = [
    Some(wgpu::ColorTargetState {
        format: HDR_FORMAT,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    }),
    Some(wgpu::ColorTargetState {
        format: MASK_FORMAT,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    }),
];

const LINE_TARGETS: [Option<wgpu::ColorTargetState>; 2] = [
    Some(wgpu::ColorTargetState {
        format: HDR_FORMAT,
        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    }),
    Some(wgpu::ColorTargetState {
        format: MASK_FORMAT,
        blend: None,
        write_mask: wgpu::ColorWrites::empty(),
    }),
];

impl ViewerRenderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let (main_src, rest) = SHADER_SOURCE
            .split_once(COMPOSITE_MARKER)
            .expect("composite marker in shaders.wgsl");
        // Skip the rest of the marker line.
        let composite_src = rest.split_once('\n').map_or("", |(_, src)| src);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viewer_shaders"),
            source: wgpu::ShaderSource::Wgsl(main_src.into()),
        });
        let composite_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viewer_composite"),
            source: wgpu::ShaderSource::Wgsl(composite_src.into()),
        });
        let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("viewer_frame_layout"),
            entries: &[
                uniform_entry(0, vf),
                texture_entry(1, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layer_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("viewer_layer_layout"),
            entries: &[
                uniform_entry(0, vf),
                storage_entry(1),
                storage_entry(2),
                storage_entry(3),
                storage_entry(4),
                storage_entry(5),
                storage_entry(6),
                storage_entry(7),
            ],
        });
        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("viewer_composite_layout"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                texture_entry(1, false),
                texture_entry(2, false),
                texture_entry(3, false),
                texture_entry(4, false),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("viewer_layout"),
            bind_group_layouts: &[&frame_layout, &layer_layout],
            push_constant_ranges: &[],
        });
        let composite_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("viewer_composite_layout"),
                bind_group_layouts: &[&composite_layout],
                push_constant_ranges: &[],
            });
        let ms = wgpu::MultisampleState {
            count: SAMPLES,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };
        let depth = |write: bool, compare, bias: wgpu::DepthBiasState| {
            Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: write,
                depth_compare: compare,
                stencil: wgpu::StencilState::default(),
                bias,
            })
        };
        // Reversed Z: push surfaces slightly away (towards 0) so coincident edges win.
        let surface_bias = wgpu::DepthBiasState {
            constant: -2,
            slope_scale: -1.5,
            clamp: 0.0,
        };
        let pipeline = |label: &str,
                        vs: &str,
                        fs: &str,
                        targets: &[Option<wgpu::ColorTargetState>],
                        depth_stencil: Option<wgpu::DepthStencilState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: vs,
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: fs,
                    compilation_options: Default::default(),
                    targets,
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    // Two-sided: CFD surfaces are often open or inconsistently wound.
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil,
                multisample: ms,
                multiview: None,
            })
        };
        let surface = pipeline(
            "viewer_surface",
            "vs_surface",
            "fs_surface",
            &OPAQUE_TARGETS,
            depth(true, wgpu::CompareFunction::Greater, surface_bias),
        );
        let oit = pipeline(
            "viewer_surface_oit",
            "vs_surface",
            "fs_surface_oit",
            &[
                Some(wgpu::ColorTargetState {
                    format: ACCUM_FORMAT,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                }),
                Some(wgpu::ColorTargetState {
                    format: REVEAL_FORMAT,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::OneMinusSrc,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::OneMinusSrc,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                }),
            ],
            depth(false, wgpu::CompareFunction::Greater, Default::default()),
        );
        let edges = pipeline(
            "viewer_edges",
            "vs_edge",
            "fs_line",
            &LINE_TARGETS,
            depth(
                true,
                wgpu::CompareFunction::GreaterEqual,
                Default::default(),
            ),
        );
        let points = pipeline(
            "viewer_points",
            "vs_point",
            "fs_point",
            &OPAQUE_TARGETS,
            depth(
                true,
                wgpu::CompareFunction::GreaterEqual,
                Default::default(),
            ),
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("viewer_cmap_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let limits = device.limits();
        Self {
            surface,
            oit,
            edges,
            points,
            frame_layout,
            layer_layout,
            composite_layout,
            composite_module,
            composite_pipeline_layout,
            composite: HashMap::new(),
            sampler,
            viewers: HashMap::new(),
            max_binding: (limits.max_storage_buffer_binding_size as u64)
                .min(limits.max_buffer_size),
        }
    }

    fn composite_pipeline(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> &wgpu::RenderPipeline {
        let (module, layout) = (&self.composite_module, &self.composite_pipeline_layout);
        self.composite.entry(format).or_insert_with(|| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("viewer_composite"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: "vs_blit",
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: "fs_composite",
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
            })
        })
    }

    /// Drops the GPU state of viewers that no longer exist.
    fn collect_garbage(&mut self) {
        self.viewers.retain(|_, v| v.token.strong_count() > 0);
    }

    /// Bytes of GPU memory a viewer's mesh buffers use (for the stats line).
    pub fn viewer_count(&self) -> usize {
        self.viewers.len()
    }

    /// Records the off-screen scene passes for viewer `id` at `size` pixels and prepares its
    /// composite (drawn by `paint`) for a target of `format`.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        id: u64,
        token: &Arc<()>,
        size: [u32; 2],
        format: wgpu::TextureFormat,
        draw: &SceneDraw,
    ) {
        self.collect_garbage();
        self.composite_pipeline(device, format);
        let size = [size[0].max(1), size[1].max(1)];
        let frame_layout = &self.frame_layout;
        let sampler = &self.sampler;
        let viewer = self.viewers.entry(id).or_insert_with(|| {
            new_viewer_gpu(device, frame_layout, sampler, Arc::downgrade(token))
        });
        if viewer.targets.as_ref().map(|t| t.size) != Some(size) {
            let targets = create_targets(device, size);
            viewer.composite_bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("viewer_composite_bind"),
                layout: &self.composite_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: viewer.composite_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&targets.hdr),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&targets.mask),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&targets.accum),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&targets.reveal),
                    },
                ],
            }));
            viewer.targets = Some(targets);
        }
        if viewer.cmap != Some(draw.colormap) {
            let lut = draw.colormap.lut();
            queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &viewer.cmap_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&lut),
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(LUT_SIZE as u32 * 4),
                    rows_per_image: Some(1),
                },
                wgpu::Extent3d {
                    width: LUT_SIZE as u32,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            viewer.cmap = Some(draw.colormap);
        }
        queue.write_buffer(&viewer.frame_buf, 0, bytemuck::bytes_of(&draw.frame));
        let mut composite = draw.composite;
        composite.size = [size[0] as f32, size[1] as f32, 0.0, 0.0];
        viewer.oit = draw.any_transparent();
        composite.params[2] = if viewer.oit { 1.0 } else { 0.0 };
        // egui draws into a non-sRGB target with gamma-space colours: encode there.
        composite.params[1] = if format.is_srgb() { 0.0 } else { 1.0 };
        queue.write_buffer(&viewer.composite_buf, 0, bytemuck::bytes_of(&composite));

        // Upload changed layers; drop layers no longer drawn.
        viewer
            .layers
            .retain(|slot, _| draw.layers.iter().any(|l| l.slot == *slot));
        for l in &draw.layers {
            let stale = viewer
                .layers
                .get(&l.slot)
                .is_none_or(|g| g.mesh_id != l.mesh.id);
            if stale {
                if let Some(gpu) = upload_layer(device, &self.layer_layout, l, self.max_binding) {
                    viewer.layers.insert(l.slot, gpu);
                } else {
                    viewer.layers.remove(&l.slot);
                    continue;
                }
            }
            let Some(gpu) = viewer.layers.get_mut(&l.slot) else {
                continue;
            };
            if gpu.attr_version != l.attrs.version {
                if l.attrs.attrs.len() == gpu.triangles as usize {
                    queue.write_buffer(&gpu.attrs, 0, bytemuck::cast_slice(&l.attrs.attrs));
                }
                if l.attrs.scalars.len() == gpu.triangles as usize {
                    queue.write_buffer(&gpu.scalars, 0, bytemuck::cast_slice(&l.attrs.scalars));
                }
                gpu.attr_version = l.attrs.version;
            }
            queue.write_buffer(&gpu.uniform, 0, bytemuck::bytes_of(&l.uniform));
            if let Some(lod) = &gpu.lod {
                let mut u = l.uniform;
                u.flags[1] = 1;
                u.flags[2] = 1;
                queue.write_buffer(&lod.uniform, 0, bytemuck::bytes_of(&u));
            }
        }

        let Some(targets) = viewer.targets.as_ref() else {
            return;
        };
        let planes = frustum_planes(Mat4::from_cols_array_2d(&draw.frame.view_proj));
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewer_opaque"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.hdr_ms,
                        resolve_target: Some(&targets.hdr),
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.mask_ms,
                        resolve_target: Some(&targets.mask),
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_bind_group(0, &viewer.frame_bind, &[]);
            pass.set_pipeline(&self.surface);
            for l in draw.layers.iter().filter(|l| l.surface && !l.transparent) {
                let Some(gpu) = viewer.layers.get(&l.slot) else {
                    continue;
                };
                draw_surface(&mut pass, gpu, l, &planes, &mut viewer.ranges);
            }
            pass.set_pipeline(&self.edges);
            for l in &draw.layers {
                let Some(gpu) = viewer.layers.get(&l.slot) else {
                    continue;
                };
                let range = match l.edges {
                    EdgeSet::None => continue,
                    EdgeSet::Feature => 0..gpu.feature_edges,
                    EdgeSet::All => gpu.feature_edges..gpu.feature_edges + gpu.all_edges,
                };
                if range.is_empty() {
                    continue;
                }
                pass.set_bind_group(1, &gpu.bind, &[]);
                pass.draw(range.start * 6..range.end * 6, 0..1);
            }
            pass.set_pipeline(&self.points);
            for l in draw.layers.iter().filter(|l| l.points) {
                let Some(gpu) = viewer.layers.get(&l.slot) else {
                    continue;
                };
                pass.set_bind_group(1, &gpu.bind, &[]);
                pass.draw(0..gpu.vertices * 6, 0..1);
            }
        }
        if viewer.oit {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewer_transparent"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.accum_ms,
                        resolve_target: Some(&targets.accum),
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Discard,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.reveal_ms,
                        resolve_target: Some(&targets.reveal),
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                            store: wgpu::StoreOp::Discard,
                        },
                    }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_bind_group(0, &viewer.frame_bind, &[]);
            pass.set_pipeline(&self.oit);
            for l in draw.layers.iter().filter(|l| l.surface && l.transparent) {
                let Some(gpu) = viewer.layers.get(&l.slot) else {
                    continue;
                };
                draw_surface(&mut pass, gpu, l, &planes, &mut viewer.ranges);
            }
        }
    }

    /// Draws viewer `id`'s composite into the current (egui) pass.
    pub fn paint<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        id: u64,
        format: wgpu::TextureFormat,
    ) {
        let (Some(viewer), Some(pipeline)) = (self.viewers.get(&id), self.composite.get(&format))
        else {
            return;
        };
        let Some(bind) = &viewer.composite_bind else {
            return;
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Renders `draw` off-screen at `size` and returns RGBA8 pixels (sRGB-encoded,
    /// premultiplied alpha), row-major. Used for screenshot export, tests and the benchmark.
    pub fn render_offscreen(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        draw: &SceneDraw,
    ) -> Vec<u8> {
        let (texture, encoder) = self.render_offscreen_texture(device, queue, size, draw);
        read_texture(device, queue, encoder, &texture, size)
    }

    /// As `render_offscreen`, but leaves the result in a texture (`Rgba8Unorm`, which overlays
    /// can be drawn onto) and returns the encoder with the work recorded but not submitted.
    pub fn render_offscreen_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        draw: &SceneDraw,
    ) -> (wgpu::Texture, wgpu::CommandEncoder) {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let token = Arc::new(());
        let id = u64::MAX - 1;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("viewer_offscreen"),
        });
        self.viewers.remove(&id);
        self.prepare(device, queue, &mut encoder, id, &token, size, format, draw);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewer_offscreen_color"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewer_offscreen_composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            self.paint(&mut pass, id, format);
        }
        drop(token);
        (texture, encoder)
    }
}

/// Submits `encoder`, copies `texture` (RGBA8) back and returns its pixels row-major.
pub fn read_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mut encoder: wgpu::CommandEncoder,
    texture: &wgpu::Texture,
    size: [u32; 2],
) -> Vec<u8> {
    let row = size[0] * 4;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("viewer_readback"),
        size: (padded * size[1]) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::ImageCopyTexture {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::ImageCopyBuffer {
            buffer: &buffer,
            layout: wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(size[1]),
            },
        },
        wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::Maintain::Wait);
    let data = slice.get_mapped_range();
    let mut out = Vec::with_capacity((row * size[1]) as usize);
    for y in 0..size[1] {
        let start = (y * padded) as usize;
        out.extend_from_slice(&data[start..start + row as usize]);
    }
    drop(data);
    buffer.unmap();
    out
}

fn draw_surface<'a>(
    pass: &mut wgpu::RenderPass<'a>,
    gpu: &'a LayerGpu,
    l: &LayerDraw,
    planes: &[Vec4; 6],
    ranges: &mut Vec<(u32, u32)>,
) {
    if l.use_lod {
        if let Some(lod) = &gpu.lod {
            pass.set_bind_group(1, &lod.bind, &[]);
            pass.draw(0..lod.triangles * 3, 0..1);
            return;
        }
    }
    pass.set_bind_group(1, &gpu.bind, &[]);
    ranges.clear();
    if l.mesh.chunks.len() <= 1 {
        ranges.push((0, gpu.triangles));
    } else {
        for c in &l.mesh.chunks {
            if !aabb_visible(planes, c.bounds.min, c.bounds.max) {
                continue;
            }
            match ranges.last_mut() {
                Some(last) if last.1 == c.start => last.1 = c.end,
                _ => ranges.push((c.start, c.end)),
            }
        }
    }
    for &(s, e) in ranges.iter() {
        pass.draw(s * 3..e * 3, 0..1);
    }
}

/// Frustum planes (`dot(plane.xyz, p) + plane.w >= 0` inside) for a reversed-Z, 0..1 depth
/// projection.
pub fn frustum_planes(m: Mat4) -> [Vec4; 6] {
    let r = |i: usize| m.row(i);
    let (x, y, z, w) = (r(0), r(1), r(2), r(3));
    [w + x, w - x, w + y, w - y, z, w - z]
}

pub fn aabb_visible(planes: &[Vec4; 6], min: Vec3, max: Vec3) -> bool {
    planes.iter().all(|p| {
        let v = Vec3::new(
            if p.x >= 0.0 { max.x } else { min.x },
            if p.y >= 0.0 { max.y } else { min.y },
            if p.z >= 0.0 { max.z } else { min.z },
        );
        p.truncate().dot(v) + p.w >= 0.0
    })
}

fn new_viewer_gpu(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    token: Weak<()>,
) -> ViewerGpu {
    let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("viewer_frame"),
        size: std::mem::size_of::<FrameUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let composite_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("viewer_composite"),
        size: std::mem::size_of::<CompositeUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let cmap_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("viewer_colormap"),
        size: wgpu::Extent3d {
            width: LUT_SIZE as u32,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let cmap_view = cmap_tex.create_view(&Default::default());
    let frame_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("viewer_frame_bind"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: frame_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&cmap_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    ViewerGpu {
        token,
        frame_buf,
        frame_bind,
        cmap_tex,
        cmap: None,
        composite_buf,
        targets: None,
        composite_bind: None,
        layers: HashMap::new(),
        ranges: Vec::new(),
        oit: false,
    }
}

fn create_targets(device: &wgpu::Device, size: [u32; 2]) -> Targets {
    let make = |label: &str, format: wgpu::TextureFormat, samples: u32, sampled: bool| {
        let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        if sampled {
            usage |= wgpu::TextureUsages::TEXTURE_BINDING;
        }
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    Targets {
        size,
        hdr_ms: make("viewer_hdr_ms", HDR_FORMAT, SAMPLES, false),
        hdr: make("viewer_hdr", HDR_FORMAT, 1, true),
        mask_ms: make("viewer_mask_ms", MASK_FORMAT, SAMPLES, false),
        mask: make("viewer_mask", MASK_FORMAT, 1, true),
        depth: make("viewer_depth", DEPTH_FORMAT, SAMPLES, false),
        accum_ms: make("viewer_accum_ms", ACCUM_FORMAT, SAMPLES, false),
        accum: make("viewer_accum", ACCUM_FORMAT, 1, true),
        reveal_ms: make("viewer_reveal_ms", REVEAL_FORMAT, SAMPLES, false),
        reveal: make("viewer_reveal", REVEAL_FORMAT, 1, true),
    }
}

fn buffer<T: bytemuck::Pod>(
    device: &wgpu::Device,
    label: &str,
    data: &[T],
    extra: wgpu::BufferUsages,
) -> wgpu::Buffer {
    let bytes: &[u8] = bytemuck::cast_slice(data);
    if bytes.is_empty() {
        return device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: &[0u8; 16],
            usage: wgpu::BufferUsages::STORAGE | extra,
        });
    }
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytes,
        usage: wgpu::BufferUsages::STORAGE | extra,
    })
}

fn upload_layer(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    l: &LayerDraw,
    max_binding: u64,
) -> Option<LayerGpu> {
    let mesh = &l.mesh;
    let t = mesh.triangles.len();
    let edge_count = mesh.feature_edges.len() + mesh.all_edges.len();
    let too_big = |bytes: usize| bytes as u64 > max_binding;
    if too_big(t * 12) || too_big(mesh.positions.len() * 12) {
        tracing::warn!(
            "The mesh ({} triangles) is larger than this GPU's buffer limit; it is not drawn.",
            t
        );
        return None;
    }
    let mut edges: Vec<[u32; 3]> = Vec::new();
    let all_edges = if too_big(edge_count * 12) {
        0
    } else {
        mesh.all_edges.len()
    };
    edges.reserve(mesh.feature_edges.len() + all_edges);
    edges.extend_from_slice(&mesh.feature_edges);
    if all_edges > 0 {
        edges.extend_from_slice(&mesh.all_edges);
    }
    let uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("viewer_layer_uniform"),
        size: std::mem::size_of::<LayerUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let none = wgpu::BufferUsages::empty();
    let dst = wgpu::BufferUsages::COPY_DST;
    let positions = buffer(device, "viewer_positions", &mesh.positions, none);
    let normals = buffer(device, "viewer_normals", &mesh.normals, none);
    let indices = buffer(device, "viewer_indices", &mesh.triangles, none);
    let attrs_data: Vec<u32> = if l.attrs.attrs.len() == t {
        l.attrs.attrs.clone()
    } else {
        vec![pack_attr([0x9A, 0xA3, 0xAD], 0); t]
    };
    let scalars_data: Vec<f32> = if l.attrs.scalars.len() == t {
        l.attrs.scalars.clone()
    } else {
        vec![f32::NAN; t]
    };
    let attrs = buffer(device, "viewer_attrs", &attrs_data, dst);
    let scalars = buffer(device, "viewer_scalars", &scalars_data, dst);
    let edge_buf = buffer(device, "viewer_edges", &edges, none);
    let dummy = buffer::<u32>(device, "viewer_dummy", &[], none);
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("viewer_layer_bind"),
        layout,
        entries: &[
            entry(0, &uniform),
            entry(1, &positions),
            entry(2, &normals),
            entry(3, &indices),
            entry(4, &attrs),
            entry(5, &scalars),
            entry(6, &edge_buf),
            entry(7, &dummy),
        ],
    });
    let lod = mesh.lod.as_ref().map(|lod| {
        let lod_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewer_lod_uniform"),
            size: std::mem::size_of::<LayerUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let p = buffer(device, "viewer_lod_positions", &lod.positions, none);
        let i = buffer(device, "viewer_lod_indices", &lod.triangles, none);
        let s = buffer(device, "viewer_lod_source", &lod.source, none);
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viewer_lod_bind"),
            layout,
            entries: &[
                entry(0, &lod_uniform),
                entry(1, &p),
                entry(2, &dummy),
                entry(3, &i),
                entry(4, &attrs),
                entry(5, &scalars),
                entry(6, &dummy),
                entry(7, &s),
            ],
        });
        LodGpu {
            uniform: lod_uniform,
            bind,
            triangles: lod.triangles.len() as u32,
            _buffers: vec![p, i, s],
        }
    });
    Some(LayerGpu {
        mesh_id: mesh.id,
        attr_version: l.attrs.version,
        triangles: t as u32,
        vertices: mesh.positions.len() as u32,
        feature_edges: mesh.feature_edges.len() as u32,
        all_edges: all_edges as u32,
        uniform,
        attrs,
        scalars,
        bind,
        lod,
        _buffers: vec![positions, normals, indices, edge_buf, dummy],
    })
}

fn entry(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

/// The paint callback one viewer registers each frame.
pub struct ViewerCallback {
    pub id: u64,
    pub token: Arc<()>,
    pub size: [u32; 2],
    pub format: wgpu::TextureFormat,
    pub draw: SceneDraw,
}

impl egui_wgpu::CallbackTrait for ViewerCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if !resources.contains::<ViewerRenderer>() {
            resources.insert(ViewerRenderer::new(device));
        }
        if let Some(r) = resources.get_mut::<ViewerRenderer>() {
            r.prepare(
                device,
                queue,
                encoder,
                self.id,
                &self.token,
                self.size,
                self.format,
                &self.draw,
            );
        }
        Vec::new()
    }

    fn paint<'a>(
        &'a self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'a>,
        resources: &'a egui_wgpu::CallbackResources,
    ) {
        if let Some(r) = resources.get::<ViewerRenderer>() {
            r.paint(pass, self.id, self.format);
        }
    }
}
