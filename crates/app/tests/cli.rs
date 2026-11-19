use assert_cmd::Command;
use predicates::prelude::*;
use std::io::Write;
use std::path::{Path, PathBuf};

/// TOR-01-SXtfmvw: The tool shall report its name and semantic version to standard output
/// when invoked with --version, exiting with code 0.
#[test]
fn test_version_flag() {
    Command::cargo_bin("stokesfoam")
        .unwrap()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::is_match(r"^stokesfoam v\d+\.\d+\.\d+\s*$").unwrap());
}

/// TOR-01-WdZJz4m: The tool shall exit with code 2 on invalid invocation.
#[test]
fn test_invalid_flag_exit_code() {
    Command::cargo_bin("stokesfoam")
        .unwrap()
        .arg("--bogus-flag")
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "Try 'stokesfoam --help' for usage.",
        ))
        // TOR-01-3Vko3rn: the problem is named, not only the usage hint.
        .stderr(predicate::str::contains(
            "Error: unknown option '--bogus-flag'.",
        ));
}

/// TOR-01-L7NStxy: The application shall emit a log line at startup containing its name and
/// semantic version.
#[test]
fn test_startup_log_line() {
    Command::cargo_bin("stokesfoam")
        .unwrap()
        .arg("self-check-logging")
        .env("RUST_LOG", "info")
        .assert()
        .success()
        .stderr(predicate::str::is_match(r"StokesFOAM v\d+\.\d+\.\d+ starting").unwrap());
}

/// TOR-01-p7EFKC0: The application shall emit log records at DEBUG, INFO, WARN, and ERROR
/// levels as human-readable plain text to stderr.
#[test]
fn test_log_levels() {
    let assert = Command::cargo_bin("stokesfoam")
        .unwrap()
        .arg("self-check-logging")
        .env("RUST_LOG", "debug")
        .assert()
        .success();
    let output = assert.get_output();
    let stderr = String::from_utf8_lossy(&output.stderr);
    for level in ["DEBUG", "INFO", "WARN", "ERROR"] {
        assert!(
            stderr.lines().any(|line| line.starts_with(level)),
            "expected a line starting with {level} in stderr: {stderr}"
        );
    }
}

fn unique_temp_dir(label: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "stokesfoam-cli-test-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// A sweep folder holding a base case (`wing-case/`, with the dictionaries the sweep
/// parameters target), an existing project folder, and `sweep.toml` naming both by relative
/// path, with one `end_time = <10 * i>` combination per case. Returns (folder, sweep path).
fn sweep_folder(label: &str, cases: usize, concurrency: usize) -> (PathBuf, PathBuf) {
    let folder = unique_temp_dir(label);
    let base_case = folder.join("wing-case");
    std::fs::create_dir_all(base_case.join("system")).unwrap();
    std::fs::write(
        base_case.join("system/controlDict"),
        "application     simpleFoam;\nstartFrom       latestTime;\nendTime         1000;\n",
    )
    .unwrap();
    std::fs::create_dir_all(folder.join("project")).unwrap();
    let sweep_path = folder.join("sweep.toml");
    let mut file = std::fs::File::create(&sweep_path).unwrap();
    write!(
        file,
        "project = \"project/Wing Study.stokesfoam.json\"\nbase_case = \"wing-case\"\n\
         concurrency = {concurrency}\n"
    )
    .unwrap();
    for i in 1..=cases {
        write!(file, "\n[[combinations]]\nend_time = {}\n", i * 10).unwrap();
    }
    (folder, sweep_path)
}

fn run_stub_sweep(sweep_path: &Path) -> std::process::Output {
    Command::cargo_bin("stokesfoam")
        .unwrap()
        .args([
            "run-script",
            sweep_path.to_str().unwrap(),
            "--headless",
            "--stub-backend",
        ])
        .output()
        .unwrap()
}

/// TOR-04-S1KOUGW (missing-script Given/Then) / TOR-01-3Vko3rn: a missing sweep file exits
/// non-zero with the exact named-problem-and-next-action text on stderr.
#[test]
fn test_run_script_missing_file_exit_code_and_message() {
    Command::cargo_bin("stokesfoam")
        .unwrap()
        .args(["run-script", "missing.toml", "--headless"])
        .assert()
        .code(predicate::ne(0))
        .stderr(predicate::str::contains("sweep file not found"))
        .stderr(predicate::str::contains("Check the path and try again."));
}

/// TOR-04-QSCqMYm — Given a sweep script naming a base case and 20 parameter combinations,
/// When the Tool is Run with 'run-script sweep.toml --headless', Then 20 case variant
/// directories exist on disk, one per combination — each carrying its own combination's
/// `endTime`.
#[test]
fn test_tor_04_qscqmym_run_script_creates_one_variant_directory_per_combination() {
    let (folder, sweep_path) = sweep_folder("qscqmym", 20, 2);

    let output = run_stub_sweep(&sweep_path);
    assert_eq!(output.status.code(), Some(0));

    let variants_dir = folder.join("sweep-variants");
    let mut dirs: Vec<String> = std::fs::read_dir(&variants_dir)
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.file_type().unwrap().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    dirs.sort();
    let expected: Vec<String> = (1..=20).map(|i| format!("case-{i:04}")).collect();
    assert_eq!(dirs, expected);
    for i in 1..=20 {
        let control = std::fs::read_to_string(
            variants_dir
                .join(format!("case-{i:04}"))
                .join("system/controlDict"),
        )
        .unwrap();
        assert!(
            control.contains(&format!("endTime         {};\n", i * 10)),
            "case-{i:04} must carry its own end_time: {control}"
        );
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// TOR-04-QSCqMYm (validation): a combination naming a parameter with no known dictionary
/// target is an invalid invocation — exit 2, the parameter named, and no variant generated.
#[test]
fn test_run_script_unknown_parameter_exits_2_with_named_error() {
    let (folder, sweep_path) = sweep_folder("unknown-param", 1, 1);
    let mut text = std::fs::read_to_string(&sweep_path).unwrap();
    text.push_str("inlet_velocity = 3.0\n");
    std::fs::write(&sweep_path, text).unwrap();

    Command::cargo_bin("stokesfoam")
        .unwrap()
        .args(["run-script", sweep_path.to_str().unwrap(), "--headless"])
        .assert()
        .code(2)
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains(
            "Error: sweep file is invalid: combination 1 sets unknown parameter \
             'inlet_velocity'. Use only end_time, delta_t, write_interval, kinematic_viscosity, \
             then try again.",
        ));
    assert!(!folder.join("sweep-variants").exists());
    let _ = std::fs::remove_dir_all(&folder);
}

/// TOR-04-S1KOUGW (ran-to-completion Given/Then): every case ran to completion (one could not
/// reach its distribution, none converged) — the exit code is 0.
#[test]
fn test_tor_04_s1kougw_sweep_that_ran_exits_zero() {
    let (folder, sweep_path) = sweep_folder("s1kougw", 5, 2);
    let output = run_stub_sweep(&sweep_path);
    assert_eq!(output.status.code(), Some(0));
    let _ = std::fs::remove_dir_all(&folder);
}

/// TOR-01-wCJb3Tc — Given the args 'run-script sweep.toml --headless', When the Tool is Run,
/// Then stdout contains only the run results (one `case-NNNN: completed|failed` line per case,
/// nothing else), And stderr contains the progress and diagnostic lines.
#[test]
fn test_tor_01_wcjb3tc_stdout_has_only_results_and_stderr_has_progress() {
    let (folder, sweep_path) = sweep_folder("wcjb3tc", 5, 2);
    let output = run_stub_sweep(&sweep_path);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    // stdout: exactly the five result lines, in case order, and nothing else.
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        vec![
            "case-0001: failed",
            "case-0002: completed",
            "case-0003: completed",
            "case-0004: completed",
            "case-0005: completed",
        ],
        "stdout: {stdout}"
    );
    let result_line = predicate::str::is_match(r"^case-\d{4}: (completed|failed)$").unwrap();
    assert!(stdout.lines().all(|l| result_line.eval(l)));

    // stderr: the startup log line, the sweep's start, every case's progress, the failure's
    // cause, and the summary — and none of that on stdout.
    let stderr_lines: Vec<&str> = stderr.lines().collect();
    let has = |line: &str| stderr_lines.contains(&line);
    assert!(
        stderr.contains("StokesFOAM v") && stderr.contains("starting"),
        "{stderr}"
    );
    assert!(has("Starting sweep: 5 case(s), concurrency 2."), "{stderr}");
    for i in 1..=5 {
        assert!(has(&format!("case-{i:04}: started")), "{stderr}");
    }
    assert!(
        has("case-0001: failed (WSL2 distribution 'Ubuntu' could not be reached)"),
        "{stderr}"
    );
    for i in 2..=5 {
        assert!(
            has(&format!("case-{i:04}: completed (not converged)")),
            "{stderr}"
        );
    }
    assert!(
        has("Sweep finished: 4 completed, 0 converged, 1 failed, of 5 total."),
        "{stderr}"
    );
    for line in stdout.lines() {
        assert!(
            !stderr_lines.contains(&line),
            "{line:?} must only be on stdout"
        );
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// TOR-04-5XAwmFI (headless half): a sweep's cases land in the named project's own Run
/// History file — the very file the GUI reads — each with its own case directory, log, start
/// time, and the Headless source.
#[test]
fn test_run_script_records_each_case_in_the_projects_run_history() {
    let (folder, sweep_path) = sweep_folder("history", 3, 1);
    let output = run_stub_sweep(&sweep_path);
    assert_eq!(output.status.code(), Some(0));

    let history_path = folder.join("project").join("Wing Study.runs.json");
    let history = run_control::history::RunHistory::load(&history_path)
        .unwrap_or_else(|e| panic!("expected the project's run history at {history_path:?}: {e}"));
    assert_eq!(history.records.len(), 3);
    for (i, record) in history.records.iter().enumerate() {
        assert_eq!(
            record.source,
            run_control::history::RunSource::Headless("sweep.toml".to_string())
        );
        let case_dir = folder
            .join("sweep-variants")
            .join(format!("case-{:04}", i + 1));
        assert_eq!(record.case_dir.as_deref(), Some(case_dir.as_path()));
        if i > 0 {
            assert_eq!(record.log_path, Some(case_dir.join("run.log")));
            assert!(case_dir.join("run.log").is_file());
        }
        assert!(record.started_at.ends_with('Z'));
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// TOR-04-QSCqMYm — When the Tool is Run with exactly 'run-script sweep.toml --headless' (a path
/// relative to the working directory, the scenario's own command), Then a variant directory
/// exists per combination, And every case path handed to the backend is a full path: the run
/// translates it to its WSL path (which refuses a relative one — "not a full path on a local
/// drive"), so the cases run, and the Run History records each case at an absolute path.
#[test]
fn test_tor_04_qscqmym_relative_sweep_path_hands_backend_absolute_case_paths() {
    let (folder, _sweep_path) = sweep_folder("qscqmym-relative", 3, 1);
    let output = Command::cargo_bin("stokesfoam")
        .unwrap()
        .current_dir(&folder)
        .args(["run-script", "sweep.toml", "--headless", "--stub-backend"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(!stderr.contains("not a full path"), "{stderr}");
    // case-0001 is the stub's fixed unreachable distribution; the rest must actually run.
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        vec![
            "case-0001: failed",
            "case-0002: completed",
            "case-0003: completed"
        ],
        "{stderr}"
    );

    let history = run_control::history::RunHistory::load(
        &folder.join("project").join("Wing Study.runs.json"),
    )
    .unwrap();
    assert_eq!(history.records.len(), 3);
    for (i, record) in history.records.iter().enumerate() {
        let case_dir = record.case_dir.as_deref().expect("case dir recorded");
        assert!(case_dir.is_absolute(), "{}", case_dir.display());
        assert_eq!(
            case_dir,
            folder
                .join("sweep-variants")
                .join(format!("case-{:04}", i + 1))
        );
        assert!(case_dir.is_dir());
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// CLAUDE.md "Local Environment": `stokesfoam --headless <script>` is `run-script <script>
/// --headless` — same validation, same exit codes, same error text.
#[test]
fn test_headless_flag_is_an_alias_of_run_script() {
    Command::cargo_bin("stokesfoam")
        .unwrap()
        .args(["--headless", "missing.toml"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "sweep file not found. Check the path and try again.",
        ));
}
