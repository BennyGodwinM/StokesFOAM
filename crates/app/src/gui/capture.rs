//! Developer-only screenshot mode (`stokesfoam --capture-screens <DIR>`, debug builds only).
//!
//! It exists to take the pictures for the User Guide from the real application: the real
//! `eframe` window, the real screens, the real wgpu 3D viewport. The window is opened at a fixed
//! size and driven through every screen state of the guide with demo data (a generated wing STL,
//! the stub OpenFOAM backend, a fixed installation list) in a scratch folder, one state at a
//! time; after each state has settled the window asks `eframe` for a screenshot
//! (`ViewportCommand::Screenshot`) and the PNG is written into `DIR`.
//!
//! What it does not do: it reads or writes no saved app state and no real project, makes no
//! network or WSL2 call, and a release build does not contain it (CLAUDE.md "Security Baseline":
//! the debug-only hooks are compiled out). `scripts/capture-screens.sh` runs it under Xvfb.
//!
//! How a state is reached: each [`Shot`] has a `setup` that builds a fresh app and drives it with
//! the very calls and synthetic input the app-level tests use. That input goes to a second,
//! off-screen `egui::Context` (the "shadow" context) that runs the same `ui_frame` as the window
//! does; it finds a button by its text and clicks it exactly as `gui/tests.rs` does. The window
//! itself only draws the resulting state, so it shows no hover or focus left over from the
//! driving.

use super::*;
use crate::screens::general_settings::ThemeChoice;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

mod demo;
mod shots;

/// The window's size in points. 1600 x 1000 is larger than the 1024 x 768 minimum, so no screen
/// is clipped, and small enough to read when printed at the User Guide's column width.
const WINDOW_POINTS: (f32, f32) = (1600.0, 1000.0);

/// The window's size in points for this run: [`WINDOW_POINTS`] unless `--capture-window` named
/// another (the layout-floor check runs every shot at 1024 x 768, and at 1920 x 1080 for 200%
/// scaling on a 4K display). Set once, before the window opens.
static WINDOW: std::sync::OnceLock<(f32, f32)> = std::sync::OnceLock::new();

fn window_points() -> (f32, f32) {
    *WINDOW.get().unwrap_or(&WINDOW_POINTS)
}

/// The size a `--capture-window` value names, `<width>x<height>` in points, no smaller than the
/// app's 1024 x 768 minimum window.
pub(super) fn parse_window(text: &str) -> Result<(f32, f32), String> {
    let problem = || {
        format!(
            "'{text}' is not a window size. Use --capture-window <width>x<height> in points, \
             at least 1024x768 (for example 1024x768)."
        )
    };
    let (w, h) = text.split_once(['x', 'X']).ok_or_else(problem)?;
    let w: u32 = w.trim().parse().map_err(|_| problem())?;
    let h: u32 = h.trim().parse().map_err(|_| problem())?;
    if w < 1024 || h < 768 || w > 4000 || h > 3000 {
        return Err(problem());
    }
    Ok((w as f32, h as f32))
}

/// How many frames the window draws after a state is reached before its screenshot is requested:
/// the dock layout, scroll areas and the wgpu viewport settle over the first few.
const SETTLE_FRAMES: u32 = 12;

/// How many frames the window waits for the screenshot reply before it gives the shot up.
const SCREENSHOT_TIMEOUT_FRAMES: u32 = 600;

static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Whether the screenshot mode is running in this process (`debug_controls_shown`).
pub(super) fn is_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// What a shot's setup reports.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// The state is on screen; take the picture.
    Ready,
    /// The screen this shot shows is not in this build of the app (named); no picture is taken
    /// and the run lists it as missing. The shot is kept so that a build that has the screen
    /// produces the picture with no change to the script.
    Missing(String),
}

/// One screenshot (and the close-ups cut from it).
pub(super) struct Shot {
    /// The file name without theme or extension, e.g. `s02-mesh-populated`.
    pub name: &'static str,
    /// Builds the state. Receives a stage to drive the app with.
    pub setup: fn(&mut Stage) -> Result<Outcome, String>,
    /// Close-ups cut from this shot's picture.
    pub crops: &'static [Crop],
}

/// A rectangle of the window cut out as its own picture.
pub(super) struct Crop {
    /// The close-up's file name without theme or extension, e.g. `s02-mesh-crop-quality-table`.
    pub name: &'static str,
    /// Left, top, width and height in points of the 1600 x 1000 window.
    pub rect: [f32; 4],
}

/// What a shot's setup drives: the app, plus the off-screen context its synthetic input goes to.
pub(super) struct Stage<'a> {
    pub app: &'a mut StokesFoamApp,
    pub shadow: &'a egui::Context,
    /// The scratch folder every demo project and case lives in.
    pub root: &'a Path,
    pub theme: ThemeChoice,
    /// The shot's state lives partly in egui's own memory (an open menu or popup, the command
    /// palette, a scroll position, a window's place): the window then starts from the shadow
    /// context's memory instead of its own (see [`Driver::share_memory`]).
    pub share_ui: bool,
}

/// The window's size as the shadow context lays it out.
fn window_size() -> egui::Vec2 {
    let (w, h) = window_points();
    egui::vec2(w, h)
}

/// The theme a `--capture-theme` value names.
pub(super) fn parse_theme(text: &str) -> Result<ThemeChoice, String> {
    match text {
        "dark" => Ok(ThemeChoice::Dark),
        "light" => Ok(ThemeChoice::Light),
        other => Err(format!(
            "'{other}' is not a theme. Use --capture-theme dark or --capture-theme light."
        )),
    }
}

fn theme_suffix(theme: ThemeChoice) -> &'static str {
    match theme {
        ThemeChoice::Light => "light",
        _ => "dark",
    }
}

/// The file a picture is written to: `<dir>/<name>-<theme>.png` at scale 1, and
/// `<dir>/2x/<name>-<theme>.png` for the print-size set.
pub(super) fn picture_path(dir: &Path, name: &str, theme: ThemeChoice, scale: u32) -> PathBuf {
    let file = format!("{name}-{}.png", theme_suffix(theme));
    if scale == 1 {
        dir.join(file)
    } else {
        dir.join(format!("{scale}x")).join(file)
    }
}

/// An RGB picture (8 bits per channel, row after row).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

impl Picture {
    pub fn from_color_image(image: &egui::ColorImage) -> Self {
        let mut rgb = Vec::with_capacity(image.pixels.len() * 3);
        for pixel in &image.pixels {
            rgb.extend_from_slice(&[pixel.r(), pixel.g(), pixel.b()]);
        }
        Self {
            width: image.size[0],
            height: image.size[1],
            rgb,
        }
    }

    /// The part of the picture inside `rect` (left, top, width, height in points), at `scale`
    /// pixels per point, clamped to the picture. `None` when nothing of it is inside.
    pub fn crop(&self, rect: [f32; 4], scale: u32) -> Option<Picture> {
        let s = scale as f32;
        let left = ((rect[0] * s).round().max(0.0) as usize).min(self.width);
        let top = ((rect[1] * s).round().max(0.0) as usize).min(self.height);
        let right = (((rect[0] + rect[2]) * s).round().max(0.0) as usize).min(self.width);
        let bottom = (((rect[1] + rect[3]) * s).round().max(0.0) as usize).min(self.height);
        if right <= left || bottom <= top {
            return None;
        }
        let (width, height) = (right - left, bottom - top);
        let mut rgb = Vec::with_capacity(width * height * 3);
        for y in top..bottom {
            let start = (y * self.width + left) * 3;
            rgb.extend_from_slice(&self.rgb[start..start + width * 3]);
        }
        Some(Picture { width, height, rgb })
    }

    /// Whether the picture is a single colour — a blank or black capture.
    pub fn is_blank(&self) -> bool {
        self.rgb.chunks_exact(3).all(|p| p == &self.rgb[0..3])
    }

    pub fn write_png(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                // path-ok: debug-only capture mode; the developer running it needs the full path
                .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
        }
        let file = std::fs::File::create(path)
            // path-ok: debug-only capture mode; the developer running it needs the full path
            .map_err(|e| format!("could not write {}: {e}", path.display()))?;
        let mut encoder = png::Encoder::new(
            std::io::BufWriter::new(file),
            self.width as u32,
            self.height as u32,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Best);
        let mut writer = encoder
            .write_header()
            // path-ok: debug-only capture mode; the developer running it needs the full path
            .map_err(|e| format!("could not write {}: {e}", path.display()))?;
        writer
            .write_image_data(&self.rgb)
            // path-ok: debug-only capture mode; the developer running it needs the full path
            .map_err(|e| format!("could not write {}: {e}", path.display()))
    }
}

/// How the run went, for the summary and the exit code.
#[derive(Default)]
struct Report {
    written: Vec<String>,
    missing: Vec<(String, String)>,
    failed: Vec<(String, String)>,
}

/// Where the driver is in a shot.
enum Phase {
    /// The next shot's setup runs on the next frame.
    Next,
    /// The state is on screen; draw this many more frames, then ask for the screenshot.
    Settling(u32),
    /// The screenshot was asked for; frames waited so far.
    Awaiting(u32),
    Finished,
}

struct Driver {
    out_dir: PathBuf,
    theme: ThemeChoice,
    scale: u32,
    root: PathBuf,
    shots: Vec<&'static Shot>,
    next: usize,
    phase: Phase,
    shadow: egui::Context,
    report: Report,
}

impl Driver {
    fn current(&self) -> &'static Shot {
        self.shots[self.next]
    }

    /// Gives the window the shadow context's egui memory (open menus and popups, the palette,
    /// scroll offsets, focus, window positions), keeping the window's own options (its zoom
    /// factor and style).
    fn share_memory(&self, ctx: &egui::Context) {
        let shared = self.shadow.memory(|m| m.clone());
        ctx.memory_mut(|m| {
            let options = m.options.clone();
            *m = shared;
            m.options = options;
        });
    }

    /// One step of the state machine, before the app draws its frame.
    fn tick(&mut self, app: &mut StokesFoamApp, ctx: &egui::Context) {
        ctx.request_repaint();
        match self.phase {
            Phase::Finished => {}
            Phase::Next => {
                // The window installs its fonts and type styles over its first frames; the first
                // shot waits for them, since sharing the shadow's memory also shares its record
                // that they are installed.
                if ctx.frame_nr() < 3 {
                    return;
                }
                if self.next >= self.shots.len() {
                    self.phase = Phase::Finished;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                let shot = self.current();
                tracing::debug!("capture: {}", shot.name);
                crate::logging::restart_recent_lines();
                // Each shot drives a shadow context of its own: a menu, popup or palette left
                // open by the previous shot must not catch this one's clicks.
                self.shadow = egui::Context::default();
                let (result, share_ui) = {
                    let mut stage = Stage {
                        app,
                        shadow: &self.shadow,
                        root: &self.root,
                        theme: self.theme,
                        share_ui: false,
                    };
                    let result = (shot.setup)(&mut stage);
                    (result, stage.share_ui)
                };
                if matches!(result, Ok(Outcome::Ready)) {
                    if share_ui {
                        self.share_memory(ctx);
                    } else {
                        // Nothing of an earlier shot's menus, popups or scrolling stays open.
                        ctx.memory_mut(|m| {
                            let options = m.options.clone();
                            *m = egui::Memory::default();
                            m.options = options;
                        });
                    }
                }
                // The setup's own log lines are the picture's Log panel.
                app.first_frame_logged = true;
                match result {
                    Ok(Outcome::Ready) => self.phase = Phase::Settling(SETTLE_FRAMES),
                    Ok(Outcome::Missing(reason)) => {
                        self.report.missing.push((shot.name.to_string(), reason));
                        self.next += 1;
                    }
                    Err(problem) => {
                        self.report.failed.push((shot.name.to_string(), problem));
                        self.next += 1;
                    }
                }
            }
            Phase::Settling(left) => {
                if left > 1 {
                    self.phase = Phase::Settling(left - 1);
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
                    self.phase = Phase::Awaiting(0);
                }
            }
            Phase::Awaiting(waited) => {
                let image = ctx.input(|i| {
                    i.events.iter().find_map(|event| match event {
                        egui::Event::Screenshot { image, .. } => Some(Arc::clone(image)),
                        _ => None,
                    })
                });
                match image {
                    Some(image) => {
                        let shot = self.current();
                        if let Err(problem) = self.save(shot, &image) {
                            self.report.failed.push((shot.name.to_string(), problem));
                        }
                        self.next += 1;
                        self.phase = Phase::Next;
                    }
                    None if waited > SCREENSHOT_TIMEOUT_FRAMES => {
                        let shot = self.current();
                        self.report.failed.push((
                            shot.name.to_string(),
                            "the window never answered the screenshot request".to_string(),
                        ));
                        self.next += 1;
                        self.phase = Phase::Next;
                    }
                    None => self.phase = Phase::Awaiting(waited + 1),
                }
            }
        }
    }

    /// Writes the shot's picture and its close-ups.
    fn save(&mut self, shot: &Shot, image: &egui::ColorImage) -> Result<(), String> {
        let picture = Picture::from_color_image(image);
        let points = window_points();
        let want = (
            (points.0 * self.scale as f32) as usize,
            (points.1 * self.scale as f32) as usize,
        );
        if (picture.width, picture.height) != want {
            return Err(format!(
                "the window is {}x{} pixels, not the {}x{} the guide uses",
                picture.width, picture.height, want.0, want.1
            ));
        }
        if picture.is_blank() {
            return Err("the capture is a single colour (nothing was drawn)".to_string());
        }
        let path = picture_path(&self.out_dir, shot.name, self.theme, self.scale);
        picture.write_png(&path)?;
        self.report.written.push(shot.name.to_string());
        // The close-ups are cut at the guide's window size; another size only checks the layout.
        let crops = if window_points() == WINDOW_POINTS {
            shot.crops
        } else {
            &[]
        };
        for crop in crops {
            let part = picture
                .crop(crop.rect, self.scale)
                .ok_or_else(|| format!("close-up '{}' is outside the window", crop.name))?;
            part.write_png(&picture_path(
                &self.out_dir,
                crop.name,
                self.theme,
                self.scale,
            ))?;
            self.report.written.push(crop.name.to_string());
        }
        Ok(())
    }
}

/// The window the mode runs: the real app, drawn by the real `update`, with the driver ahead of
/// it each frame.
struct CaptureApp {
    app: StokesFoamApp,
    driver: Driver,
    scale: u32,
    /// Where the run's result is left for `capture_screens` when the window closes.
    exit_code: Arc<Mutex<Option<i32>>>,
    report_out: Arc<Mutex<Report>>,
}

impl eframe::App for CaptureApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        eframe::App::raw_input_hook(&mut self.app, ctx, raw_input);
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        ctx.set_zoom_factor(self.scale as f32);
        self.driver.tick(&mut self.app, ctx);
        eframe::App::update(&mut self.app, ctx, frame);
        if matches!(self.driver.phase, Phase::Finished) && self.exit_code.lock().unwrap().is_none()
        {
            let report = std::mem::take(&mut self.driver.report);
            *self.exit_code.lock().unwrap() = Some(i32::from(!report.failed.is_empty()));
            *self.report_out.lock().unwrap() = report;
        }
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        eframe::App::on_exit(&mut self.app, gl);
    }
}

/// The names of every shot, in the order they are taken (what `--capture-only list` prints).
pub(super) fn shot_names() -> Vec<&'static str> {
    shots::ALL.iter().map(|s| s.name).collect()
}

/// `--capture-screens`: opens the window and takes every picture. Returns the exit code: 0 when
/// every shot was taken (or is named as missing from this build), 1 when one failed, 2 for an
/// invalid invocation.
pub fn capture_screens(
    dir: &Path,
    theme: &str,
    scale: u32,
    only: &[String],
    window: Option<&str>,
) -> i32 {
    if let Some(text) = window {
        match parse_window(text) {
            Ok(size) => {
                let _ = WINDOW.set(size);
            }
            Err(message) => {
                eprintln!("{message}");
                return crate::cli::EXIT_INVALID_INVOCATION;
            }
        }
    }
    let theme = match parse_theme(theme) {
        Ok(theme) => theme,
        Err(message) => {
            eprintln!("{message}");
            return crate::cli::EXIT_INVALID_INVOCATION;
        }
    };
    if scale != 1 && scale != 2 {
        eprintln!("'{scale}' is not a scale. Use --capture-scale 1 or --capture-scale 2.");
        return crate::cli::EXIT_INVALID_INVOCATION;
    }
    if only == ["list"] {
        for name in shot_names() {
            println!("{name}");
        }
        return crate::cli::EXIT_SUCCESS;
    }
    let selected: Vec<&'static Shot> = if only.is_empty() {
        shots::ALL.iter().collect()
    } else {
        let mut chosen = Vec::new();
        for name in only {
            match shots::ALL.iter().find(|s| s.name == name) {
                Some(shot) => chosen.push(shot),
                None => {
                    eprintln!(
                        "'{name}' is not a screenshot. Run with --capture-only list to see them."
                    );
                    return crate::cli::EXIT_INVALID_INVOCATION;
                }
            }
        }
        chosen
    };

    // Absolute before the working folder changes below.
    let dir = match std::path::absolute(dir) {
        Ok(dir) => dir,
        Err(problem) => {
            eprintln!(
                "Could not resolve {}: {problem}. Choose another folder.",
                // path-ok: debug-only capture mode; the developer running it needs the full path
                dir.display()
            );
            return crate::cli::EXIT_INVALID_INVOCATION;
        }
    };
    let dir = dir.as_path();
    ACTIVE.store(true, Ordering::Relaxed);
    let root = demo::scratch_root();
    if let Err(problem) = demo::reset_scratch(&root) {
        eprintln!("{problem}");
        return crate::cli::EXIT_OPERATIONAL_FAILURE;
    }
    if let Err(problem) = std::env::set_current_dir(&root) {
        eprintln!("Could not use the scratch folder as the working folder: {problem}.");
        return crate::cli::EXIT_OPERATIONAL_FAILURE;
    }
    if let Err(problem) = std::fs::create_dir_all(dir) {
        eprintln!(
            "Could not create {}: {problem}. Choose another folder.",
            // path-ok: debug-only capture mode; the developer running it needs the full path
            dir.display()
        );
        return crate::cli::EXIT_OPERATIONAL_FAILURE;
    }

    let exit_code = Arc::new(Mutex::new(None));
    let report_out = Arc::new(Mutex::new(Report::default()));
    let points = window_points();
    let size = [points.0 * scale as f32, points.1 * scale as f32];
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size(size)
            .with_max_inner_size(size)
            .with_resizable(false)
            .with_decorations(false)
            .with_position([0.0, 0.0])
            .with_title("StokesFOAM"),
        ..Default::default()
    };
    let out_dir = dir.to_path_buf();
    let result = {
        let exit_code = Arc::clone(&exit_code);
        let report_out = Arc::clone(&report_out);
        eframe::run_native(
            "stokesfoam-capture",
            options,
            Box::new(move |cc| {
                cc.egui_ctx.set_zoom_factor(scale as f32);
                // A detached tool is drawn as a window inside the main one: the screenshot is of
                // the main window only.
                cc.egui_ctx.set_embed_viewports(true);
                let app = shots::fresh_app(theme);
                let driver = Driver {
                    out_dir,
                    theme,
                    scale,
                    root,
                    shots: selected,
                    next: 0,
                    phase: Phase::Next,
                    shadow: egui::Context::default(),
                    report: Report::default(),
                };
                Ok(Box::new(CaptureApp {
                    app,
                    driver,
                    scale,
                    exit_code,
                    report_out,
                }))
            }),
        )
    };
    let report = std::mem::take(&mut *report_out.lock().unwrap());
    if let Err(error) = result {
        eprintln!("The window could not be opened: {error}. Is a display (Xvfb) available?");
        return crate::cli::EXIT_OPERATIONAL_FAILURE;
    }
    print_report(&report);
    // Leave the scratch folder (and the working folder inside it) behind.
    let root = demo::scratch_root();
    let _ = std::env::set_current_dir(std::env::temp_dir());
    let _ = std::fs::remove_dir_all(&root);
    let code = exit_code
        .lock()
        .unwrap()
        .unwrap_or(crate::cli::EXIT_OPERATIONAL_FAILURE);
    code
}

fn print_report(report: &Report) {
    println!("Captured {} picture(s).", report.written.len());
    for (name, reason) in &report.missing {
        println!("MISSING {name}: {reason}");
    }
    for (name, problem) in &report.failed {
        eprintln!("FAILED {name}: {problem}");
    }
}

#[cfg(test)]
mod tests;
