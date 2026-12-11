//! BAS-15: the UI zoom shown for a moment when it changes ("Zoom 125%", top centre), so a
//! Ctrl+= / Ctrl+- / Ctrl+0 press is acknowledged on screen. It fades out unless motion is
//! reduced (UX Baseline "Reduced motion"): then it simply disappears when its time is up.

use super::scaling;
use crate::motion::{self, duration};
use crate::theme::{self, color32, radius, space};
use egui::{Align2, Context, Id, Rounding, Stroke, Vec2};

/// How long the indicator stays fully visible, in seconds (the fade-out comes after).
pub const SHOWN_SECONDS: f64 = 1.5;

/// The indicator's text for `zoom`: "Zoom 125%".
pub fn text(zoom: f32) -> String {
    format!("Zoom {}", scaling::percent_label(zoom))
}

fn state_id() -> Id {
    Id::new("stokesfoam_zoom_indicator")
}

/// Shows the indicator for `zoom` from now (replacing one already on screen).
pub fn announce(ctx: &Context, zoom: f32) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(state_id(), (zoom, now)));
    ctx.request_repaint();
}

/// The text on screen now, if any (for tests).
pub fn shown_text(ctx: &Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<(f32, f64)>(state_id()))
        .map(|(zoom, _)| text(zoom))
}

/// Draws the indicator while it is due; call once a frame. Never takes focus or input.
pub fn show(ctx: &Context) {
    let Some((zoom, since)) = ctx.data(|d| d.get_temp::<(f32, f64)>(state_id())) else {
        return;
    };
    let now = ctx.input(|i| i.time);
    let fade = motion::dur(ctx, duration::SLOW) as f64;
    let age = now - since;
    if age >= SHOWN_SECONDS + fade {
        ctx.data_mut(|d| d.remove::<(f32, f64)>(state_id()));
        return;
    }
    let alpha = if age <= SHOWN_SECONDS || fade <= 0.0 {
        1.0
    } else {
        1.0 - ((age - SHOWN_SECONDS) / fade) as f32
    };
    if age < SHOWN_SECONDS {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(SHOWN_SECONDS - age));
    } else {
        ctx.request_repaint();
    }
    let tk = theme::tokens_for(&ctx.style().visuals);
    egui::Area::new(state_id().with("area"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, space::XL * 2.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            egui::Frame::none()
                .fill(color32(tk.paper))
                .stroke(Stroke::new(1.0_f32, color32(tk.mid)))
                .rounding(Rounding::same(radius::MD))
                .shadow(theme::elevation::TOAST.shadow())
                .inner_margin(egui::Margin::symmetric(space::M, space::S))
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(text(zoom)).color(color32(tk.ink)));
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_at(ctx: &Context, time: f64) {
        let input = egui::RawInput {
            time: Some(time),
            ..Default::default()
        };
        let _ = ctx.run(input, show);
    }

    #[test]
    fn test_text_names_the_percentage() {
        assert_eq!(text(1.25), "Zoom 125%");
        assert_eq!(text(0.67), "Zoom 67%");
    }

    /// Shown at once, gone after its time (plus the fade, which reduced motion drops).
    #[test]
    fn test_indicator_shows_then_goes_and_reduced_motion_drops_the_fade() {
        for reduced in [false, true] {
            let ctx = Context::default();
            motion::configure(&ctx, reduced);
            frame_at(&ctx, 10.0);
            ctx.data_mut(|d| d.insert_temp(state_id(), (1.5_f32, 10.0_f64)));
            frame_at(&ctx, 10.1);
            assert_eq!(shown_text(&ctx).as_deref(), Some("Zoom 150%"));
            // Just after its time: still fading with motion, gone at once when reduced.
            frame_at(&ctx, 10.0 + SHOWN_SECONDS + 0.05);
            assert_eq!(shown_text(&ctx).is_some(), !reduced, "reduced = {reduced}");
            frame_at(&ctx, 10.0 + SHOWN_SECONDS + 1.0);
            assert_eq!(shown_text(&ctx), None);
        }
    }
}
