use assert_cmd::Command;
use predicates::prelude::*;
use std::io::Write;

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
    std::env::temp_dir().join(format!(
        "stokesfoam-cli-test-{label}-{}-{n}",
        std::process::id()
    ))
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

/// TOR-04-S1KOUGW (ran-to-completion Given/Then) / TOR-04-QSCqMYm / TOR-04-UKZ58Gn /
/// TOR-01-wCJb3Tc: a sweep run against the hidden stub backend exits 0 and stdout carries only
/// one result line per case (its diagnostics go to stderr, not stdout).
#[test]
fn test_run_script_stub_backend_exits_zero_with_one_result_line_per_case_on_stdout_only() {
    let base_case = unique_temp_dir("base-case");
    std::fs::create_dir_all(&base_case).unwrap();
    std::fs::write(base_case.join("controlDict"), b"stub case file").unwrap();

    let sweep_path = unique_temp_dir("sweep").with_extension("toml");
    let mut file = std::fs::File::create(&sweep_path).unwrap();
    write!(
        file,
        "base_case = {:?}\nconcurrency = 2\n",
        base_case.to_string_lossy()
    )
    .unwrap();
    for i in 0..5 {
        write!(file, "\n[[combinations]]\ninlet_velocity = {}.0\n", i + 1).unwrap();
    }
    drop(file);

    let assert = Command::cargo_bin("stokesfoam")
        .unwrap()
        .args([
            "run-script",
            sweep_path.to_str().unwrap(),
            "--headless",
            "--stub-backend",
        ])
        .assert()
        .success();
    let output = assert.get_output();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let stdout_lines: Vec<&str> = stdout.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(
        stdout_lines.len(),
        5,
        "stdout should carry exactly one result line per case: {stdout}"
    );
    assert!(
        stdout_lines.iter().any(|l| l.contains("failed")),
        "the deterministic stub fails case-0001: {stdout}"
    );
    assert!(!stderr.is_empty(), "diagnostics should go to stderr");

    // TOR-04-5XAwmFI: headless runs land in the Run History shared with interactive runs.
    let history_path = base_case.parent().unwrap().join(format!(
        "{}.runs.json",
        base_case.file_name().unwrap().to_str().unwrap()
    ));
    let history_json = std::fs::read_to_string(&history_path)
        .unwrap_or_else(|e| panic!("expected a run history file at {history_path:?}: {e}"));
    assert!(history_json.contains("Headless"));
    assert!(history_json.contains("sweep"));
    let _ = std::fs::remove_file(&history_path);

    let _ = std::fs::remove_dir_all(&base_case);
    let _ = std::fs::remove_file(&sweep_path);
    let _ = std::fs::remove_dir_all(sweep_path.with_file_name(format!(
        "{}-variants",
        sweep_path.file_stem().unwrap().to_str().unwrap()
    )));
}
