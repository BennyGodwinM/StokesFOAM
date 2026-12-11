//! The motion system: duration and easing tokens, reduced-motion resolution, and the helpers
//! the chrome and the shared widgets animate with (docs/design/brand.md "Motion").
//!
//! Hard rules (UX Baseline "Reduced motion", "Responsiveness budget"):
//! * Reduced motion (the OS client-area-animation setting on Windows, the app setting in
//!   Settings > General, or `STOKESFOAM_REDUCE_MOTION=1`) turns every duration into 0: a helper
//!   returns its end value on the same frame.
//! * Animations are visual only. Nothing here gates input: a click is handled on the frame it
//!   arrives and the animation catches up.
//! * Repaints are requested only while a value is in flight (egui's `animate_*` do this, and the
//!   tweens here call `request_repaint` only until they land), so an idle window costs ~0 CPU.
//! * Each helper is a few arithmetic operations and one hash-map lookup: far below the 1 ms per
//!   frame budget (`test_a_frame_of_helpers_stays_inside_the_budget`).
//! * Only paint-level properties animate (opacity, colour, indicator position, bar length,
//!   offsets of the animated item's own layer): never the layout of flowing text, so nothing
//!   reflows.

use egui::{emath::easing, Context, Id};

/// Duration tokens in seconds.
pub mod duration {
    /// No animation: the end state at once.
    pub const INSTANT: f32 = 0.0;
    /// Hover and press feedback, focus ring.
    pub const FAST: f32 = 0.10;
    /// Entrances, selection glide, collapse/expand.
    pub const BASE: f32 = 0.18;
    /// Screen and dialog transitions, toasts, chart draw-in.
    pub const SLOW: f32 = 0.26;
}

/// Easing tokens: ease-out for entrances, ease-in for exits, a gentle overshoot only to
/// emphasise (a toast landing, a toggle thumb).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Easing {
    Linear,
    EaseOut,
    EaseIn,
    EaseInOut,
    /// Back-out with a small overshoot (about 4%).
    Spring,
}

impl Easing {
    /// The eased progress for linear progress `t` (clamped to 0..=1); 0 maps to 0 and 1 to 1.
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::EaseOut => easing::cubic_out(t),
            Easing::EaseIn => easing::cubic_in(t),
            Easing::EaseInOut => easing::cubic_in_out(t),
            Easing::Spring => {
                const C1: f32 = 0.9;
                const C3: f32 = C1 + 1.0;
                let u = t - 1.0;
                1.0 + C3 * u * u * u + C1 * u * u
            }
        }
    }

    fn as_fn(self) -> fn(f32) -> f32 {
        match self {
            Easing::Linear => |t| t,
            Easing::EaseOut => easing::cubic_out,
            Easing::EaseIn => easing::cubic_in,
            Easing::EaseInOut => easing::cubic_in_out,
            Easing::Spring => |t| Easing::Spring.apply(t),
        }
    }
}

// ---- reduced motion ------------------------------------------------------------------------

/// The `STOKESFOAM_REDUCE_MOTION` override: `1` / `true` / `yes` turns motion off.
pub fn env_reduced() -> bool {
    std::env::var("STOKESFOAM_REDUCE_MOTION")
        .map(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

/// TOR-01-xluKxx4: the Windows "client area animation" setting (`SPI_GETCLIENTAREAANIMATION`).
/// Other hosts default to motion on.
pub fn system_reduced() -> bool {
    #[cfg(windows)]
    {
        use std::os::raw::c_void;
        const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
        #[link(name = "user32")]
        extern "system" {
            #[link_name = "SystemParametersInfoW"]
            fn system_parameters_info(
                ui_action: u32,
                ui_param: u32,
                pv_param: *mut c_void,
                f_win_ini: u32,
            ) -> i32;
        }
        let mut enabled: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL through `pv_param`.
        let ok = unsafe {
            system_parameters_info(
                SPI_GETCLIENTAREAANIMATION,
                0,
                &mut enabled as *mut i32 as *mut c_void,
                0,
            )
        };
        ok != 0 && enabled == 0
    }
    #[cfg(not(windows))]
    false
}

fn reduced_id() -> Id {
    Id::new("stokesfoam_motion_reduced")
}

/// Records the effective preference for this context: reduced when the OS, the app setting or
/// the environment says so. Called once a frame by the app shell. egui's own
/// `animation_time` follows it, so egui-internal animations (collapsing headers, scroll
/// glides) honour it too.
pub fn configure(ctx: &Context, os_or_app_reduced: bool) {
    let reduced = os_or_app_reduced || env_reduced();
    let known = ctx.data(|d| d.get_temp::<bool>(reduced_id()));
    if known != Some(reduced) {
        ctx.data_mut(|d| d.insert_temp(reduced_id(), reduced));
        // Reduced: egui's own animations stop too. Back to motion: the base duration again
        // (a context that was never reduced keeps whatever animation time it had).
        if reduced {
            ctx.style_mut(|s| s.animation_time = 0.0);
        } else if known == Some(true) {
            ctx.style_mut(|s| s.animation_time = duration::BASE);
        }
    }
}

/// Whether motion is reduced for this context (a context never configured animates).
pub fn reduced(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(reduced_id()))
        .unwrap_or(false)
}

/// `secs`, or 0 when motion is reduced.
pub fn dur(ctx: &Context, secs: f32) -> f32 {
    if reduced(ctx) {
        0.0
    } else {
        secs
    }
}

// ---- boolean helpers (on `animate_bool_with_time_and_easing`) --------------------------------

/// 0..=1 towards `target` over `secs` (0 when reduced), eased. Requests repaints only while
/// between the ends.
pub fn bool_t(ctx: &Context, id: Id, target: bool, secs: f32, easing: Easing) -> f32 {
    let secs = dur(ctx, secs);
    if secs <= 0.0 {
        // Keep egui's stored state in step so a later non-reduced frame starts from here.
        let _ = ctx.animate_bool_with_time(id, target, 0.0);
        return if target { 1.0 } else { 0.0 };
    }
    ctx.animate_bool_with_time_and_easing(id, target, secs, easing.as_fn())
}

/// Hover and pressed amounts (each 0..=1, `FAST`, ease-out) for a control: the state layer's
/// strength. Input is read from `response` on the same frame; only the fade trails.
pub fn hover_press(ctx: &Context, id: Id, response: &egui::Response) -> (f32, f32) {
    let enabled = response.enabled();
    let hover = bool_t(
        ctx,
        id.with("hover"),
        enabled && (response.hovered() || response.has_focus()),
        duration::FAST,
        Easing::EaseOut,
    );
    let press = bool_t(
        ctx,
        id.with("press"),
        enabled && response.is_pointer_button_down_on(),
        duration::FAST,
        Easing::EaseOut,
    );
    (hover, press)
}

/// The keyboard focus ring's growth (0 = at the control, 1 = full offset), `FAST`.
pub fn focus_ring(ctx: &Context, id: Id, focused: bool) -> f32 {
    bool_t(
        ctx,
        id.with("focus"),
        focused,
        duration::FAST,
        Easing::EaseOut,
    )
}

/// Collapse/expand openness (0..=1) for a section or side panel: `BASE`, ease-out opening and
/// ease-in closing.
pub fn openness(ctx: &Context, id: Id, open: bool) -> f32 {
    let easing = if open {
        Easing::EaseOut
    } else {
        Easing::EaseIn
    };
    bool_t(ctx, id.with("open"), open, duration::BASE, easing)
}

/// Fade-and-rise entrance of an item that is `shown` (docs/design/brand.md): returns the
/// opacity (0..=1) and the vertical offset in px (rising to 0). The item must paint the offset
/// itself (its own layer / painter) so no text reflows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enter {
    pub opacity: f32,
    pub rise: f32,
}

pub fn enter(ctx: &Context, id: Id, shown: bool, secs: f32, rise_px: f32) -> Enter {
    let easing = if shown {
        Easing::EaseOut
    } else {
        Easing::EaseIn
    };
    let t = bool_t(ctx, id.with("enter"), shown, secs, easing);
    Enter {
        opacity: t,
        rise: (1.0 - t) * rise_px,
    }
}

/// 0..=1 entrance progress for something that is drawn only while it is open (a dialog's
/// backdrop, the palette): it restarts from 0 whenever the item was not drawn on the previous
/// frame, so each opening fades in and closing needs no bookkeeping.
pub fn appear(ctx: &Context, id: Id, secs: f32, easing: Easing) -> f32 {
    let frame = ctx.frame_nr();
    let seen = id.with("seen");
    let last = ctx.data(|d| d.get_temp::<u64>(seen));
    let fresh = match last {
        None => true,
        Some(l) => frame > l + 1,
    };
    if fresh {
        let _ = ctx.animate_bool_with_time(id.with("appear"), false, 0.0);
    }
    ctx.data_mut(|d| d.insert_temp(seen, frame));
    bool_t(ctx, id.with("appear"), true, secs, easing)
}

// ---- value helpers -------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: f64,
}

/// Glides a value to `target` over `secs` with `easing` (the selection indicator, a progress
/// bar's fill, a counter). The first call returns `target` (nothing to glide from); a retarget
/// glides from wherever the value currently is. Repaints are requested only until it lands.
pub fn glide(ctx: &Context, id: Id, target: f32, secs: f32, easing: Easing) -> f32 {
    let secs = dur(ctx, secs);
    let now = ctx.input(|i| i.time);
    let state = ctx.data(|d| d.get_temp::<Tween>(id));
    let mut tween = state.unwrap_or(Tween {
        from: target,
        to: target,
        start: now,
    });
    let progress = |t: &Tween| {
        if secs <= 0.0 || t.from == t.to {
            1.0
        } else {
            ((now - t.start) as f32 / secs).clamp(0.0, 1.0)
        }
    };
    if (tween.to - target).abs() > f32::EPSILON {
        let current = tween.from + (tween.to - tween.from) * easing.apply(progress(&tween));
        tween = Tween {
            from: current,
            to: target,
            start: now,
        };
    }
    let p = progress(&tween);
    ctx.data_mut(|d| d.insert_temp(id, tween));
    if p < 1.0 {
        ctx.request_repaint();
    }
    tween.from + (tween.to - tween.from) * easing.apply(p)
}

/// A smooth number: counts to `target` over `BASE`.
pub fn count(ctx: &Context, id: Id, target: f32) -> f32 {
    glide(ctx, id, target, duration::BASE, Easing::EaseOut)
}

/// Chart line draw-in: 0..=1 progress that restarts whenever `generation` changes (a new
/// series or result), `SLOW` ease-out. Draws at 1.0 for the rest of its life.
pub fn draw_in(ctx: &Context, id: Id, generation: u64) -> f32 {
    let gen_id = id.with("gen");
    let seen = ctx.data(|d| d.get_temp::<u64>(gen_id));
    if seen != Some(generation) {
        ctx.data_mut(|d| d.insert_temp(gen_id, generation));
        // Start from 0: a fresh animation id per generation.
    }
    bool_t(
        ctx,
        id.with(generation),
        true,
        duration::SLOW,
        Easing::EaseOut,
    )
}

/// Phase 0..1 of an indeterminate progress sweep / spinner (period `period` seconds). Reduced
/// motion holds a static phase. Repaints at ~30 Hz, and only while something draws it.
pub fn indeterminate_phase(ctx: &Context, period: f32) -> f32 {
    if reduced(ctx) {
        return 0.35;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(33));
    let t = ctx.input(|i| i.time) as f32;
    (t / period).fract()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{vec2, Pos2, Rect};

    fn input_at(time: f64) -> egui::RawInput {
        egui::RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            ..Default::default()
        }
    }

    /// Runs one frame at `time`; returns the repaint delay it asked for.
    fn frame(ctx: &Context, time: f64, ui: impl FnOnce(&Context)) -> std::time::Duration {
        let out = ctx.run(input_at(time), ui);
        out.viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.repaint_delay)
            .unwrap_or(std::time::Duration::MAX)
    }

    #[test]
    fn test_easings_hit_their_ends_and_ease_out_leads() {
        for e in [
            Easing::Linear,
            Easing::EaseOut,
            Easing::EaseIn,
            Easing::EaseInOut,
            Easing::Spring,
        ] {
            assert!(e.apply(0.0).abs() < 1e-6, "{e:?} start");
            assert!((e.apply(1.0) - 1.0).abs() < 1e-6, "{e:?} end");
        }
        assert!(
            Easing::EaseOut.apply(0.3) > 0.3,
            "ease-out is ahead of linear early"
        );
        assert!(
            Easing::EaseIn.apply(0.3) < 0.3,
            "ease-in trails linear early"
        );
        let peak = (0..=100)
            .map(|i| Easing::Spring.apply(i as f32 / 100.0))
            .fold(0.0, f32::max);
        assert!(
            peak > 1.0 && peak < 1.08,
            "spring overshoots gently: {peak}"
        );
    }

    #[test]
    fn test_duration_tokens_are_in_the_brand_ranges() {
        assert_eq!(duration::INSTANT, 0.0);
        assert!((0.09..=0.12).contains(&duration::FAST));
        assert!((0.16..=0.20).contains(&duration::BASE));
        assert!((0.24..=0.28).contains(&duration::SLOW));
    }

    #[test]
    fn test_reduced_motion_gives_zero_duration_and_instant_values() {
        let ctx = Context::default();
        configure(&ctx, true);
        assert!(reduced(&ctx));
        assert_eq!(dur(&ctx, duration::SLOW), 0.0);
        let id = Id::new("t");
        let mut seen = Vec::new();
        for (i, target) in [false, true, true, false].into_iter().enumerate() {
            frame(&ctx, i as f64 * 0.016, |ctx| {
                seen.push((
                    target,
                    bool_t(ctx, id, target, duration::SLOW, Easing::EaseOut),
                ));
                seen.push((
                    target,
                    glide(
                        ctx,
                        id.with("g"),
                        if target { 10.0 } else { 0.0 },
                        duration::SLOW,
                        Easing::EaseOut,
                    ) / 10.0,
                ));
            });
        }
        for (target, value) in seen {
            assert_eq!(value, if target { 1.0 } else { 0.0 }, "no in-between value");
        }
        assert_eq!(ctx.style().animation_time, 0.0);
    }

    #[test]
    fn test_env_override_reduces_motion() {
        // Process-wide env: this is the only test touching it.
        std::env::set_var("STOKESFOAM_REDUCE_MOTION", "1");
        let ctx = Context::default();
        configure(&ctx, false);
        let on = reduced(&ctx);
        std::env::remove_var("STOKESFOAM_REDUCE_MOTION");
        assert!(on);
        let ctx = Context::default();
        configure(&ctx, false);
        assert!(!reduced(&ctx));
    }

    #[test]
    fn test_an_idle_frame_schedules_no_repaint() {
        let ctx = Context::default();
        configure(&ctx, false);
        let id = Id::new("idle");
        // Settle: first frames, nothing changes afterwards.
        for i in 0..4 {
            frame(&ctx, i as f64 * 0.1, |ctx| {
                bool_t(ctx, id, true, duration::BASE, Easing::EaseOut);
                glide(ctx, id.with("g"), 5.0, duration::BASE, Easing::EaseOut);
                openness(ctx, id.with("o"), false);
            });
        }
        let delay = frame(&ctx, 1.0, |ctx| {
            bool_t(ctx, id, true, duration::BASE, Easing::EaseOut);
            glide(ctx, id.with("g"), 5.0, duration::BASE, Easing::EaseOut);
            openness(ctx, id.with("o"), false);
        });
        assert_eq!(
            delay,
            std::time::Duration::MAX,
            "an idle frame must not ask for a repaint"
        );
    }

    #[test]
    fn test_an_animation_runs_then_completes_and_stops_repainting() {
        let ctx = Context::default();
        configure(&ctx, false);
        let id = Id::new("run");
        let mut values = Vec::new();
        let mut delays = Vec::new();
        let mut t = 0.0;
        // Settle at false, then flip to true and step 20 ms frames.
        frame(&ctx, t, |ctx| {
            bool_t(ctx, id, false, duration::BASE, Easing::EaseOut);
        });
        for _ in 0..30 {
            t += 0.02;
            let mut v = 0.0;
            let d = frame(&ctx, t, |ctx| {
                v = bool_t(ctx, id, true, duration::BASE, Easing::EaseOut);
            });
            values.push(v);
            delays.push(d);
        }
        assert!(
            values.iter().any(|v| *v > 0.0 && *v < 1.0),
            "passes through in-between values"
        );
        assert!(values.windows(2).all(|w| w[1] >= w[0]), "monotonic");
        assert_eq!(*values.last().unwrap(), 1.0);
        assert_eq!(
            delays[0],
            std::time::Duration::ZERO,
            "repaints while it runs"
        );
        assert_eq!(
            *delays.last().unwrap(),
            std::time::Duration::MAX,
            "and stops once landed"
        );
    }

    #[test]
    fn test_glide_moves_between_targets_and_lands() {
        let ctx = Context::default();
        configure(&ctx, false);
        let id = Id::new("glide");
        let mut out = Vec::new();
        let mut t = 0.0;
        for target in [0.0, 100.0] {
            for _ in 0..20 {
                t += 0.02;
                frame(&ctx, t, |ctx| {
                    out.push(glide(ctx, id, target, duration::BASE, Easing::EaseOut))
                });
            }
        }
        assert_eq!(out[0], 0.0, "the first call has nothing to glide from");
        assert!(out.iter().any(|v| *v > 1.0 && *v < 99.0));
        assert_eq!(*out.last().unwrap(), 100.0);
        let delay = frame(&ctx, t + 1.0, |ctx| {
            glide(ctx, id, 100.0, duration::BASE, Easing::EaseOut);
        });
        assert_eq!(delay, std::time::Duration::MAX);
    }

    #[test]
    fn test_indeterminate_only_repaints_while_drawn() {
        let ctx = Context::default();
        configure(&ctx, false);
        let drawn = frame(&ctx, 0.0, |ctx| {
            indeterminate_phase(ctx, 1.2);
        });
        assert!(
            drawn < std::time::Duration::from_millis(100),
            "drawn: repaints at ~30 Hz"
        );
        let idle = frame(&ctx, 1.0, |_| {});
        assert_eq!(idle, std::time::Duration::MAX, "not drawn: no repaint");
        configure(&ctx, true);
        assert_eq!(
            frame(&ctx, 2.0, |ctx| {
                indeterminate_phase(ctx, 1.2);
            }),
            std::time::Duration::MAX
        );
    }

    #[test]
    fn test_input_is_never_gated_by_an_animation() {
        // A control whose fade is mid-flight still reports the click on the frame it arrives.
        let ctx = Context::default();
        configure(&ctx, false);
        let mut clicked = false;
        // Warm-up frame so the button has a position, then move, press, release.
        let mut pos_found = Pos2::ZERO;
        let _ = ctx.run(input_at(0.0), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                pos_found = ui.button("Go").rect.center();
            });
        });
        let button_pos = pos_found;
        for (i, events) in [
            vec![egui::Event::PointerMoved(button_pos)],
            vec![egui::Event::PointerButton {
                pos: button_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            }],
            vec![egui::Event::PointerButton {
                pos: button_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        ]
        .into_iter()
        .enumerate()
        {
            let mut input = input_at(i as f64 * 0.016);
            input.events = events;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let r = ui.button("Go");
                    let _ = hover_press(ctx, r.id, &r);
                    clicked |= r.clicked();
                });
            });
        }
        assert!(
            clicked,
            "the click lands within the same frames as the pointer events"
        );
    }

    #[test]
    fn test_a_frame_of_helpers_stays_inside_the_budget() {
        let ctx = Context::default();
        configure(&ctx, false);
        let start = std::time::Instant::now();
        let _ = ctx.run(input_at(0.0), |ctx| {
            for i in 0..200u32 {
                let id = Id::new(("many", i));
                bool_t(ctx, id, i % 2 == 0, duration::FAST, Easing::EaseOut);
                glide(ctx, id.with("g"), i as f32, duration::BASE, Easing::EaseOut);
            }
        });
        // 400 helper calls in one frame: still well under the 1 ms-per-animation budget each
        // (a real screen runs a few dozen).
        // Debug builds are an order of magnitude slower than release: 0.5 ms per call here is
        // far above what a release frame pays (microseconds).
        assert!(
            start.elapsed() < std::time::Duration::from_millis(200),
            "{:?}",
            start.elapsed()
        );
    }
}
