use assert_cmd::Command;
use predicates::prelude::*;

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
