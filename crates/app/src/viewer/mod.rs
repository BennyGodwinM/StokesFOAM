//! The mesh / geometry / results viewer: a self-contained egui widget (`Viewer::show`) with no
//! global state, so any number of instances can live in any panel or OS window.
//!
//! - Rendering (`render`): shaded surfaces with two-light studio lighting and hemispheric
//!   ambient, flat or crease-aware smooth shading, 4x MSAA, reversed-Z depth, screen-space
//!   constant-width edges, points, order-independent transparency, selection and failed-cell
//!   highlight with an outline glow, colour by patch or field through perceptual colour maps.
//! - Camera (`camera`): turntable/trackball orbit, pan, zoom to cursor, eased transitions
//!   (instant under reduced motion), fit all / fit selection, standard views from a view cube
//!   or the keyboard, perspective/orthographic, saved views, near/far fitted to the bounds.
//! - Data (`scene`): prepared off the UI thread with rayon (BVH, normals, edges, LOD proxy).
//! - Tools: picking in face/cell/patch/point/edge modes, box and lasso select, distance /
//!   angle / coordinate measurement, clip plane and box, slices through the volume mesh with a
//!   draggable gizmo and a 2D side view, probe readout, context menus, image export.

pub mod bvh;
pub mod camera;
pub mod colormap;
pub mod export;
pub mod overlay;
pub mod render;
pub mod scene;
pub mod slice;

use camera::{Camera, CameraPose, Projection, RotateMode, StandardView};
use colormap::{format_value, ColorMap, ScalarMapping};
use egui::{Align2, Color32, Key, PointerButton, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use glam::Vec3;
use rayon::prelude::*;
use render::{pack_attr, AttrData, EdgeSet, FrameUniform, LayerDraw, LayerUniform, SceneDraw};
use scene::{MeshInput, PreparedMesh};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

/// Below this many triangles a mesh is prepared on the calling thread (it takes a few ms), so
/// small scenes appear in the same frame and tests see them at once.
const INLINE_PREPARE_TRIANGLES: usize = 150_000;
/// Camera transition length.
const TRANSITION_S: f64 = 0.2;

/// Patch id for faces that belong to no patch (drawn in the neutral surface colour).
pub const NO_PATCH: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DisplayMode {
    Surface,
    SurfaceEdges,
    Wireframe,
    Points,
}

impl DisplayMode {
    pub const ALL: [DisplayMode; 4] = [
        DisplayMode::Surface,
        DisplayMode::SurfaceEdges,
        DisplayMode::Wireframe,
        DisplayMode::Points,
    ];
    pub fn label(self) -> &'static str {
        match self {
            DisplayMode::Surface => "Surface",
            DisplayMode::SurfaceEdges => "Surface with edges",
            DisplayMode::Wireframe => "Wireframe",
            DisplayMode::Points => "Points",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ColorBy {
    Solid,
    Patch,
    /// The host's per-triangle colours (`set_triangle_colors`).
    Custom,
    /// Field `i` of `set_fields`.
    Field(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PickMode {
    Face,
    Cell,
    Patch,
    Point,
    Edge,
    Box,
    Lasso,
}

impl PickMode {
    pub const ALL: [PickMode; 7] = [
        PickMode::Face,
        PickMode::Cell,
        PickMode::Patch,
        PickMode::Point,
        PickMode::Edge,
        PickMode::Box,
        PickMode::Lasso,
    ];
    pub fn label(self) -> &'static str {
        match self {
            PickMode::Face => "Face",
            PickMode::Cell => "Cell",
            PickMode::Patch => "Patch",
            PickMode::Point => "Point",
            PickMode::Edge => "Edge",
            PickMode::Box => "Box region",
            PickMode::Lasso => "Lasso region",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Tool {
    Select,
    Distance,
    Angle,
    Probe,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ClipAxis {
    X,
    Y,
    Z,
    /// Normal to the view direction when the clip was turned on.
    View([f32; 3]),
}

impl ClipAxis {
    fn normal(self) -> Vec3 {
        match self {
            ClipAxis::X => Vec3::X,
            ClipAxis::Y => Vec3::Y,
            ClipAxis::Z => Vec3::Z,
            ClipAxis::View(n) => Vec3::from(n).normalize_or_zero(),
        }
    }
}

/// Display settings; serializable so a host can persist them per view.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ViewerSettings {
    pub display: DisplayMode,
    pub smooth: bool,
    pub feature_edges: bool,
    pub feature_angle: f32,
    pub opacity: f32,
    pub color_by: ColorBy,
    pub colormap: ColorMap,
    pub auto_range: bool,
    pub mapping: ScalarMapping,
    pub pick_mode: PickMode,
    pub tool: Tool,
    pub show_view_cube: bool,
    pub show_triad: bool,
    pub show_scale_bar: bool,
    pub show_legend: bool,
    pub edge_width: f32,
    pub point_size: f32,
    /// Ghost the surface so highlighted (failed) cells inside show through.
    pub xray_highlight: bool,
    /// Drag in empty space box-selects (selection-first workspaces like Geometry).
    pub drag_selects: bool,
}

impl Default for ViewerSettings {
    fn default() -> Self {
        Self {
            display: DisplayMode::Surface,
            smooth: true,
            feature_edges: true,
            feature_angle: scene::DEFAULT_FEATURE_ANGLE_DEG,
            opacity: 1.0,
            color_by: ColorBy::Solid,
            colormap: ColorMap::BrandSequential,
            auto_range: true,
            mapping: ScalarMapping::default(),
            pick_mode: PickMode::Face,
            tool: Tool::Select,
            show_view_cube: true,
            show_triad: true,
            show_scale_bar: true,
            show_legend: true,
            edge_width: 1.0,
            point_size: 4.0,
            xray_highlight: true,
            drag_selects: false,
        }
    }
}

/// A per-triangle scalar the surface can be coloured by.
#[derive(Clone, Debug, Default)]
pub struct Field {
    pub name: String,
    pub unit: String,
    /// One value per source triangle (NaN = no value).
    pub values: Vec<f32>,
    /// Optional per-cell values (for slices through the volume mesh).
    pub cell_values: Vec<f32>,
}

/// The volume mesh, for slicing.
#[derive(Clone, Debug, Default)]
pub struct VolumeMesh {
    pub points: Vec<[f64; 3]>,
    pub faces: Vec<Vec<usize>>,
    pub owner: Vec<usize>,
    pub neighbour: Vec<usize>,
}

/// What a pick found.
#[derive(Clone, Debug, PartialEq)]
pub struct PickInfo {
    /// Source triangle index.
    pub triangle: u32,
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub patch: Option<u32>,
    pub patch_name: Option<String>,
    pub cell: Option<u32>,
    /// Nearest corner (source vertex index) and its position.
    pub vertex: u32,
    pub vertex_position: [f32; 3],
    /// Nearest edge of the triangle.
    pub edge: [u32; 2],
    pub value: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ViewerEvent {
    Picked(PickInfo),
    SelectionChanged(Vec<u32>),
    Query(PickInfo),
    ImageExported(std::path::PathBuf),
    Error(String),
}

#[derive(Clone, Debug)]
struct Measurement {
    points: Vec<Vec3>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ClipState {
    plane: bool,
    axis: ClipAxis,
    /// Position along the axis across the bounds, 0..1.
    offset: f32,
    flip: bool,
    boxed: bool,
    box_min: [f32; 3],
    box_max: [f32; 3],
}

impl Default for ClipState {
    fn default() -> Self {
        Self {
            plane: false,
            axis: ClipAxis::X,
            offset: 0.5,
            flip: false,
            boxed: false,
            box_min: [0.0; 3],
            box_max: [1.0; 3],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SliceSettings {
    on: bool,
    axis: ClipAxis,
    offset: f32,
    side_view: bool,
    clip_at_slice: bool,
}

impl Default for SliceSettings {
    fn default() -> Self {
        Self {
            on: false,
            axis: ClipAxis::X,
            offset: 0.5,
            side_view: true,
            clip_at_slice: true,
        }
    }
}

enum SliceGeometry {
    Polygons(Arc<PreparedMesh>, Arc<AttrData>),
    Segments(Vec<[[f32; 3]; 2]>),
}

struct Pending {
    rx: Receiver<PreparedMesh>,
    started: Instant,
    triangles: usize,
}

/// What a box or lasso drag does to the selection: a plain drag replaces it, Ctrl+drag adds to
/// it and Shift+drag removes from it (decided by the modifiers held when the drag starts).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum RegionOp {
    #[default]
    Replace,
    Add,
    Remove,
}

impl RegionOp {
    fn from_modifiers(m: egui::Modifiers) -> Self {
        if m.command {
            Self::Add
        } else if m.shift {
            Self::Remove
        } else {
            Self::Replace
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Gesture {
    None,
    Orbit,
    Pan,
    Zoom,
    Box(Pos2),
    Lasso,
    Gizmo,
}

/// What `show` returns.
pub struct ViewerOutput {
    /// The 3D canvas' response (its rect is the canvas).
    pub response: egui::Response,
    pub events: Vec<ViewerEvent>,
}

/// What a right-click was on, for host context-menu items.
#[derive(Clone, Debug, Default)]
pub struct ContextTarget {
    pub pick: Option<PickInfo>,
    pub selection_len: usize,
}

pub struct Viewer {
    token: Arc<()>,
    id: u64,
    pub settings: ViewerSettings,
    pub camera: Camera,
    mesh: Option<Arc<PreparedMesh>>,
    pending: Option<Pending>,
    /// Source triangle count of the latest mesh (known before preparation finishes).
    source_triangles: usize,
    source_bounds: bvh::Aabb,
    custom_colors: Vec<[u8; 3]>,
    patch_names: Vec<String>,
    fields: Vec<Field>,
    highlight: Option<(Arc<PreparedMesh>, Arc<AttrData>)>,
    /// Selected triangles, BVH order.
    selected: Vec<bool>,
    selected_count: usize,
    selected_point: Option<(u32, Vec3)>,
    selected_edge: Option<[Vec3; 2]>,
    hidden_patches: Vec<u32>,
    attrs: Arc<AttrData>,
    attrs_dirty: bool,
    version: u64,
    volume: Option<Arc<VolumeMesh>>,
    clip: ClipState,
    slice: SliceSettings,
    slice_geometry: Option<SliceGeometry>,
    slice_key: Option<(SliceSettings, u64)>,
    side: Option<Box<Viewer>>,
    measurements: Vec<Measurement>,
    measuring: Vec<Vec3>,
    pub units: String,
    pub unit_scale: f32,
    saved_views: Vec<(String, CameraPose)>,
    gesture: Gesture,
    /// What the box or lasso drag in progress does to the selection.
    region_op: RegionOp,
    lasso: Vec<Pos2>,
    last_interaction: f64,
    needs_fit: bool,
    last_rect: Option<Rect>,
    hover: Option<PickInfo>,
    query: Option<PickInfo>,
    context: ContextTarget,
    cube_hover: Option<StandardView>,
    events: Vec<ViewerEvent>,
    reduce_motion_env: bool,
    /// 2D mode: orthographic along this axis, rotation locked.
    mode_2d: Option<usize>,
    two_d_offered: bool,
    export_scale: u32,
    export_transparent: bool,
    status: Option<String>,
    frame_ms: f32,
    last_frame: Option<Instant>,
    background: Option<[Color32; 2]>,
}

impl Default for Viewer {
    fn default() -> Self {
        Self::new()
    }
}

static NEXT_VIEWER_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear(c: Color32) -> [f32; 4] {
    [
        srgb_to_linear(c.r() as f32 / 255.0),
        srgb_to_linear(c.g() as f32 / 255.0),
        srgb_to_linear(c.b() as f32 / 255.0),
        c.a() as f32 / 255.0,
    ]
}

/// Brand chart colours (dark set) for patches, then lighter variants.
pub const PATCH_PALETTE: [[u8; 3]; 10] = [
    [0x5B, 0x9B, 0xFF],
    [0xF5, 0xA5, 0x24],
    [0x2C, 0xC4, 0xA8],
    [0xF0, 0x67, 0x4E],
    [0x9B, 0x87, 0xF5],
    [0x9F, 0xC6, 0xFF],
    [0xF8, 0xC9, 0x7A],
    [0x86, 0xE0, 0xCF],
    [0xF6, 0xA8, 0x99],
    [0xC9, 0xBE, 0xFA],
];

const SELECT_COLOR: Color32 = Color32::from_rgb(0x4C, 0x8D, 0xFF);

impl Viewer {
    pub fn new() -> Self {
        Self {
            token: Arc::new(()),
            id: NEXT_VIEWER_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            settings: ViewerSettings::default(),
            camera: Camera::default(),
            mesh: None,
            pending: None,
            source_triangles: 0,
            source_bounds: bvh::Aabb::EMPTY,
            custom_colors: Vec::new(),
            patch_names: Vec::new(),
            fields: Vec::new(),
            highlight: None,
            selected: Vec::new(),
            selected_count: 0,
            selected_point: None,
            selected_edge: None,
            hidden_patches: Vec::new(),
            attrs: Arc::new(AttrData::default()),
            attrs_dirty: true,
            version: 1,
            volume: None,
            clip: ClipState::default(),
            slice: SliceSettings::default(),
            slice_geometry: None,
            slice_key: None,
            side: None,
            measurements: Vec::new(),
            measuring: Vec::new(),
            units: "m".to_string(),
            unit_scale: 1.0,
            saved_views: Vec::new(),
            gesture: Gesture::None,
            region_op: RegionOp::Replace,
            lasso: Vec::new(),
            last_interaction: -1.0,
            needs_fit: false,
            last_rect: None,
            hover: None,
            query: None,
            context: ContextTarget::default(),
            cube_hover: None,
            events: Vec::new(),
            reduce_motion_env: std::env::var("STOKESFOAM_REDUCE_MOTION").is_ok_and(|v| v == "1"),
            mode_2d: None,
            two_d_offered: false,
            export_scale: 2,
            export_transparent: false,
            status: None,
            frame_ms: 0.0,
            last_frame: None,
            background: None,
        }
    }

    // ---- Data -------------------------------------------------------------------------

    /// Shows `input`. Small meshes are prepared at once; large ones on the rayon pool while
    /// the previous mesh (if any) stays on screen. The camera fits the new bounds when there
    /// was no mesh before (`refit` forces it).
    pub fn set_mesh(&mut self, input: MeshInput, refit: bool) {
        let mut bounds = bvh::Aabb::EMPTY;
        for p in &input.positions {
            bounds.grow(Vec3::from(*p));
        }
        let first = self.mesh.is_none() && self.pending.is_none();
        self.source_triangles = input.triangles.len();
        self.source_bounds = bounds;
        self.selected_point = None;
        self.selected_edge = None;
        self.query = None;
        self.hover = None;
        self.measurements.clear();
        self.measuring.clear();
        self.slice_geometry = None;
        self.slice_key = None;
        if self.custom_colors.len() != self.source_triangles {
            self.custom_colors.clear();
        }
        if first || refit {
            self.camera.scene_center = bounds.center();
            self.camera.scene_radius = bounds.radius().max(1e-6);
            self.needs_fit = true;
        }
        let angle = self.settings.feature_angle;
        if input.triangles.len() <= INLINE_PREPARE_TRIANGLES {
            self.pending = None;
            self.install(PreparedMesh::build(input, angle));
        } else {
            let (tx, rx) = std::sync::mpsc::channel();
            let triangles = input.triangles.len();
            rayon::spawn(move || {
                let _ = tx.send(PreparedMesh::build(input, angle));
            });
            self.pending = Some(Pending {
                rx,
                started: Instant::now(),
                triangles,
            });
        }
    }

    fn install(&mut self, mesh: PreparedMesh) {
        let t = mesh.triangle_count();
        self.selected = vec![false; t];
        self.selected_count = 0;
        self.camera.scene_center = mesh.bounds.center();
        self.camera.scene_radius = mesh.bounds.radius().max(1e-6);
        let thin = mesh.thin_axis();
        if thin.is_some() && !self.two_d_offered {
            self.two_d_offered = true;
            self.mode_2d = thin;
            self.settings.display = DisplayMode::SurfaceEdges;
            self.needs_fit = true;
        }
        if self.settings.color_by == ColorBy::Patch && mesh.patch.is_empty() {
            self.settings.color_by = ColorBy::Solid;
        }
        self.mesh = Some(Arc::new(mesh));
        self.attrs_dirty = true;
    }

    /// Clears the scene.
    pub fn clear(&mut self) {
        self.mesh = None;
        self.pending = None;
        self.source_triangles = 0;
        self.highlight = None;
        self.slice_geometry = None;
        self.selected.clear();
        self.selected_count = 0;
    }

    pub fn has_mesh(&self) -> bool {
        self.mesh.is_some()
    }

    pub fn is_preparing(&self) -> bool {
        self.pending.is_some()
    }

    pub fn mesh(&self) -> Option<&Arc<PreparedMesh>> {
        self.mesh.as_ref()
    }

    pub fn source_triangle_count(&self) -> usize {
        self.source_triangles
    }

    /// Per-source-triangle colours (sRGB); switches colouring to them.
    pub fn set_triangle_colors(&mut self, colors: Vec<[u8; 3]>) {
        self.custom_colors = colors;
        self.settings.color_by = ColorBy::Custom;
        self.attrs_dirty = true;
    }

    pub fn triangle_colors(&self) -> &[[u8; 3]] {
        &self.custom_colors
    }

    pub fn set_patch_names(&mut self, names: Vec<String>) {
        self.patch_names = names;
    }

    /// Fields the surface can be coloured by (per source triangle). Colours by the first one
    /// when `activate`.
    pub fn set_fields(&mut self, fields: Vec<Field>, activate: bool) {
        self.fields = fields;
        if activate && !self.fields.is_empty() {
            self.settings.color_by = ColorBy::Field(0);
        } else if let ColorBy::Field(i) = self.settings.color_by {
            if i >= self.fields.len() {
                self.settings.color_by = ColorBy::Solid;
            }
        }
        if self.settings.auto_range {
            self.auto_range();
        }
        self.attrs_dirty = true;
        self.slice_key = None;
    }

    /// Colours the surface by field `index` (as the Colour menu does); out of range does
    /// nothing.
    pub fn select_field(&mut self, index: usize) {
        if index >= self.fields.len() || self.settings.color_by == ColorBy::Field(index) {
            return;
        }
        self.settings.color_by = ColorBy::Field(index);
        self.attrs_dirty = true;
        self.slice_key = None;
        if self.settings.auto_range {
            self.auto_range();
        }
    }

    /// The fields set by `set_fields`.
    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    /// The colour field colouring gives source triangle `index` (sRGB), through the current
    /// colour map and range, log scale and bands: what the GPU draws. `None` when the surface is
    /// not coloured by a field or the triangle has no value.
    pub fn field_color(&self, index: usize) -> Option<[u8; 3]> {
        let v = *self.active_field()?.values.get(index)?;
        v.is_finite().then(|| {
            self.settings
                .colormap
                .sample(self.settings.mapping.normalize(v))
        })
    }

    /// Whether a volume mesh is set (the slice cuts through cells).
    pub fn has_volume_mesh(&self) -> bool {
        self.volume.is_some()
    }

    pub fn set_volume_mesh(&mut self, volume: Option<VolumeMesh>) {
        self.volume = volume.map(Arc::new);
        self.slice_key = None;
    }

    /// The failed-cell (or any) highlight overlay, drawn on top with a glow (MSH-33).
    pub fn set_highlight(&mut self, overlay: Option<MeshInput>) {
        self.highlight = overlay.map(|m| {
            let mesh = PreparedMesh::build(m, self.settings.feature_angle);
            let t = mesh.triangle_count();
            let attrs = AttrData {
                version: 1,
                attrs: vec![pack_attr([0xD9, 0x40, 0x33], render::FLAG_HIGHLIGHT); t],
                scalars: vec![f32::NAN; t],
            };
            (Arc::new(mesh), Arc::new(attrs))
        });
    }

    pub fn highlight_triangle_count(&self) -> usize {
        self.highlight.as_ref().map_or(0, |h| h.0.triangle_count())
    }

    /// Sets the length unit shown by the scale bar, rulers and readouts; `scale` converts
    /// model units to that unit.
    pub fn set_units(&mut self, unit: &str, scale: f32) {
        self.units = unit.to_string();
        self.unit_scale = scale;
    }

    /// The selected source triangles, ascending.
    pub fn selection(&self) -> Vec<u32> {
        let Some(mesh) = &self.mesh else {
            return Vec::new();
        };
        let mut out: Vec<u32> = self
            .selected
            .par_iter()
            .enumerate()
            .filter(|(_, s)| **s)
            .map(|(i, _)| mesh.order[i])
            .collect();
        out.par_sort_unstable();
        out
    }

    /// Replaces the selection with these source triangles (no event).
    pub fn set_selection(&mut self, source: &[u32]) {
        let Some(mesh) = &self.mesh else {
            return;
        };
        self.selected.iter_mut().for_each(|s| *s = false);
        let mut n = 0;
        for &s in source {
            if let Some(b) = mesh.bvh_triangle(s) {
                if !self.selected[b as usize] {
                    self.selected[b as usize] = true;
                    n += 1;
                }
            }
        }
        self.selected_count = n;
        self.attrs_dirty = true;
    }

    pub fn take_events(&mut self) -> Vec<ViewerEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn saved_views(&self) -> &[(String, CameraPose)] {
        &self.saved_views
    }

    /// The 3D canvas rect from the last frame.
    pub fn canvas_rect(&self) -> Option<Rect> {
        self.last_rect
    }

    pub fn set_background(&mut self, colors: Option<[Color32; 2]>) {
        self.background = colors;
    }

    pub fn is_2d(&self) -> bool {
        self.mode_2d.is_some()
    }

    /// Locks the view to 2D (orthographic along `axis`) or back to 3D.
    pub fn set_2d(&mut self, axis: Option<usize>) {
        self.two_d_offered = true;
        self.mode_2d = axis;
        self.needs_fit = true;
    }

    fn auto_range(&mut self) {
        if let ColorBy::Field(i) = self.settings.color_by {
            if let Some(f) = self.fields.get(i) {
                let (lo, hi) = f
                    .values
                    .par_iter()
                    .chain(f.cell_values.par_iter())
                    .filter(|v| v.is_finite())
                    .fold(
                        || (f32::INFINITY, f32::NEG_INFINITY),
                        |(a, b), v| (a.min(*v), b.max(*v)),
                    )
                    .reduce(
                        || (f32::INFINITY, f32::NEG_INFINITY),
                        |x, y| (x.0.min(y.0), x.1.max(y.1)),
                    );
                if lo.is_finite() && hi.is_finite() {
                    self.settings.mapping.min = lo;
                    self.settings.mapping.max = if hi > lo { hi } else { lo + 1.0 };
                }
            }
        }
    }

    fn active_field(&self) -> Option<&Field> {
        match self.settings.color_by {
            ColorBy::Field(i) => self.fields.get(i),
            _ => None,
        }
    }

    fn rebuild_attrs(&mut self) {
        let Some(mesh) = &self.mesh else {
            return;
        };
        let surface = [0xB4, 0xBC, 0xC8];
        let color_by = self.settings.color_by;
        let custom = &self.custom_colors;
        let field = self.active_field();
        let hidden = &self.hidden_patches;
        let selected = &self.selected;
        let attrs: Vec<u32> = (0..mesh.triangle_count())
            .into_par_iter()
            .map(|i| {
                let src = mesh.order[i] as usize;
                // `NO_PATCH` marks faces that belong to no patch yet: neutral, not a palette colour.
                let patch = mesh.patch.get(i).copied().filter(|&p| p != NO_PATCH);
                let rgb = match color_by {
                    ColorBy::Patch => {
                        patch.map_or(surface, |p| PATCH_PALETTE[p as usize % PATCH_PALETTE.len()])
                    }
                    ColorBy::Custom => custom.get(src).copied().unwrap_or(surface),
                    _ => surface,
                };
                let mut flags = 0;
                if selected.get(i).copied().unwrap_or(false) {
                    flags |= render::FLAG_SELECTED;
                }
                if let Some(p) = patch {
                    if hidden.contains(&p) {
                        flags |= render::FLAG_HIDDEN;
                    }
                }
                pack_attr(rgb, flags)
            })
            .collect();
        let scalars: Vec<f32> = match field {
            Some(f) if f.values.len() == mesh.order.len() => mesh
                .order
                .par_iter()
                .map(|&s| f.values[s as usize])
                .collect(),
            _ => Vec::new(),
        };
        self.version += 1;
        self.attrs = Arc::new(AttrData {
            version: self.version,
            attrs,
            scalars,
        });
        self.attrs_dirty = false;
    }

    // ---- Camera -------------------------------------------------------------------------

    fn motion_s(&self, ui: &egui::Ui) -> f64 {
        if self.reduce_motion_env || ui.style().animation_time <= 0.0 {
            0.0
        } else {
            TRANSITION_S
        }
    }

    fn aspect(&self) -> f32 {
        self.last_rect
            .map_or(16.0 / 9.0, |r| r.width() / r.height().max(1.0))
    }

    /// Fits the whole scene (animated unless `instant`).
    pub fn fit_all(&mut self, now: f64, duration: f64) {
        let pose = self.camera.fit_pose(
            self.camera.scene_center,
            self.camera.scene_radius,
            self.aspect(),
        );
        self.camera.animate_to(pose, now, duration);
    }

    fn fit_selection(&mut self, now: f64, duration: f64) {
        let Some(mesh) = &self.mesh else {
            return;
        };
        let mut b = bvh::Aabb::EMPTY;
        for (i, s) in self.selected.iter().enumerate() {
            if *s {
                for k in mesh.triangles[i] {
                    b.grow(Vec3::from(mesh.positions[k as usize]));
                }
            }
        }
        if b.is_empty() {
            return;
        }
        let pose = self.camera.fit_pose(
            b.center(),
            b.radius().max(self.camera.scene_radius * 1e-3),
            self.aspect(),
        );
        self.camera.animate_to(pose, now, duration);
    }

    pub fn view(&mut self, view: StandardView, now: f64, duration: f64) {
        if self.mode_2d.is_some() {
            return;
        }
        let pose = self.camera.standard_pose(view, self.aspect());
        self.camera.animate_to(pose, now, duration);
    }

    fn apply_2d_view(&mut self) {
        if let Some(axis) = self.mode_2d {
            self.camera.projection = Projection::Orthographic;
            let view = [StandardView::PosX, StandardView::PosY, StandardView::PosZ][axis];
            let mut pose = self.camera.standard_pose(view, self.aspect());
            if axis == 2 {
                // Plan view: +Y up.
                pose.rotation = glam::Quat::IDENTITY.to_array();
            }
            self.camera.set_pose(pose);
        }
    }

    // ---- Picking ------------------------------------------------------------------------

    fn clip_uniform(&self) -> (ClipPlane, ClipBox) {
        let b = self.mesh.as_ref().map_or(self.source_bounds, |m| m.bounds);
        if b.is_empty() {
            return (None, None);
        }
        let mut plane = None;
        let slice_clip = self.slice.on && self.slice.clip_at_slice;
        if self.clip.plane || slice_clip {
            let (axis, offset, flip) = if self.clip.plane {
                (self.clip.axis, self.clip.offset, self.clip.flip)
            } else {
                (self.slice.axis, self.slice.offset, false)
            };
            let n = axis.normal();
            let (lo, hi) = extent_along(&b, n);
            let d = lo + (hi - lo) * offset;
            let (n, d) = if flip { (-n, -d) } else { (n, d) };
            plane = Some([n.x, n.y, n.z, d]);
        }
        let boxed = self.clip.boxed.then(|| {
            let e = b.extent();
            let lerp = |t: [f32; 3]| (b.min + e * Vec3::from(t)).to_array();
            (lerp(self.clip.box_min), lerp(self.clip.box_max))
        });
        (plane, boxed)
    }

    fn point_clipped(&self, p: Vec3) -> bool {
        let (plane, boxed) = self.clip_uniform();
        clipped(p, plane, boxed)
    }

    /// Ray-picks the visible surface under `pos`.
    pub fn pick(&self, pos: Pos2, rect: Rect) -> Option<PickInfo> {
        let mesh = self.mesh.as_ref()?;
        let (o, d) = self.camera.screen_to_ray(pos, rect);
        let hidden = &self.hidden_patches;
        let hit = mesh
            .bvh
            .raycast(&mesh.positions, &mesh.triangles, o, d, |tri, t| {
                if let Some(p) = mesh.patch.get(tri as usize) {
                    if hidden.contains(p) {
                        return false;
                    }
                }
                !self.point_clipped(o + d * t)
            })?;
        let tri = mesh.triangles[hit.triangle as usize];
        let point = o + d * hit.t;
        let corners = tri.map(|k| Vec3::from(mesh.positions[k as usize]));
        // Nearest corner and edge in screen space feel right at any zoom.
        let to_screen = |p: Vec3| self.camera.world_to_screen(p, rect).unwrap_or(pos);
        let (ci, _) = corners
            .iter()
            .enumerate()
            .map(|(i, c)| (i, (to_screen(*c) - pos).length()))
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        let (ei, _) = (0..3)
            .map(|i| {
                let a = to_screen(corners[i]);
                let b = to_screen(corners[(i + 1) % 3]);
                (i, segment_distance(pos, a, b))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        let src = mesh.order[hit.triangle as usize];
        let patch = mesh.patch.get(hit.triangle as usize).copied();
        Some(PickInfo {
            triangle: src,
            position: point.to_array(),
            normal: mesh.face_normal(hit.triangle).to_array(),
            patch,
            patch_name: patch.and_then(|p| self.patch_names.get(p as usize).cloned()),
            cell: mesh.cell.get(hit.triangle as usize).copied(),
            vertex: tri[ci],
            vertex_position: corners[ci].to_array(),
            edge: [tri[ei], tri[(ei + 1) % 3]],
            value: self
                .active_field()
                .and_then(|f| f.values.get(src as usize).copied())
                .filter(|v| v.is_finite()),
        })
    }

    fn select_where(&mut self, additive: bool, pred: impl Fn(usize) -> bool + Sync) {
        if !additive {
            self.selected.iter_mut().for_each(|s| *s = false);
        }
        self.selected.par_iter_mut().enumerate().for_each(|(i, s)| {
            if pred(i) {
                *s = true;
            }
        });
        self.selected_count = self.selected.par_iter().filter(|s| **s).count();
        self.attrs_dirty = true;
        self.events
            .push(ViewerEvent::SelectionChanged(self.selection()));
    }

    fn clear_selection(&mut self) {
        if self.selected_count > 0 || self.selected_point.is_some() || self.selected_edge.is_some()
        {
            self.selected.iter_mut().for_each(|s| *s = false);
            self.selected_count = 0;
            self.selected_point = None;
            self.selected_edge = None;
            self.attrs_dirty = true;
            self.events.push(ViewerEvent::SelectionChanged(Vec::new()));
        }
    }

    fn apply_pick(&mut self, info: &PickInfo, additive: bool) {
        let Some(mesh) = self.mesh.clone() else {
            return;
        };
        let Some(b) = mesh.bvh_triangle(info.triangle) else {
            return;
        };
        match self.settings.pick_mode {
            PickMode::Face | PickMode::Box | PickMode::Lasso => {
                if additive && self.selected[b as usize] {
                    // Ctrl-click toggles off.
                    self.selected[b as usize] = false;
                    self.selected_count -= 1;
                    self.attrs_dirty = true;
                    self.events
                        .push(ViewerEvent::SelectionChanged(self.selection()));
                } else {
                    self.select_where(additive, |i| i == b as usize);
                }
            }
            PickMode::Cell => match info.cell {
                Some(c) => self.select_where(additive, |i| mesh.cell[i] == c),
                None => self.select_where(additive, |i| i == b as usize),
            },
            PickMode::Patch => match info.patch {
                Some(p) => self.select_where(additive, |i| mesh.patch[i] == p),
                None => {
                    // No patches: select the connected surface region (whole mesh here).
                    self.select_where(additive, |_| true)
                }
            },
            PickMode::Point => {
                self.selected_point = Some((info.vertex, Vec3::from(info.vertex_position)));
            }
            PickMode::Edge => {
                let p = |k: u32| Vec3::from(mesh.positions[k as usize]);
                self.selected_edge = Some([p(info.edge[0]), p(info.edge[1])]);
            }
        }
        self.events.push(ViewerEvent::Picked(info.clone()));
    }

    fn select_in_screen_region(
        &mut self,
        rect: Rect,
        op: RegionOp,
        contains: impl Fn(Pos2) -> bool + Sync,
    ) {
        let Some(mesh) = self.mesh.clone() else {
            return;
        };
        let camera = self.camera.clone();
        let vp = camera.view_proj(rect.width() / rect.height().max(1.0));
        let hidden = self.hidden_patches.clone();
        let (plane, boxed) = self.clip_uniform();
        let flags: Vec<bool> = (0..mesh.triangle_count())
            .into_par_iter()
            .map(|i| {
                if let Some(p) = mesh.patch.get(i) {
                    if hidden.contains(p) {
                        return false;
                    }
                }
                let c = mesh.centroid(i as u32);
                if clipped(c, plane, boxed) {
                    return false;
                }
                let clip = vp * c.extend(1.0);
                if clip.w <= 0.0 {
                    return false;
                }
                let ndc = clip.truncate() / clip.w;
                let s = Pos2::new(
                    rect.left() + (ndc.x + 1.0) * 0.5 * rect.width(),
                    rect.top() + (1.0 - ndc.y) * 0.5 * rect.height(),
                );
                contains(s)
            })
            .collect();
        match op {
            RegionOp::Replace => self.select_where(false, |i| flags[i]),
            RegionOp::Add => self.select_where(true, |i| flags[i]),
            RegionOp::Remove => {
                self.selected
                    .par_iter_mut()
                    .zip(flags.par_iter())
                    .for_each(|(s, f)| {
                        if *f {
                            *s = false;
                        }
                    });
                self.selected_count = self.selected.par_iter().filter(|s| **s).count();
                self.attrs_dirty = true;
                self.events
                    .push(ViewerEvent::SelectionChanged(self.selection()));
            }
        }
    }

    /// Whether a left drag selects a region (a box, or the lasso) rather than moving the view:
    /// in the Box and Lasso pick modes, and where the screen turns "Drag selects a box" on.
    fn drag_selects_region(&self) -> bool {
        self.settings.drag_selects
            || matches!(self.settings.pick_mode, PickMode::Box | PickMode::Lasso)
    }

    // ---- UI -----------------------------------------------------------------------------

    /// Shows the viewer filling `size` (toolbar + canvas).
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        render_state: Option<&egui_wgpu::RenderState>,
        size: Vec2,
        host_menu: &mut dyn FnMut(&mut egui::Ui, &ContextTarget),
    ) -> ViewerOutput {
        let now_i = Instant::now();
        if let Some(last) = self.last_frame {
            let dt = now_i.duration_since(last).as_secs_f32() * 1000.0;
            self.frame_ms = if self.frame_ms == 0.0 {
                dt
            } else {
                self.frame_ms * 0.9 + dt * 0.1
            };
        }
        self.last_frame = Some(now_i);
        self.poll_pending(ui.ctx());

        let mut out_response = None;
        // Top-down whatever the parent's layout (the 2D side view sits in a horizontal row).
        ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_size(size);
            ui.spacing_mut().item_spacing.y = 0.0;
            self.toolbar(ui, render_state);
            let avail = ui.available_size();
            let canvas_size = Vec2::new(avail.x.max(64.0), avail.y.max(64.0));
            let show_side = self.slice.on && self.slice.side_view && self.side.is_some();
            if show_side {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let w = (canvas_size.x - 4.0) * 0.62;
                    out_response =
                        Some(self.canvas(ui, render_state, Vec2::new(w, canvas_size.y), host_menu));
                    let side_size = Vec2::new(canvas_size.x - w - 4.0, canvas_size.y);
                    if let Some(side) = self.side.as_mut() {
                        side.show(ui, render_state, side_size, &mut |_, _| {});
                    }
                });
            } else {
                out_response = Some(self.canvas(ui, render_state, canvas_size, host_menu));
            }
        });
        let response = out_response.expect("canvas drawn");
        ViewerOutput {
            response,
            events: self.take_events(),
        }
    }

    fn poll_pending(&mut self, ctx: &egui::Context) {
        if let Some(p) = &self.pending {
            match p.rx.try_recv() {
                Ok(mesh) => {
                    self.pending = None;
                    self.install(mesh);
                    ctx.request_repaint();
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.status = Some("Preparing the mesh failed.".to_string());
                }
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, render_state: Option<&egui_wgpu::RenderState>) {
        let now = ui.input(|i| i.time);
        let motion = self.motion_s(ui);
        let frame = egui::Frame::none()
            .inner_margin(egui::Margin::symmetric(6.0, 4.0))
            .fill(ui.visuals().faint_bg_color);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.menu_button("Display", |ui| self.display_menu(ui));
                ui.menu_button("Colour", |ui| self.colour_menu(ui));
                ui.menu_button("Select", |ui| self.select_menu(ui));
                ui.menu_button("Tools", |ui| self.tools_menu(ui));
                ui.menu_button("View", |ui| self.view_menu(ui, now, motion));
                ui.separator();
                if ui.button("Fit").on_hover_text("Fit all (F)").clicked() {
                    self.fit_all(now, motion);
                }
                let proj = match self.camera.projection {
                    Projection::Perspective => "Persp",
                    Projection::Orthographic => "Ortho",
                };
                if crate::widgets::skippable::add_enabled_skippable(
                    ui,
                    self.mode_2d.is_none(),
                    egui::Button::new(proj),
                )
                .on_hover_text("Perspective / orthographic (P)")
                .clicked()
                {
                    self.toggle_projection();
                }
                let two_d = self.mode_2d.is_some();
                if crate::widgets::selectable::selectable_label(ui, two_d, "2D")
                    .on_hover_text(
                        "2D view: orthographic, rotation locked (for 2D and axisymmetric cases)",
                    )
                    .clicked()
                {
                    if two_d {
                        self.mode_2d = None;
                        self.camera.projection = Projection::Perspective;
                        self.view(StandardView::Iso, now, motion);
                    } else {
                        let axis = self.mesh.as_ref().and_then(|m| m.thin_axis()).unwrap_or(2);
                        self.set_2d(Some(axis));
                    }
                }
                if crate::widgets::selectable::selectable_label(ui, self.slice.on, "Slice")
                    .on_hover_text("Cut the mesh with a plane; drag the handle to move it")
                    .clicked()
                {
                    self.slice.on = !self.slice.on;
                    self.slice_key = None;
                }
                ui.menu_button("Image\u{2026}", |ui| {
                    if self.image_menu(ui) {
                        ui.close_menu();
                        self.export_dialog(ui.ctx(), render_state);
                    }
                })
                .response
                .on_hover_text("Export a PNG of this view: choose the size and background");
                if let Some(msg) = &self.status {
                    ui.label(egui::RichText::new(msg).small());
                }
            });
        });
    }

    fn toggle_projection(&mut self) {
        self.camera.projection = match self.camera.projection {
            Projection::Perspective => Projection::Orthographic,
            Projection::Orthographic => Projection::Perspective,
        };
    }

    fn display_menu(&mut self, ui: &mut egui::Ui) {
        for mode in DisplayMode::ALL {
            ui.radio_value(&mut self.settings.display, mode, mode.label());
        }
        ui.separator();
        ui.checkbox(&mut self.settings.feature_edges, "Feature edges");
        ui.checkbox(&mut self.settings.smooth, "Smooth shading");
        ui.horizontal(|ui| {
            ui.label("Opacity");
            ui.add(egui::Slider::new(&mut self.settings.opacity, 0.05..=1.0).fixed_decimals(2));
        });
        ui.horizontal(|ui| {
            ui.label("Edge width");
            ui.add(egui::Slider::new(&mut self.settings.edge_width, 0.5..=4.0).suffix(" px"));
        });
        if self.settings.display == DisplayMode::Points {
            ui.horizontal(|ui| {
                ui.label("Point size");
                ui.add(egui::Slider::new(&mut self.settings.point_size, 1.0..=12.0).suffix(" px"));
            });
        }
        ui.checkbox(&mut self.settings.xray_highlight, "X-ray highlighted cells");
        ui.separator();
        ui.checkbox(&mut self.settings.show_view_cube, "View cube");
        ui.checkbox(&mut self.settings.show_triad, "Axis triad");
        ui.checkbox(&mut self.settings.show_scale_bar, "Scale bar");
        ui.checkbox(&mut self.settings.show_legend, "Colour legend");
        if !self.hidden_patches.is_empty() && ui.button("Show all patches").clicked() {
            self.hidden_patches.clear();
            self.attrs_dirty = true;
            ui.close_menu();
        }
    }

    fn colour_menu(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.color_by;
        ui.radio_value(&mut self.settings.color_by, ColorBy::Solid, "Solid colour");
        let has_patches = self.mesh.as_ref().is_some_and(|m| !m.patch.is_empty());
        // Disabled controls go through the skippable helpers, so none is a Tab stop (#177).
        if has_patches {
            ui.radio_value(&mut self.settings.color_by, ColorBy::Patch, "By patch");
        } else {
            crate::widgets::skippable::add_disabled_label(ui, "By patch (no patches yet)");
        }
        if !self.custom_colors.is_empty() {
            ui.radio_value(
                &mut self.settings.color_by,
                ColorBy::Custom,
                "Result colours",
            );
        }
        for (i, f) in self.fields.iter().enumerate() {
            let label = if f.unit.is_empty() {
                f.name.clone()
            } else {
                format!("{} [{}]", f.name, f.unit)
            };
            ui.radio_value(&mut self.settings.color_by, ColorBy::Field(i), label);
        }
        if before != self.settings.color_by {
            self.attrs_dirty = true;
            self.slice_key = None;
            if self.settings.auto_range {
                self.auto_range();
            }
        }
        if matches!(self.settings.color_by, ColorBy::Field(_)) {
            ui.separator();
            egui::ComboBox::from_label("Map")
                .selected_text(self.settings.colormap.name())
                .show_ui(ui, |ui| {
                    for m in ColorMap::ALL {
                        crate::widgets::selectable::selectable_value(
                            ui,
                            &mut self.settings.colormap,
                            m,
                            m.name(),
                        );
                    }
                });
            if ui
                .checkbox(&mut self.settings.auto_range, "Auto range")
                .changed()
                && self.settings.auto_range
            {
                self.auto_range();
            }
            if self.settings.auto_range {
                crate::widgets::skippable::add_disabled_label(
                    ui,
                    format!(
                        "Min {}  Max {}",
                        self.settings.mapping.min, self.settings.mapping.max
                    ),
                );
            } else {
                ui.horizontal(|ui| {
                    ui.label("Min");
                    ui.add(egui::DragValue::new(&mut self.settings.mapping.min).speed(0.01));
                    ui.label("Max");
                    ui.add(egui::DragValue::new(&mut self.settings.mapping.max).speed(0.01));
                });
            }
            let log_ok = self.settings.mapping.log_valid();
            if log_ok {
                ui.checkbox(&mut self.settings.mapping.log, "Log scale");
            } else {
                crate::widgets::skippable::add_disabled_label(ui, "Log scale")
                    .on_hover_text("Log scale needs a range above zero.");
            }
            ui.horizontal(|ui| {
                ui.label("Bands");
                ui.add(egui::DragValue::new(&mut self.settings.mapping.bands).range(0..=32))
                    .on_hover_text("0 = continuous");
            });
        }
    }

    fn select_menu(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("PICK MODE").small().monospace());
        for mode in PickMode::ALL {
            if ui
                .radio_value(&mut self.settings.pick_mode, mode, mode.label())
                .clicked()
            {
                self.settings.tool = Tool::Select;
            }
        }
        ui.separator();
        if crate::widgets::skippable::add_enabled_skippable(
            ui,
            self.selected_count > 0,
            egui::Button::new("Clear selection (Esc)"),
        )
        .clicked()
        {
            self.clear_selection();
            ui.close_menu();
        }
        if ui.button("Select all").clicked() {
            self.select_where(false, |_| true);
            ui.close_menu();
        }
        ui.checkbox(&mut self.settings.drag_selects, "Drag selects a box");
        if self.selected_count > 0 {
            ui.label(
                egui::RichText::new(format!("{} faces selected", self.selected_count))
                    .small()
                    .monospace(),
            );
        }
    }

    fn tools_menu(&mut self, ui: &mut egui::Ui) {
        ui.radio_value(&mut self.settings.tool, Tool::Select, "Select");
        ui.radio_value(
            &mut self.settings.tool,
            Tool::Probe,
            "Probe (point and value)",
        );
        ui.radio_value(&mut self.settings.tool, Tool::Distance, "Measure distance");
        ui.radio_value(&mut self.settings.tool, Tool::Angle, "Measure angle");
        if !self.measurements.is_empty() && ui.button("Clear measurements").clicked() {
            self.measurements.clear();
            self.measuring.clear();
        }
        ui.separator();
        ui.label(egui::RichText::new("CLIP").small().monospace());
        ui.checkbox(&mut self.clip.plane, "Clip plane");
        if self.clip.plane {
            self.axis_picker(ui, true);
            ui.add(egui::Slider::new(&mut self.clip.offset, 0.0..=1.0).text("position"));
            ui.checkbox(&mut self.clip.flip, "Flip side");
        }
        ui.checkbox(&mut self.clip.boxed, "Clip box");
        if self.clip.boxed {
            for (k, name) in ["X", "Y", "Z"].iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(*name);
                    ui.add(
                        egui::Slider::new(&mut self.clip.box_min[k], 0.0..=1.0).show_value(false),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.clip.box_max[k], 0.0..=1.0).show_value(false),
                    );
                });
            }
        }
        ui.separator();
        ui.label(egui::RichText::new("SLICE").small().monospace());
        if ui.checkbox(&mut self.slice.on, "Slice").changed() {
            self.slice_key = None;
        }
        if self.slice.on {
            self.axis_picker(ui, false);
            ui.add(egui::Slider::new(&mut self.slice.offset, 0.0..=1.0).text("position"));
            ui.checkbox(&mut self.slice.side_view, "2D side view");
            ui.checkbox(&mut self.slice.clip_at_slice, "Clip model at slice");
        }
    }

    fn axis_picker(&mut self, ui: &mut egui::Ui, clip: bool) {
        let forward = self.camera.forward();
        let axis = if clip {
            &mut self.clip.axis
        } else {
            &mut self.slice.axis
        };
        ui.horizontal(|ui| {
            for (a, label) in [(ClipAxis::X, "X"), (ClipAxis::Y, "Y"), (ClipAxis::Z, "Z")] {
                if crate::widgets::selectable::selectable_label(ui, *axis == a, label).clicked() {
                    *axis = a;
                }
            }
            if crate::widgets::selectable::selectable_label(
                ui,
                matches!(axis, ClipAxis::View(_)),
                "View",
            )
            .on_hover_text("Normal to the current view direction")
            .clicked()
            {
                *axis = ClipAxis::View((-forward).to_array());
            }
        });
    }

    fn view_menu(&mut self, ui: &mut egui::Ui, now: f64, motion: f64) {
        ui.label(egui::RichText::new("STANDARD VIEWS").small().monospace());
        ui.horizontal(|ui| {
            for v in StandardView::ALL {
                if ui.button(v.label()).clicked() {
                    self.view(v, now, motion);
                }
            }
        });
        ui.separator();
        if ui.button("Fit all (F)").clicked() {
            self.fit_all(now, motion);
            ui.close_menu();
        }
        if crate::widgets::skippable::add_enabled_skippable(
            ui,
            self.selected_count > 0,
            egui::Button::new("Fit selection (Shift+F)"),
        )
        .clicked()
        {
            self.fit_selection(now, motion);
            ui.close_menu();
        }
        ui.separator();
        ui.radio_value(
            &mut self.camera.rotate_mode,
            RotateMode::Turntable,
            "Turntable rotation",
        );
        ui.radio_value(
            &mut self.camera.rotate_mode,
            RotateMode::Trackball,
            "Trackball rotation",
        );
        ui.radio_value(
            &mut self.camera.projection,
            Projection::Perspective,
            "Perspective",
        );
        ui.radio_value(
            &mut self.camera.projection,
            Projection::Orthographic,
            "Orthographic",
        );
        ui.separator();
        if ui.button("Save view").clicked() {
            let name = format!("View {}", self.saved_views.len() + 1);
            self.saved_views.push((name, self.camera.pose()));
        }
        let mut restore = None;
        let mut remove = None;
        for (i, (name, pose)) in self.saved_views.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.button(name).clicked() {
                    restore = Some(*pose);
                }
                if ui
                    .small_button("\u{00D7}")
                    .on_hover_text("Delete this view")
                    .clicked()
                {
                    remove = Some(i);
                }
            });
        }
        if let Some(p) = restore {
            self.camera.animate_to(p, now, motion);
        }
        if let Some(i) = remove {
            self.saved_views.remove(i);
        }
        ui.separator();
        ui.label(egui::RichText::new(SHORTCUTS).small().monospace());
    }

    /// The image export options: the scale (1, 2 or 4) and whether the background is
    /// transparent.
    pub fn export_options(&self) -> (u32, bool) {
        (self.export_scale, self.export_transparent)
    }

    /// The image export popover: the scale (1x, 2x or 4x the view's size on screen, with the
    /// resulting pixel size) and a transparent background. True when "Save PNG…" was clicked.
    fn image_menu(&mut self, ui: &mut egui::Ui) -> bool {
        ui.label(egui::RichText::new("EXPORT IMAGE").small().monospace());
        ui.horizontal(|ui| {
            ui.label("Scale");
            for scale in EXPORT_SCALES {
                ui.radio_value(&mut self.export_scale, scale, format!("{scale}\u{00D7}"));
            }
        });
        if let Some(rect) = self.last_rect {
            let ppp = ui.ctx().pixels_per_point() * self.export_scale as f32;
            ui.label(
                egui::RichText::new(format!(
                    "{} \u{00D7} {} px",
                    (rect.width() * ppp).round(),
                    (rect.height() * ppp).round()
                ))
                .small()
                .monospace(),
            );
        }
        ui.checkbox(&mut self.export_transparent, "Transparent background");
        ui.separator();
        ui.button("Save PNG\u{2026}").clicked()
    }

    fn export_dialog(
        &mut self,
        ctx: &egui::Context,
        render_state: Option<&egui_wgpu::RenderState>,
    ) {
        let Some(rs) = render_state else {
            self.status = Some("Image export needs the GPU renderer.".to_string());
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export view image")
            .add_filter("PNG image", &["png"])
            .set_file_name("view.png")
            .save_file()
        else {
            return;
        };
        match self.export_png(ctx, rs, &path, self.export_scale, self.export_transparent) {
            Ok(()) => {
                let name = path.file_name().map_or_else(
                    || "the image".to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                self.status = Some(format!("Saved {name}"));
                self.events.push(ViewerEvent::ImageExported(path));
            }
            Err(e) => {
                let msg = format!(
                    "Could not export the image: {e}. Choose another folder and try again."
                );
                self.status = Some(msg.clone());
                self.events.push(ViewerEvent::Error(msg));
            }
        }
    }

    /// Renders this view (with its overlays) at `scale` x the on-screen size and writes a PNG.
    pub fn export_png(
        &mut self,
        ctx: &egui::Context,
        rs: &egui_wgpu::RenderState,
        path: &std::path::Path,
        scale: u32,
        transparent: bool,
    ) -> Result<(), String> {
        let rect = self.last_rect.ok_or("the view has not been drawn yet")?;
        let ppp = ctx.pixels_per_point();
        let pixels =
            export::render_view_image(self, ctx, rs, rect, ppp * scale as f32, transparent)?;
        export::write_png(path, &pixels.0, pixels.1, pixels.2)
    }

    /// The scene and overlays for `rect` at `pixels_per_point`.
    pub(crate) fn build_draw(
        &mut self,
        rect: Rect,
        pixels_per_point: f32,
        transparent: bool,
    ) -> Option<SceneDraw> {
        if self.attrs_dirty {
            self.rebuild_attrs();
        }
        let size_px = [
            (rect.width() * pixels_per_point).round().max(1.0),
            (rect.height() * pixels_per_point).round().max(1.0),
        ];
        let aspect = size_px[0] / size_px[1];
        let cam = &self.camera;
        let forward = cam.forward();
        let right = cam.right();
        let up = cam.camera_up();
        let to_world = |v: Vec3| (right * v.x + up * v.y - forward * v.z).normalize();
        let key = to_world(Vec3::new(-0.45, 0.65, 0.62));
        let fill = to_world(Vec3::new(0.75, -0.1, 0.5));
        let (plane, boxed) = self.clip_uniform();
        let wireframe = self.settings.display == DisplayMode::Wireframe;
        let edge_color = if wireframe {
            [0.62, 0.70, 0.80, 1.0]
        } else {
            [0.006, 0.007, 0.009, 0.62]
        };
        let ppp_scale = pixels_per_point;
        let frame = FrameUniform {
            view_proj: cam.view_proj(aspect).to_cols_array_2d(),
            eye: cam
                .eye()
                .extend(if cam.projection == Projection::Orthographic {
                    1.0
                } else {
                    0.0
                })
                .to_array(),
            forward: forward.extend(0.0).to_array(),
            right: right.extend(0.0).to_array(),
            up: up.extend(0.0).to_array(),
            world_up: cam.up.extend(0.0).to_array(),
            viewport: [size_px[0], size_px[1], 1.0 / size_px[0], 1.0 / size_px[1]],
            clip_plane: plane.unwrap_or([0.0; 4]),
            clip_box_min: boxed.map_or([0.0; 4], |b| [b.0[0], b.0[1], b.0[2], 0.0]),
            clip_box_max: boxed.map_or([0.0; 4], |b| [b.1[0], b.1[1], b.1[2], 0.0]),
            params: [
                self.settings.edge_width * ppp_scale,
                self.settings.point_size * ppp_scale,
                (35.0_f32).to_radians().cos(),
                0.16,
            ],
            scalar: [
                self.settings.mapping.min,
                self.settings.mapping.max,
                if self.settings.mapping.log { 1.0 } else { 0.0 },
                self.settings.mapping.bands as f32,
            ],
            flags: [
                self.settings.smooth as u32,
                plane.is_some() as u32,
                boxed.is_some() as u32,
                0,
            ],
            key_light: key.extend(0.78).to_array(),
            fill_light: fill.extend(0.28).to_array(),
            sky: [0.36, 0.38, 0.42, 1.0],
            ground: [0.12, 0.11, 0.105, 1.0],
            edge_color,
            select_color: linear(SELECT_COLOR),
            highlight_color: linear(Color32::from_rgb(0xE5, 0x48, 0x3A)),
            nan_color: [0.25, 0.25, 0.25, 1.0],
        };
        let [top, bottom] = self.background.unwrap_or([
            Color32::from_rgb(0x2A, 0x2F, 0x37),
            Color32::from_rgb(0x0E, 0x10, 0x13),
        ]);
        let composite = render::CompositeUniform {
            bg_top: linear(top),
            bg_bottom: linear(bottom),
            select_glow: {
                let mut c = linear(SELECT_COLOR);
                c[3] = 0.9;
                c
            },
            highlight_glow: {
                let mut c = linear(Color32::from_rgb(0xFF, 0x6A, 0x4D));
                c[3] = 0.95;
                c
            },
            params: [transparent as u32 as f32, 1.0, 0.0, 3.0 * pixels_per_point],
            size: [0.0; 4],
        };
        let mesh = self.mesh.clone()?;
        let mut layers = Vec::with_capacity(3);
        let field_mode =
            matches!(self.settings.color_by, ColorBy::Field(_)) && !self.attrs.scalars.is_empty();
        let highlight_on = self.highlight.is_some();
        let xray = highlight_on && self.settings.xray_highlight;
        let opacity = if xray {
            self.settings.opacity.min(0.28)
        } else {
            self.settings.opacity
        };
        let interacting = !matches!(
            self.gesture,
            Gesture::None | Gesture::Box(_) | Gesture::Lasso
        ) || self.camera.is_animating();
        let edges = match self.settings.display {
            DisplayMode::SurfaceEdges | DisplayMode::Wireframe => EdgeSet::All,
            _ if self.settings.feature_edges => EdgeSet::Feature,
            _ => EdgeSet::None,
        };
        let surface = matches!(
            self.settings.display,
            DisplayMode::Surface | DisplayMode::SurfaceEdges
        );
        layers.push(LayerDraw {
            slot: 0,
            mesh: mesh.clone(),
            attrs: self.attrs.clone(),
            uniform: LayerUniform {
                color: [0.0, 0.0, 0.0, opacity],
                flags: [if field_mode { 1 } else { 0 }, 0, 0, 0],
                extra: [0.0; 4],
            },
            surface,
            transparent: opacity < 0.999,
            edges: if interacting
                && mesh.triangle_count() > scene::LOD_MIN_TRIANGLES
                && edges == EdgeSet::All
            {
                EdgeSet::Feature
            } else {
                edges
            },
            points: self.settings.display == DisplayMode::Points,
            use_lod: interacting && mesh.lod.is_some(),
        });
        if let Some((h, a)) = &self.highlight {
            layers.push(LayerDraw {
                slot: 1,
                mesh: h.clone(),
                attrs: a.clone(),
                uniform: LayerUniform {
                    color: [0.0, 0.0, 0.0, 1.0],
                    flags: [0, 0, 0, render::FLAG_HIGHLIGHT],
                    extra: [0.0; 4],
                },
                surface: true,
                transparent: false,
                edges: EdgeSet::Feature,
                points: false,
                use_lod: false,
            });
        }
        if let Some(SliceGeometry::Polygons(m, a)) = &self.slice_geometry {
            let scalar = !a.scalars.is_empty();
            layers.push(LayerDraw {
                slot: 2,
                mesh: m.clone(),
                attrs: a.clone(),
                uniform: LayerUniform {
                    color: linear(Color32::from_rgb(0xD6, 0xDE, 0xEA)),
                    flags: [if scalar { 1 } else { 2 }, 0, 1, 0],
                    extra: [0.0; 4],
                },
                surface: true,
                transparent: false,
                edges: if m.triangle_count() < 400_000 {
                    EdgeSet::Feature
                } else {
                    EdgeSet::None
                },
                points: false,
                use_lod: false,
            });
        }
        Some(SceneDraw {
            frame,
            composite,
            colormap: self.settings.colormap,
            layers,
        })
    }

    fn canvas(
        &mut self,
        ui: &mut egui::Ui,
        render_state: Option<&egui_wgpu::RenderState>,
        size: Vec2,
        host_menu: &mut dyn FnMut(&mut egui::Ui, &ContextTarget),
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let first_rect = self.last_rect.is_none();
        self.last_rect = Some(rect);
        let now = ui.input(|i| i.time);
        let motion = self.motion_s(ui);
        if self.needs_fit && (self.mesh.is_some() || !self.source_bounds.is_empty()) {
            self.needs_fit = false;
            if self.mode_2d.is_some() {
                self.apply_2d_view();
            } else if first_rect || self.mesh.is_some() {
                let pose = self.camera.fit_pose(
                    self.camera.scene_center,
                    self.camera.scene_radius,
                    self.aspect(),
                );
                self.camera.set_pose(pose);
            }
        }
        if self.camera.tick(now) {
            ui.ctx().request_repaint();
        }

        self.handle_input(ui, &response, rect, now, motion);
        self.update_slice(ui.ctx());

        let painter = ui.painter_at(rect);
        let ppp = ui.ctx().pixels_per_point();
        let drew = match (render_state, self.build_draw(rect, ppp, false)) {
            (Some(rs), Some(draw)) => {
                let size_px = [
                    (rect.width() * ppp).round().max(1.0) as u32,
                    (rect.height() * ppp).round().max(1.0) as u32,
                ];
                painter.add(egui_wgpu::Callback::new_paint_callback(
                    rect,
                    render::ViewerCallback {
                        id: self.id,
                        token: self.token.clone(),
                        size: size_px,
                        format: rs.target_format,
                        draw,
                    },
                ));
                true
            }
            _ => false,
        };
        if !drew {
            let [top, bottom] = self.background.unwrap_or([
                Color32::from_rgb(0x2A, 0x2F, 0x37),
                Color32::from_rgb(0x0E, 0x10, 0x13),
            ]);
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(rect.left_top(), top);
            mesh.colored_vertex(rect.right_top(), top);
            mesh.colored_vertex(rect.right_bottom(), bottom);
            mesh.colored_vertex(rect.left_bottom(), bottom);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(Shape::mesh(mesh));
            let text = if self.pending.is_some() || self.mesh.is_some() || render_state.is_some() {
                ""
            } else {
                "3D view (no GPU renderer)"
            };
            if !text.is_empty() {
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(13.0),
                    Color32::from_rgb(0xC8, 0xCD, 0xD2),
                );
            }
        }
        self.draw_overlays(ui, &painter, rect, &response);
        if response.has_focus() {
            painter.rect_stroke(
                rect.shrink(1.0),
                0.0_f32,
                Stroke::new(2.0_f32, SELECT_COLOR),
            );
        }

        // Context menu: host items first, then the viewer's own (only valid ones).
        let target = self.context.clone();
        response.context_menu(|ui| {
            host_menu(ui, &target);
            self.context_menu(ui, &target, now, motion);
        });
        if self.camera.is_animating() || self.pending.is_some() {
            ui.ctx().request_repaint();
        } else if now - self.last_interaction < 0.3 {
            // Back to the full mesh after the LOD proxy.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(160));
        }
        response
    }

    fn context_menu(&mut self, ui: &mut egui::Ui, target: &ContextTarget, now: f64, motion: f64) {
        if let Some(pick) = &target.pick {
            if ui.button("Query here").clicked() {
                self.query = Some(pick.clone());
                self.events.push(ViewerEvent::Query(pick.clone()));
                ui.close_menu();
            }
            if ui.button("Rotate about this point").clicked() {
                let mut pose = self.camera.pose();
                let new_target = Vec3::from(pick.position);
                let d = (self.camera.eye() - new_target).length();
                pose.target = new_target.to_array();
                pose.distance = d;
                self.camera.animate_to(pose, now, motion);
                ui.close_menu();
            }
            if let Some(p) = pick.patch {
                let name = pick
                    .patch_name
                    .clone()
                    .unwrap_or_else(|| format!("patch {p}"));
                if ui
                    .button(format!("Select patch \u{201C}{name}\u{201D}"))
                    .clicked()
                {
                    if let Some(mesh) = self.mesh.clone() {
                        self.select_where(false, |i| mesh.patch[i] == p);
                    }
                    ui.close_menu();
                }
                if ui
                    .button(format!("Hide patch \u{201C}{name}\u{201D}"))
                    .clicked()
                {
                    self.hidden_patches.push(p);
                    self.attrs_dirty = true;
                    ui.close_menu();
                }
                if ui.button("Isolate patch").clicked() {
                    if let Some(mesh) = &self.mesh {
                        let mut all: Vec<u32> = mesh.patch.clone();
                        all.sort_unstable();
                        all.dedup();
                        self.hidden_patches = all.into_iter().filter(|q| *q != p).collect();
                        self.attrs_dirty = true;
                    }
                    ui.close_menu();
                }
            }
            if ui.button("Copy coordinates").clicked() {
                let s = self.format_point(Vec3::from(pick.position));
                ui.output_mut(|o| o.copied_text = s);
                ui.close_menu();
            }
            ui.separator();
        }
        if target.selection_len > 0 {
            if ui.button("Fit selection").clicked() {
                self.fit_selection(now, motion);
                ui.close_menu();
            }
            if ui.button("Clear selection").clicked() {
                self.clear_selection();
                ui.close_menu();
            }
        }
        if !self.hidden_patches.is_empty() && ui.button("Show all patches").clicked() {
            self.hidden_patches.clear();
            self.attrs_dirty = true;
            ui.close_menu();
        }
        if ui.button("Fit all").clicked() {
            self.fit_all(now, motion);
            ui.close_menu();
        }
        ui.menu_button("Standard view", |ui| {
            for v in StandardView::ALL {
                if ui.button(v.label()).clicked() {
                    self.view(v, now, motion);
                    ui.close_menu();
                }
            }
        });
    }

    fn format_point(&self, p: Vec3) -> String {
        let s = self.unit_scale;
        let span = self.camera.scene_radius * s;
        format!(
            "({}, {}, {}) {}",
            format_value(p.x * s, span),
            format_value(p.y * s, span),
            format_value(p.z * s, span),
            self.units
        )
    }

    fn handle_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: Rect,
        now: f64,
        motion: f64,
    ) {
        let (hover, modifiers, scroll, zoom, press_origin) = ui.input(|i| {
            (
                i.pointer.hover_pos(),
                i.modifiers,
                i.smooth_scroll_delta.y,
                i.zoom_delta(),
                i.pointer.press_origin(),
            )
        });
        let style = overlay::OverlayStyle::default();
        let cube = overlay::view_cube_rect(rect, &style);
        self.cube_hover = if self.settings.show_view_cube && self.mode_2d.is_none() {
            hover.and_then(|p| overlay::view_cube_hit(&self.camera, cube, p, &style))
        } else {
            None
        };
        let height = rect.height();

        // Gesture start.
        if response.drag_started() {
            self.camera.stop_animation();
            let origin = press_origin.unwrap_or(rect.center());
            let primary = response.dragged_by(PointerButton::Primary);
            let middle = response.dragged_by(PointerButton::Middle);
            let secondary = response.dragged_by(PointerButton::Secondary);
            // Where a left drag selects a region, every modifier goes to the selection
            // (Ctrl adds, Shift removes), so the view moves with the other buttons and the
            // wheel: right drag rotates, middle drag pans.
            let region = self.drag_selects_region();
            self.gesture = if primary && self.gizmo_hit(origin, rect) {
                Gesture::Gizmo
            } else if primary && region {
                self.region_op = RegionOp::from_modifiers(modifiers);
                if self.settings.pick_mode == PickMode::Lasso {
                    self.lasso.clear();
                    self.lasso.push(origin);
                    Gesture::Lasso
                } else {
                    Gesture::Box(origin)
                }
            } else if secondary && region {
                if self.mode_2d.is_some() {
                    Gesture::Pan
                } else {
                    Gesture::Orbit
                }
            } else if middle || secondary || (primary && modifiers.shift) {
                Gesture::Pan
            } else if primary && modifiers.command {
                Gesture::Zoom
            } else if self.mode_2d.is_some() {
                Gesture::Pan
            } else {
                Gesture::Orbit
            };
        }
        if response.dragged() {
            self.last_interaction = now;
            let d = response.drag_delta();
            match self.gesture {
                Gesture::Orbit => self.camera.rotate(d, height),
                Gesture::Pan => self.camera.pan(d, height),
                Gesture::Zoom => {
                    let f = (d.y * 0.005).exp();
                    let t = self.camera.target;
                    self.camera.zoom_about(t, f);
                }
                Gesture::Lasso => {
                    if let Some(p) = hover {
                        if self.lasso.last().is_none_or(|l| (*l - p).length() > 3.0) {
                            self.lasso.push(p);
                        }
                    }
                }
                Gesture::Gizmo => self.drag_gizmo(d, rect),
                _ => {}
            }
        }
        if response.drag_stopped() {
            match self.gesture {
                Gesture::Box(start) => {
                    if let Some(end) = hover.or(ui.input(|i| i.pointer.interact_pos())) {
                        let region = Rect::from_two_pos(start, end);
                        self.select_in_screen_region(rect, self.region_op, |p| region.contains(p));
                    }
                }
                Gesture::Lasso => {
                    let poly = std::mem::take(&mut self.lasso);
                    self.select_in_screen_region(rect, self.region_op, |p| {
                        overlay::lasso_contains(p, &poly)
                    });
                }
                _ => {}
            }
            self.gesture = Gesture::None;
        }

        // Zoom to cursor.
        if response.hovered() && (scroll != 0.0 || zoom != 1.0) {
            self.camera.stop_animation();
            self.last_interaction = now;
            let factor = (-scroll * 0.0018).exp() / zoom;
            let pos = hover.unwrap_or(rect.center());
            let about = self
                .pick(pos, rect)
                .map(|p| Vec3::from(p.position))
                .unwrap_or_else(|| self.camera.focal_point(pos, rect));
            self.camera.zoom_about(about, factor);
        }

        // Clicks.
        if response.clicked_by(PointerButton::Primary) {
            response.request_focus();
            if let Some(p) = hover {
                if let Some(v) = self.cube_hover {
                    self.view(v, now, motion);
                } else {
                    self.click(p, rect, modifiers.command || modifiers.shift, now, motion);
                }
            }
        }
        if response.double_clicked() {
            if let Some(info) = hover.and_then(|p| self.pick(p, rect)) {
                // Rotate about the double-clicked point.
                let mut pose = self.camera.pose();
                let t = Vec3::from(info.position);
                pose.target = t.to_array();
                pose.distance = (self.camera.eye() - t).length();
                self.camera.animate_to(pose, now, motion);
            }
        }
        if response.secondary_clicked() {
            let pick = hover.and_then(|p| self.pick(p, rect));
            self.context = ContextTarget {
                pick,
                selection_len: self.selected_count,
            };
        }

        // Hover probe (only while not dragging, and only for the probe tool or 2D mode).
        let probe = self.settings.tool == Tool::Probe || self.mode_2d.is_some();
        if probe && self.gesture == Gesture::None {
            self.hover = hover
                .filter(|p| rect.contains(*p))
                .and_then(|p| self.pick(p, rect));
        } else {
            self.hover = None;
        }

        if response.has_focus() || response.hovered() {
            self.keyboard(ui, rect, now, motion);
        }
    }

    fn keyboard(&mut self, ui: &egui::Ui, rect: Rect, now: f64, motion: f64) {
        let (keys, shift, alt) = ui.input(|i| {
            let mut keys = Vec::new();
            for e in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = e
                {
                    if !modifiers.command {
                        keys.push(*key);
                    }
                }
            }
            (keys, i.modifiers.shift, i.modifiers.alt)
        });
        let step = rect.height() / 12.0;
        for key in keys {
            match key {
                Key::F if shift => self.fit_selection(now, motion),
                Key::F => self.fit_all(now, motion),
                Key::X => self.view(
                    if shift {
                        StandardView::NegX
                    } else {
                        StandardView::PosX
                    },
                    now,
                    motion,
                ),
                Key::Y => self.view(
                    if shift {
                        StandardView::NegY
                    } else {
                        StandardView::PosY
                    },
                    now,
                    motion,
                ),
                Key::Z => self.view(
                    if shift {
                        StandardView::NegZ
                    } else {
                        StandardView::PosZ
                    },
                    now,
                    motion,
                ),
                Key::I => self.view(StandardView::Iso, now, motion),
                Key::P if self.mode_2d.is_none() => self.toggle_projection(),
                Key::W => {
                    self.settings.display = if self.settings.display == DisplayMode::Wireframe {
                        DisplayMode::Surface
                    } else {
                        DisplayMode::Wireframe
                    }
                }
                Key::E => {
                    self.settings.display = if self.settings.display == DisplayMode::SurfaceEdges {
                        DisplayMode::Surface
                    } else {
                        DisplayMode::SurfaceEdges
                    }
                }
                Key::S => self.settings.smooth = !self.settings.smooth,
                Key::Escape => {
                    self.measuring.clear();
                    self.query = None;
                    self.clear_selection();
                }
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                    let d = match key {
                        Key::ArrowLeft => Vec2::new(-step, 0.0),
                        Key::ArrowRight => Vec2::new(step, 0.0),
                        Key::ArrowUp => Vec2::new(0.0, -step),
                        _ => Vec2::new(0.0, step),
                    };
                    if shift || self.mode_2d.is_some() {
                        self.camera.pan(d, rect.height());
                    } else if alt {
                        self.camera.roll(d.x / rect.height() * std::f32::consts::PI);
                    } else {
                        self.camera.rotate(d, rect.height());
                    }
                }
                Key::Plus | Key::Equals => {
                    let t = self.camera.target;
                    self.camera.zoom_about(t, 0.8);
                }
                Key::Minus => {
                    let t = self.camera.target;
                    self.camera.zoom_about(t, 1.25);
                }
                Key::Enter | Key::Space => {
                    // Keyboard pick at the centre of the view.
                    self.click(rect.center(), rect, false, now, motion);
                }
                _ => {}
            }
        }
    }

    fn click(&mut self, pos: Pos2, rect: Rect, additive: bool, _now: f64, _motion: f64) {
        let pick = self.pick(pos, rect);
        match self.settings.tool {
            Tool::Select => match pick {
                Some(info) => self.apply_pick(&info, additive),
                None => {
                    if !additive {
                        self.clear_selection();
                    }
                }
            },
            Tool::Probe => {
                if let Some(info) = pick {
                    self.query = Some(info.clone());
                    self.events.push(ViewerEvent::Query(info.clone()));
                    self.events.push(ViewerEvent::Picked(info));
                }
            }
            Tool::Distance | Tool::Angle => {
                if let Some(info) = pick {
                    // Snap to a vertex within 8 px.
                    let v = Vec3::from(info.vertex_position);
                    let snapped = self
                        .camera
                        .world_to_screen(v, rect)
                        .is_some_and(|s| (s - pos).length() < 8.0);
                    let p = if snapped {
                        v
                    } else {
                        Vec3::from(info.position)
                    };
                    self.measuring.push(p);
                    let need = if self.settings.tool == Tool::Distance {
                        2
                    } else {
                        3
                    };
                    if self.measuring.len() >= need {
                        self.measurements.push(Measurement {
                            points: std::mem::take(&mut self.measuring),
                        });
                    }
                }
            }
        }
    }

    // ---- Slice and gizmo ---------------------------------------------------------------

    fn slice_plane(&self) -> Option<(Vec3, f32, Vec3)> {
        let b = self.mesh.as_ref().map_or(self.source_bounds, |m| m.bounds);
        if b.is_empty() {
            return None;
        }
        let n = self.slice.axis.normal();
        let (lo, hi) = extent_along(&b, n);
        let d = lo + (hi - lo) * self.slice.offset;
        let c = b.center();
        let center = c + n * (d - n.dot(c));
        Some((n, d, center))
    }

    fn update_slice(&mut self, ctx: &egui::Context) {
        if !self.slice.on {
            self.slice_geometry = None;
            self.side = None;
            return;
        }
        let Some(mesh) = self.mesh.clone() else {
            return;
        };
        let key = (self.slice, mesh.id ^ self.version.rotate_left(17));
        if self.slice_key == Some(key) {
            return;
        }
        self.slice_key = Some(key);
        let Some((n, d, _)) = self.slice_plane() else {
            return;
        };
        let plane = slice::Plane {
            normal: [n.x as f64, n.y as f64, n.z as f64],
            offset: d as f64,
        };
        if let Some(vol) = self.volume.clone() {
            let polys = slice::slice_poly_mesh(
                &slice::PolyMeshRef {
                    points: &vol.points,
                    faces: &vol.faces,
                    owner: &vol.owner,
                    neighbour: &vol.neighbour,
                },
                plane,
            );
            let input = slice::polygons_to_mesh(&polys);
            let cells = input.triangle_cell.clone();
            let prepared = PreparedMesh::build(input, 30.0);
            let t = prepared.triangle_count();
            let cell_values = self
                .active_field()
                .map(|f| f.cell_values.clone())
                .unwrap_or_default();
            let scalars: Vec<f32> = if cell_values.is_empty() {
                Vec::new()
            } else {
                prepared
                    .order
                    .iter()
                    .map(|&s| {
                        cell_values
                            .get(cells[s as usize] as usize)
                            .copied()
                            .unwrap_or(f32::NAN)
                    })
                    .collect()
            };
            let attrs = AttrData {
                version: self.version + 1_000_000,
                attrs: vec![pack_attr([0xD6, 0xDE, 0xEA], 0); t],
                scalars,
            };
            let prepared = Arc::new(prepared);
            let attrs = Arc::new(attrs);
            // The 2D side view shows the same slice, flat-on.
            let mut side = self.side.take().unwrap_or_else(|| {
                let mut v = Viewer::new();
                v.settings.show_view_cube = false;
                v.settings.feature_edges = true;
                Box::new(v)
            });
            side.settings.colormap = self.settings.colormap;
            side.settings.mapping = self.settings.mapping;
            side.settings.auto_range = false;
            side.units = self.units.clone();
            side.unit_scale = self.unit_scale;
            let fresh = !side.has_mesh();
            let mut side_input = MeshInput {
                positions: prepared.positions.clone(),
                triangles: prepared.order.iter().map(|_| [0, 0, 0]).collect(),
                ..Default::default()
            };
            // Back to source order for the side viewer.
            for (b, &s) in prepared.order.iter().enumerate() {
                side_input.triangles[s as usize] = prepared.triangles[b];
            }
            side_input.triangle_patch = cells.clone();
            side_input.triangle_cell = cells.clone();
            side_input.triangle_face = cells;
            side.set_mesh(side_input, fresh);
            if let Some(f) = self.active_field() {
                let per_tri: Vec<f32> = side
                    .mesh
                    .as_ref()
                    .map(|m| {
                        let mut v = vec![f32::NAN; m.triangle_count()];
                        for (b, &s) in m.order.iter().enumerate() {
                            v[s as usize] = m
                                .cell
                                .get(b)
                                .and_then(|c| f.cell_values.get(*c as usize))
                                .copied()
                                .unwrap_or(f32::NAN);
                        }
                        v
                    })
                    .unwrap_or_default();
                side.set_fields(
                    vec![Field {
                        name: f.name.clone(),
                        unit: f.unit.clone(),
                        values: per_tri,
                        cell_values: Vec::new(),
                    }],
                    true,
                );
                side.settings.mapping = self.settings.mapping;
            }
            side.settings.display = DisplayMode::SurfaceEdges;
            // The main view already carries the legend and the view cube.
            side.settings.show_legend = false;
            side.settings.show_view_cube = false;
            let axis = if n.x.abs() > 0.99 {
                Some(0)
            } else if n.y.abs() > 0.99 {
                Some(1)
            } else if n.z.abs() > 0.99 {
                Some(2)
            } else {
                None
            };
            if side.mode_2d != axis.or(Some(2)) || fresh {
                side.set_2d(axis.or(Some(2)));
                if axis.is_none() {
                    side.needs_fit = false;
                    side.camera.projection = Projection::Orthographic;
                    let pose = side.camera.standard_pose(StandardView::PosZ, 1.0);
                    side.camera.set_pose(pose);
                    let rot = side.camera.view_rotation(n);
                    side.camera.rotation = rot;
                }
            }
            self.side = Some(side);
            self.slice_geometry = Some(SliceGeometry::Polygons(prepared, attrs));
        } else {
            let segs = slice::slice_triangles(&mesh.positions, &mesh.triangles, plane);
            self.slice_geometry = Some(SliceGeometry::Segments(segs));
            self.side = None;
        }
        ctx.request_repaint();
    }

    fn gizmo_screen(&self, rect: Rect) -> Option<(Pos2, Pos2, Vec3)> {
        let (n, _, center) = if self.slice.on {
            self.slice_plane()?
        } else if self.clip.plane {
            let b = self.mesh.as_ref()?.bounds;
            let n = self.clip.axis.normal();
            let (lo, hi) = extent_along(&b, n);
            let d = lo + (hi - lo) * self.clip.offset;
            let c = b.center();
            (n, d, c + n * (d - n.dot(c)))
        } else {
            return None;
        };
        let len = self.camera.scene_radius * 0.35;
        let a = self.camera.world_to_screen(center, rect)?;
        let b = self.camera.world_to_screen(center + n * len, rect)?;
        Some((a, b, n))
    }

    fn gizmo_hit(&self, p: Pos2, rect: Rect) -> bool {
        self.gizmo_screen(rect)
            .is_some_and(|(a, b, _)| (p - b).length() < 12.0 || segment_distance(p, a, b) < 6.0)
    }

    fn drag_gizmo(&mut self, d: Vec2, rect: Rect) {
        let Some((a, b, n)) = self.gizmo_screen(rect) else {
            return;
        };
        let screen = b - a;
        let len2 = screen.length_sq();
        if len2 < 1.0 {
            return;
        }
        let along = d.dot(screen) / len2; // in units of the handle length
        let world = along * self.camera.scene_radius * 0.35;
        let bounds = self.mesh.as_ref().map_or(self.source_bounds, |m| m.bounds);
        let (lo, hi) = extent_along(&bounds, n);
        let span = (hi - lo).max(1e-12);
        if self.slice.on {
            self.slice.offset = (self.slice.offset + world / span).clamp(0.0, 1.0);
        } else {
            self.clip.offset = (self.clip.offset + world / span).clamp(0.0, 1.0);
        }
    }

    // ---- Overlays ----------------------------------------------------------------------

    fn draw_overlays(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        response: &egui::Response,
    ) {
        let style = overlay::OverlayStyle::default();
        let mut sink = overlay::Sink::new(ui.ctx());
        self.overlay_shapes(&mut sink, rect, &style, true);
        painter.extend(sink.shapes);

        // Live-only elements.
        let s = &style;
        if let Some(p) = &self.pending {
            let secs = p.started.elapsed().as_secs_f32();
            let msg = format!(
                "Preparing {} triangles\u{2026} {:.1} s",
                group_thousands(p.triangles),
                secs
            );
            let r = Rect::from_center_size(rect.center(), Vec2::new(260.0, 30.0));
            painter.rect_filled(r, 6.0_f32, s.panel);
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                msg,
                overlay::mono(11.5, s),
                s.text,
            );
        }
        if let Gesture::Box(start) = self.gesture {
            if let Some(end) = ui.input(|i| i.pointer.hover_pos()) {
                let r = Rect::from_two_pos(start, end);
                painter.rect_filled(r, 0.0_f32, SELECT_COLOR.gamma_multiply(0.12));
                painter.rect_stroke(r, 0.0_f32, Stroke::new(1.0_f32, SELECT_COLOR));
            }
        }
        if self.gesture == Gesture::Lasso && self.lasso.len() > 1 {
            let mut pts = self.lasso.clone();
            pts.push(self.lasso[0]);
            painter.add(Shape::line(pts, Stroke::new(1.5_f32, SELECT_COLOR)));
        }
        // Hover probe readout.
        if let (Some(h), Some(pos)) = (&self.hover, response.hover_pos()) {
            let mut text = self.format_point(Vec3::from(h.position));
            if let Some(v) = h.value {
                let unit = self
                    .active_field()
                    .map(|f| f.unit.clone())
                    .unwrap_or_default();
                text.push_str(&format!(
                    "\n{} {unit}",
                    format_value(v, self.settings.mapping.max - self.settings.mapping.min)
                ));
            }
            let galley = ui.fonts(|f| f.layout_no_wrap(text, overlay::mono(11.0, s), s.text));
            let r = Rect::from_min_size(
                pos + Vec2::new(14.0, 14.0),
                galley.size() + Vec2::new(12.0, 8.0),
            );
            painter.rect_filled(r, 4.0_f32, s.panel);
            painter.galley(r.min + Vec2::new(6.0, 4.0), galley, s.text);
            painter.circle_stroke(
                self.camera
                    .world_to_screen(Vec3::from(h.position), rect)
                    .unwrap_or(pos),
                4.0,
                Stroke::new(1.5_f32, SELECT_COLOR),
            );
        }
    }

    /// Overlays shared by the live view and exported images (`interactive` adds the view cube
    /// and the query card).
    pub(crate) fn overlay_shapes(
        &self,
        sink: &mut overlay::Sink<'_>,
        rect: Rect,
        style: &overlay::OverlayStyle,
        interactive: bool,
    ) {
        let s = style.scale;
        // Slice outline / gizmo.
        if let Some(SliceGeometry::Segments(segs)) = &self.slice_geometry {
            for seg in segs {
                if let (Some(a), Some(b)) = (
                    self.camera.world_to_screen(Vec3::from(seg[0]), rect),
                    self.camera.world_to_screen(Vec3::from(seg[1]), rect),
                ) {
                    sink.add(Shape::line_segment(
                        [a, b],
                        Stroke::new(2.0 * s, Color32::from_rgb(0xF5, 0xA5, 0x24)),
                    ));
                }
            }
        }
        if interactive {
            if let Some((a, b, n)) = self.gizmo_screen(rect) {
                // Plane outline across the bounds.
                if let Some(bounds) = self.mesh.as_ref().map(|m| m.bounds) {
                    let (u, v) = plane_axes(n);
                    let c = self.slice_plane().map(|p| p.2).unwrap_or(bounds.center());
                    let center = if self.slice.on {
                        c
                    } else {
                        let (lo, hi) = extent_along(&bounds, n);
                        let d = lo + (hi - lo) * self.clip.offset;
                        bounds.center() + n * (d - n.dot(bounds.center()))
                    };
                    // The box's half-extent along each in-plane axis, plus a small margin.
                    let half = (bounds.max - bounds.min) * 0.5;
                    let ru = u.abs().dot(half) * 1.06;
                    let rv = v.abs().dot(half) * 1.06;
                    let corners: Vec<Pos2> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                        .iter()
                        .filter_map(|(x, y)| {
                            self.camera
                                .world_to_screen(center + u * (ru * x) + v * (rv * y), rect)
                        })
                        .collect();
                    if corners.len() == 4 {
                        sink.add(Shape::convex_polygon(
                            corners,
                            Color32::from_rgba_unmultiplied(0x4C, 0x8D, 0xFF, 22),
                            Stroke::new(
                                1.0 * s,
                                Color32::from_rgba_unmultiplied(0x6F, 0xA8, 0xFF, 160),
                            ),
                        ));
                    }
                }
                sink.add(Shape::line_segment(
                    [a, b],
                    Stroke::new(2.0 * s, style.accent),
                ));
                sink.add(Shape::circle_filled(b, 6.0 * s, style.accent));
                sink.add(Shape::circle_stroke(
                    b,
                    6.0 * s,
                    Stroke::new(1.5 * s, Color32::WHITE),
                ));
                sink.add(Shape::circle_filled(a, 3.0 * s, style.accent));
            }
        }
        // Selected point / edge markers.
        if let Some((_, p)) = self.selected_point {
            if let Some(sp) = self.camera.world_to_screen(p, rect) {
                sink.add(Shape::circle_filled(sp, 5.0 * s, SELECT_COLOR));
                sink.add(Shape::circle_stroke(
                    sp,
                    5.0 * s,
                    Stroke::new(1.5 * s, Color32::WHITE),
                ));
                sink.text(
                    sp + Vec2::new(9.0, -9.0) * s,
                    Align2::LEFT_BOTTOM,
                    &self.format_point(p),
                    overlay::mono(11.0, style),
                    style.text,
                );
            }
        }
        if let Some([a, b]) = self.selected_edge {
            if let (Some(sa), Some(sb)) = (
                self.camera.world_to_screen(a, rect),
                self.camera.world_to_screen(b, rect),
            ) {
                sink.add(Shape::line_segment(
                    [sa, sb],
                    Stroke::new(4.0 * s, SELECT_COLOR),
                ));
                let len = (a - b).length() * self.unit_scale;
                sink.text(
                    sa.lerp(sb, 0.5) + Vec2::new(8.0, -8.0) * s,
                    Align2::LEFT_BOTTOM,
                    &format!("{} {}", format_value(len, len), self.units),
                    overlay::mono(11.0, style),
                    style.text,
                );
            }
        }
        // Measurements.
        let mut all: Vec<&[Vec3]> = self
            .measurements
            .iter()
            .map(|m| m.points.as_slice())
            .collect();
        if !self.measuring.is_empty() {
            all.push(&self.measuring);
        }
        let amber = Color32::from_rgb(0xF5, 0xA5, 0x24);
        for pts in all {
            let screen: Vec<Option<Pos2>> = pts
                .iter()
                .map(|p| self.camera.world_to_screen(*p, rect))
                .collect();
            for w in screen.windows(2) {
                if let (Some(a), Some(b)) = (w[0], w[1]) {
                    sink.add(Shape::line_segment([a, b], Stroke::new(1.8 * s, amber)));
                }
            }
            for p in screen.iter().flatten() {
                sink.add(Shape::circle_filled(*p, 3.5 * s, amber));
            }
            let label = match pts.len() {
                2 => {
                    let d = (pts[1] - pts[0]).length() * self.unit_scale;
                    let delta = (pts[1] - pts[0]) * self.unit_scale;
                    Some((
                        screen[0].zip(screen[1]).map(|(a, b)| a.lerp(b, 0.5)),
                        format!(
                            "{} {}  \u{0394}({}, {}, {})",
                            format_value(d, d),
                            self.units,
                            format_value(delta.x, d),
                            format_value(delta.y, d),
                            format_value(delta.z, d)
                        ),
                    ))
                }
                3 => {
                    let a = (pts[0] - pts[1]).normalize_or_zero();
                    let b = (pts[2] - pts[1]).normalize_or_zero();
                    let ang = a.dot(b).clamp(-1.0, 1.0).acos().to_degrees();
                    Some((screen[1], format!("{ang:.2}\u{00B0}")))
                }
                _ => None,
            };
            if let Some((Some(at), text)) = label {
                let r = sink.text(
                    at + Vec2::new(8.0, -8.0) * s,
                    Align2::LEFT_BOTTOM,
                    &text,
                    overlay::mono(11.5, style),
                    style.text,
                );
                sink.shapes.insert(
                    sink.shapes.len() - 1,
                    Shape::rect_filled(r.expand(4.0 * s), 4.0 * s, style.panel),
                );
            }
        }
        // Query card (UIX-35).
        if interactive {
            if let Some(q) = &self.query {
                let mut lines = vec![
                    format!("FACE   {}", q.triangle),
                    format!("POINT  {}", self.format_point(Vec3::from(q.position))),
                ];
                if let Some(c) = q.cell {
                    lines.push(format!("CELL   {c}"));
                }
                if let Some(p) = &q.patch_name {
                    lines.push(format!("PATCH  {p}"));
                } else if let Some(p) = q.patch {
                    lines.push(format!("PATCH  {p}"));
                }
                if let (Some(v), Some(f)) = (q.value, self.active_field()) {
                    lines.push(format!(
                        "{}  {} {}",
                        f.name.to_uppercase(),
                        format_value(v, self.settings.mapping.max - self.settings.mapping.min),
                        f.unit
                    ));
                }
                let text = lines.join("\n");
                let galley = sink
                    .ctx
                    .fonts(|f| f.layout_no_wrap(text, overlay::mono(11.0, style), style.text));
                let r = Rect::from_min_size(
                    rect.left_top() + Vec2::new(12.0, 12.0) * s,
                    galley.size() + Vec2::new(20.0, 16.0) * s,
                );
                sink.panel(r, style);
                sink.add(Shape::galley(
                    r.min + Vec2::new(10.0, 8.0) * s,
                    galley,
                    style.text,
                ));
            }
        }
        if self.settings.show_view_cube && self.mode_2d.is_none() && interactive {
            let cube = overlay::view_cube_rect(rect, style);
            overlay::draw_view_cube(sink, &self.camera, cube, self.cube_hover, style);
        }
        if self.settings.show_triad {
            overlay::draw_triad(sink, &self.camera, rect, style);
        }
        if self.settings.show_scale_bar {
            // Exact on the focal plane (and everywhere in orthographic and 2D views).
            let wpp = self.camera.world_per_pixel(rect.height()) / s;
            overlay::draw_scale_bar(sink, wpp, &self.units, self.unit_scale, rect, style);
        }
        if self.settings.show_legend {
            if let Some(f) = self.active_field() {
                let title = if f.unit.is_empty() {
                    f.name.clone()
                } else {
                    format!("{} [{}]", f.name, f.unit)
                };
                overlay::draw_scalar_bar(
                    sink,
                    rect,
                    &title,
                    self.settings.colormap,
                    &self.settings.mapping,
                    style,
                );
            }
        }
        // Status line, bottom right.
        if interactive {
            let mut parts = Vec::new();
            if let Some(m) = &self.mesh {
                parts.push(format!("{} tris", group_thousands(m.triangle_count())));
            }
            if self.selected_count > 0 {
                parts.push(format!("{} selected", group_thousands(self.selected_count)));
            }
            if self.mode_2d.is_some() {
                parts.push("2D".to_string());
            }
            parts.push(match self.settings.tool {
                Tool::Select => self.settings.pick_mode.label().to_uppercase(),
                Tool::Probe => "PROBE".into(),
                Tool::Distance => "DISTANCE".into(),
                Tool::Angle => "ANGLE".into(),
            });
            sink.text(
                rect.right_bottom() - Vec2::new(12.0, 10.0) * s,
                Align2::RIGHT_BOTTOM,
                &parts.join("  \u{00B7}  "),
                overlay::mono(10.5, style),
                style.muted,
            );
        }
    }
}

/// The image export scales offered (times the view's size on screen).
pub const EXPORT_SCALES: [u32; 3] = [1, 2, 4];

pub const SHORTCUTS: &str = "Drag: rotate   Shift/middle drag: pan\n\
Ctrl drag: zoom   Wheel: zoom to cursor\n\
Box/lasso select: drag (Ctrl adds, Shift removes)\n\
  then right drag rotates, middle drag pans\n\
Double-click: rotate about point\n\
F fit  Shift+F fit selection  I iso\n\
X Y Z views (Shift: opposite)   P projection\n\
W wireframe  E edges  S smooth/flat\n\
Arrows rotate (Shift pan, Alt roll)  +/- zoom\n\
Enter pick centre   Esc clear";

type ClipPlane = Option<[f32; 4]>;
type ClipBox = Option<([f32; 3], [f32; 3])>;

fn clipped(p: Vec3, plane: ClipPlane, boxed: ClipBox) -> bool {
    if let Some(pl) = plane {
        if Vec3::new(pl[0], pl[1], pl[2]).dot(p) > pl[3] {
            return true;
        }
    }
    if let Some((lo, hi)) = boxed {
        if p.cmplt(Vec3::from(lo)).any() || p.cmpgt(Vec3::from(hi)).any() {
            return true;
        }
    }
    false
}

fn extent_along(b: &bvh::Aabb, n: Vec3) -> (f32, f32) {
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for i in 0..8 {
        let p = Vec3::new(
            if i & 1 == 0 { b.min.x } else { b.max.x },
            if i & 2 == 0 { b.min.y } else { b.max.y },
            if i & 4 == 0 { b.min.z } else { b.max.z },
        );
        let d = n.dot(p);
        lo = lo.min(d);
        hi = hi.max(d);
    }
    (lo, hi)
}

fn plane_axes(n: Vec3) -> (Vec3, Vec3) {
    let helper = if n.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
    let u = helper.cross(n).normalize();
    (u, n.cross(u))
}

fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-12)).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

pub fn group_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{202F}');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests;
