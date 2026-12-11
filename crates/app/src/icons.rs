//! The one icon set (UIX-29, UIX-31): single-stroke vector icons drawn from code on a 24-unit
//! design grid, so there are no raster assets and no third-party artwork. Every icon is stroked
//! at one width (`theme::stroke::ICON`, in screen px, whatever the icon's size) with the colour
//! the caller passes, and is drawn at the 16, 20 or 24 px grids of `theme::icon_size`.
//!
//! An icon never carries meaning alone: callers pair it with text (status chips, workflow tabs,
//! buttons) so colour and shape are redundant, not the only signal.

use crate::theme;
use egui::{epaint::PathStroke, Color32, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Geometry,
    Mesh,
    CaseSetup,
    Run,
    PostProcessing,
    History,
    Check,
    Warning,
    Error,
    Info,
    Close,
    ChevronRight,
    ChevronDown,
    Search,
    Play,
    Stop,
    Folder,
    Export,
    Settings,
    Undo,
    Redo,
    Plus,
    Lock,
    Help,
    Command,
}

/// One drawing primitive in the 24 x 24 design grid.
enum Prim {
    Line(&'static [(f32, f32)]),
    Circle(f32, f32, f32),
}

use Prim::{Circle, Line};

impl Icon {
    fn prims(self) -> &'static [Prim] {
        match self {
            // Isometric cube.
            Icon::Geometry => &[
                Line(&[
                    (12.0, 3.0),
                    (20.0, 7.5),
                    (20.0, 16.5),
                    (12.0, 21.0),
                    (4.0, 16.5),
                    (4.0, 7.5),
                    (12.0, 3.0),
                ]),
                Line(&[(4.0, 7.5), (12.0, 12.0), (20.0, 7.5)]),
                Line(&[(12.0, 12.0), (12.0, 21.0)]),
            ],
            // A mesh: grid with a diagonal.
            Icon::Mesh => &[
                Line(&[
                    (4.0, 4.0),
                    (20.0, 4.0),
                    (20.0, 20.0),
                    (4.0, 20.0),
                    (4.0, 4.0),
                ]),
                Line(&[(4.0, 12.0), (20.0, 12.0)]),
                Line(&[(12.0, 4.0), (12.0, 20.0)]),
                Line(&[(4.0, 20.0), (12.0, 12.0), (20.0, 4.0)]),
            ],
            // Sliders.
            Icon::CaseSetup => &[
                Line(&[(4.0, 7.0), (20.0, 7.0)]),
                Line(&[(4.0, 17.0), (20.0, 17.0)]),
                Circle(9.0, 7.0, 2.5),
                Circle(15.0, 17.0, 2.5),
            ],
            Icon::Run | Icon::Play => &[Line(&[(8.0, 5.0), (19.0, 12.0), (8.0, 19.0), (8.0, 5.0)])],
            Icon::Stop => &[Line(&[
                (6.0, 6.0),
                (18.0, 6.0),
                (18.0, 18.0),
                (6.0, 18.0),
                (6.0, 6.0),
            ])],
            // Bar chart with axis.
            Icon::PostProcessing => &[
                Line(&[(4.0, 4.0), (4.0, 20.0), (20.0, 20.0)]),
                Line(&[(9.0, 16.0), (9.0, 11.0)]),
                Line(&[(14.0, 16.0), (14.0, 7.0)]),
                Line(&[(19.0, 16.0), (19.0, 13.0)]),
            ],
            // Clock.
            Icon::History => &[
                Circle(12.0, 12.0, 8.5),
                Line(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]),
            ],
            Icon::Check => &[Line(&[(5.0, 12.5), (10.0, 17.5), (19.0, 7.0)])],
            Icon::Warning => &[
                Line(&[(12.0, 3.5), (21.5, 20.0), (2.5, 20.0), (12.0, 3.5)]),
                Line(&[(12.0, 10.0), (12.0, 14.5)]),
                Line(&[(12.0, 17.0), (12.0, 17.3)]),
            ],
            Icon::Error => &[
                Circle(12.0, 12.0, 9.0),
                Line(&[(8.5, 8.5), (15.5, 15.5)]),
                Line(&[(15.5, 8.5), (8.5, 15.5)]),
            ],
            Icon::Info => &[
                Circle(12.0, 12.0, 9.0),
                Line(&[(12.0, 11.0), (12.0, 16.5)]),
                Line(&[(12.0, 7.7), (12.0, 8.0)]),
            ],
            Icon::Help => &[
                Circle(12.0, 12.0, 9.0),
                Line(&[
                    (9.2, 9.8),
                    (9.8, 8.4),
                    (11.2, 7.6),
                    (12.9, 7.8),
                    (14.2, 8.9),
                    (14.3, 10.4),
                    (13.4, 11.5),
                    (12.0, 12.4),
                    (12.0, 13.8),
                ]),
                Line(&[(12.0, 16.4), (12.0, 16.7)]),
            ],
            Icon::Close => &[
                Line(&[(6.0, 6.0), (18.0, 18.0)]),
                Line(&[(18.0, 6.0), (6.0, 18.0)]),
            ],
            Icon::ChevronRight => &[Line(&[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)])],
            Icon::ChevronDown => &[Line(&[(5.0, 9.0), (12.0, 16.0), (19.0, 9.0)])],
            Icon::Search => &[Circle(10.5, 10.5, 6.5), Line(&[(15.5, 15.5), (20.5, 20.5)])],
            Icon::Folder => &[Line(&[
                (3.5, 6.5),
                (9.5, 6.5),
                (11.5, 9.0),
                (20.5, 9.0),
                (20.5, 19.0),
                (3.5, 19.0),
                (3.5, 6.5),
            ])],
            Icon::Export => &[
                Line(&[(12.0, 15.0), (12.0, 3.5)]),
                Line(&[(7.5, 8.0), (12.0, 3.5), (16.5, 8.0)]),
                Line(&[(4.5, 13.0), (4.5, 20.0), (19.5, 20.0), (19.5, 13.0)]),
            ],
            // A gear reduced to a ring and four spokes.
            Icon::Settings => &[
                Circle(12.0, 12.0, 3.5),
                Circle(12.0, 12.0, 7.5),
                Line(&[(12.0, 2.5), (12.0, 4.5)]),
                Line(&[(12.0, 19.5), (12.0, 21.5)]),
                Line(&[(2.5, 12.0), (4.5, 12.0)]),
                Line(&[(19.5, 12.0), (21.5, 12.0)]),
            ],
            Icon::Undo => &[
                Line(&[(9.0, 5.0), (4.5, 9.5), (9.0, 14.0)]),
                Line(&[(4.5, 9.5), (14.5, 9.5), (19.5, 12.0), (19.5, 18.0)]),
            ],
            Icon::Redo => &[
                Line(&[(15.0, 5.0), (19.5, 9.5), (15.0, 14.0)]),
                Line(&[(19.5, 9.5), (9.5, 9.5), (4.5, 12.0), (4.5, 18.0)]),
            ],
            Icon::Plus => &[
                Line(&[(12.0, 5.0), (12.0, 19.0)]),
                Line(&[(5.0, 12.0), (19.0, 12.0)]),
            ],
            Icon::Lock => &[
                Line(&[
                    (5.5, 11.0),
                    (18.5, 11.0),
                    (18.5, 20.5),
                    (5.5, 20.5),
                    (5.5, 11.0),
                ]),
                Line(&[
                    (8.5, 11.0),
                    (8.5, 7.5),
                    (10.0, 4.8),
                    (14.0, 4.8),
                    (15.5, 7.5),
                    (15.5, 11.0),
                ]),
            ],
            // The command key glyph: a looped square.
            Icon::Command => &[Line(&[
                (9.0, 9.0),
                (9.0, 6.0),
                (7.0, 4.5),
                (5.0, 6.0),
                (6.0, 9.0),
                (9.0, 9.0),
                (15.0, 9.0),
                (18.0, 9.0),
                (19.0, 6.0),
                (17.0, 4.5),
                (15.0, 6.0),
                (15.0, 9.0),
                (15.0, 15.0),
                (15.0, 18.0),
                (17.0, 19.5),
                (19.0, 18.0),
                (18.0, 15.0),
                (15.0, 15.0),
                (9.0, 15.0),
                (6.0, 15.0),
                (5.0, 18.0),
                (7.0, 19.5),
                (9.0, 18.0),
                (9.0, 15.0),
                (9.0, 9.0),
            ])],
        }
    }
}

/// Paints `icon` centred in `rect` (the icon grid is the rect's shorter side), stroked at
/// `theme::stroke::ICON` in `color`.
pub fn paint(painter: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let side = rect.width().min(rect.height());
    let scale = side / 24.0;
    let origin = rect.center() - Vec2::splat(side / 2.0);
    let map = |(x, y): (f32, f32)| origin + Vec2::new(x, y) * scale;
    let stroke = Stroke::new(theme::stroke::ICON, color);
    for prim in icon.prims() {
        match prim {
            Line(points) => {
                let pts: Vec<Pos2> = points.iter().map(|p| map(*p)).collect();
                painter.add(Shape::line(pts, PathStroke::from(stroke)));
            }
            Circle(cx, cy, r) => {
                painter.circle_stroke(map((*cx, *cy)), r * scale, stroke);
            }
        }
    }
}

/// An arc (the spinner), `from`..`to` radians, drawn with the icon stroke.
pub fn paint_arc(painter: &Painter, center: Pos2, radius: f32, from: f32, to: f32, color: Color32) {
    let steps = 24;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            center + Vec2::new(a.cos(), a.sin()) * radius
        })
        .collect();
    painter.add(Shape::line(
        pts,
        PathStroke::from(Stroke::new(theme::stroke::ICON, color)),
    ));
}

/// An icon as a widget: allocates `size` x `size` and paints it in `color`.
pub fn icon(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        paint(ui.painter(), icon, rect, color);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Icon; 25] = [
        Icon::Geometry,
        Icon::Mesh,
        Icon::CaseSetup,
        Icon::Run,
        Icon::PostProcessing,
        Icon::History,
        Icon::Check,
        Icon::Warning,
        Icon::Error,
        Icon::Info,
        Icon::Close,
        Icon::ChevronRight,
        Icon::ChevronDown,
        Icon::Search,
        Icon::Play,
        Icon::Stop,
        Icon::Folder,
        Icon::Export,
        Icon::Settings,
        Icon::Undo,
        Icon::Redo,
        Icon::Plus,
        Icon::Lock,
        Icon::Help,
        Icon::Command,
    ];

    /// Every icon stays on the 24-unit grid (with the stroke inside the box) and has geometry.
    #[test]
    fn test_every_icon_is_inside_the_design_grid() {
        for icon in ALL {
            let prims = icon.prims();
            assert!(!prims.is_empty(), "{icon:?}");
            for p in prims {
                match p {
                    Line(pts) => {
                        assert!(pts.len() >= 2, "{icon:?}");
                        for (x, y) in *pts {
                            assert!(
                                (1.5..=22.5).contains(x) && (1.5..=22.5).contains(y),
                                "{icon:?} {x},{y}"
                            );
                        }
                    }
                    Circle(cx, cy, r) => {
                        assert!(
                            cx - r >= 1.5 && cx + r <= 22.5 && cy - r >= 1.5 && cy + r <= 22.5,
                            "{icon:?}"
                        );
                    }
                }
            }
        }
    }

    /// One stroke width at all three grids, and every paint is a vector shape (no textures).
    #[test]
    fn test_one_stroke_width_at_every_grid_and_no_raster() {
        for size in [
            theme::icon_size::SM,
            theme::icon_size::MD,
            theme::icon_size::LG,
        ] {
            for icon in ALL {
                let ctx = egui::Context::default();
                let out = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        super::icon(ui, icon, size, Color32::WHITE);
                    });
                });
                fn walk(s: &Shape, widths: &mut Vec<f32>) {
                    match s {
                        Shape::Vec(v) => v.iter().for_each(|s| walk(s, widths)),
                        Shape::LineSegment { stroke, .. } => widths.push(stroke.width),
                        Shape::Path(p) => widths.push(p.stroke.width),
                        Shape::Circle(c) => {
                            if c.stroke.width > 0.0 {
                                widths.push(c.stroke.width)
                            }
                        }
                        Shape::Mesh(_) => panic!("icons are vector strokes, not meshes"),
                        _ => {}
                    }
                }
                let mut widths = Vec::new();
                for c in &out.shapes {
                    walk(&c.shape, &mut widths);
                }
                assert!(!widths.is_empty(), "{icon:?} painted nothing");
                assert!(
                    widths
                        .iter()
                        .all(|w| (*w - theme::stroke::ICON).abs() < 1e-6),
                    "{icon:?} at {size}: {widths:?}"
                );
            }
        }
    }
}
