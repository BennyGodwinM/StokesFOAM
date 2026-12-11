//! Image export: the 3D scene rendered off-screen at any scale (1x/2x/4x of the on-screen
//! size), with the overlays (triad, scale bar, scalar bar, measurements) drawn on top by a
//! private egui renderer at the same pixel density, optionally on a transparent background.

use super::overlay::{OverlayStyle, Sink};
use super::render::{read_texture, ViewerRenderer};
use super::Viewer;
use egui::Rect;

/// Renders `viewer`'s view of `rect` at `pixels_per_point`; returns straight-alpha RGBA8
/// pixels (sRGB) with the width and height.
pub fn render_view_image(
    viewer: &mut Viewer,
    ctx: &egui::Context,
    rs: &egui_wgpu::RenderState,
    rect: Rect,
    pixels_per_point: f32,
    transparent: bool,
) -> Result<(Vec<u8>, u32, u32), String> {
    let draw = viewer
        .build_draw(rect, pixels_per_point, transparent)
        .ok_or("there is no mesh to export")?;
    let size = [
        (rect.width() * pixels_per_point).round().max(1.0) as u32,
        (rect.height() * pixels_per_point).round().max(1.0) as u32,
    ];
    let max = rs.device.limits().max_texture_dimension_2d;
    if size[0] > max || size[1] > max {
        return Err(format!(
            "{} x {} pixels is larger than this GPU allows ({max}); choose a smaller scale",
            size[0], size[1]
        ));
    }
    let (device, queue) = (&rs.device, &rs.queue);
    let (texture, mut encoder) = {
        let mut renderer = rs.renderer.write();
        let resources = &mut renderer.callback_resources;
        if !resources.contains::<ViewerRenderer>() {
            resources.insert(ViewerRenderer::new(device));
        }
        let vr = resources
            .get_mut::<ViewerRenderer>()
            .ok_or("the viewer renderer is missing")?;
        vr.render_offscreen_texture(device, queue, size, &draw)
    };

    // Overlays, in the canvas' own coordinates moved to the image origin.
    let style = OverlayStyle::default();
    let mut sink = Sink::new(ctx);
    viewer.overlay_shapes(&mut sink, rect, &style, false);
    let shapes: Vec<egui::epaint::ClippedShape> = sink
        .shapes
        .into_iter()
        .map(|mut s| {
            s.translate(-rect.min.to_vec2());
            egui::epaint::ClippedShape {
                clip_rect: Rect::from_min_size(egui::Pos2::ZERO, rect.size()),
                shape: s,
            }
        })
        .collect();
    let primitives = ctx.tessellate(shapes, pixels_per_point);
    let mut egui_renderer =
        egui_wgpu::Renderer::new(device, wgpu::TextureFormat::Rgba8Unorm, None, 1);
    let font_image = ctx.fonts(|f| f.image());
    egui_renderer.update_texture(
        device,
        queue,
        egui::TextureId::default(),
        &egui::epaint::ImageDelta::full(font_image, egui::TextureOptions::LINEAR),
    );
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: size,
        pixels_per_point,
    };
    let extra = egui_renderer.update_buffers(device, queue, &mut encoder, &primitives, &screen);
    {
        let view = texture.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("viewer_export_overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        egui_renderer.render(&mut pass, &primitives, &screen);
    }
    queue.submit(extra);
    let mut pixels = read_texture(device, queue, encoder, &texture, size);
    unpremultiply(&mut pixels);
    Ok((pixels, size[0], size[1]))
}

/// Premultiplied to straight alpha (PNG stores straight alpha).
pub fn unpremultiply(rgba: &mut [u8]) {
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    for px in pixels {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

pub fn write_png(
    path: &std::path::Path,
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())
}

/// Renders a whole egui frame (`output` from `Context::run`) off-screen through `rs` (whose
/// `target_format` must be `Rgba8Unorm`), paint callbacks included, so the real UI with its
/// 3D viewers can be captured without a window. Returns straight-alpha RGBA8 pixels.
pub fn render_full_output(
    ctx: &egui::Context,
    rs: &egui_wgpu::RenderState,
    output: egui::FullOutput,
) -> (Vec<u8>, u32, u32) {
    let ppp = output.pixels_per_point;
    let rect = ctx.screen_rect();
    let size = [
        (rect.width() * ppp).round() as u32,
        (rect.height() * ppp).round() as u32,
    ];
    let primitives = ctx.tessellate(output.shapes, ppp);
    let (device, queue) = (&rs.device, &rs.queue);
    let mut encoder = device.create_command_encoder(&Default::default());
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ui_capture"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: size,
        pixels_per_point: ppp,
    };
    let extra = {
        let mut renderer = rs.renderer.write();
        for (id, delta) in &output.textures_delta.set {
            renderer.update_texture(device, queue, *id, delta);
        }
        let extra = renderer.update_buffers(device, queue, &mut encoder, &primitives, &screen);
        let view = texture.create_view(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ui_capture"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            renderer.render(&mut pass, &primitives, &screen);
        }
        for id in &output.textures_delta.free {
            renderer.free_texture(id);
        }
        extra
    };
    queue.submit(extra);
    let mut pixels = read_texture(device, queue, encoder, &texture, size);
    unpremultiply(&mut pixels);
    (pixels, size[0], size[1])
}
