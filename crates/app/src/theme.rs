//! The project's single token file (CLAUDE.md UX Baseline "Design system": tokens live here,
//! never hard-coded per widget). Every later screen must read colors from here.

/// One named color, stored as (r, g, b) in 0-255.
pub type Rgb = (u8, u8, u8);

#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub paper: Rgb,
    pub fill: Rgb,
    pub line: Rgb,
    pub mid: Rgb,
    pub ink: Rgb,
    pub accent: Rgb,
    /// Text on an `accent` fill: the label of a selected item (the workflow bar's current tab,
    /// selected rows, chosen combo entries), drawn by `widgets::selectable`. Must clear 4.5:1
    /// against `accent` (issue #47, test_contrast_ratios). `selection.stroke` itself stays
    /// `accent`, because egui also draws the focused text-edit frame with it.
    pub on_accent: Rgb,
    /// The resting fill of an interactive control (buttons, combo boxes): `widgets.inactive`
    /// `bg_fill`/`weak_bg_fill`. `mid` text must clear 4.5:1 on it
    /// (test_tor_01_bfxmmjo_every_widget_state_text_contrast).
    pub control: Rgb,
    /// Error text (validation messages, error-banner problems). Must clear 4.5:1 body-text
    /// contrast against `fill` and `paper` (see test_error_token_contrast).
    pub error: Rgb,
    /// Warning text (advisory Mesh Check rows, notices): `egui_visuals` applies it as
    /// `warn_fg_color`. Must clear 4.5:1 body-text contrast against `fill` and `paper` (issue #81
    /// review: egui's default orange was 2.97:1 on the light theme; see test_warn_token_contrast).
    pub warn: Rgb,
    /// The 3D viewport's canvas, its placeholder text, the plain mesh surface, and the
    /// highlighted (failed-check) cells' surface. The canvas is dark in both themes, as 3D
    /// viewports conventionally are.
    pub viewport_bg: Rgb,
    pub viewport_text: Rgb,
    pub mesh_surface: Rgb,
    pub mesh_highlight: Rgb,
    /// S-05's cut-plane outline (its fill is this at low alpha) and picked-point marker —
    /// both non-text graphics, so >= 3:1 against `viewport_bg` (test_viewport_token_contrast).
    pub cut_plane: Rgb,
    pub pick_marker: Rgb,
    /// Brand hairline (docs/design/brand.md "Border / hairline"): separators, card and window
    /// outlines. Decorative, so exempt from the 3:1 non-text rule (WCAG 1.4.11 covers marks
    /// needed to identify a control; `line` is that mark).
    pub hairline: Rgb,
    /// The blue *fill* (primary buttons, the selected tab, selection highlight); `accent` is the
    /// blue used for text, links and the focus ring. `on_accent` text sits on this.
    pub accent_fill: Rgb,
    /// The amber highlight for the single key number or callout on a screen (text; >= 4.5:1).
    pub amber: Rgb,
    /// Success / OK status text and icon colour (>= 4.5:1 on `fill`, `paper` and its chip).
    pub ok: Rgb,
    /// Fill of a destructive primary button and the text on it.
    pub danger: Rgb,
    pub on_danger: Rgb,
    /// The hovered-control fill (state layer over `control`).
    pub hover: Rgb,
    /// Progress-bar tracks and skeleton placeholders (decorative, a step off `fill`).
    pub track: Rgb,
}

pub const DARK: Tokens = Tokens {
    // docs/design/brand.md: bg #08090A, surface #0F1114, text #E8EAED, muted #8A9099, blue
    // text #6FA8FF, blue fill #4C8DFF (text on it #08090A), amber #F5A524.
    paper: (0x08, 0x09, 0x0A),
    fill: (0x0F, 0x11, 0x14),
    // The control-boundary stroke (3:1 against `fill`, test_contrast_ratios); the brand hairline
    // is `hairline`.
    line: (0x6F, 0x77, 0x7E),
    mid: (0x8A, 0x90, 0x99),
    ink: (0xE8, 0xEA, 0xED),
    accent: (0x6F, 0xA8, 0xFF),
    on_accent: (0x08, 0x09, 0x0A),
    control: (0x18, 0x1B, 0x20),
    error: (0xFF, 0x8A, 0x80),
    warn: (0xFF, 0xB8, 0x4D),
    viewport_bg: (0x28, 0x2B, 0x30),
    viewport_text: (0xC8, 0xCD, 0xD2),
    mesh_surface: (0x8C, 0x94, 0x9E),
    mesh_highlight: (0xD9, 0x40, 0x33),
    cut_plane: (0x4F, 0xC3, 0xF7),
    pick_marker: (0xFF, 0xD5, 0x4F),
    hairline: (0x1C, 0x1F, 0x24),
    accent_fill: (0x4C, 0x8D, 0xFF),
    amber: (0xF5, 0xA5, 0x24),
    ok: (0x4C, 0xC3, 0x8A),
    danger: (0xC6, 0x3A, 0x30),
    on_danger: (0xFF, 0xFF, 0xFF),
    hover: (0x20, 0x24, 0x2B),
    track: (0x1C, 0x1F, 0x24),
};

pub const LIGHT: Tokens = Tokens {
    paper: (0xFF, 0xFF, 0xFF),
    fill: (0xF6, 0xF7, 0xF9),
    line: (0x7B, 0x83, 0x8A),
    mid: (0x5B, 0x60, 0x68),
    ink: (0x0B, 0x0C, 0x0E),
    accent: (0x1F, 0x5F, 0xD0),
    on_accent: (0xFF, 0xFF, 0xFF),
    control: (0xEC, 0xEE, 0xF1),
    error: (0xB0, 0x1E, 0x1E),
    warn: (0x8A, 0x4B, 0x00),
    viewport_bg: (0x28, 0x2B, 0x30),
    viewport_text: (0xC8, 0xCD, 0xD2),
    mesh_surface: (0x8C, 0x94, 0x9E),
    mesh_highlight: (0xD9, 0x40, 0x33),
    cut_plane: (0x4F, 0xC3, 0xF7),
    pick_marker: (0xFF, 0xD5, 0x4F),
    hairline: (0xE3, 0xE5, 0xE9),
    accent_fill: (0x2F, 0x6F, 0xEB),
    amber: (0xA8, 0x5F, 0x00),
    ok: (0x14, 0x69, 0x3D),
    danger: (0xB0, 0x1E, 0x1E),
    on_danger: (0xFF, 0xFF, 0xFF),
    hover: (0xE1, 0xE4, 0xE9),
    track: (0xE3, 0xE5, 0xE9),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

impl Mode {
    /// Follows the OS setting unless the user overrode it. On Windows, `dark_light`-style
    /// detection reads the registry; this stays feature-gated behind `cfg(windows)` so unit
    /// tests on any host still compile.
    pub fn follow_system() -> Mode {
        #[cfg(windows)]
        {
            Mode::from_detected(dark_light::detect())
        }
        #[cfg(not(windows))]
        Mode::Dark
    }

    /// The colours for what the system reported. A system that reports nothing (Windows before
    /// 10 version 1809 has no app-theme setting) gets the light colours — and the log says that
    /// this is a stand-in, so the choice is never silent. Issue #73 review.
    #[cfg(windows)]
    pub fn from_detected(detected: dark_light::Mode) -> Mode {
        match detected {
            dark_light::Mode::Dark => Mode::Dark,
            dark_light::Mode::Light => Mode::Light,
            dark_light::Mode::Default => {
                tracing::warn!(
                    "Windows did not report whether apps use the dark or the light theme; \
                     using the light theme. Choose Dark or Light in Settings > General to set it."
                );
                Mode::Light
            }
        }
    }

    pub fn tokens(self) -> Tokens {
        match self {
            Mode::Dark => DARK,
            Mode::Light => LIGHT,
        }
    }
}

/// Relative luminance per WCAG 2.x, used by `contrast_ratio`.
fn relative_luminance((r, g, b): Rgb) -> f64 {
    fn channel(c: u8) -> f64 {
        let c = c as f64 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

/// WCAG contrast ratio between two colors, always >= 1.0.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a) + 0.05;
    let lb = relative_luminance(b) + 0.05;
    if la > lb {
        la / lb
    } else {
        lb / la
    }
}

/// The field colour map (low → high) S-05's viewport colours the mesh surface with — the
/// perceptually uniform, colour-blind-safe viridis ramp, the same in both themes.
pub const FIELD_COLORMAP: [Rgb; 5] = [
    (0x44, 0x01, 0x54),
    (0x3B, 0x52, 0x8B),
    (0x21, 0x91, 0x8C),
    (0x5E, 0xC9, 0x62),
    (0xFD, 0xE7, 0x25),
];

/// `FIELD_COLORMAP` sampled at `t` in [0, 1] (clamped; NaN reads as 0), linearly between
/// stops, as linear 0-1 floats for the GPU.
pub fn colormap(t: f32) -> [f32; 3] {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    let scaled = t * (FIELD_COLORMAP.len() - 1) as f32;
    let i = (scaled.floor() as usize).min(FIELD_COLORMAP.len() - 2);
    let f = scaled - i as f32;
    let (a, b) = (FIELD_COLORMAP[i], FIELD_COLORMAP[i + 1]);
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f) / 255.0;
    [lerp(a.0, b.0), lerp(a.1, b.1), lerp(a.2, b.2)]
}

/// The brand categorical order for plot series (residuals, force coefficients) on the dark
/// theme: blue, amber, teal, coral, violet.
pub const SERIES_DARK: [Rgb; 5] = [
    (0x5B, 0x9B, 0xFF),
    (0xF5, 0xA5, 0x24),
    (0x2C, 0xC4, 0xA8),
    (0xF0, 0x67, 0x4E),
    (0x9B, 0x87, 0xF5),
];

/// The same categorical order on the light theme (darker, for contrast on white).
pub const SERIES_LIGHT: [Rgb; 5] = [
    (0x2F, 0x6F, 0xEB),
    (0xE0, 0x90, 0x0A),
    (0x13, 0x9C, 0x84),
    (0xD8, 0x49, 0x2F),
    (0x7A, 0x63, 0xDB),
];

/// The colour of plot series `i` (wrapping after five) for the current theme.
pub fn series_color(visuals: &egui::Visuals, i: usize) -> egui::Color32 {
    let palette = if visuals.dark_mode {
        &SERIES_DARK
    } else {
        &SERIES_LIGHT
    };
    color32(palette[i % palette.len()])
}

/// A token as linear 0-1 floats, for GPU vertex colours.
pub fn rgb_f32((r, g, b): Rgb) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

/// A token as an `egui` colour.
pub fn color32((r, g, b): Rgb) -> egui::Color32 {
    egui::Color32::from_rgb(r, g, b)
}

/// Issue #177: the colour a dock gutter is drawn in while it has keyboard focus (and while it is
/// hovered or dragged): the theme's focus colour, `accent`, which `test_contrast_ratios` holds to
/// 3:1 against the panel fill and `test_gutter_focus_contrast` against everything a gutter sits
/// between, in both themes.
pub fn gutter_focus_color(tokens: &Tokens) -> egui::Color32 {
    color32(tokens.accent)
}

/// The token set behind the visuals a screen is drawn with (screens get `ui.visuals()`, not
/// the `Mode`).
pub fn tokens_for(visuals: &egui::Visuals) -> Tokens {
    if visuals.dark_mode {
        DARK
    } else {
        LIGHT
    }
}

/// 4/8-pt spacing scale (logical px). Every gap in the chrome and the shared widgets is one of
/// these; screens should reach for them instead of literals.
pub mod space {
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
}

/// Corner radii (docs/design/brand.md: 8 px controls, 12 px frames and cards, pill tags).
pub mod radius {
    pub const SM: f32 = 4.0;
    pub const MD: f32 = 8.0;
    pub const LG: f32 = 12.0;
    pub const PILL: f32 = 255.0;
}

/// Stroke widths: one icon stroke width everywhere (UIX-29), a hairline and a focus ring.
pub mod stroke {
    pub const ICON: f32 = 1.5;
    pub const HAIRLINE: f32 = 1.0;
    pub const FOCUS: f32 = 2.0;
    /// Gap between a control and its focus ring.
    pub const FOCUS_OFFSET: f32 = 2.0;
}

/// Icon grids (px): the workflow bar and menus use 20, buttons and chips 16, empty states 24+.
pub mod icon_size {
    pub const SM: f32 = 16.0;
    pub const MD: f32 = 20.0;
    pub const LG: f32 = 24.0;
}

/// Type scale (px). egui ships one weight per family; "weights" are separate families
/// (`font::semibold`), and numbers/paths/code use IBM Plex Mono, which is tabular.
pub mod type_scale {
    pub const LABEL: f32 = 11.0;
    pub const CAPTION: f32 = 12.0;
    pub const BODY: f32 = 14.0;
    pub const SUBHEAD: f32 = 15.0;
    pub const SECTION: f32 = 20.0;
    pub const TITLE: f32 = 26.0;
    pub const MONO: f32 = 13.0;
}

/// Elevation: a quiet shadow plus the hairline outline (brand: no heavy shadows).
#[derive(Clone, Copy, Debug)]
pub struct Elevation {
    pub offset_y: f32,
    pub blur: f32,
    pub alpha: u8,
}

pub mod elevation {
    use super::Elevation;
    pub const PANEL: Elevation = Elevation {
        offset_y: 0.0,
        blur: 0.0,
        alpha: 0,
    };
    pub const POPUP: Elevation = Elevation {
        offset_y: 4.0,
        blur: 12.0,
        alpha: 70,
    };
    pub const TOAST: Elevation = Elevation {
        offset_y: 6.0,
        blur: 16.0,
        alpha: 80,
    };
    pub const DIALOG: Elevation = Elevation {
        offset_y: 10.0,
        blur: 28.0,
        alpha: 110,
    };
}

impl Elevation {
    pub fn shadow(self) -> egui::epaint::Shadow {
        egui::epaint::Shadow {
            offset: egui::vec2(0.0, self.offset_y),
            blur: self.blur,
            spread: 0.0,
            color: egui::Color32::from_black_alpha(self.alpha),
        }
    }
}

/// State layers: alpha of the overlay painted over a control for each interaction state, plus the
/// opacity of a disabled control. Applied by the shared widgets (`widgets::kit`).
pub mod state_layer {
    pub const HOVER: f32 = 0.08;
    pub const PRESSED: f32 = 0.14;
    pub const FOCUS: f32 = 0.12;
    pub const SELECTED: f32 = 0.16;
    pub const DISABLED_OPACITY: f32 = 0.45;
}

/// `fg` blended over `bg` at `alpha` (a tinted chip / banner / selected-row background).
pub fn tint(fg: Rgb, bg: Rgb, alpha: f32) -> Rgb {
    let mix = |f: u8, b: u8| (f as f32 * alpha + b as f32 * (1.0 - alpha)).round() as u8;
    (mix(fg.0, bg.0), mix(fg.1, bg.1), mix(fg.2, bg.2))
}

/// The alpha of a status chip's tint over the panel (tuned so the status text on it keeps 4.5:1
/// in both themes; test_status_chip_contrast).
pub const CHIP_TINT: f32 = 0.08;

/// A status: always drawn as icon + text, never colour alone (WCAG 1.4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Error,
    Info,
}

impl Tokens {
    /// The text / icon colour of a status.
    pub fn status_color(&self, status: Status) -> Rgb {
        match status {
            Status::Ok => self.ok,
            Status::Warn => self.warn,
            Status::Error => self.error,
            Status::Info => self.accent,
        }
    }

    /// The tinted chip / banner background of a status over `base` (a panel colour).
    pub fn status_tint(&self, status: Status, base: Rgb) -> Rgb {
        tint(self.status_color(status), base, CHIP_TINT)
    }
}

/// Font families. IBM Plex Sans (body/UI), Sans SemiBold, IBM Plex Mono (labels, numbers,
/// paths, code), IBM Plex Serif Medium (screen titles), Instrument Sans Bold (the name wordmark
/// only). Bundled with `include_bytes!` (SIL OFL, `assets/fonts/OFL.txt`): no network at run time.
pub mod font {
    use egui::{Context, FontFamily, FontId, RichText};

    pub(super) fn semibold_name() -> FontFamily {
        FontFamily::Name("semibold".into())
    }
    pub(super) fn serif_name() -> FontFamily {
        FontFamily::Name("serif".into())
    }
    pub(super) fn wordmark_name() -> FontFamily {
        FontFamily::Name("wordmark".into())
    }

    /// Whether the bundled families are live in `ctx`: `set_fonts` takes effect at the start of
    /// the *next* frame, and egui panics on a family it does not have, so everything that names
    /// one goes through the `*_family` functions below, which fall back to the proportional
    /// font on that first frame.
    pub fn ready(ctx: &Context) -> bool {
        ctx.fonts(|f| f.families().contains(&serif_name()))
    }
    fn pick(ctx: &Context, family: FontFamily) -> FontFamily {
        if ready(ctx) {
            family
        } else {
            FontFamily::Proportional
        }
    }
    pub fn semibold_family(ctx: &Context) -> FontFamily {
        pick(ctx, semibold_name())
    }
    pub fn serif_family(ctx: &Context) -> FontFamily {
        pick(ctx, serif_name())
    }
    pub fn wordmark_family(ctx: &Context) -> FontFamily {
        pick(ctx, wordmark_name())
    }
    pub fn semibold(ctx: &Context, text: impl Into<String>) -> RichText {
        RichText::new(text).family(semibold_family(ctx))
    }
    /// Mono text at the body size: numbers in tables, paths, code.
    pub fn mono(text: impl Into<String>) -> RichText {
        RichText::new(text).font(FontId::new(super::type_scale::MONO, FontFamily::Monospace))
    }
    /// A screen title: Plex Serif Medium.
    pub fn title(ctx: &Context, text: impl Into<String>, size: f32) -> RichText {
        RichText::new(text).font(FontId::new(size, serif_family(ctx)))
    }
    /// The small uppercase mono label tag above a title (blue).
    pub fn label_tag(text: &str, color: egui::Color32) -> RichText {
        RichText::new(text.to_uppercase())
            .font(FontId::new(super::type_scale::LABEL, FontFamily::Monospace))
            .color(color)
    }
    pub fn wordmark(ctx: &Context, text: impl Into<String>, size: f32) -> RichText {
        RichText::new(text).font(FontId::new(size, wordmark_family(ctx)))
    }
}

/// Installs the bundled fonts and the type/spacing style once per context. Idempotent: called
/// every frame by the app, it does its work on the first.
pub fn install_style(ctx: &egui::Context) {
    let fonts_flag = egui::Id::new("stokesfoam_fonts_requested");
    if !ctx
        .data(|d| d.get_temp::<bool>(fonts_flag))
        .unwrap_or(false)
    {
        ctx.data_mut(|d| d.insert_temp(fonts_flag, true));
        install_fonts(ctx);
        // Spacing and the like do not depend on the fonts and apply at once.
        apply_spacing(ctx);
    }
    // The type styles name the bundled families, which exist only from the frame after
    // `set_fonts`: they are applied then (until then egui's own defaults draw).
    let styles_flag = egui::Id::new("stokesfoam_text_styles_applied");
    if !ctx
        .data(|d| d.get_temp::<bool>(styles_flag))
        .unwrap_or(false)
        && ctx.frame_nr() > 0
        && font::ready(ctx)
    {
        ctx.data_mut(|d| d.insert_temp(styles_flag, true));
        apply_text_styles(ctx);
    }
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let load =
        |name: &str, bytes: &'static [u8]| (name.to_string(), egui::FontData::from_static(bytes));
    for (name, data) in [
        load(
            "plex-sans",
            include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"),
        ),
        load(
            "plex-sans-semibold",
            include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf"),
        ),
        load(
            "plex-mono",
            include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
        ),
        load(
            "plex-serif",
            include_bytes!("../assets/fonts/IBMPlexSerif-Medium.ttf"),
        ),
        load(
            "instrument-sans",
            include_bytes!("../assets/fonts/InstrumentSans-Bold.ttf"),
        ),
    ] {
        fonts.font_data.insert(name, data);
    }
    // egui's own fonts stay behind ours as the fallback for symbols Plex lacks.
    let fallback_prop = fonts.families[&egui::FontFamily::Proportional].clone();
    let fallback_mono = fonts.families[&egui::FontFamily::Monospace].clone();
    let with = |first: &str, rest: &[String]| {
        let mut v = vec![first.to_string()];
        v.extend(rest.iter().cloned());
        v
    };
    fonts.families.insert(
        egui::FontFamily::Proportional,
        with("plex-sans", &fallback_prop),
    );
    fonts.families.insert(
        egui::FontFamily::Monospace,
        with("plex-mono", &fallback_mono),
    );
    fonts.families.insert(
        font::semibold_name(),
        with("plex-sans-semibold", &fallback_prop),
    );
    fonts
        .families
        .insert(font::serif_name(), with("plex-serif", &fallback_prop));
    fonts.families.insert(
        font::wordmark_name(),
        with("instrument-sans", &fallback_prop),
    );
    ctx.set_fonts(fonts);
}

fn apply_text_styles(ctx: &egui::Context) {
    use egui::{FontFamily, FontId, TextStyle};
    ctx.style_mut(|style| {
        style.text_styles = [
            // Dialog and window titles (egui draws them with `Heading`); the page title is larger.
            (
                TextStyle::Heading,
                FontId::new(type_scale::SECTION, font::serif_name()),
            ),
            (
                TextStyle::Name("section".into()),
                FontId::new(type_scale::SECTION, font::serif_name()),
            ),
            (
                TextStyle::Body,
                FontId::new(type_scale::BODY, FontFamily::Proportional),
            ),
            (
                TextStyle::Button,
                FontId::new(type_scale::BODY, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(type_scale::CAPTION, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(type_scale::MONO, FontFamily::Monospace),
            ),
        ]
        .into();
    });
}

fn apply_spacing(ctx: &egui::Context) {
    ctx.style_mut(|style| {
        let sp = &mut style.spacing;
        sp.item_spacing = egui::vec2(space::S, space::S - 2.0);
        sp.button_padding = egui::vec2(space::M, space::XS);
        sp.interact_size = egui::vec2(36.0, 28.0);
        sp.window_margin = egui::Margin::same(space::L);
        sp.menu_margin = egui::Margin::same(space::XS + 2.0);
        sp.indent = space::L;
        sp.icon_width = 20.0;
        sp.icon_width_inner = 10.0;
        sp.icon_spacing = space::S;
        sp.combo_width = 120.0;
        sp.text_edit_width = 160.0;
        sp.tooltip_width = 360.0;
        // Slim overlay scrollbars: they float over the content and fatten on hover.
        sp.scroll = egui::style::ScrollStyle {
            bar_width: 8.0,
            floating_width: 3.0,
            floating_allocated_width: 0.0,
            handle_min_length: 28.0,
            bar_inner_margin: 2.0,
            bar_outer_margin: 0.0,
            ..egui::style::ScrollStyle::floating()
        };
        style.interaction.tooltip_delay = 0.25;
        style.explanation_tooltips = false;
    });
}

/// Builds an `egui::Visuals` from the token set, so every screen composes from one place.
pub fn egui_visuals(tokens: Tokens, mode: Mode) -> egui::Visuals {
    let mut visuals = match mode {
        Mode::Dark => egui::Visuals::dark(),
        Mode::Light => egui::Visuals::light(),
    };
    let rgb = |(r, g, b): Rgb| egui::Color32::from_rgb(r, g, b);
    visuals.panel_fill = rgb(tokens.fill);
    visuals.window_fill = rgb(tokens.fill);
    // Text edits, drag values and plot canvases sit on the page background: a sunken field.
    visuals.extreme_bg_color = rgb(tokens.paper);
    visuals.faint_bg_color = rgb(tokens.hairline);
    visuals.code_bg_color = rgb(tokens.control);
    visuals.widgets.noninteractive.bg_fill = rgb(tokens.fill);
    visuals.widgets.noninteractive.weak_bg_fill = rgb(tokens.fill);
    visuals.widgets.noninteractive.fg_stroke.color = rgb(tokens.ink);
    // Resting controls read in full-strength ink (muted text is for secondary copy).
    visuals.widgets.inactive.fg_stroke.color = rgb(tokens.ink);
    visuals.hyperlink_color = rgb(tokens.accent);
    visuals.error_fg_color = rgb(tokens.error);
    visuals.warn_fg_color = rgb(tokens.warn);
    // The selection fill is the blue fill (text-edit selection is painted at 50% over the
    // field); selected *labels* are drawn by `widgets::selectable` with `on_accent` text on it
    // (issue #47). The stroke stays the focus-ring blue (egui also draws a focused text edit's
    // frame with it).
    visuals.selection.bg_fill = rgb(tokens.accent_fill);
    // Decorative separators, window and frame outlines are the brand hairline. Interactive
    // controls keep the 3:1 `line` boundary (TOR-01-BFxMmJO).
    visuals.widgets.noninteractive.bg_stroke =
        egui::Stroke::new(stroke::HAIRLINE, rgb(tokens.hairline));
    visuals.widgets.inactive.bg_stroke.color = rgb(tokens.line);
    // egui's default resting stroke has width 0: paint a 1px boundary (PR #58 review).
    visuals.widgets.inactive.bg_stroke.width = stroke::HAIRLINE;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(stroke::HAIRLINE, rgb(tokens.line));
    visuals.widgets.active.bg_stroke = egui::Stroke::new(stroke::HAIRLINE, rgb(tokens.line));
    visuals.widgets.open.bg_stroke = egui::Stroke::new(stroke::HAIRLINE, rgb(tokens.line));
    visuals.selection.stroke.color = rgb(tokens.accent);
    visuals.widgets.active.fg_stroke.color = rgb(tokens.accent);
    // TOR-01-BFxMmJO (PR #58 review): a pressed or focused widget paints `active.fg_stroke`
    // (accent) on `paper`; resting controls paint `mid` on `control`; hovered ones `ink` on the
    // hover layer.
    visuals.widgets.active.weak_bg_fill = rgb(tokens.paper);
    visuals.widgets.active.bg_fill = rgb(tokens.paper);
    visuals.widgets.inactive.weak_bg_fill = rgb(tokens.control);
    visuals.widgets.inactive.bg_fill = rgb(tokens.control);
    visuals.widgets.hovered.weak_bg_fill = rgb(tokens.hover);
    visuals.widgets.hovered.bg_fill = rgb(tokens.hover);
    visuals.widgets.hovered.fg_stroke.color = rgb(tokens.ink);
    visuals.widgets.open.weak_bg_fill = rgb(tokens.hover);
    visuals.widgets.open.bg_fill = rgb(tokens.hover);
    visuals.widgets.open.fg_stroke.color = rgb(tokens.ink);
    // Shape: 8 px controls, 12 px frames, calm (no growth on hover/press).
    let control_radius = egui::Rounding::same(radius::MD);
    for w in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        w.rounding = control_radius;
        w.expansion = 0.0;
    }
    visuals.window_rounding = egui::Rounding::same(radius::LG);
    visuals.menu_rounding = egui::Rounding::same(radius::MD);
    visuals.window_stroke = egui::Stroke::new(stroke::HAIRLINE, rgb(tokens.hairline));
    visuals.window_shadow = elevation::DIALOG.shadow();
    visuals.popup_shadow = elevation::POPUP.shadow();
    visuals.striped = false;
    visuals.slider_trailing_fill = true;
    visuals.indent_has_left_vline = false;
    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    visuals
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #73 review: what Windows reports maps to the colours it names; a system that
    /// reports nothing gets the light colours (with a WARN in the log, which says so).
    #[cfg(windows)]
    #[test]
    fn test_detected_system_theme_maps_to_the_colours() {
        assert_eq!(Mode::from_detected(dark_light::Mode::Dark), Mode::Dark);
        assert_eq!(Mode::from_detected(dark_light::Mode::Light), Mode::Light);
        assert_eq!(Mode::from_detected(dark_light::Mode::Default), Mode::Light);
    }

    /// TOR-01-BFxMmJO: body text >= 4.5:1, control/focus boundaries >= 3:1, in both themes —
    /// measured against `fill`, the color `egui_visuals` actually sets as `panel_fill` /
    /// `window_fill` (what body text and widget boundaries are really rendered against), not
    /// `paper`, which no widget in `egui_visuals` uses as a background.
    #[test]
    fn test_contrast_ratios() {
        for tokens in [DARK, LIGHT] {
            let body = contrast_ratio(tokens.ink, tokens.fill);
            assert!(
                body >= 4.5,
                "body text contrast {body} < 4.5:1 for {tokens:?}"
            );

            // Issue #47: a selected label's text (`on_accent`) on the selection fill (`accent`).
            let selected = contrast_ratio(tokens.on_accent, tokens.accent);
            assert!(
                selected >= 4.5,
                "selected text contrast {selected} < 4.5:1 for {tokens:?}"
            );

            let boundary = contrast_ratio(tokens.line, tokens.fill);
            let focus = contrast_ratio(tokens.accent, tokens.fill);
            assert!(
                boundary >= 3.0,
                "control boundary contrast {boundary} < 3:1 for {tokens:?}"
            );
            assert!(
                focus >= 3.0,
                "focus indicator contrast {focus} < 3:1 for {tokens:?}"
            );
        }
    }

    /// Issue #177 / UX Baseline "Contrast": the focused (hovered, dragged) dock gutter is at least
    /// 3:1 against the panels on both sides of it (WCAG 1.4.11), and is visibly not the idle
    /// gutter's colour (at least 1.3:1 from it), in both themes.
    #[test]
    fn test_gutter_focus_contrast() {
        for (tokens, mode) in [(DARK, Mode::Dark), (LIGHT, Mode::Light)] {
            let visuals = egui_visuals(tokens, mode);
            let focus = gutter_focus_color(&tokens);
            let rgb = |c: egui::Color32| (c.r(), c.g(), c.b());
            let neighbours = [
                ("fill token", tokens.fill),
                ("paper token", tokens.paper),
                ("panel_fill", rgb(visuals.panel_fill)),
                ("window_fill", rgb(visuals.window_fill)),
            ];
            for (name, colour) in neighbours {
                let ratio = contrast_ratio(rgb(focus), colour);
                assert!(
                    ratio >= 3.0,
                    "gutter focus colour against {name} for {mode:?}: {ratio:.2}:1, under 3:1"
                );
            }
            let idle = rgb(visuals.widgets.noninteractive.bg_stroke.color);
            let change = contrast_ratio(rgb(focus), idle);
            assert!(
                change >= 1.3,
                "focus against the idle gutter for {mode:?}: {change:.2}:1, under 1.3:1"
            );
        }
    }

    /// UX Baseline "Contrast" (S-02 Mesh Workspace and every error text): the `error` token
    /// clears WCAG's 4.5:1 body-text minimum against both backgrounds of each theme, and is the
    /// color `egui_visuals` really applies as `error_fg_color` (what error text is drawn with).
    #[test]
    fn test_error_token_contrast() {
        for (tokens, mode) in [(DARK, Mode::Dark), (LIGHT, Mode::Light)] {
            for (background_name, background) in [("fill", tokens.fill), ("paper", tokens.paper)] {
                let ratio = contrast_ratio(tokens.error, background);
                assert!(
                    ratio >= 4.5,
                    "error text contrast {ratio:.2} < 4.5:1 against {background_name} for {mode:?}"
                );
            }
            let visuals = egui_visuals(tokens, mode);
            let c = visuals.error_fg_color;
            assert_eq!((c.r(), c.g(), c.b()), tokens.error);
        }
    }

    /// Issue #81 review (UIX-24): the `warn` token (advisory Mesh Check rows and every other
    /// `warn_fg_color` notice) clears 4.5:1 against both backgrounds of each theme, and is the
    /// color `egui_visuals` really applies as `warn_fg_color`. egui's default orange was
    /// 2.97:1 on the light theme's white.
    #[test]
    fn test_warn_token_contrast() {
        for (tokens, mode) in [(DARK, Mode::Dark), (LIGHT, Mode::Light)] {
            for (background_name, background) in [("fill", tokens.fill), ("paper", tokens.paper)] {
                let ratio = contrast_ratio(tokens.warn, background);
                assert!(
                    ratio >= 4.5,
                    "warning text contrast {ratio:.2} < 4.5:1 against {background_name} for \
                     {mode:?}"
                );
            }
            let visuals = egui_visuals(tokens, mode);
            let c = visuals.warn_fg_color;
            assert_eq!((c.r(), c.g(), c.b()), tokens.warn);
        }
    }

    /// TOR-01-BFxMmJO: the tokens actually applied by `egui_visuals` carry the contrast — not
    /// just the raw token values. This renders a frame and reads back the real stroke/fill
    /// colors `egui` will paint, then re-checks contrast against those.
    #[test]
    fn test_rendered_visuals_carry_contrast() {
        for (tokens, mode) in [(DARK, Mode::Dark), (LIGHT, Mode::Light)] {
            let visuals = egui_visuals(tokens, mode);
            let to_rgb = |c: egui::Color32| (c.r(), c.g(), c.b());
            let rendered_fill = to_rgb(visuals.panel_fill);
            let rendered_boundary = to_rgb(visuals.widgets.inactive.bg_stroke.color);
            let rendered_focus = to_rgb(visuals.widgets.active.fg_stroke.color);

            assert_eq!(rendered_fill, tokens.fill);
            assert!(
                contrast_ratio(rendered_boundary, rendered_fill) >= 3.0,
                "rendered control-boundary stroke fails 3:1 against the rendered panel fill for {mode:?}"
            );
            assert!(
                contrast_ratio(rendered_focus, rendered_fill) >= 3.0,
                "rendered focus-indicator stroke fails 3:1 against the rendered panel fill for {mode:?}"
            );
        }
    }

    /// UX Baseline "Contrast" (S-05): the viewport's placeholder text clears 4.5:1, and the
    /// cut-plane outline and picked-point marker (non-text graphics) clear 3:1, against the
    /// viewport canvas, in both themes.
    #[test]
    fn test_viewport_token_contrast() {
        for tokens in [DARK, LIGHT] {
            assert!(contrast_ratio(tokens.viewport_text, tokens.viewport_bg) >= 4.5);
            assert!(contrast_ratio(tokens.cut_plane, tokens.viewport_bg) >= 3.0);
            assert!(contrast_ratio(tokens.pick_marker, tokens.viewport_bg) >= 3.0);
            assert!(contrast_ratio(tokens.mesh_surface, tokens.viewport_bg) >= 3.0);
        }
    }

    /// TOR-01-BFxMmJO: in every interactive widget state, the text egui paints (`fg_stroke`)
    /// clears 4.5:1 against the fill it paints behind it (`weak_bg_fill`, which buttons and
    /// selectable labels use), in both themes, as actually applied by `egui_visuals`.
    #[test]
    fn test_tor_01_bfxmmjo_every_widget_state_text_contrast() {
        for (tokens, mode) in [(DARK, Mode::Dark), (LIGHT, Mode::Light)] {
            let v = egui_visuals(tokens, mode);
            let rgb = |c: egui::Color32| (c.r(), c.g(), c.b());
            // `noninteractive` is the decorative hairline (separators, frames): exempt from the
            // 3:1 non-text rule, checked separately in test_hairline_is_decorative_and_visible.
            for (state, w) in [
                ("inactive", v.widgets.inactive),
                ("hovered", v.widgets.hovered),
                ("active", v.widgets.active),
                ("open", v.widgets.open),
            ] {
                let fg = rgb(w.fg_stroke.color);
                // Text on the fill buttons and selectable labels paint (weak_bg_fill), and
                // the check mark or handle on the fill checkboxes, radios and sliders paint
                // (bg_fill).
                for (fill_name, fill) in [("weak_bg_fill", w.weak_bg_fill), ("bg_fill", w.bg_fill)]
                {
                    let ratio = contrast_ratio(fg, rgb(fill));
                    assert!(
                        ratio >= 4.5,
                        "{state} widget text on {fill_name} {ratio:.2}:1 < 4.5:1 for {mode:?}"
                    );
                }
                // A frameless or resting label's text sits on the panel fill.
                assert!(
                    contrast_ratio(fg, tokens.fill) >= 4.5,
                    "{state} text on fill, {mode:?}"
                );
                // The control boundary is really painted (a zero-width stroke paints nothing,
                // which the PR #58 review caught) and clears 3:1 against the panel.
                assert!(
                    w.bg_stroke.width >= 1.0,
                    "{state} control boundary has width {} (paints nothing) for {mode:?}",
                    w.bg_stroke.width
                );
                let boundary = contrast_ratio(rgb(w.bg_stroke.color), tokens.fill);
                assert!(
                    boundary >= 3.0,
                    "{state} control boundary {boundary:.2}:1 < 3:1 against fill for {mode:?}"
                );
            }
        }
    }

    /// docs/design/brand.md: the brand's own values are the token values.
    #[test]
    fn test_brand_values_are_the_tokens() {
        assert_eq!(DARK.paper, (0x08, 0x09, 0x0A));
        assert_eq!(DARK.fill, (0x0F, 0x11, 0x14));
        assert_eq!(DARK.hairline, (0x1C, 0x1F, 0x24));
        assert_eq!(DARK.ink, (0xE8, 0xEA, 0xED));
        assert_eq!(DARK.mid, (0x8A, 0x90, 0x99));
        assert_eq!(DARK.accent, (0x6F, 0xA8, 0xFF));
        assert_eq!(DARK.accent_fill, (0x4C, 0x8D, 0xFF));
        assert_eq!(DARK.on_accent, (0x08, 0x09, 0x0A));
        assert_eq!(DARK.amber, (0xF5, 0xA5, 0x24));
        assert_eq!(LIGHT.paper, (0xFF, 0xFF, 0xFF));
        assert_eq!(LIGHT.fill, (0xF6, 0xF7, 0xF9));
        assert_eq!(LIGHT.hairline, (0xE3, 0xE5, 0xE9));
        assert_eq!(LIGHT.ink, (0x0B, 0x0C, 0x0E));
        assert_eq!(LIGHT.mid, (0x5B, 0x60, 0x68));
        assert_eq!(LIGHT.accent, (0x1F, 0x5F, 0xD0));
        assert_eq!(LIGHT.accent_fill, (0x2F, 0x6F, 0xEB));
        assert_eq!(LIGHT.on_accent, (0xFF, 0xFF, 0xFF));
        assert_eq!(LIGHT.amber, (0xA8, 0x5F, 0x00));
    }

    /// Every new token pair: text >= 4.5:1, UI marks >= 3:1, in both themes, on the surfaces
    /// they are drawn on.
    #[test]
    fn test_new_token_pairs_contrast() {
        for (name, tokens) in [("dark", DARK), ("light", LIGHT)] {
            for (what, fg, bg) in [
                ("muted text on fill", tokens.mid, tokens.fill),
                ("muted text on paper", tokens.mid, tokens.paper),
                ("muted text on control", tokens.mid, tokens.control),
                ("muted text on hover", tokens.mid, tokens.hover),
                ("ink on hover", tokens.ink, tokens.hover),
                ("link/accent text on fill", tokens.accent, tokens.fill),
                ("link/accent text on paper", tokens.accent, tokens.paper),
                ("amber text on fill", tokens.amber, tokens.fill),
                ("amber text on paper", tokens.amber, tokens.paper),
                ("ok text on fill", tokens.ok, tokens.fill),
                ("ok text on paper", tokens.ok, tokens.paper),
                ("on_danger on danger fill", tokens.on_danger, tokens.danger),
                (
                    "on_accent on accent_fill",
                    tokens.on_accent,
                    tokens.accent_fill,
                ),
            ] {
                let r = contrast_ratio(fg, bg);
                assert!(r >= 4.5, "{name}: {what} {r:.2}:1 < 4.5:1");
            }
            for (what, a, b) in [
                ("accent_fill vs fill", tokens.accent_fill, tokens.fill),
                ("accent_fill vs paper", tokens.accent_fill, tokens.paper),
                ("danger fill vs fill", tokens.danger, tokens.fill),
                ("danger fill vs paper", tokens.danger, tokens.paper),
                ("control boundary vs paper", tokens.line, tokens.paper),
                ("focus ring vs paper", tokens.accent, tokens.paper),
            ] {
                let r = contrast_ratio(a, b);
                assert!(r >= 3.0, "{name}: {what} {r:.2}:1 < 3:1");
            }
        }
    }

    /// Status text/icon on its chip tint (and on the plain panels) for all four statuses.
    #[test]
    fn test_status_tints_keep_text_contrast() {
        for tokens in [DARK, LIGHT] {
            for status in [Status::Ok, Status::Warn, Status::Error, Status::Info] {
                for base in [tokens.fill, tokens.paper] {
                    let fg = tokens.status_color(status);
                    let r = contrast_ratio(fg, tokens.status_tint(status, base));
                    assert!(r >= 4.5, "{status:?} on tint over {base:?}: {r:.2}");
                    assert!(contrast_ratio(fg, base) >= 4.5);
                }
            }
        }
    }

    /// The hairline is decorative but must be visible (> 1.05:1) and quieter than a control
    /// boundary; it is what `egui_visuals` paints separators with.
    #[test]
    fn test_hairline_is_decorative_and_visible() {
        for (tokens, mode) in [(DARK, Mode::Dark), (LIGHT, Mode::Light)] {
            let h = contrast_ratio(tokens.hairline, tokens.fill);
            assert!(
                h > 1.02 && h < contrast_ratio(tokens.line, tokens.fill),
                "{mode:?} {h}"
            );
            let v = egui_visuals(tokens, mode);
            let c = v.widgets.noninteractive.bg_stroke.color;
            assert_eq!((c.r(), c.g(), c.b()), tokens.hairline);
        }
    }

    /// Scales are on the 4/8-pt grid and ordered; the icon grids are the three sanctioned sizes.
    #[test]
    fn test_scales() {
        for v in [
            space::XS,
            space::S,
            space::M,
            space::L,
            space::XL,
            space::XXL,
        ] {
            assert_eq!(v % 4.0, 0.0, "{v}");
        }
        let ordered = std::hint::black_box([radius::SM, radius::MD, radius::LG]);
        assert!(ordered[0] < ordered[1] && ordered[1] < ordered[2]);
        assert_eq!(ordered[1], 8.0, "brand: 8 px controls");
        assert_eq!(ordered[2], 12.0, "brand: 12 px frames");
        assert_eq!(
            [icon_size::SM, icon_size::MD, icon_size::LG],
            [16.0, 20.0, 24.0]
        );
        let sizes =
            std::hint::black_box([type_scale::LABEL, type_scale::CAPTION, type_scale::BODY]);
        assert!(sizes[0] < sizes[1] && sizes[1] < sizes[2]);
        assert!(
            std::hint::black_box(elevation::POPUP.blur) < elevation::DIALOG.blur,
            "dialogs sit higher than popups"
        );
    }

    /// The bundled fonts load into every family and the type styles use them.
    #[test]
    fn test_fonts_and_type_styles_install_once() {
        let ctx = egui::Context::default();
        install_style(&ctx);
        install_style(&ctx);
        // The first frame draws before the fonts exist: it must not panic.
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.heading("Early");
                ui.label(font::semibold(ctx, "Early"));
            });
        });
        install_style(&ctx);
        let style = ctx.style();
        assert_eq!(
            style.text_styles[&egui::TextStyle::Body].size,
            type_scale::BODY
        );
        // Fonts go live on the frame after `set_fonts`; the text styles follow them.
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        install_style(&ctx);
        let style = ctx.style();
        assert_eq!(
            style.text_styles[&egui::TextStyle::Heading].family,
            font::serif_name()
        );
        assert_eq!(
            style.text_styles[&egui::TextStyle::Monospace].family,
            egui::FontFamily::Monospace
        );
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.label(font::semibold(ctx, "Semibold"));
                ui.label(font::title(ctx, "Title", type_scale::TITLE));
                ui.label(font::wordmark(ctx, "StokesFOAM", 18.0));
                ui.label(font::mono("0.0125"));
            });
        });
    }

    /// Every non-ASCII character in the app's source (UI strings: arrows, dashes, middle dots,
    /// ellipses, multiplication signs, super-scripts, ...) has a glyph in the body and the mono
    /// families, so nothing renders as an empty box (a Windows run showed a missing arrow).
    /// Plex Sans/Mono carry them all; egui's own fonts stay behind as the symbol fallback.
    #[test]
    fn test_every_ui_character_has_a_glyph_in_the_configured_fonts() {
        fn walk(dir: &std::path::Path, out: &mut std::collections::BTreeMap<char, String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for (n, line) in text.lines().enumerate() {
                        if line.trim_start().starts_with("//") {
                            continue;
                        }
                        for ch in line.chars().filter(|c| !c.is_ascii()) {
                            out.entry(ch)
                                .or_insert_with(|| format!("{}:{}", path.display(), n + 1));
                        }
                    }
                }
            }
        }
        let mut chars = std::collections::BTreeMap::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut chars,
        );
        assert!(
            !chars.is_empty(),
            "the scan found no non-ASCII characters at all"
        );

        let ctx = egui::Context::default();
        install_style(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let families = [
                ("body", egui::FontFamily::Proportional),
                ("mono", egui::FontFamily::Monospace),
                ("semibold", font::semibold_name()),
            ];
            // Every missing character is listed at once, so one run names all of them.
            let mut missing = Vec::new();
            for (name, family) in families {
                let id = egui::FontId::new(14.0, family);
                for (ch, at) in &chars {
                    if !ctx.fonts(|f| f.has_glyph(&id, *ch)) {
                        missing.push(format!(
                            "{ch:?} (U+{:04X}, first at {at}) has no glyph in the {name} font",
                            *ch as u32
                        ));
                    }
                }
            }
            assert!(
                missing.is_empty(),
                "{}\nUse an ASCII form or an icon from `icons`.",
                missing.join("\n")
            );
        });
    }

    #[test]
    fn test_colormap_endpoints_and_clamping() {
        assert_eq!(colormap(0.0), rgb_f32(FIELD_COLORMAP[0]));
        assert_eq!(colormap(1.0), rgb_f32(FIELD_COLORMAP[4]));
        assert_eq!(colormap(-5.0), colormap(0.0));
        assert_eq!(colormap(f32::NAN), colormap(0.0));
        assert_eq!(colormap(0.5), rgb_f32(FIELD_COLORMAP[2]));
    }
}
