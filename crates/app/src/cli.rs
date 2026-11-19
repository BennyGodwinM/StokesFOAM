use clap::Parser;

/// StokesFOAM — a Windows-native OpenFOAM GUI with a headless automation mode.
///
/// Running with no subcommand launches the GUI.
#[derive(Parser, Debug)]
#[command(
    name = "stokesfoam",
    version = concat!("v", env!("CARGO_PKG_VERSION")),
    disable_help_subcommand = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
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
        /// Drive a fixed, deterministic stub backend instead of the real WSL2 bridge — used
        /// only by this epic's own CLI tests, which have no WSL2/OpenFOAM installation to run
        /// against.
        #[arg(long, hide = true)]
        stub_backend: bool,
    },
    /// Initialize logging and exit — used by this epic's own tests to observe the startup
    /// log line and level formatting without launching the GUI or depending on run-script.
    #[command(hide = true)]
    SelfCheckLogging,
}

/// Exit codes per TOR-01-WdZJz4m: 0 success, 1 operational failure, 2 invalid invocation.
pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_OPERATIONAL_FAILURE: i32 = 1;
pub const EXIT_INVALID_INVOCATION: i32 = 2;

/// TOR-04-QSCqMYm / TOR-04-UKZ58Gn / TOR-04-S1KOUGW / TOR-01-wCJb3Tc / TOR-01-3Vko3rn:
/// validates the sweep script, generates one case variant per combination, runs them respecting
/// the configured concurrency limit (one failure never stops the rest), prints exactly one
/// result line per case to stdout (nothing else — diagnostics/progress go to stderr), and
/// returns the exit code: 0 whenever the sweep ran (whatever each case's own outcome), non-zero
/// only for an invocation/setup error (the sweep file itself missing or invalid).
pub fn run_script(file: &str, stub_backend: bool) -> i32 {
    let sweep_path = std::path::Path::new(file);
    let sweep = match run_control::sweep::parse_sweep_file(sweep_path) {
        Ok(sweep) => sweep,
        Err(e) => {
            eprintln!("Error: {e}");
            return EXIT_INVALID_INVOCATION;
        }
    };

    eprintln!(
        "Starting sweep: {} case(s), concurrency {}.",
        sweep.combinations.len(),
        sweep.concurrency
    );

    let variants_dir = sweep_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join(format!(
            "{}-variants",
            sweep_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("sweep")
        ));
    let variants = match run_control::sweep::generate_case_variants(&sweep, &variants_dir) {
        Ok(variants) => variants,
        Err(e) => {
            eprintln!(
                "Error: could not generate case variants: {e}. Check the base case path and try again."
            );
            return EXIT_OPERATIONAL_FAILURE;
        }
    };

    let distribution = "Ubuntu";
    let report = if stub_backend {
        run_control::sweep::run_sweep(&variants, sweep.concurrency, distribution, |index| {
            if index == 0 {
                Box::new(stub_backend::StubBackend::forced_unreachable("Ubuntu"))
            } else {
                Box::new(stub_backend::StubBackend::new().with_exit_code(0))
            }
        })
    } else {
        run_control::sweep::run_sweep(&variants, sweep.concurrency, distribution, |_index| {
            Box::new(wsl2_bridge::Wsl2Bridge::new())
        })
    };

    let mut cases = report.cases.clone();
    cases.sort_by_key(|c| c.index);
    for case in &cases {
        let name = case
            .dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("case");
        if case.failed {
            println!("{name}: failed");
        } else {
            println!("{name}: completed");
        }
    }
    eprintln!(
        "Sweep finished: {} completed, {} converged, {} failed, of {} total.",
        report.completed, report.converged, report.failed, report.total
    );

    record_headless_history(&sweep.base_case, file, &cases);

    EXIT_SUCCESS
}

/// TOR-04-5XAwmFI: a headless sweep's cases land in the same `RunHistory` mechanism an
/// interactive run uses, so they appear in the Run & Monitoring screen's Run History table once
/// opened against the same case location — stored beside the sweep's base case, since headless
/// mode has no GUI "project" of its own.
fn record_headless_history(
    base_case: &std::path::Path,
    script_name: &str,
    cases: &[run_control::sweep::CaseOutcome],
) {
    let Some(base_case_name) = base_case.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let history_path = base_case
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join(format!("{base_case_name}.runs.json"));

    let mut history = run_control::history::RunHistory::load(&history_path).unwrap_or_default();
    let started_at = change_history::now_rfc3339();
    for case in cases {
        let id = case
            .dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("case")
            .to_string();
        history.push(run_control::history::RunRecord {
            id,
            started_at: started_at.clone(),
            status: if case.failed {
                run_control::history::RunStatusRecord::Failed
            } else if case.converged {
                run_control::history::RunStatusRecord::Converged
            } else {
                run_control::history::RunStatusRecord::Finished
            },
            source: run_control::history::RunSource::Headless(script_name.to_string()),
            log_path: case.log_path.clone(),
            locked: false,
        });
    }
    let _ = history.save(&history_path);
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
                    eprintln!("Try 'stokesfoam --help' for usage.");
                    std::process::exit(EXIT_INVALID_INVOCATION);
                }
            }
        }
    }
}
