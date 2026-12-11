//! The preset library: the built-in presets (read-only resource files) and the user's own,
//! one TOML file each in the user config folder (`<config>/StokesFOAM/presets`), written
//! atomically. A user file that does not load is listed by name with its problem; it never
//! stops the others loading.

use super::model::{name_problem, parse, to_toml, Preset, PresetError, PresetKind};
use std::path::{Path, PathBuf};

/// The built-in presets, in the order the picker shows them.
const BUILTIN: [(&str, &str); 13] = [
    (
        "mesh-coarse.toml",
        include_str!("../../resources/presets/mesh-coarse.toml"),
    ),
    (
        "mesh-medium.toml",
        include_str!("../../resources/presets/mesh-medium.toml"),
    ),
    (
        "mesh-fine.toml",
        include_str!("../../resources/presets/mesh-fine.toml"),
    ),
    (
        "mesh-fine-layers.toml",
        include_str!("../../resources/presets/mesh-fine-layers.toml"),
    ),
    (
        "numerics-robust.toml",
        include_str!("../../resources/presets/numerics-robust.toml"),
    ),
    (
        "numerics-standard.toml",
        include_str!("../../resources/presets/numerics-standard.toml"),
    ),
    (
        "numerics-accurate.toml",
        include_str!("../../resources/presets/numerics-accurate.toml"),
    ),
    (
        "inlet-low.toml",
        include_str!("../../resources/presets/inlet-low.toml"),
    ),
    (
        "inlet-medium.toml",
        include_str!("../../resources/presets/inlet-medium.toml"),
    ),
    (
        "inlet-high.toml",
        include_str!("../../resources/presets/inlet-high.toml"),
    ),
    (
        "run-quick.toml",
        include_str!("../../resources/presets/run-quick.toml"),
    ),
    (
        "run-converged.toml",
        include_str!("../../resources/presets/run-converged.toml"),
    ),
    (
        "run-tight.toml",
        include_str!("../../resources/presets/run-tight.toml"),
    ),
];

/// The folder name under the app's config folder.
pub const PRESETS_DIR_NAME: &str = "presets";

/// One preset in the library.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub preset: Preset,
    /// Built-in presets are read-only: they cannot be renamed or deleted.
    pub builtin: bool,
    file: Option<PathBuf>,
}

#[derive(Debug, Default)]
pub struct PresetLibrary {
    /// Where user presets are saved; `None` keeps them in memory only (tests, no config folder).
    dir: Option<PathBuf>,
    entries: Vec<Entry>,
    /// User preset files that did not load, each naming the file and the problem.
    pub load_problems: Vec<PresetError>,
}

fn builtins() -> Vec<Entry> {
    BUILTIN
        .iter()
        .map(|(file, text)| Entry {
            // A broken built-in is a build defect; the unit test below catches it.
            preset: parse(text, file).expect("built-in preset parses"),
            builtin: true,
            file: None,
        })
        .collect()
}

/// A file-name-safe form of `name`: lowercase letters and digits, other runs as one `-`.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "preset".to_string()
    } else {
        out
    }
}

fn io_problem(action: &str, e: &std::io::Error) -> String {
    // The error kind, not the path: paths can reveal more of the machine than needed.
    format!("Could not {action} the preset file ({e}). Check that the folder is writable and try again.")
}

impl PresetLibrary {
    /// Built-in presets only; user presets are kept in memory, never written.
    pub fn builtin_only() -> Self {
        PresetLibrary {
            dir: None,
            entries: builtins(),
            load_problems: Vec::new(),
        }
    }

    /// Built-in presets plus the user presets in `dir` (created on first save).
    pub fn with_dir(dir: PathBuf) -> Self {
        let mut library = PresetLibrary {
            dir: Some(dir),
            ..Self::builtin_only()
        };
        library.load_user();
        library
    }

    /// The user's own presets folder in the app's config folder.
    pub fn in_app_data() -> Self {
        match dirs::config_dir() {
            Some(config) => Self::with_dir(config.join("StokesFOAM").join(PRESETS_DIR_NAME)),
            None => Self::builtin_only(),
        }
    }

    fn load_user(&mut self) {
        let Some(dir) = &self.dir else { return };
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        let mut files: Vec<PathBuf> = read
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        files.sort();
        for path in files {
            let source = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let loaded = std::fs::read_to_string(&path)
                .map_err(|e| PresetError {
                    source: source.clone(),
                    problem: format!("it could not be read ({e})"),
                })
                .and_then(|text| parse(&text, &source));
            match loaded {
                Ok(preset) => {
                    if self.find(preset.kind(), &preset.name).is_some() {
                        self.load_problems.push(PresetError {
                            source,
                            problem: format!(
                                "another {} preset is already named '{}'",
                                preset.kind().key(),
                                preset.name
                            ),
                        });
                    } else {
                        self.entries.push(Entry {
                            preset,
                            builtin: false,
                            file: Some(path),
                        });
                    }
                }
                Err(e) => {
                    tracing::warn!("{e}");
                    self.load_problems.push(e);
                }
            }
        }
    }

    pub fn of_kind(&self, kind: PresetKind) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| e.preset.kind() == kind)
            .collect()
    }

    pub fn find(&self, kind: PresetKind, name: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.preset.kind() == kind && e.preset.name.eq_ignore_ascii_case(name.trim()))
    }

    fn index(&self, kind: PresetKind, name: &str) -> Result<usize, String> {
        self.entries
            .iter()
            .position(|e| e.preset.kind() == kind && e.preset.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("There is no preset named '{name}'. Choose one from the list."))
    }

    /// Why `name` cannot be used for a new `kind` preset, if it cannot.
    pub fn new_name_problem(&self, kind: PresetKind, name: &str) -> Option<String> {
        name_problem(name).or_else(|| {
            self.find(kind, name).map(|_| {
                format!(
                    "A {} preset named '{}' already exists. Choose another name.",
                    kind.key(),
                    name.trim()
                )
            })
        })
    }

    fn write(&self, preset: &Preset) -> Result<Option<PathBuf>, String> {
        let Some(dir) = &self.dir else {
            return Ok(None);
        };
        std::fs::create_dir_all(dir).map_err(|e| io_problem("create the folder for", &e))?;
        let stem = format!("{}-{}", preset.kind().key(), slug(&preset.name));
        let mut path = dir.join(format!("{stem}.toml"));
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{stem}-{n}.toml"));
            n += 1;
        }
        project_store::atomic_write::atomic_write(&path, to_toml(preset).as_bytes())
            .map_err(|e| io_problem("write", &e))?;
        Ok(Some(path))
    }

    /// Adds `preset` as a user preset.
    pub fn save_new(&mut self, mut preset: Preset) -> Result<(), String> {
        if let Some(problem) = self.new_name_problem(preset.kind(), &preset.name) {
            return Err(problem);
        }
        super::model::validate(&preset.values).map_err(|p| {
            format!("The preset was not saved: {p}. Correct the field and save again.")
        })?;
        preset.name = preset.name.trim().to_string();
        let file = self.write(&preset)?;
        self.entries.push(Entry {
            preset,
            builtin: false,
            file,
        });
        Ok(())
    }

    pub fn rename(&mut self, kind: PresetKind, old: &str, new: &str) -> Result<(), String> {
        let i = self.index(kind, old)?;
        if self.entries[i].builtin {
            return Err(crate::help::ui_text("presets.readonly").to_string());
        }
        if !self.entries[i].preset.name.eq_ignore_ascii_case(new.trim()) {
            if let Some(problem) = self.new_name_problem(kind, new) {
                return Err(problem);
            }
        } else if let Some(problem) = name_problem(new) {
            return Err(problem);
        }
        let mut preset = self.entries[i].preset.clone();
        preset.name = new.trim().to_string();
        let old_file = self.entries[i].file.clone();
        let file = self.write(&preset)?;
        if let Some(old_file) = old_file {
            std::fs::remove_file(&old_file).map_err(|e| io_problem("remove the old", &e))?;
        }
        self.entries[i] = Entry {
            preset,
            builtin: false,
            file,
        };
        Ok(())
    }

    /// Copies a preset (built-in or own) as a new user preset "<name> copy"; returns its name.
    pub fn duplicate(&mut self, kind: PresetKind, name: &str) -> Result<String, String> {
        let i = self.index(kind, name)?;
        let mut copy = self.entries[i].preset.clone();
        let base = format!("{} copy", copy.name);
        let mut candidate = base.clone();
        let mut n = 2;
        while self.find(kind, &candidate).is_some() {
            candidate = format!("{base} {n}");
            n += 1;
        }
        copy.name = candidate
            .chars()
            .take(super::model::MAX_NAME_CHARS)
            .collect();
        let new_name = copy.name.clone();
        self.save_new(copy)?;
        Ok(new_name)
    }

    pub fn delete(&mut self, kind: PresetKind, name: &str) -> Result<(), String> {
        let i = self.index(kind, name)?;
        if self.entries[i].builtin {
            return Err(crate::help::ui_text("presets.readonly").to_string());
        }
        if let Some(file) = &self.entries[i].file {
            std::fs::remove_file(file).map_err(|e| io_problem("delete", &e))?;
        }
        self.entries.remove(i);
        Ok(())
    }

    /// Writes one preset to `path` (any preset, built-ins included).
    pub fn export(&self, kind: PresetKind, name: &str, path: &Path) -> Result<(), String> {
        let i = self.index(kind, name)?;
        project_store::atomic_write::atomic_write(path, to_toml(&self.entries[i].preset).as_bytes())
            .map_err(|e| io_problem("export", &e))
    }

    /// Reads a preset file and adds it as a user preset; returns its kind and name. A name
    /// already in use gets " (imported)" appended.
    pub fn import(&mut self, path: &Path) -> Result<(PresetKind, String), String> {
        let source = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into());
        let text = std::fs::read_to_string(path).map_err(|e| {
            format!("Could not read '{source}' ({e}). Choose a StokesFOAM preset file (.toml).")
        })?;
        let mut preset = parse(&text, &source).map_err(|e| e.to_string())?;
        if self.find(preset.kind(), &preset.name).is_some() {
            let base: String = preset.name.chars().take(28).collect();
            let mut candidate = format!("{base} (imported)");
            let mut n = 2;
            while self.find(preset.kind(), &candidate).is_some() {
                candidate = format!("{base} (imported {n})");
                n += 1;
            }
            preset.name = candidate;
        }
        let out = (preset.kind(), preset.name.clone());
        self.save_new(preset)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::{InletValues, PresetValues};
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "stokesfoam-presets-{tag}-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn inlet(name: &str, v: f64) -> Preset {
        Preset {
            name: name.into(),
            description: String::new(),
            values: PresetValues::Inlet(InletValues {
                turbulence_intensity_percent: Some(v),
            }),
        }
    }

    #[test]
    fn test_builtins_parse_and_cover_every_kind() {
        let lib = PresetLibrary::builtin_only();
        let names = |k| {
            lib.of_kind(k)
                .iter()
                .map(|e| e.preset.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(PresetKind::Mesh),
            ["Coarse", "Medium", "Fine", "Fine + layers"]
        );
        assert_eq!(
            names(PresetKind::Numerics),
            ["Robust start", "Standard", "Accurate"]
        );
        assert_eq!(
            names(PresetKind::Inlet),
            ["Low (1%)", "Medium (5%)", "High (10%)"]
        );
        assert_eq!(
            names(PresetKind::Run),
            ["Quick look", "Converged", "Tight convergence"]
        );
        assert!(lib.entries.iter().all(|e| e.builtin));
    }

    #[test]
    fn test_builtins_are_read_only() {
        let mut lib = PresetLibrary::builtin_only();
        assert!(lib.delete(PresetKind::Mesh, "Fine").is_err());
        assert!(lib.rename(PresetKind::Mesh, "Fine", "Mine").is_err());
        assert!(lib.find(PresetKind::Mesh, "Fine").is_some());
    }

    #[test]
    fn test_user_presets_persist_rename_duplicate_delete() {
        let dir = temp_dir("crud");
        let mut lib = PresetLibrary::with_dir(dir.clone());
        lib.save_new(inlet("Gusty", 7.5)).unwrap();
        assert!(
            lib.save_new(inlet("gusty", 3.0)).is_err(),
            "names are unique per kind"
        );
        let again = PresetLibrary::with_dir(dir.clone());
        assert_eq!(
            again.find(PresetKind::Inlet, "Gusty").unwrap().preset,
            inlet("Gusty", 7.5)
        );

        lib.rename(PresetKind::Inlet, "Gusty", "Windy").unwrap();
        let copy = lib.duplicate(PresetKind::Inlet, "Windy").unwrap();
        assert_eq!(copy, "Windy copy");
        lib.delete(PresetKind::Inlet, "Windy").unwrap();
        let again = PresetLibrary::with_dir(dir.clone());
        assert!(again.find(PresetKind::Inlet, "Windy").is_none());
        assert!(again.find(PresetKind::Inlet, "Windy copy").is_some());
        assert!(again.load_problems.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_export_import_round_trip() {
        let dir = temp_dir("io");
        let mut lib = PresetLibrary::with_dir(dir.join("a"));
        lib.save_new(inlet("Gusty", 7.5)).unwrap();
        let file = dir.join("gusty.toml");
        lib.export(PresetKind::Inlet, "Gusty", &file).unwrap();

        let mut other = PresetLibrary::with_dir(dir.join("b"));
        let (kind, name) = other.import(&file).unwrap();
        assert_eq!((kind, name.as_str()), (PresetKind::Inlet, "Gusty"));
        assert_eq!(other.find(kind, &name).unwrap().preset, inlet("Gusty", 7.5));
        // Importing it again keeps both.
        let (_, name) = other.import(&file).unwrap();
        assert_eq!(name, "Gusty (imported)");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_malformed_user_file_is_a_named_problem_not_a_crash() {
        let dir = temp_dir("bad");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("inlet-broken.toml"),
            "name = 'Broken'\nkind = 'inlet'\n[inlet]\nturbulence_intensity_percent = -2\n",
        )
        .unwrap();
        let lib = PresetLibrary::with_dir(dir.clone());
        assert_eq!(lib.load_problems.len(), 1);
        let text = lib.load_problems[0].to_string();
        assert!(text.contains("inlet-broken.toml"), "{text}");
        assert!(text.contains("turbulence_intensity_percent"), "{text}");
        assert_eq!(
            lib.of_kind(PresetKind::Inlet).len(),
            3,
            "built-ins still load"
        );

        let mut lib = lib;
        let e = lib.import(&dir.join("inlet-broken.toml")).unwrap_err();
        assert!(
            e.starts_with("Preset 'inlet-broken.toml' was not loaded"),
            "{e}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
