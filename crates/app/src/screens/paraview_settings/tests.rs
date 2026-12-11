//! Settings > ParaView driven through real `egui::Context` frames and a fixture probe (the same
//! `ParaViewProbe` interface the real Program Files / registry / `wsl.exe` probe implements).
//! Real-ParaView behaviour is covered by `crates/paraview-bridge/tests/paraview_validation.rs`.

use super::*;
use paraview_bridge::discovery::{InstallSource, Program};
use std::sync::Mutex;

const SCREEN: egui::Vec2 = egui::vec2(1280.0, 900.0);

/// A probe with fixed answers.
#[derive(Clone)]
struct Probe {
    candidates: Vec<(PathBuf, InstallSource)>,
    files: Vec<PathBuf>,
    versions: HashMap<PathBuf, String>,
    distributions: Result<Vec<String>, String>,
    wsl: HashMap<String, String>,
}

impl Default for Probe {
    fn default() -> Self {
        Self {
            candidates: Vec::new(),
            files: Vec::new(),
            versions: HashMap::new(),
            distributions: Ok(Vec::new()),
            wsl: HashMap::new(),
        }
    }
}

impl ParaViewProbe for Probe {
    fn native_candidates(&self) -> Vec<(PathBuf, InstallSource)> {
        self.candidates.clone()
    }
    fn exists(&self, path: &Path) -> bool {
        self.files.iter().any(|f| f == path)
    }
    fn version_output(&self, exe: &Path) -> Option<String> {
        self.versions.get(exe).cloned()
    }
    fn wsl_distributions(&self) -> Result<Vec<String>, String> {
        self.distributions.clone()
    }
    fn wsl_probe(&self, d: &str, _: Option<&str>, bin: Option<&str>) -> Result<String, String> {
        let key = bin.map_or_else(|| d.to_string(), |b| format!("{d}|{b}"));
        Ok(self.wsl.get(&key).cloned().unwrap_or_default())
    }
}

fn bin(v: &str) -> PathBuf {
    PathBuf::from(format!("C:/Program Files/ParaView {v}/bin"))
}

const UBUNTU: &str = "BIN\tparaview\t/usr/bin/paraview\nBIN\tpvpython\t/usr/bin/pvpython\nBIN\tpvbatch\t/usr/bin/pvbatch\nBIN\tparaFoam\t\nVERSION\tparaview version 5.11.2\n";

/// Windows ParaView 5.12.0 (with Python) and a WSL ParaView 5.11.2 in Ubuntu.
fn installed() -> Probe {
    let exe = |p: Program| bin("5.12.0").join(p.native_file_name());
    let mut probe = Probe {
        candidates: vec![(exe(Program::ParaView), InstallSource::ProgramFiles)],
        files: vec![
            exe(Program::ParaView),
            exe(Program::PvPython),
            exe(Program::PvBatch),
        ],
        distributions: Ok(vec!["Ubuntu".into()]),
        ..Probe::default()
    };
    probe
        .versions
        .insert(exe(Program::PvPython), "paraview version 5.12.0".into());
    probe.wsl.insert("Ubuntu".into(), UBUNTU.into());
    probe
}

fn none_installed() -> Probe {
    Probe {
        distributions: Ok(vec!["Ubuntu".into()]),
        ..Probe::default()
    }
}

fn frame(
    ctx: &egui::Context,
    s: &mut ParaViewSettings,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
        events,
        ..Default::default()
    };
    s.filter_modal_input(&mut input);
    ctx.run(input, |ctx| {
        s.render(ctx);
    })
}

fn texts(output: &egui::FullOutput) -> Vec<String> {
    fn collect(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for c in &output.shapes {
        collect(&c.shape, &mut out);
    }
    out
}

fn settle(ctx: &egui::Context, s: &mut ParaViewSettings) -> egui::FullOutput {
    for _ in 0..400 {
        frame(ctx, s, vec![]);
        if !s.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!s.is_busy(), "background work never finished");
    frame(ctx, s, vec![]);
    frame(ctx, s, vec![])
}

fn key(k: egui::Key) -> Vec<egui::Event> {
    vec![egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]
}

fn opened(probe: Probe) -> (egui::Context, ParaViewSettings, egui::FullOutput) {
    let ctx = egui::Context::default();
    let mut s = ParaViewSettings::new(Arc::new(probe), ParaViewChoice::default());
    s.open_screen(None);
    let out = settle(&ctx, &mut s);
    (ctx, s, out)
}

/// Loading, then populated: both installations are listed with where they were found, and the
/// default (Windows first) is used without the screen ever being saved.
#[test]
fn test_lists_windows_and_wsl_paraview_and_uses_the_default() {
    let ctx = egui::Context::default();
    let mut s = ParaViewSettings::new(Arc::new(installed()), ParaViewChoice::default());
    s.open_screen(None);
    // Loading: the detection runs off the UI thread and the screen says what it is doing.
    assert_eq!(s.detection, DetectionState::Detecting);
    assert_eq!(s.busy_text, Some(LOADING_TEXT));
    let out = settle(&ctx, &mut s);
    let all = texts(&out).join("\n");
    assert!(all.contains("ParaView 5.12.0 — Windows:"), "{all}");
    assert!(all.contains("[Program Files]   (used by default)"), "{all}");
    assert!(
        all.contains("ParaView 5.11.2 — WSL2 Ubuntu: /usr/bin   [WSL2]"),
        "{all}"
    );
    let usable = s.usable().unwrap();
    assert_eq!(usable.version_text(), "ParaView 5.12.0");
    assert_eq!(s.chip_text(), "ParaView 5.12.0 (Windows)");
}

/// None installed: the screen says so, names the free download, and opens the page only on a
/// click (INT-22: nothing reaches the network unasked).
#[test]
fn test_none_installed_shows_the_install_prompt_and_opens_the_page_only_on_click() {
    let (ctx, mut s, out) = opened(none_installed());
    let all = texts(&out).join("\n");
    assert!(all.contains(paraview_bridge::INSTALL_PROMPT), "{all}");
    assert!(all.contains(paraview_bridge::DOWNLOAD_URL), "{all}");
    let opened: Arc<Mutex<Vec<String>>> = Arc::default();
    let record = Arc::clone(&opened);
    s.url_opener = Box::new(move |u| {
        record.lock().unwrap().push(u.to_string());
        Ok(())
    });
    for _ in 0..3 {
        frame(&ctx, &mut s, vec![]);
    }
    assert!(opened.lock().unwrap().is_empty(), "never opened unasked");
    // Keyboard: Tab from Close cycles inside the dialog to the link; Enter follows it.
    let mut reached = false;
    for _ in 0..8 {
        frame(&ctx, &mut s, key(egui::Key::Tab));
        let focused = ctx.memory(|m| m.focused());
        frame(&ctx, &mut s, key(egui::Key::Enter));
        if !opened.lock().unwrap().is_empty() {
            reached = focused.is_some();
            break;
        }
    }
    assert!(
        reached,
        "the download link is reachable and operable by keyboard"
    );
    assert_eq!(
        *opened.lock().unwrap(),
        vec![paraview_bridge::DOWNLOAD_URL.to_string()]
    );
    let (problem, next) = s.usable().unwrap_err();
    assert_eq!(problem, "ParaView is not installed.");
    assert!(next.contains(paraview_bridge::DOWNLOAD_URL));
    assert_eq!(s.chip_text(), "ParaView: not installed");
}

/// Choosing the WSL ParaView and saving keeps it; Escape closes the dialog.
#[test]
fn test_choose_save_and_escape() {
    let (ctx, mut s, _) = opened(installed());
    let wsl = s.listed().into_iter().find(|i| i.is_wsl()).unwrap();
    s.pending = Some(wsl.clone());
    assert!(s.save());
    assert_eq!(s.choice.chosen.as_ref(), Some(&wsl));
    assert!(s.usable().unwrap().is_wsl());
    frame(&ctx, &mut s, key(egui::Key::Escape));
    assert!(!s.open, "Escape closes the dialog");
}

/// A chosen ParaView that is gone is named, with the next action.
#[test]
fn test_chosen_but_missing_is_named() {
    let ctx = egui::Context::default();
    let gone = installed();
    let mut s = ParaViewSettings::new(Arc::new(gone), ParaViewChoice::default());
    s.open_screen(None);
    settle(&ctx, &mut s);
    let mut chosen = s.usable().unwrap();
    chosen.location = paraview_bridge::InstallLocation::Native {
        bin_dir: bin("5.9.0"),
    };
    s.choice.chosen = Some(chosen);
    let (problem, next) = s.usable().unwrap_err();
    assert!(problem.contains("was not found"), "{problem}");
    assert!(next.contains("Settings > ParaView"), "{next}");
}

/// Browse…: a picked paraview.exe is checked on the background thread, added and selected; a
/// folder with no ParaView is refused with the problem and the next action.
#[test]
fn test_browse_adds_a_picked_paraview_or_names_the_problem() {
    let mut probe = none_installed();
    let picked = PathBuf::from("D:/Tools/PV/bin").join(Program::ParaView.native_file_name());
    probe.files.push(picked.clone());
    let (ctx, mut s, _) = opened(probe);
    s.browse(picked.clone());
    settle(&ctx, &mut s);
    let added = s.pending.clone().expect("selected");
    assert_eq!(added.source, InstallSource::UserPicked);
    assert_eq!(s.pending_added.len(), 1);
    s.browse(PathBuf::from("D:/Nothing/here"));
    let out = settle(&ctx, &mut s);
    let all = texts(&out).join("\n");
    assert!(all.contains("That is not a ParaView installation"), "{all}");
    assert!(all.contains("Choose paraview.exe"), "{all}");
}

/// Verify runs the version check and says what works.
#[test]
fn test_verify_reports_the_version_and_capabilities() {
    let (ctx, mut s, _) = opened(installed());
    s.pending = s.listed().into_iter().find(|i| !i.is_wsl());
    s.verify_selected();
    let out = settle(&ctx, &mut s);
    let all = texts(&out).join("\n");
    assert!(all.contains("ParaView 5.12.0 — Windows:"), "{all}");
    assert!(all.contains("works."), "{all}");
}

/// The choice survives a restart through its own crash-safe file.
#[test]
fn test_choice_is_saved_and_restored() {
    let dir = std::env::temp_dir().join(format!("sf-pv-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let state = dir.join(crate::state_file::STATE_FILE_NAME);
    let file = || Some(ParaViewSettings::file_beside(&state));
    let ctx = egui::Context::default();
    let mut s = ParaViewSettings::with_file(Arc::new(installed()), file());
    s.open_screen(None);
    settle(&ctx, &mut s);
    let wsl = s.listed().into_iter().find(|i| i.is_wsl()).unwrap();
    s.pending = Some(wsl.clone());
    s.save();
    drop(s); // flushes the saver
    let restored = ParaViewSettings::with_file(Arc::new(installed()), file());
    assert_eq!(restored.choice.chosen, Some(wsl));
    assert!(dir.join(SETTINGS_FILE_NAME).exists());
    // A file from before any field existed still opens.
    std::fs::write(dir.join(SETTINGS_FILE_NAME), "{}").unwrap();
    let _ = std::fs::remove_file(dir.join(format!("{SETTINGS_FILE_NAME}.bak")));
    let old = ParaViewSettings::with_file(Arc::new(installed()), file());
    assert_eq!(old.choice, ParaViewChoice::default());
    let _ = std::fs::remove_dir_all(&dir);
}
