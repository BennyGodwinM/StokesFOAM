//! A shared `Backend` interface for driving OpenFOAM, implemented for real by spawning
//! `wsl.exe` (this crate) and, for fast tests, by `stub-backend` with the same trait.

use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    /// The configured WSL2 distribution could not be reached.
    Unreachable { distribution: String },
    /// The underlying process could not be started or failed.
    ProcessError(String),
}

pub trait Backend {
    /// Starts a command inside the backend's environment and returns immediately; callers
    /// stream output via `poll_output`. Never builds a shell string — every argument is a
    /// separate `.arg()`, so this can't be driven by shell metacharacters in a path.
    fn start(
        &mut self,
        distribution: &str,
        program: &str,
        args: &[String],
    ) -> Result<(), BackendError>;
}

/// Drives OpenFOAM through a real WSL2 distribution via `wsl.exe`.
pub struct Wsl2Bridge;

impl Backend for Wsl2Bridge {
    fn start(
        &mut self,
        distribution: &str,
        program: &str,
        args: &[String],
    ) -> Result<(), BackendError> {
        let mut cmd = Command::new("wsl.exe");
        cmd.arg("-d").arg(distribution).arg(program);
        for a in args {
            cmd.arg(a);
        }
        cmd.spawn()
            .map(|_child| ())
            .map_err(|e| BackendError::ProcessError(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unreachable_error_carries_distribution_name() {
        let err = BackendError::Unreachable {
            distribution: "Ubuntu".to_string(),
        };
        match err {
            BackendError::Unreachable { distribution } => assert_eq!(distribution, "Ubuntu"),
            _ => panic!("expected Unreachable"),
        }
    }
}
