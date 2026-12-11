//! Finding ParaView (Settings > ParaView): on Windows under Program Files, through the
//! registry's App Paths and Uninstall keys and on `PATH`; inside every WSL2 distribution
//! (`paraview`, `pvpython`, `pvbatch`, and OpenFOAM's `paraFoam` wrapper with the chosen
//! OpenFOAM environment loaded); or at a path the user picked. The version is read from
//! `pvpython --version` (falling back to the install folder's name).
//!
//! Everything that touches the system goes through [`ParaViewProbe`], so the screen and its
//! tests drive the very same logic with fixtures. The real probe ([`SystemProbe`]) starts
//! every program with an argument list; the WSL probe is a fixed script whose only inputs
//! (the OpenFOAM environment file and a picked folder) are positional parameters.

use crate::version::{Capabilities, ParaViewVersion};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where a ParaView lives.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum InstallLocation {
    /// On this computer (Windows): the folder holding `paraview.exe`.
    Native { bin_dir: PathBuf },
    /// Inside a WSL2 distribution: the Linux folder holding `paraview` (its windows appear
    /// through WSLg on Windows 11).
    Wsl {
        distribution: String,
        bin_dir: String,
    },
}

/// How an installation was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InstallSource {
    ProgramFiles,
    Registry,
    Path,
    Wsl,
    /// Added with "Browse…".
    UserPicked,
}

impl InstallSource {
    pub fn label(self) -> &'static str {
        match self {
            InstallSource::ProgramFiles => "Program Files",
            InstallSource::Registry => "registry",
            InstallSource::Path => "PATH",
            InstallSource::Wsl => "WSL2",
            InstallSource::UserPicked => "added with Browse…",
        }
    }
}

/// The ParaView programs StokesFOAM starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    /// The GUI.
    ParaView,
    /// The Python interpreter with ParaView loaded (CGNS export, validation).
    PvPython,
    /// The batch (offscreen) interpreter (image rendering).
    PvBatch,
}

impl Program {
    pub fn base_name(self) -> &'static str {
        match self {
            Program::ParaView => "paraview",
            Program::PvPython => "pvpython",
            Program::PvBatch => "pvbatch",
        }
    }

    /// The file name on this computer (`paraview.exe` on Windows).
    pub fn native_file_name(self) -> String {
        format!("{}{}", self.base_name(), std::env::consts::EXE_SUFFIX)
    }
}

/// One ParaView installation.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ParaViewInstall {
    pub location: InstallLocation,
    pub source: InstallSource,
    /// `None` when it could not be read (the installation is still usable).
    pub version: Option<ParaViewVersion>,
    #[serde(default)]
    pub has_pvpython: bool,
    #[serde(default)]
    pub has_pvbatch: bool,
    /// WSL only: OpenFOAM's `paraFoam` wrapper is on the PATH once the chosen OpenFOAM
    /// environment is loaded.
    #[serde(default)]
    pub has_para_foam: bool,
}

impl ParaViewInstall {
    /// The program's path in the installation's own path space.
    pub fn program_path(&self, program: Program) -> String {
        match &self.location {
            InstallLocation::Native { bin_dir } => bin_dir
                .join(program.native_file_name())
                .to_string_lossy() // path-ok: passed to Command, never logged
                .into_owned(),
            InstallLocation::Wsl { bin_dir, .. } => {
                format!("{}/{}", bin_dir.trim_end_matches('/'), program.base_name())
            }
        }
    }

    pub fn has(&self, program: Program) -> bool {
        match program {
            Program::ParaView => true,
            Program::PvPython => self.has_pvpython,
            Program::PvBatch => self.has_pvbatch,
        }
    }

    /// "ParaView 5.12.0" or "ParaView (version unknown)".
    pub fn version_text(&self) -> String {
        match self.version {
            Some(v) => format!("ParaView {v}"),
            None => "ParaView (version unknown)".to_string(),
        }
    }

    /// Where it is, for the settings list: "Windows: C:\…\bin" / "WSL2 Ubuntu: /usr/bin".
    pub fn place(&self) -> String {
        match &self.location {
            InstallLocation::Native { bin_dir } => {
                format!("Windows: {}", bin_dir.display()) // path-ok: shown to the user on their own screen
            }
            InstallLocation::Wsl {
                distribution,
                bin_dir,
            } => format!("WSL2 {distribution}: {bin_dir}"),
        }
    }

    /// "ParaView 5.12.0 — Windows: C:\Program Files\ParaView 5.12.0\bin".
    pub fn display(&self) -> String {
        format!("{} — {}", self.version_text(), self.place())
    }

    /// The short chip text: "ParaView 5.12.0 (Windows)".
    pub fn chip(&self) -> String {
        let place = match &self.location {
            InstallLocation::Native { .. } => "Windows".to_string(),
            InstallLocation::Wsl { distribution, .. } => format!("WSL2 {distribution}"),
        };
        format!("{} ({place})", self.version_text())
    }

    pub fn same_place(&self, other: &ParaViewInstall) -> bool {
        match (&self.location, &other.location) {
            (InstallLocation::Native { bin_dir: a }, InstallLocation::Native { bin_dir: b }) => {
                same_native_dir(a, b)
            }
            (
                InstallLocation::Wsl {
                    distribution: d1,
                    bin_dir: b1,
                },
                InstallLocation::Wsl {
                    distribution: d2,
                    bin_dir: b2,
                },
            ) => {
                d1.eq_ignore_ascii_case(d2) && b1.trim_end_matches('/') == b2.trim_end_matches('/')
            }
            _ => false,
        }
    }

    pub fn capabilities(&self) -> Capabilities {
        Capabilities::for_install(self.version, self.has_pvpython && self.has_pvbatch)
    }

    pub fn is_wsl(&self) -> bool {
        matches!(self.location, InstallLocation::Wsl { .. })
    }
}

/// Windows paths compare case-insensitively and ignore a trailing separator.
fn same_native_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        p.to_string_lossy() // path-ok: compared only
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
            .to_ascii_lowercase()
    };
    norm(a) == norm(b)
}

/// Everything that touches the system.
pub trait ParaViewProbe: Send + Sync {
    /// `paraview` executables at this computer's standard places, with how each was found
    /// (Program Files, registry, PATH). May contain duplicates and paths that do not exist.
    fn native_candidates(&self) -> Vec<(PathBuf, InstallSource)>;
    fn exists(&self, path: &Path) -> bool;
    /// The first line `<exe> --version` printed, or `None`.
    fn version_output(&self, exe: &Path) -> Option<String>;
    /// The WSL2 distributions (`Err` names why they could not be listed).
    fn wsl_distributions(&self) -> Result<Vec<String>, String>;
    /// The output of [`WSL_PROBE_SCRIPT`] in `distribution`, with `openfoam_bashrc` loaded
    /// first (if given) and `bin_dir` searched first (if given).
    fn wsl_probe(
        &self,
        distribution: &str,
        openfoam_bashrc: Option<&str>,
        bin_dir: Option<&str>,
    ) -> Result<String, String>;
}

/// The fixed WSL probe (bash). `$1`: an OpenFOAM environment file to load first (may be
/// empty), `$2`: a folder to search first (may be empty). Prints `BIN\t<name>\t<path>` per
/// program and `VERSION\t<first line of pvpython --version>`.
pub const WSL_PROBE_SCRIPT: &str = r#"__sf_env="$1"; __sf_bin="$2"; set --; if [ -n "$__sf_env" ] && [ -f "$__sf_env" ]; then . "$__sf_env" >/dev/null 2>&1; fi; if [ -n "$__sf_bin" ]; then PATH="$__sf_bin:$PATH"; fi; for __sf_p in paraview pvpython pvbatch paraFoam; do printf 'BIN\t%s\t%s\n' "$__sf_p" "$(command -v "$__sf_p" 2>/dev/null)"; done; __sf_v=""; if command -v pvpython >/dev/null 2>&1; then __sf_v=$(pvpython --version 2>/dev/null | head -n 1); fi; if [ -z "$__sf_v" ] && command -v pvbatch >/dev/null 2>&1; then __sf_v=$(pvbatch --version 2>/dev/null | head -n 1); fi; printf 'VERSION\t%s\n' "$__sf_v""#;

/// `$0` for the probe.
pub const WSL_PROBE_NAME: &str = "stokesfoam-paraview-probe";

/// The `wsl.exe` arguments that run the probe: the script is fixed; the environment file and
/// folder are separate arguments after it, never part of its text.
pub fn wsl_probe_argv(
    distribution: &str,
    openfoam_bashrc: Option<&str>,
    bin_dir: Option<&str>,
) -> Vec<String> {
    vec![
        "-d".to_string(),
        distribution.to_string(),
        "--exec".to_string(),
        "bash".to_string(),
        "-c".to_string(),
        WSL_PROBE_SCRIPT.to_string(),
        WSL_PROBE_NAME.to_string(),
        openfoam_bashrc.unwrap_or("").to_string(),
        bin_dir.unwrap_or("").to_string(),
    ]
}

/// What the WSL probe printed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WslProbeOutput {
    pub paraview: Option<String>,
    pub pvpython: Option<String>,
    pub pvbatch: Option<String>,
    pub para_foam: Option<String>,
    pub version: Option<ParaViewVersion>,
}

pub fn parse_wsl_probe(text: &str) -> WslProbeOutput {
    let mut out = WslProbeOutput::default();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let mut parts = line.splitn(3, '\t');
        match (parts.next(), parts.next(), parts.next()) {
            (Some("BIN"), Some(name), Some(path)) => {
                let path = path.trim();
                let path = (!path.is_empty() && path.starts_with('/')).then(|| path.to_string());
                match name {
                    "paraview" => out.paraview = path,
                    "pvpython" => out.pvpython = path,
                    "pvbatch" => out.pvbatch = path,
                    "paraFoam" => out.para_foam = path,
                    _ => {}
                }
            }
            (Some("VERSION"), Some(v), None) => out.version = ParaViewVersion::parse(v),
            _ => {}
        }
    }
    out
}

impl WslProbeOutput {
    /// The installation this output describes, if `paraview` (or at least pvpython) exists.
    pub fn install(&self, distribution: &str, source: InstallSource) -> Option<ParaViewInstall> {
        let any = self
            .paraview
            .as_ref()
            .or(self.pvpython.as_ref())
            .or(self.pvbatch.as_ref())?;
        let bin_dir = any
            .rsplit_once('/')
            .map(|(dir, _)| if dir.is_empty() { "/" } else { dir })
            .unwrap_or("/")
            .to_string();
        let in_bin = |p: &Option<String>| {
            p.as_ref()
                .is_some_and(|p| p.rsplit_once('/').map(|(d, _)| d) == Some(bin_dir.as_str()))
        };
        self.paraview.as_ref()?;
        Some(ParaViewInstall {
            location: InstallLocation::Wsl {
                distribution: distribution.to_string(),
                bin_dir: bin_dir.clone(),
            },
            source,
            version: self.version,
            has_pvpython: in_bin(&self.pvpython),
            has_pvbatch: in_bin(&self.pvbatch),
            has_para_foam: self.para_foam.is_some(),
        })
    }
}

/// One distribution's result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WslResult {
    pub distribution: String,
    /// The ParaView found there (`Ok(None)`: none), or why it could not be looked in.
    pub install: Result<Option<ParaViewInstall>, String>,
}

/// What one detection pass found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detection {
    pub native: Vec<ParaViewInstall>,
    pub wsl: Vec<WslResult>,
    /// Why WSL could not be looked in at all (WSL not installed, …); not an error for a user
    /// with a Windows ParaView.
    pub wsl_problem: Option<String>,
}

impl Detection {
    pub fn installs(&self) -> Vec<ParaViewInstall> {
        let mut all = self.native.clone();
        all.extend(
            self.wsl
                .iter()
                .filter_map(|w| w.install.as_ref().ok().cloned().flatten()),
        );
        all
    }

    /// The installation chosen when the user has chosen none: the newest Windows ParaView,
    /// else the newest WSL one (Windows ParaView opens a Windows case without WSLg).
    pub fn default_choice(&self) -> Option<ParaViewInstall> {
        let newest = |list: Vec<ParaViewInstall>| list.into_iter().max_by_key(|i| i.version);
        newest(self.native.clone()).or_else(|| {
            newest(
                self.wsl
                    .iter()
                    .filter_map(|w| w.install.as_ref().ok().cloned().flatten())
                    .collect(),
            )
        })
    }
}

/// Checks one native `paraview` executable and reads its version.
pub fn check_native(
    probe: &dyn ParaViewProbe,
    exe: &Path,
    source: InstallSource,
) -> Option<ParaViewInstall> {
    if !probe.exists(exe) {
        return None;
    }
    let bin_dir = exe.parent()?.to_path_buf();
    let pvpython = bin_dir.join(Program::PvPython.native_file_name());
    let pvbatch = bin_dir.join(Program::PvBatch.native_file_name());
    let has_pvpython = probe.exists(&pvpython);
    let has_pvbatch = probe.exists(&pvbatch);
    // pvpython is a console program on every platform; `paraview.exe` on Windows is a GUI
    // program whose output cannot be read. The install folder's own name is the fallback.
    let version = has_pvpython
        .then(|| probe.version_output(&pvpython))
        .flatten()
        .and_then(|o| ParaViewVersion::parse(&o))
        .or_else(|| {
            exe.ancestors()
                .filter_map(|a| a.file_name())
                .find_map(|n| ParaViewVersion::parse(&n.to_string_lossy()))
        })
        .or_else(|| {
            (!cfg!(windows))
                .then(|| probe.version_output(exe))
                .flatten()
                .and_then(|o| ParaViewVersion::parse(&o))
        });
    Some(ParaViewInstall {
        location: InstallLocation::Native { bin_dir },
        source,
        version,
        has_pvpython,
        has_pvbatch,
        has_para_foam: false,
    })
}

/// A full detection pass. `openfoam_bashrc(distribution)` names the chosen OpenFOAM
/// environment in that distribution (so `paraFoam` and a ThirdParty ParaView are found).
pub fn detect(
    probe: &dyn ParaViewProbe,
    openfoam_bashrc: &dyn Fn(&str) -> Option<String>,
) -> Detection {
    let mut native: Vec<ParaViewInstall> = Vec::new();
    for (exe, source) in probe.native_candidates() {
        if let Some(found) = check_native(probe, &exe, source) {
            if !native.iter().any(|n| n.same_place(&found)) {
                native.push(found);
            }
        }
    }
    let (wsl, wsl_problem) = match probe.wsl_distributions() {
        Ok(distributions) => (
            distributions
                .into_iter()
                .map(|d| {
                    let bashrc = openfoam_bashrc(&d);
                    let install = probe
                        .wsl_probe(&d, bashrc.as_deref(), None)
                        .map(|out| parse_wsl_probe(&out).install(&d, InstallSource::Wsl));
                    WslResult {
                        distribution: d,
                        install,
                    }
                })
                .collect(),
            None,
        ),
        Err(problem) => (Vec::new(), Some(problem)),
    };
    Detection {
        native,
        wsl,
        wsl_problem,
    }
}

/// Why a picked path is not a usable ParaView.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickError {
    /// No `paraview` in it, its `bin` folder, or as the file itself.
    NotParaView,
    /// It is in WSL, and the probe there failed.
    WslFailed { distribution: String, why: String },
}

impl std::fmt::Display for PickError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PickError::NotParaView => f.write_str(
                "That is not a ParaView installation: no paraview program was found in it or in \
                 its bin folder. Choose paraview.exe, or the ParaView folder that contains bin.",
            ),
            PickError::WslFailed { distribution, why } => write!(
                f,
                "That folder could not be checked in WSL2 distribution '{distribution}' ({why}). \
                 Make sure it starts with 'wsl -d {distribution}', then choose Browse… again."
            ),
        }
    }
}

/// Resolves what the user picked with "Browse…": `paraview(.exe)` itself, its `bin` folder,
/// or the installation folder that contains `bin` — on this computer, or under
/// `\\wsl.localhost\<distribution>\…`.
pub fn check_picked(
    probe: &dyn ParaViewProbe,
    picked: &Path,
) -> Result<ParaViewInstall, PickError> {
    if let Ok((distribution, linux)) = wsl2_bridge::installation::wsl_unc_to_distro_path(picked) {
        let linux = linux.trim_end_matches('/');
        let mut candidates = Vec::new();
        if let Some(dir) = linux.strip_suffix("/paraview") {
            candidates.push(if dir.is_empty() {
                "/".to_string()
            } else {
                dir.to_string()
            });
        } else {
            candidates.push(format!("{linux}/bin"));
            candidates.push(linux.to_string());
        }
        let mut last = Err(PickError::NotParaView);
        for dir in candidates {
            match probe.wsl_probe(&distribution, None, Some(&dir)) {
                Ok(out) => {
                    let parsed = parse_wsl_probe(&out);
                    if let Some(install) = parsed.install(&distribution, InstallSource::UserPicked)
                    {
                        if matches!(&install.location, InstallLocation::Wsl { bin_dir, .. } if *bin_dir == dir)
                        {
                            return Ok(install);
                        }
                    }
                }
                Err(why) => {
                    last = Err(PickError::WslFailed {
                        distribution: distribution.clone(),
                        why,
                    })
                }
            }
        }
        return last;
    }
    let exe_name = Program::ParaView.native_file_name();
    let is_exe = picked
        .file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&exe_name));
    let candidates = if is_exe {
        vec![picked.to_path_buf()]
    } else {
        vec![picked.join("bin").join(&exe_name), picked.join(&exe_name)]
    };
    candidates
        .iter()
        .find_map(|exe| check_native(probe, exe, InstallSource::UserPicked))
        .ok_or(PickError::NotParaView)
}

/// Re-checks a saved installation where it is (the "Verify" button). `Err` names the problem
/// and the next action.
pub fn verify(
    probe: &dyn ParaViewProbe,
    install: &ParaViewInstall,
    openfoam_bashrc: Option<&str>,
) -> Result<ParaViewInstall, String> {
    match &install.location {
        InstallLocation::Native { bin_dir } => {
            check_native(
                probe,
                &bin_dir.join(Program::ParaView.native_file_name()),
                install.source,
            )
            .ok_or_else(|| {
                format!(
                    "ParaView is no longer at {}. Reinstall it, or choose another \
                         installation in Settings > ParaView.",
                    bin_dir.display() // path-ok: the user's own install folder, on screen
                )
            })
        }
        InstallLocation::Wsl {
            distribution,
            bin_dir,
        } => {
            let out = probe
                .wsl_probe(distribution, openfoam_bashrc, Some(bin_dir))
                .map_err(|why| {
                    format!(
                        "WSL2 distribution '{distribution}' could not be reached ({why}). Start \
                         it with 'wsl -d {distribution}', then choose Verify again."
                    )
                })?;
            parse_wsl_probe(&out)
                .install(distribution, install.source)
                .filter(|i| i.same_place(install))
                .ok_or_else(|| {
                    format!(
                        "ParaView is no longer at {bin_dir} in WSL2 distribution \
                         '{distribution}'. Install it there again (for example 'sudo apt \
                         install paraview'), or choose another installation."
                    )
                })
        }
    }
}

/// `paraview.exe` paths from Program Files sub-folder names (`ParaView 5.12.0`, …).
pub fn program_files_candidates(program_files: &Path, entries: &[String]) -> Vec<PathBuf> {
    entries
        .iter()
        .filter(|name| name.to_ascii_lowercase().starts_with("paraview"))
        .map(|name| {
            program_files
                .join(name)
                .join("bin")
                .join(Program::ParaView.native_file_name())
        })
        .collect()
}

/// Every directory of a `PATH` value that holds `paraview(.exe)`.
pub fn path_candidates(path_var: &std::ffi::OsStr) -> Vec<PathBuf> {
    std::env::split_paths(path_var)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(Program::ParaView.native_file_name()))
        .collect()
}

/// One registry key's values, from `reg query` output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegKey {
    pub key: String,
    pub values: Vec<(String, String)>,
}

impl RegKey {
    pub fn value(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Parses `reg query` output: `HKEY_…` key lines, each followed by indented
/// `<name>    REG_<type>    <value>` lines.
pub fn parse_reg_query(text: &str) -> Vec<RegKey> {
    let mut keys: Vec<RegKey> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with("HKEY_") {
            keys.push(RegKey {
                key: line.trim().to_string(),
                values: Vec::new(),
            });
        } else if line.starts_with(' ') || line.starts_with('\t') {
            let Some(key) = keys.last_mut() else { continue };
            let trimmed = line.trim_start();
            let Some(type_at) = trimmed.find("    REG_") else {
                continue;
            };
            let name = trimmed[..type_at].trim().to_string();
            let after = trimmed[type_at + 4..].trim_start();
            let value = after
                .split_once("    ")
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_default();
            key.values.push((name, value));
        }
    }
    keys
}

/// `paraview.exe` paths a registry key names: App Paths' `(Default)`, an Uninstall key's
/// `InstallLocation` (+ `bin\paraview.exe`) or `DisplayIcon` (an `.exe`, maybe with `,0`).
pub fn registry_candidates(keys: &[RegKey]) -> Vec<PathBuf> {
    let exe = Program::ParaView.native_file_name();
    let mut out = Vec::new();
    for key in keys {
        let display = key.value("DisplayName").unwrap_or("");
        let is_app_path = key.key.to_ascii_lowercase().contains("app paths");
        if !is_app_path && !display.to_ascii_lowercase().contains("paraview") {
            continue;
        }
        if let Some(default) = key.value("(Default)") {
            out.push(PathBuf::from(default.trim_matches('"')));
        }
        if let Some(location) = key.value("InstallLocation") {
            let location = location.trim_matches('"').trim_end_matches(['\\', '/']);
            if !location.is_empty() {
                out.push(PathBuf::from(location).join("bin").join(&exe));
            }
        }
        if let Some(icon) = key.value("DisplayIcon") {
            let icon = icon.split(',').next().unwrap_or("").trim_matches('"');
            // The registry is Windows-only: the icon names `paraview.exe` there.
            if icon.to_ascii_lowercase().ends_with("paraview.exe") {
                out.push(PathBuf::from(icon));
            }
        }
    }
    out
}

/// The real probe.
#[derive(Default)]
pub struct SystemProbe;

/// How long a version or WSL probe may take (a cold WSL2 boot is the slow case).
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(60);

/// Runs `command` (stdout captured, stdin and stderr closed), killing it after `timeout`.
pub fn output_within(
    mut command: std::process::Command,
    timeout: Duration,
) -> Option<std::process::Output> {
    use std::process::Stdio;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::launch::hide_console(&mut command);
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stdout, &mut buf);
        buf
    });
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = reader.join().unwrap_or_default();
                return Some(std::process::Output {
                    status,
                    stdout,
                    stderr: Vec::new(),
                });
            }
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(50))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

impl ParaViewProbe for SystemProbe {
    fn native_candidates(&self) -> Vec<(PathBuf, InstallSource)> {
        let mut out: Vec<(PathBuf, InstallSource)> = Vec::new();
        #[cfg(windows)]
        {
            for var in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
                let Some(dir) = std::env::var_os(var).map(PathBuf::from) else {
                    continue;
                };
                let entries: Vec<String> = std::fs::read_dir(&dir)
                    .map(|d| {
                        d.filter_map(Result::ok)
                            .map(|e| e.file_name().to_string_lossy().into_owned()) // path-ok: folder names
                            .collect()
                    })
                    .unwrap_or_default();
                out.extend(
                    program_files_candidates(&dir, &entries)
                        .into_iter()
                        .map(|p| (p, InstallSource::ProgramFiles)),
                );
            }
            for key in windows_registry::QUERIES {
                if let Some(text) = windows_registry::query(key) {
                    let keys = parse_reg_query(&text);
                    // A search returns matching keys only; read each one's values in full.
                    let mut full = Vec::new();
                    for k in keys {
                        if k.key.to_ascii_lowercase().contains("app paths") {
                            full.push(k);
                        } else if let Some(text) = windows_registry::read_key(&k.key) {
                            full.extend(parse_reg_query(&text));
                        }
                    }
                    out.extend(
                        registry_candidates(&full)
                            .into_iter()
                            .map(|p| (p, InstallSource::Registry)),
                    );
                }
            }
        }
        if let Some(path) = std::env::var_os("PATH") {
            out.extend(
                path_candidates(&path)
                    .into_iter()
                    .map(|p| (p, InstallSource::Path)),
            );
        }
        out
    }

    fn exists(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn version_output(&self, exe: &Path) -> Option<String> {
        let mut command = std::process::Command::new(exe);
        command.arg("--version");
        let out = output_within(command, PROBE_TIMEOUT)?;
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .find(|l| !l.trim().is_empty())
            .map(str::to_string)
    }

    fn wsl_distributions(&self) -> Result<Vec<String>, String> {
        use wsl2_bridge::installation::InstallationProbe;
        if !cfg!(windows) {
            return Ok(Vec::new());
        }
        wsl2_bridge::installation::WslProbe
            .distributions()
            .map_err(|e| e.to_string())
    }

    fn wsl_probe(
        &self,
        distribution: &str,
        openfoam_bashrc: Option<&str>,
        bin_dir: Option<&str>,
    ) -> Result<String, String> {
        let mut command = std::process::Command::new("wsl.exe");
        for a in wsl_probe_argv(distribution, openfoam_bashrc, bin_dir) {
            command.arg(a);
        }
        let out = output_within(command, PROBE_TIMEOUT)
            .ok_or_else(|| "it did not answer within a minute".to_string())?;
        if out.status.code() == Some(wsl2_bridge::WSL_UNREACHABLE_EXIT_CODE) {
            return Err("it could not be started".to_string());
        }
        Ok(wsl2_bridge::installation::decode_wsl_text(&out.stdout))
    }
}

#[cfg(windows)]
mod windows_registry {
    /// The searches run (`reg query <key> /s /f ParaView /d`, or `/ve` for App Paths).
    pub const QUERIES: [&str; 5] = [
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\paraview.exe",
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\paraview.exe",
    ];

    fn run(args: &[&str]) -> Option<String> {
        let mut command = std::process::Command::new("reg.exe");
        command.args(args);
        let out = super::output_within(command, std::time::Duration::from_secs(20))?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    pub fn query(key: &str) -> Option<String> {
        if key.to_ascii_lowercase().contains("app paths") {
            run(&["query", key, "/ve"])
        } else {
            run(&["query", key, "/s", "/f", "ParaView", "/d"])
        }
    }

    pub fn read_key(key: &str) -> Option<String> {
        run(&["query", key])
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A fixture probe: files that exist, version outputs, WSL distributions and outputs.
    pub struct FixtureProbe {
        pub candidates: Vec<(PathBuf, InstallSource)>,
        pub files: Vec<PathBuf>,
        pub versions: HashMap<PathBuf, String>,
        pub distributions: Result<Vec<String>, String>,
        pub wsl: HashMap<String, Result<String, String>>,
    }

    impl Default for FixtureProbe {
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

    impl ParaViewProbe for FixtureProbe {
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
        fn wsl_probe(
            &self,
            distribution: &str,
            _bashrc: Option<&str>,
            bin_dir: Option<&str>,
        ) -> Result<String, String> {
            let key = match bin_dir {
                Some(b) => format!("{distribution}|{b}"),
                None => distribution.to_string(),
            };
            self.wsl
                .get(&key)
                .cloned()
                .unwrap_or_else(|| Ok(String::new()))
        }
    }

    pub const UBUNTU_PROBE: &str = "BIN\tparaview\t/usr/bin/paraview\nBIN\tpvpython\t/usr/bin/pvpython\nBIN\tpvbatch\t/usr/bin/pvbatch\nBIN\tparaFoam\t/usr/lib/openfoam/openfoam2406/bin/paraFoam\nVERSION\tparaview version 5.11.2\n";

    fn win_bin(v: &str) -> PathBuf {
        PathBuf::from(format!(r"C:\Program Files\ParaView {v}")).join("bin")
    }

    pub fn fixture() -> FixtureProbe {
        let exe = |v: &str, p: Program| win_bin(v).join(p.native_file_name());
        let mut probe = FixtureProbe {
            candidates: vec![
                (
                    exe("5.12.0", Program::ParaView),
                    InstallSource::ProgramFiles,
                ),
                (exe("5.12.0", Program::ParaView), InstallSource::Registry),
                (
                    exe("5.10.1", Program::ParaView),
                    InstallSource::ProgramFiles,
                ),
                (
                    PathBuf::from(r"C:\nowhere\paraview.exe"),
                    InstallSource::Path,
                ),
            ],
            files: vec![
                exe("5.12.0", Program::ParaView),
                exe("5.12.0", Program::PvPython),
                exe("5.12.0", Program::PvBatch),
                exe("5.10.1", Program::ParaView),
            ],
            distributions: Ok(vec!["Ubuntu".into(), "docker-desktop".into()]),
            ..FixtureProbe::default()
        };
        probe.versions.insert(
            exe("5.12.0", Program::PvPython),
            "paraview version 5.12.0".into(),
        );
        probe.wsl.insert("Ubuntu".into(), Ok(UBUNTU_PROBE.into()));
        probe
            .wsl
            .insert("docker-desktop".into(), Err("it has no bash".into()));
        probe
    }

    #[test]
    fn test_detects_windows_and_wsl_installs_without_duplicates() {
        let d = detect(&fixture(), &|_| None);
        assert_eq!(d.native.len(), 2, "{:?}", d.native);
        let v512 = &d.native[0];
        assert_eq!(v512.version, Some(ParaViewVersion::new(5, 12, 0)));
        assert!(v512.has_pvpython && v512.has_pvbatch);
        assert_eq!(v512.source, InstallSource::ProgramFiles);
        // Read from the folder name: no pvpython there.
        let v510 = &d.native[1];
        assert_eq!(v510.version, Some(ParaViewVersion::new(5, 10, 1)));
        assert!(!v510.has_pvpython);
        assert!(v510.capabilities().batch.is_err());

        assert_eq!(d.wsl.len(), 2);
        let ubuntu = d.wsl[0].install.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(
            ubuntu.location,
            InstallLocation::Wsl {
                distribution: "Ubuntu".into(),
                bin_dir: "/usr/bin".into()
            }
        );
        assert!(ubuntu.has_para_foam && ubuntu.has_pvpython);
        assert_eq!(ubuntu.program_path(Program::PvBatch), "/usr/bin/pvbatch");
        assert!(d.wsl[1].install.is_err());
        assert_eq!(d.installs().len(), 3);
        assert_eq!(d.default_choice().unwrap().version, v512.version);
        assert!(ubuntu.display().contains("WSL2 Ubuntu: /usr/bin"));
        assert_eq!(ubuntu.chip(), "ParaView 5.11.2 (WSL2 Ubuntu)");
    }

    #[test]
    fn test_none_installed_is_an_empty_detection_not_an_error() {
        let probe = FixtureProbe {
            distributions: Err("WSL is not installed".into()),
            ..FixtureProbe::default()
        };
        let d = detect(&probe, &|_| None);
        assert!(d.installs().is_empty());
        assert!(d.default_choice().is_none());
        assert_eq!(d.wsl_problem.as_deref(), Some("WSL is not installed"));
    }

    #[test]
    fn test_wsl_probe_argv_keeps_inputs_out_of_the_script() {
        let argv = wsl_probe_argv("Ubuntu", Some("/opt/of; rm -rf /"), Some("/x $(y)"));
        assert_eq!(argv[5], WSL_PROBE_SCRIPT);
        assert!(!WSL_PROBE_SCRIPT.contains("rm -rf"));
        assert_eq!(argv[7], "/opt/of; rm -rf /");
        assert_eq!(argv[8], "/x $(y)");
        assert_eq!(&argv[..5], ["-d", "Ubuntu", "--exec", "bash", "-c"]);
    }

    #[test]
    fn test_parse_wsl_probe_without_paraview() {
        let out = parse_wsl_probe("BIN\tparaview\t\nBIN\tpvpython\t\nVERSION\t\n");
        assert_eq!(out, WslProbeOutput::default());
        assert!(out.install("Ubuntu", InstallSource::Wsl).is_none());
    }

    #[test]
    fn test_picked_paths_resolve_exe_bin_or_root() {
        let probe = fixture();
        let root = PathBuf::from(r"C:\Program Files\ParaView 5.12.0");
        for picked in [
            root.clone(),
            root.join("bin"),
            root.join("bin").join(Program::ParaView.native_file_name()),
        ] {
            let i = check_picked(&probe, &picked).unwrap();
            assert_eq!(i.source, InstallSource::UserPicked);
            assert_eq!(i.version, Some(ParaViewVersion::new(5, 12, 0)));
        }
        let e = check_picked(&probe, Path::new(r"C:\Windows")).unwrap_err();
        assert!(e.to_string().contains("not a ParaView installation"));
    }

    #[test]
    fn test_picked_wsl_folder_is_probed_in_its_distribution() {
        let mut probe = fixture();
        probe.wsl.insert(
            "Ubuntu|/opt/ParaView-5.13/bin".into(),
            Ok("BIN\tparaview\t/opt/ParaView-5.13/bin/paraview\nBIN\tpvpython\t/opt/ParaView-5.13/bin/pvpython\nBIN\tpvbatch\t/opt/ParaView-5.13/bin/pvbatch\nBIN\tparaFoam\t\nVERSION\tparaview version 5.13.1\n".into()),
        );
        let i = check_picked(
            &probe,
            Path::new(r"\\wsl.localhost\Ubuntu\opt\ParaView-5.13"),
        )
        .unwrap();
        assert_eq!(i.version, Some(ParaViewVersion::new(5, 13, 1)));
        assert_eq!(
            i.program_path(Program::ParaView),
            "/opt/ParaView-5.13/bin/paraview"
        );
    }

    #[test]
    fn test_verify_names_a_missing_install() {
        let probe = fixture();
        let gone = ParaViewInstall {
            location: InstallLocation::Native {
                bin_dir: PathBuf::from(r"C:\Old\ParaView 5.9\bin"),
            },
            source: InstallSource::ProgramFiles,
            version: None,
            has_pvpython: false,
            has_pvbatch: false,
            has_para_foam: false,
        };
        let e = verify(&probe, &gone, None).unwrap_err();
        assert!(e.contains("no longer") && e.contains("Settings > ParaView"));
        let d = detect(&probe, &|_| None);
        assert!(verify(&probe, &d.native[0], None).is_ok());
    }

    #[test]
    fn test_registry_and_path_parsing() {
        let text = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\ParaView 5.11.2\r\n    DisplayName    REG_SZ    ParaView 5.11.2\r\n    InstallLocation    REG_SZ    C:\\Program Files\\ParaView 5.11.2\\\r\n    DisplayIcon    REG_SZ    \"C:\\Program Files\\ParaView 5.11.2\\bin\\paraview.exe\",0\r\n\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Other\r\n    DisplayName    REG_SZ    Something else\r\n    InstallLocation    REG_SZ    C:\\Other\r\n\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\paraview.exe\r\n    (Default)    REG_SZ    D:\\PV\\bin\\paraview.exe\r\n\r\nEnd of search: 2 match(es) found.\r\n";
        let keys = parse_reg_query(text);
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[0].value("DisplayName"), Some("ParaView 5.11.2"));
        let exe = Program::ParaView.native_file_name();
        let c = registry_candidates(&keys);
        assert_eq!(c.len(), 3, "{c:?}");
        assert_eq!(
            c[0],
            PathBuf::from(r"C:\Program Files\ParaView 5.11.2")
                .join("bin")
                .join(&exe)
        );
        assert_eq!(
            c[1],
            PathBuf::from(r"C:\Program Files\ParaView 5.11.2\bin\paraview.exe")
        );
        assert_eq!(c[2], PathBuf::from(r"D:\PV\bin\paraview.exe"));

        let pf = program_files_candidates(
            Path::new(r"C:\Program Files"),
            &[
                "ParaView 5.12.0".into(),
                "Git".into(),
                "paraview-5.9".into(),
            ],
        );
        assert_eq!(pf.len(), 2);

        let joined =
            std::env::join_paths([Path::new("/opt/pv/bin"), Path::new("/usr/bin")]).unwrap();
        let p = path_candidates(&joined);
        assert_eq!(p[0], Path::new("/opt/pv/bin").join(&exe));
    }

    #[test]
    fn test_install_round_trips_through_json() {
        let d = detect(&fixture(), &|_| None);
        for i in d.installs() {
            let json = serde_json::to_string(&i).unwrap();
            let back: ParaViewInstall = serde_json::from_str(&json).unwrap();
            assert_eq!(back, i);
        }
    }
}
