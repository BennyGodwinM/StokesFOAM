//! The read-only dictionary preview (Expert mode): exactly what Mesh, Solve or Run will write,
//! produced by the same writers (`meshing::case_writer::write_case`,
//! `case_writer::dict_writer::write_case`, `decompose_par_dict_text`) into a scratch folder and
//! read back. Nothing here formats a dictionary itself.

use super::{ui_fmt, ui_text};
use std::path::{Path, PathBuf};

/// One generated file: its path in the case (e.g. `system/snappyHexMeshDict`) and its text.
pub type PreviewFile = (String, String);

/// A screen's preview: the files last generated, which one is shown, and the inputs they were
/// generated from (to say when the screen has changed since).
#[derive(Clone, Debug, Default)]
pub struct DictPreview {
    pub files: Vec<PreviewFile>,
    pub selected: usize,
    pub problem: Option<String>,
    generated_from: Option<u64>,
    copied: Option<String>,
}

impl DictPreview {
    /// The preview UI. `inputs` is a fingerprint of what the files depend on; `generate` runs
    /// only when the user clicks Generate / Refresh.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        salt: &str,
        inputs: u64,
        generate: impl FnOnce() -> Result<Vec<PreviewFile>, String>,
    ) {
        super::components::section_header(ui, ui_text("preview.heading"));
        ui.label(
            egui::RichText::new(ui_text("preview.note"))
                .small()
                .color(super::components::muted(ui)),
        );
        let label = if self.generated_from.is_some() {
            ui_text("preview.refresh")
        } else {
            ui_text("preview.generate")
        };
        if ui.button(label).clicked() {
            self.copied = None;
            match generate() {
                Ok(files) if files.is_empty() => {
                    self.files.clear();
                    self.problem = Some(ui_text("preview.no_files").to_string());
                }
                Ok(files) => {
                    self.files = files;
                    self.selected = self.selected.min(self.files.len() - 1);
                    self.problem = None;
                }
                Err(problem) => {
                    self.files.clear();
                    self.problem = Some(ui_fmt("preview.failed", &[("problem", &problem)]));
                }
            }
            self.generated_from = Some(inputs);
        }
        if let Some(problem) = &self.problem {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
        if self.files.is_empty() {
            return;
        }
        if self.generated_from != Some(inputs) {
            ui.colored_label(ui.visuals().warn_fg_color, ui_text("preview.stale"));
        }
        ui.horizontal(|ui| {
            let label = ui.label(ui_text("preview.file_label"));
            let current = self.files[self.selected].0.clone();
            egui::ComboBox::from_id_source(("dict_preview_file", salt))
                .selected_text(egui::RichText::new(&current).monospace())
                .show_ui(ui, |ui| {
                    for (i, (name, _)) in self.files.iter().enumerate() {
                        crate::widgets::selectable::selectable_value(
                            ui,
                            &mut self.selected,
                            i,
                            name,
                        );
                    }
                })
                .response
                .labelled_by(label.id);
            if ui.button(ui_text("preview.copy")).clicked() {
                let (name, text) = &self.files[self.selected];
                ui.ctx().copy_text(text.clone());
                self.copied = Some(ui_fmt("preview.copied", &[("file", name)]));
            }
        });
        if let Some(copied) = &self.copied {
            ui.label(egui::RichText::new(copied).small());
        }
        let mut text = self.files[self.selected].1.as_str();
        egui::ScrollArea::both()
            .id_source(("dict_preview_text", salt))
            .max_height(280.0)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .code_editor()
                        .desired_width(f32::INFINITY),
                );
            });
    }

    /// The value of `key` in the generated file named `file` (`maxLocalCells 10000000;` →
    /// `10000000`), for the advanced-values table.
    pub fn value_of(&self, file: &str, key: &str) -> Option<String> {
        let (_, text) = self.files.iter().find(|(name, _)| name.ends_with(file))?;
        dict_value(text, key)
    }
}

/// The first `key value;` entry in dictionary `text` (whitespace-separated, `;`-terminated).
pub fn dict_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.trim();
        let rest = line.strip_prefix(key)?;
        if !rest.starts_with(char::is_whitespace) {
            return None;
        }
        Some(rest.trim().trim_end_matches(';').trim().to_string())
    })
}

/// A fresh scratch folder for one preview.
fn scratch_dir(label: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "stokesfoam-preview-{label}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Every text file the writer left under `dir`, as (relative path, text), dictionaries only
/// (no STL surfaces).
fn read_back(dir: &Path) -> Result<Vec<PreviewFile>, String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let entries = std::fs::read_dir(&d).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_none() {
                let relative = path
                    .strip_prefix(dir)
                    .map_err(|e| e.to_string())?
                    // path-ok: relative to the scratch folder (e.g. system/controlDict)
                    .to_string_lossy()
                    .replace('\\', "/");
                let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                out.push((relative, text));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// Runs `write` into a scratch folder, reads the dictionaries back, and removes the folder.
fn generate_in_scratch(
    label: &str,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<Vec<PreviewFile>, String> {
    let dir = scratch_dir(label);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let result = write(&dir).and_then(|()| read_back(&dir));
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// The meshing dictionaries Mesh would write now (`meshing::case_writer::write_case`).
#[allow(clippy::too_many_arguments)]
pub fn mesh_files(
    mesh: &geometry::mesh::TriangleMesh,
    unit: case_writer::units::LengthUnit,
    domain: &geometry::domain::DomainBox,
    refinement_boxes: &[geometry::domain::RefinementBox],
    patches: &geometry::patch::PatchSet,
    material_point: [f32; 3],
    settings: &meshing::case_writer::MeshSettings,
) -> Result<Vec<PreviewFile>, String> {
    generate_in_scratch("mesh", |dir| {
        meshing::case_writer::write_case(
            dir,
            mesh,
            unit,
            domain,
            refinement_boxes,
            patches,
            material_point,
            settings,
        )
        .map_err(|e| e.to_string())
    })
}

/// What Solve would write now (`case_writer::dict_writer::write_case`), on a copy of the
/// case's `system/controlDict` (Solve adds to the one the mesh step wrote).
pub fn case_files(
    case_dir: &Path,
    wizard: &case_writer::wizard_state::WizardState,
    unit: Option<case_writer::units::LengthUnit>,
) -> Result<Vec<PreviewFile>, String> {
    generate_in_scratch("case", |dir| {
        std::fs::create_dir_all(dir.join("system")).map_err(|e| e.to_string())?;
        let control = case_dir.join("system/controlDict");
        std::fs::copy(&control, dir.join("system/controlDict")).map_err(|_| {
            "the case has no system/controlDict yet. Generate the mesh first.".to_string()
        })?;
        case_writer::dict_writer::write_case(dir, wizard, unit).map_err(|errors| {
            errors
                .into_iter()
                .map(|e| e.message)
                .collect::<Vec<_>>()
                .join(" ")
        })
    })
}

/// What Run writes for `num_cores` (decomposeParDict) together with the controlDict and
/// fvSolution the run reads, as the case holds them now.
pub fn run_files(case_dir: &Path, num_cores: Option<u32>) -> Result<Vec<PreviewFile>, String> {
    let mut files = Vec::new();
    if let Some(n) = num_cores.filter(|n| *n > 1) {
        files.push((
            "system/decomposeParDict".to_string(),
            case_writer::dict_writer::decompose_par_dict_text(n),
        ));
    }
    for name in [
        "system/controlDict",
        "system/fvSolution",
        "system/fvSchemes",
    ] {
        if let Ok(text) = std::fs::read_to_string(case_dir.join(name)) {
            files.push((name.to_string(), text));
        }
    }
    if files.is_empty() {
        return Err("the case has not been written yet. Click Solve on Case Setup first.".into());
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dict_value_reads_an_entry() {
        let text = "castellatedMeshControls\n{\n    maxLocalCells 10000000;\n    maxGlobalCells 50000000;\n}\n";
        assert_eq!(
            dict_value(text, "maxGlobalCells").as_deref(),
            Some("50000000")
        );
        assert_eq!(dict_value(text, "maxLocal"), None);
    }

    /// The preview is the case writer's own output: the same text a real Solve writes.
    #[test]
    fn test_case_preview_matches_what_solve_writes() {
        use case_writer::wizard_state::{MeshPatch, PatchRole, WizardState};
        let case = scratch_dir("case-src");
        std::fs::create_dir_all(case.join("system")).unwrap();
        std::fs::write(
            case.join("system/controlDict"),
            "FoamFile {}\nendTime 1000;\n",
        )
        .unwrap();
        let mut wizard = WizardState::default();
        wizard.seed_patch_roles(&[MeshPatch {
            name: "domain".into(),
            patch_type: Some("patch".into()),
        }]);
        wizard.patch_roles[0].role = Some(PatchRole::Freestream);
        wizard.inlet_velocity_text = "10".into();
        wizard.turbulence_intensity_text = "5".into();
        wizard.turbulence_length_scale_text = "0.01".into();
        wizard.kinematic_viscosity_text = "1.5e-5".into();
        let files = case_files(&case, &wizard, None).expect("preview");
        case_writer::dict_writer::write_case(&case, &wizard, None).expect("solve");
        for (name, text) in &files {
            let written = std::fs::read_to_string(case.join(name)).unwrap();
            assert_eq!(&written, text, "{name}");
        }
        assert!(files.iter().any(|(n, _)| n == "system/fvSchemes"));
        let _ = std::fs::remove_dir_all(&case);
    }
}
