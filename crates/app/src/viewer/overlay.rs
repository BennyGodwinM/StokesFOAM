//! 2D overlays drawn over the 3D canvas: the clickable view cube, the axis triad, the scale
//! bar and the scalar bar (legend). Each writes plain `egui::Shape`s into a `Sink`, so the same
//! code draws the live widget and the overlays of an exported image at any scale.

use super::camera::{Camera, StandardView};
use super::colormap::{format_value, nice_floor, ColorMap, ScalarMapping};
use egui::{Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, Vec2};
use glam::Vec3;

/// Overlay palette, fixed (the canvas is dark in both app themes).
pub struct OverlayStyle {
    pub text: Color32,
    pub muted: Color32,
    pub panel: Color32,
    pub panel_stroke: Color32,
    pub accent: Color32,
    pub axis: [Color32; 3],
    /// Multiplier for every length (export at 2x/4x keeps the same look).
    pub scale: f32,
}

impl Default for OverlayStyle {
    fn default() -> Self {
        Self {
            text: Color32::from_rgb(0xE8, 0xEA, 0xED),
            muted: Color32::from_rgb(0xA4, 0xAB, 0xB5),
            panel: Color32::from_rgba_unmultiplied(0x0F, 0x11, 0x14, 0xD8),
            panel_stroke: Color32::from_rgba_unmultiplied(0x3A, 0x40, 0x4A, 0xFF),
            accent: Color32::from_rgb(0x4C, 0x8D, 0xFF),
            // Brand chart colours, read as the usual X/Y/Z red/green/blue.
            axis: [
                Color32::from_rgb(0xF0, 0x67, 0x4E),
                Color32::from_rgb(0x2C, 0xC4, 0xA8),
                Color32::from_rgb(0x5B, 0x9B, 0xFF),
            ],
            scale: 1.0,
        }
    }
}

/// Collects shapes; text is laid out with the context's fonts.
pub struct Sink<'a> {
    pub ctx: &'a egui::Context,
    pub shapes: Vec<Shape>,
}

impl<'a> Sink<'a> {
    pub fn new(ctx: &'a egui::Context) -> Self {
        Self {
            ctx,
            shapes: Vec::new(),
        }
    }

    pub fn add(&mut self, s: Shape) {
        self.shapes.push(s);
    }

    /// Text; returns its rect.
    pub fn text(
        &mut self,
        pos: Pos2,
        anchor: Align2,
        text: &str,
        font: FontId,
        color: Color32,
    ) -> Rect {
        let galley = self
            .ctx
            .fonts(|f| f.layout_no_wrap(text.to_string(), font, color));
        let rect = anchor.anchor_size(pos, galley.size());
        self.shapes.push(Shape::galley(rect.min, galley, color));
        rect
    }

    pub fn panel(&mut self, rect: Rect, style: &OverlayStyle) {
        self.add(Shape::rect_filled(rect, 6.0 * style.scale, style.panel));
        self.add(Shape::rect_stroke(
            rect,
            6.0 * style.scale,
            Stroke::new(1.0 * style.scale, style.panel_stroke),
        ));
    }
}

pub fn mono(size: f32, style: &OverlayStyle) -> FontId {
    FontId::monospace(size * style.scale)
}

/// The view cube's faces as screen polygons, nearest last, for drawing and hit testing.
pub struct CubeFace {
    pub view: StandardView,
    pub polygon: [Pos2; 4],
    pub facing: f32,
}

pub fn view_cube_rect(canvas: Rect, style: &OverlayStyle) -> Rect {
    let size = 84.0 * style.scale;
    let margin = 12.0 * style.scale;
    Rect::from_min_size(
        Pos2::new(canvas.right() - size - margin, canvas.top() + margin),
        Vec2::splat(size),
    )
}

pub fn view_cube_faces(camera: &Camera, rect: Rect) -> Vec<CubeFace> {
    let c = rect.center();
    let s = rect.width() * 0.27;
    let right = camera.right();
    let up = camera.camera_up();
    let back = -camera.forward();
    let project = |p: Vec3| Pos2::new(c.x + p.dot(right) * s, c.y - p.dot(up) * s);
    let faces = [
        (StandardView::PosX, Vec3::X, Vec3::Y, Vec3::Z),
        (StandardView::NegX, -Vec3::X, -Vec3::Y, Vec3::Z),
        (StandardView::PosY, Vec3::Y, -Vec3::X, Vec3::Z),
        (StandardView::NegY, -Vec3::Y, Vec3::X, Vec3::Z),
        (StandardView::PosZ, Vec3::Z, Vec3::X, Vec3::Y),
        (StandardView::NegZ, -Vec3::Z, Vec3::X, -Vec3::Y),
    ];
    let mut out: Vec<CubeFace> = faces
        .iter()
        .map(|&(view, n, u, v)| CubeFace {
            view,
            polygon: [
                project(n - u - v),
                project(n + u - v),
                project(n + u + v),
                project(n - u + v),
            ],
            facing: n.dot(back),
        })
        .filter(|f| f.facing > 0.02)
        .collect();
    out.sort_by(|a, b| a.facing.total_cmp(&b.facing));
    out
}

fn point_in_polygon(p: Pos2, poly: &[Pos2]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub fn lasso_contains(p: Pos2, poly: &[Pos2]) -> bool {
    poly.len() >= 3 && point_in_polygon(p, poly)
}

/// The view under `p` on the cube: a face, or "Iso" on the corner button.
pub fn view_cube_hit(
    camera: &Camera,
    rect: Rect,
    p: Pos2,
    style: &OverlayStyle,
) -> Option<StandardView> {
    if iso_button_rect(rect, style).contains(p) {
        return Some(StandardView::Iso);
    }
    view_cube_faces(camera, rect)
        .iter()
        .rev()
        .find(|f| point_in_polygon(p, &f.polygon))
        .map(|f| f.view)
}

fn iso_button_rect(cube: Rect, style: &OverlayStyle) -> Rect {
    Rect::from_min_size(
        Pos2::new(
            cube.left() - 4.0 * style.scale,
            cube.bottom() - 16.0 * style.scale,
        ),
        Vec2::new(24.0 * style.scale, 16.0 * style.scale),
    )
}

pub fn draw_view_cube(
    sink: &mut Sink<'_>,
    camera: &Camera,
    rect: Rect,
    hovered: Option<StandardView>,
    style: &OverlayStyle,
) {
    for f in view_cube_faces(camera, rect) {
        let hot = hovered == Some(f.view);
        let shade = (0.55 + 0.45 * f.facing).clamp(0.0, 1.0);
        let base = if hot {
            style.accent
        } else {
            Color32::from_rgb(
                (0x2A as f32 + 0x30 as f32 * shade) as u8,
                (0x2F as f32 + 0x33 as f32 * shade) as u8,
                (0x37 as f32 + 0x38 as f32 * shade) as u8,
            )
        };
        sink.add(Shape::convex_polygon(
            f.polygon.to_vec(),
            base,
            Stroke::new(1.0 * style.scale, Color32::from_rgb(0x8A, 0x93, 0xA0)),
        ));
        if f.facing > 0.35 {
            let c = f.polygon.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / 4.0;
            let color = if hot {
                Color32::from_rgb(0x08, 0x09, 0x0A)
            } else {
                style.text
            };
            sink.text(
                c.to_pos2(),
                Align2::CENTER_CENTER,
                f.view.label(),
                mono(10.5, style),
                color,
            );
        }
    }
    let iso = iso_button_rect(rect, style);
    let hot = hovered == Some(StandardView::Iso);
    sink.add(Shape::rect_filled(
        iso,
        3.0 * style.scale,
        if hot { style.accent } else { style.panel },
    ));
    sink.text(
        iso.center(),
        Align2::CENTER_CENTER,
        "ISO",
        mono(9.0, style),
        if hot {
            Color32::from_rgb(0x08, 0x09, 0x0A)
        } else {
            style.muted
        },
    );
}

/// The axis triad in the bottom-left corner.
pub fn draw_triad(sink: &mut Sink<'_>, camera: &Camera, canvas: Rect, style: &OverlayStyle) {
    let len = 30.0 * style.scale;
    let origin = Pos2::new(
        canvas.left() + 22.0 * style.scale + len,
        canvas.bottom() - 22.0 * style.scale - len,
    );
    let right = camera.right();
    let up = camera.camera_up();
    let back = -camera.forward();
    let mut axes: Vec<(usize, Vec3)> = vec![(0, Vec3::X), (1, Vec3::Y), (2, Vec3::Z)];
    axes.sort_by(|a, b| a.1.dot(back).total_cmp(&b.1.dot(back)));
    for (i, a) in axes {
        let tip = origin + Vec2::new(a.dot(right), -a.dot(up)) * len;
        let col = style.axis[i];
        sink.add(Shape::line_segment(
            [origin, tip],
            Stroke::new(2.2 * style.scale, col),
        ));
        sink.add(Shape::circle_filled(tip, 2.4 * style.scale, col));
        let dir = (tip - origin).normalized();
        let label_pos = tip + dir * 9.0 * style.scale;
        sink.text(
            label_pos,
            Align2::CENTER_CENTER,
            ["X", "Y", "Z"][i],
            mono(11.0, style),
            col,
        );
    }
    sink.add(Shape::circle_filled(origin, 2.0 * style.scale, style.muted));
}

/// A scale bar with a 1-2-5 length, bottom left next to the triad. `unit_scale` converts
/// model units to displayed units; `None` when the view is perspective and far from flat.
pub fn draw_scale_bar(
    sink: &mut Sink<'_>,
    world_per_px: f32,
    unit: &str,
    unit_scale: f32,
    canvas: Rect,
    style: &OverlayStyle,
) {
    if !(world_per_px.is_finite() && world_per_px > 0.0) {
        return;
    }
    let target_px = 120.0 * style.scale;
    let length = nice_floor(target_px * world_per_px * unit_scale);
    let px = length / unit_scale / world_per_px;
    let left = canvas.left() + 110.0 * style.scale;
    let y = canvas.bottom() - 20.0 * style.scale;
    let stroke = Stroke::new(1.5 * style.scale, style.text);
    let tick = 5.0 * style.scale;
    sink.add(Shape::line_segment(
        [Pos2::new(left, y), Pos2::new(left + px, y)],
        stroke,
    ));
    for x in [left, left + px * 0.5, left + px] {
        let h = if x == left + px * 0.5 {
            tick * 0.6
        } else {
            tick
        };
        sink.add(Shape::line_segment(
            [Pos2::new(x, y), Pos2::new(x, y - h)],
            stroke,
        ));
    }
    let label = format!("{} {unit}", format_value(length, length));
    sink.text(
        Pos2::new(left + px * 0.5, y - tick - 3.0 * style.scale),
        Align2::CENTER_BOTTOM,
        &label,
        mono(11.0, style),
        style.text,
    );
}

/// The vertical scalar bar on the right: title, gradient (or bands), ticks in mono.
pub fn draw_scalar_bar(
    sink: &mut Sink<'_>,
    canvas: Rect,
    title: &str,
    map: ColorMap,
    mapping: &ScalarMapping,
    style: &OverlayStyle,
) -> Rect {
    let s = style.scale;
    let bar_h = (canvas.height() * 0.42).clamp(120.0 * s, 320.0 * s);
    let bar_w = 14.0 * s;
    let panel_w = 108.0 * s;
    let top = canvas.top() + 112.0 * s;
    let panel = Rect::from_min_size(
        Pos2::new(canvas.right() - panel_w - 12.0 * s, top),
        Vec2::new(panel_w, bar_h + 46.0 * s),
    );
    sink.panel(panel, style);
    let title_rect = sink.text(
        Pos2::new(panel.left() + 10.0 * s, panel.top() + 8.0 * s),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(12.0 * s),
        style.text,
    );
    let bar = Rect::from_min_size(
        Pos2::new(panel.left() + 10.0 * s, title_rect.bottom() + 10.0 * s),
        Vec2::new(bar_w, bar_h),
    );
    // Gradient: high at the top.
    let mut mesh = egui::Mesh::default();
    let steps = if mapping.bands > 0 {
        mapping.bands as usize
    } else {
        64
    };
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        let (c0, c1) = if mapping.bands > 0 {
            let c = map.sample((t0 + t1) * 0.5);
            (c, c)
        } else {
            (map.sample(t0), map.sample(t1))
        };
        let y0 = bar.bottom() - t0 * bar.height();
        let y1 = bar.bottom() - t1 * bar.height();
        let base = mesh.vertices.len() as u32;
        let col = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
        mesh.colored_vertex(Pos2::new(bar.left(), y0), col(c0));
        mesh.colored_vertex(Pos2::new(bar.right(), y0), col(c0));
        mesh.colored_vertex(Pos2::new(bar.right(), y1), col(c1));
        mesh.colored_vertex(Pos2::new(bar.left(), y1), col(c1));
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    sink.add(Shape::mesh(mesh));
    sink.add(Shape::rect_stroke(
        bar,
        0.0_f32,
        Stroke::new(1.0 * s, style.panel_stroke),
    ));
    let span = (mapping.max - mapping.min).abs();
    let mut ticks = mapping.ticks(5);
    // Always label the ends.
    ticks.retain(|t| {
        let y = mapping_y(mapping, *t);
        y > 0.06 && y < 0.94
    });
    let mut labels = vec![mapping.min, mapping.max];
    labels.extend(ticks);
    for v in labels {
        let y = bar.bottom() - mapping_y(mapping, v) * bar.height();
        sink.add(Shape::line_segment(
            [
                Pos2::new(bar.right(), y),
                Pos2::new(bar.right() + 4.0 * s, y),
            ],
            Stroke::new(1.0 * s, style.muted),
        ));
        sink.text(
            Pos2::new(bar.right() + 7.0 * s, y),
            Align2::LEFT_CENTER,
            &format_value(v, span),
            mono(10.5, style),
            style.text,
        );
    }
    if mapping.log && mapping.log_valid() {
        sink.text(
            Pos2::new(panel.left() + 10.0 * s, panel.bottom() - 6.0 * s),
            Align2::LEFT_BOTTOM,
            "LOG",
            mono(9.0, style),
            style.muted,
        );
    }
    panel
}

fn mapping_y(m: &ScalarMapping, v: f32) -> f32 {
    let unbanded = ScalarMapping { bands: 0, ..*m };
    unbanded.normalize(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_cube_shows_three_faces_and_hits_the_front_one() {
        let mut camera = Camera::default();
        let pose = camera.standard_pose(StandardView::PosX, 1.0);
        camera.set_pose(pose);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(84.0));
        let faces = view_cube_faces(&camera, rect);
        assert_eq!(faces.len(), 1, "looking straight at +X shows one face");
        assert_eq!(
            view_cube_hit(&camera, rect, rect.center(), &OverlayStyle::default()),
            Some(StandardView::PosX)
        );
        camera.set_pose(camera.standard_pose(StandardView::Iso, 1.0));
        assert_eq!(view_cube_faces(&camera, rect).len(), 3);
    }

    #[test]
    fn lasso_polygon_contains() {
        let poly = [
            Pos2::new(0.0, 0.0),
            Pos2::new(10.0, 0.0),
            Pos2::new(0.0, 10.0),
        ];
        assert!(lasso_contains(Pos2::new(2.0, 2.0), &poly));
        assert!(!lasso_contains(Pos2::new(8.0, 8.0), &poly));
    }
}
