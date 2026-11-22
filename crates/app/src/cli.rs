use clap::Parser;

/// StokesFOAM — a Windows-native OpenFOAM GUI with a headless automation mode.
///
/// Running with no subcommand launches the GUI. `--headless <SCRIPT>` is shorthand for
/// `run-script <SCRIPT> --headless`.
#[derive(Parser, Debug)]
#[command(
    name = "stokesfoam",
    version = concat!("v", env!("CARGO_PKG_VERSION")),
    disable_help_subcommand = true,
    args_conflicts_with_subcommands = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
    /// Run a sweep script with no GUI — the same as `run-script <SCRIPT> --headless`.
    #[arg(long, value_name = "SCRIPT")]
    pub headless: Option<String>,
    /// With `--headless`: the OpenFOAM installation to run with, as `<distribution>:<version>`
    /// (e.g. `Ubuntu:v2406`, `Ubuntu:11`) — instead of the one chosen in Settings > OpenFOAM.
    #[arg(long, value_name = "DISTRIBUTION:VERSION", requires = "headless")]
    pub openfoam: Option<String>,
}

#[derive(clap::Subcommand, Debug)]
pub enum Command {
    /// Run one or more cases with no GUI (automation mode). TOR-04-QSCqMYm / TOR-04-UKZ58Gn /
    /// TOR-04-S1KOUGW / TOR-01-wCJb3Tc / TOR-01-3Vko3rn.
    RunScript {
        /// Path to a sweep/script file describing the cases to run.
        file: String,
        /// Run with no GUI, writing results to stdout and diagnostics to stderr.
        #[arg(long)]
        headless: bool,
        /// TOR-04-b7idm8a: the OpenFOAM installation to run with, as `<distribution>:<version>`
        /// (e.g. `Ubuntu:v2406`, `Ubuntu:11`) — instead of the one chosen in Settings > OpenFOAM.
        #[arg(long, value_name = "DISTRIBUTION:VERSION")]
        openfoam: Option<String>,
        /// Drive a fixed, deterministic stub backend instead of the real WSL2 bridge — used
        /// only by this epic's own CLI tests, which have no WSL2/OpenFOAM installation to run
        /// against. Debug builds only: a release build has no such flag.
        #[cfg(debug_assertions)]
        #[arg(long, hide = true)]
        stub_backend: bool,
        /// The installations the CLI tests' fixture probe reports instead of asking WSL2:
        /// `none`, or `;`-separated `<distribution>` or `<distribution>|<version>|<folder>`
        /// entries. Debug builds only.
        #[cfg(debug_assertions)]
        #[arg(long, hide = true)]
        stub_installations: Option<String>,
        /// The app state file to read the saved choice from instead of %APPDATA%. Debug
        /// builds only (the CLI tests).
        #[cfg(debug_assertions)]
        #[arg(long, hide = true)]
        app_state: Option<std::path::PathBuf>,
    },
    /// Initialize logging and exit — used by this epic's own tests to observe the startup
    /// log line and level formatting without launching the GUI or depending on run-script.
    #[command(hide = true)]
    SelfCheckLogging,
}
impl Command {
    /// The headless options a `run-script` invocation gave (`None` for other commands).
    pub fn headless_options(&self) -> Option<HeadlessOptions> {
        match self {
            Command::RunScript { openfoam, .. } => {
                #[allow(unused_mut)]
                let mut options = HeadlessOptions {
                    openfoam: openfoam.clone(),
                    ..HeadlessOptions::default()
                };
                #[cfg(debug_assertions)]
                if let Command::RunScript {
                    stub_backend,
                    stub_installations,
                    app_state,
                    ..
                } = self
                {
                    options.stub_backend = *stub_backend;
                    options.stub_installations = stub_installations.clone();
                    options.app_state = app_state.clone();
                }
                Some(options)
            }
            _ => None,
        }
    }
}

/// How a headless run finds its OpenFOAM installation and backend.
#[derive(Clone, Debug, Default)]
pub struct HeadlessOptions {
    /// `--openfoam <distribution>:<version>`.
    pub openfoam: Option<String>,
    /// Debug builds only: the deterministic stub sweep.
    pub stub_backend: bool,
    /// Debug builds only: the fixture probe's installations (see `fixture_probe`).
    pub stub_installations: Option<String>,
    /// Debug builds only: the app state file holding the saved choice.
    pub app_state: Option<std::path::PathBuf>,
}

/// The installation `Settings > OpenFOAM` saved, from the GUI's own state file (TOR-04-WjjeUwT).
/// Every other field of that file is ignored here.
#[derive(serde::Deserialize, Default)]
struct SavedState {
    #[serde(default)]
    openfoam: crate::screens::openfoam_settings::OpenFoamChoice,
}

/// The fixture probe the CLI tests describe with `--stub-installations`: `none` (no WSL2
/// distribution), or `;`-separated `<distribution>` / `<distribution>|<version>|<folder>`
/// entries.
pub fn fixture_probe(spec: &str) -> stub_backend::FixtureProbe {
    let probe = stub_backend::FixtureProbe::new();
    for entry in spec
        .split(';')
        .map(str::trim)
        .filter(|e| !e.is_empty() && *e != "none")
    {
        let mut parts = entry.split('|');
        let distribution = parts.next().unwrap_or_default();
        match (parts.next(), parts.next()) {
            (Some(version), Some(folder)) => probe.install(distribution, folder, version),
            _ => probe.add_distribution(distribution),
        }
    }
    probe
}

/// Why a headless run has no installation to use: the exit code and the stderr text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoInstallation {
    pub exit_code: i32,
    pub message: String,
}

/// TOR-04-b7idm8a / TOR-04-MVwrYN1 / TOR-04-bUeOlDv / TOR-04-xubz6h0 / TOR-04-LbVVre3 /
/// TOR-04-8860YfY / TOR-04-uNb7Htu: the installation a headless run uses — the `--openfoam`
/// option, else the one chosen in Settings > OpenFOAM, else the single one detected — checked
/// against what is really installed. Nothing has started when this refuses.
pub fn resolve_installation(
    option: Option<&str>,
    saved: &crate::screens::openfoam_settings::OpenFoamChoice,
    probe: &dyn wsl2_bridge::installation::InstallationProbe,
) -> Result<wsl2_bridge::OpenFoamInstallation, NoInstallation> {
    let mut extra = saved.added.clone();
    extra.extend(saved.chosen.iter().cloned());
    let found = crate::screens::openfoam_settings::scan(probe, &extra)
        .map(|listing| listing.installations())
        .unwrap_or_default();
    let refuse = |exit_code, message: String| NoInstallation { exit_code, message };
    if let Some(option) = option {
        if let Some(found) = option.split_once(':').and_then(|(distribution, version)| {
            found
                .iter()
                .find(|i| i.distribution == distribution && i.version.label() == version)
        }) {
            return Ok(found.clone());
        }
        if found.is_empty() {
            return Err(refuse(EXIT_OPERATIONAL_FAILURE, none_found_message()));
        }
        let keys: Vec<String> = found.iter().map(|i| i.key()).collect();
        return Err(refuse(
            EXIT_INVALID_INVOCATION,
            format!(
                "Error: OpenFOAM installation '{option}' was not found. Use one of: {}.",
                keys.join(", ")
            ),
        ));
    }
    if let Some(chosen) = &saved.chosen {
        return found
            .iter()
            .find(|i| i.same_place(chosen) && i.version == chosen.version)
            .cloned()
            .ok_or_else(|| {
                refuse(
                    EXIT_OPERATIONAL_FAILURE,
                    format!(
                        "Error: the chosen OpenFOAM installation '{}' at {} no longer exists. \
                         Choose another in Settings > OpenFOAM, or pass --openfoam \
                         <distribution>:<version>.",
                        chosen.key(),
                        chosen.path
                    ),
                )
            });
    }
    match found.as_slice() {
        [] => Err(refuse(EXIT_OPERATIONAL_FAILURE, none_found_message())),
        [only] => Ok(only.clone()),
        _ => Err(refuse(
            EXIT_OPERATIONAL_FAILURE,
            "Error: no OpenFOAM installation is chosen. Pass --openfoam \
             <distribution>:<version>, or choose one in Settings > OpenFOAM."
                .to_string(),
        )),
    }
}

/// TOR-04-8860YfY.
fn none_found_message() -> String {
    "Error: no OpenFOAM installation was found in any WSL2 distribution. Install OpenFOAM v2406 \
     or OpenFOAM 11 in WSL2, then run again."
        .to_string()
}

/// Exit codes per TOR-01-WdZJz4m: 0 success, 1 operational failure, 2 invalid invocation.
pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_OPERATIONAL_FAILURE: i32 = 1;
pub const EXIT_INVALID_INVOCATION: i32 = 2;

/// TOR-01-wCJb3Tc: the one stdout line a case produces — `<case>: completed` or
/// `<case>: failed`, nothing else. Every diagnostic and progress line goes to stderr.
pub fn result_line(case: &run_control::sweep::CaseOutcome) -> String {
    format!(
        "{}: {}",
        case_name(&case.dir),
        if case.failed { "failed" } else { "completed" }
    )
}

fn case_name(dir: &std::path::Path) -> String {
    dir.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("case")
        .to_string()
}

/// TOR-01-wCJb3Tc: the stderr progress line for one sweep event.
pub fn progress_line(event: &run_control::sweep::SweepProgress) -> String {
    use run_control::sweep::SweepProgress;
    match event {
        SweepProgress::Started { dir, .. } => format!("{}: started", case_name(dir)),
        SweepProgress::Finished(outcome) => match (&outcome.failure, outcome.failed) {
            (Some(why), true) => format!("{}: failed ({why})", case_name(&outcome.dir)),
            (None, true) => format!("{}: failed", case_name(&outcome.dir)),
            (_, false) if outcome.converged => {
                format!("{}: completed (converged)", case_name(&outcome.dir))
            }
            (_, false) => format!("{}: completed (not converged)", case_name(&outcome.dir)),
        },
    }
}

/// TOR-04-QSCqMYm / TOR-04-UKZ58Gn / TOR-04-S1KOUGW / TOR-01-wCJb3Tc / TOR-01-3Vko3rn:
/// validates the sweep script, generates one case variant per combination (each with its own
/// parameter values written into its dictionaries), runs them respecting the configured
/// concurrency limit (one failure never stops the rest), prints exactly one result line per case
/// to stdout (`result_line` — nothing else; progress and diagnostics go to stderr), records
/// every case in the named project's Run History, and returns the exit code: 0 whenever the
/// sweep ran (whatever each case's own outcome), 2 for an invalid invocation (the sweep file
/// missing or invalid), 1 for a setup failure (the case variants could not be made).
pub fn run_script(file: &str, options: &HeadlessOptions) -> i32 {
    let stub_backend = options.stub_backend;
    let sweep_path = std::path::Path::new(file);
    let sweep = match run_control::sweep::parse_sweep_file(sweep_path) {
        Ok(sweep) => sweep,
        Err(e) => {
            eprintln!("Error: {e}");
            return EXIT_INVALID_INVOCATION;
        }
    };

    // Epic 5VCJdAl: the installation is settled before anything is written or started.
    let saved: SavedState = match &options.app_state {
        Some(path) => crate::state_file::StateFile::at(path).load(),
        None => crate::state_file::StateFile::in_app_data().and_then(|f| f.load()),
    }
    .unwrap_or_default();
    let probe: Box<dyn wsl2_bridge::installation::InstallationProbe> =
        match (&options.stub_installations, stub_backend) {
            (Some(spec), _) => Box::new(fixture_probe(spec)),
            // The stub sweep's own machine: one installation, v2406 in "Ubuntu".
            (None, true) => Box::new(fixture_probe("Ubuntu|v2406|/usr/lib/openfoam/openfoam2406")),
            (None, false) => Box::new(wsl2_bridge::installation::WslProbe),
        };
    let installation =
        match resolve_installation(options.openfoam.as_deref(), &saved.openfoam, &*probe) {
            Ok(installation) => installation,
            Err(refusal) => {
                eprintln!("{}", refusal.message);
                return refusal.exit_code;
            }
        };
    eprintln!(
        "Using {} in WSL2 distribution '{}'.",
        installation.display(),
        installation.distribution
    );

    eprintln!(
        "Starting sweep: {} case(s), concurrency {}.",
        sweep.combinations.len(),
        sweep.concurrency
    );

    let sweep_stem = sweep_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("sweep")
        .to_string();
    let variants_dir = match variants_dir_for(sweep_path, &sweep_stem) {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!(
                "Error: could not resolve the folder of sweep file '{file}' ({e}). Run the \
                 command from a folder you can read, or give the sweep file's full path."
            );
            return EXIT_OPERATIONAL_FAILURE;
        }
    };
    let variants = match run_control::sweep::generate_case_variants(&sweep, &variants_dir) {
        Ok(variants) => variants,
        Err(e) => {
            eprintln!("Error: {e}");
            return EXIT_OPERATIONAL_FAILURE;
        }
    };

    let on_progress =
        |event: run_control::sweep::SweepProgress| eprintln!("{}", progress_line(&event));
    let bridge_installation = installation.clone();
    let report = if stub_backend {
        // The fixed, deterministic stub sweep the CLI tests run against: the first case's
        // distribution is unreachable, every other case runs to completion.
        run_control::sweep::run_sweep(
            &variants,
            sweep.concurrency,
            &installation,
            |index| {
                if index == 0 {
                    Box::new(stub_backend::StubBackend::forced_unreachable("Ubuntu"))
                } else {
                    Box::new(stub_backend::StubBackend::new().with_exit_code(0))
                }
            },
            on_progress,
        )
    } else {
        run_control::sweep::run_sweep(
            &variants,
            sweep.concurrency,
            &installation,
            move |_index| {
                Box::new(wsl2_bridge::Wsl2Bridge::for_installation(
                    &bridge_installation,
                ))
            },
            on_progress,
        )
    };

    let mut cases = report.cases.clone();
    cases.sort_by_key(|c| c.index);
    for case in &cases {
        println!("{}", result_line(case));
    }
    eprintln!(
        "Sweep finished: {} completed, {} converged, {} failed, of {} total.",
        report.completed, report.converged, report.failed, report.total
    );

    if let Err(e) = record_headless_history(&sweep, &sweep_stem, &script_name(sweep_path), &cases) {
        // The sweep itself ran (exit 0 stands); only its history entry could not be saved.
        eprintln!(
            "Warning: the sweep's runs could not be added to the project's Run History ({e}). \
             Check the project folder is writable; the case logs are in each case folder."
        );
    }

    EXIT_SUCCESS
}

/// TOR-01-3Vko3rn / TOR-01-WdZJz4m: the stderr text for an invalid command line — the problem
/// named (which option, command or argument), then the usage hint.
pub fn invalid_invocation_message(err: &clap::Error) -> String {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    let context = |kind| match err.get(kind) {
        Some(ContextValue::String(s)) => Some(s.clone()),
        Some(ContextValue::Strings(v)) if !v.is_empty() => Some(v.join(", ")),
        _ => None,
    };
    let named = match err.kind() {
        ErrorKind::UnknownArgument => {
            context(ContextKind::InvalidArg).map(|a| format!("unknown option '{a}'"))
        }
        ErrorKind::InvalidSubcommand => {
            context(ContextKind::InvalidSubcommand).map(|c| format!("unknown command '{c}'"))
        }
        ErrorKind::MissingRequiredArgument => {
            context(ContextKind::InvalidArg).map(|a| format!("missing required argument {a}"))
        }
        _ => None,
    };
    let problem = named.unwrap_or_else(|| {
        let rendered = err.render().to_string();
        let first = rendered
            .lines()
            .next()
            .unwrap_or("the command line is not valid");
        first.trim_start_matches("error: ").trim().to_string()
    });
    format!("Error: {problem}.\nTry 'stokesfoam --help' for usage.")
}

/// Where a sweep's case variants are written: `<sweep folder>/<stem>-variants`, as a full
/// path. The real backend translates each case folder to a WSL path and refuses a relative
/// one, so `run-script sweep.toml` (a path relative to the current folder) must resolve here.
/// `std::path::absolute` keeps a plain `C:\...` path (no `\\?\` prefix, unlike `canonicalize`).
pub fn variants_dir_for(
    sweep_path: &std::path::Path,
    sweep_stem: &str,
) -> std::io::Result<std::path::PathBuf> {
    let absolute = std::path::absolute(sweep_path)?;
    let folder = absolute
        .parent()
        .ok_or_else(|| std::io::Error::other("the sweep file has no parent folder"))?;
    Ok(folder.join(format!("{sweep_stem}-variants")))
}

/// The sweep file's own name (e.g. `sweep.toml`), as the Run History shows it.
fn script_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// An RFC 3339 (UTC) timestamp for a `SystemTime`, in the same format the GUI records.
fn rfc3339(time: std::time::SystemTime) -> String {
    change_history::rfc3339_from_system_time(time)
}

/// TOR-04-5XAwmFI: a headless sweep's cases land in the named project's own Run History file
/// (`run_control::history::history_file_for_project` — exactly the file the GUI reads), each
/// with its own start time, case directory, and log, marked Headless.
pub fn record_headless_history(
    sweep: &run_control::sweep::SweepFile,
    sweep_stem: &str,
    script_name: &str,
    cases: &[run_control::sweep::CaseOutcome],
) -> std::io::Result<()> {
    use run_control::history::{
        history_file_for_project, RunHistory, RunRecord, RunSource, RunStatusRecord,
    };
    let history_path = history_file_for_project(&sweep.project_dir, &sweep.project_name);
    let mut history = match RunHistory::load(&history_path) {
        Ok(history) => history,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => RunHistory::default(),
        Err(e) => return Err(e),
    };
    for case in cases {
        let started_at = rfc3339(case.started_at);
        let started_secs = case
            .started_at
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        history.push(RunRecord {
            // Unique across repeated sweeps of the same script.
            id: format!("{sweep_stem}-{}-{started_secs}", case_name(&case.dir)),
            started_at,
            status: if case.failed {
                RunStatusRecord::Failed
            } else if case.converged {
                RunStatusRecord::Converged
            } else {
                RunStatusRecord::Finished
            },
            source: RunSource::Headless(script_name.to_string()),
            log_path: case.log_path.clone(),
            locked: false,
            case_dir: Some(case.dir.clone()),
            final_iteration: None,
        });
    }
    history.save(&history_path)
}

/// Parses argv, handling `--version`/`--help` via clap's own exit (stdout, code 0), and
/// printing a StokesFOAM-specific usage hint on any other parse failure before exiting 2.
///
/// Satisfies TOR-01-SXtfmvw (--version) and TOR-01-WdZJz4m (exit 2 on invalid invocation).
pub fn parse() -> Cli {
    match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            use clap::error::ErrorKind;
            match err.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
                    // clap already wrote the requested text to stdout; mirror its exit code.
                    print!("{err}");
                    std::process::exit(EXIT_SUCCESS);
                }
                _ => {
                    eprintln!("{}", invalid_invocation_message(&err));
                    std::process::exit(EXIT_INVALID_INVOCATION);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    /// `run-script sweep.toml` (relative to the current folder) still hands the backend full
    /// case paths — the real WSL2 bridge refuses a relative one.
    #[test]
    fn test_variants_dir_is_absolute_for_a_relative_sweep_path() {
        let dir = variants_dir_for(std::path::Path::new("sweep.toml"), "sweep").unwrap();
        assert!(dir.is_absolute(), "{}", dir.display());
        assert_eq!(dir, std::env::current_dir().unwrap().join("sweep-variants"));
        assert!(
            !dir.to_string_lossy().starts_with(r"\?\"),
            "{}",
            dir.display()
        );

        let nested = variants_dir_for(std::path::Path::new(r"studies\wing.toml"), "wing").unwrap();
        assert_eq!(
            nested,
            std::env::current_dir()
                .unwrap()
                .join("studies")
                .join("wing-variants")
        );
    }

    /// TOR-01-3Vko3rn: an invalid command line names what is wrong, then the usage hint
    /// TOR-01-WdZJz4m's scenario checks for.
    #[test]
    fn test_invalid_invocation_names_the_problem() {
        let message = |args: &[&str]| {
            let err = Cli::try_parse_from(args).expect_err("invalid");
            invalid_invocation_message(&err)
        };
        assert_eq!(
            message(&["stokesfoam", "--bogus"]),
            "Error: unknown option '--bogus'.\nTry 'stokesfoam --help' for usage."
        );
        let missing = message(&["stokesfoam", "run-script"]);
        assert!(
            missing.starts_with("Error: missing required argument"),
            "{missing}"
        );
        assert!(missing.contains("<FILE>"), "{missing}");
        let unknown = message(&["stokesfoam", "frobnicate"]);
        assert!(
            unknown.starts_with("Error: unknown command 'frobnicate'"),
            "{unknown}"
        );
    }
}
