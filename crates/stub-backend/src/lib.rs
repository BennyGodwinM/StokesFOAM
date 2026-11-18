//! A fake OpenFOAM backend implementing `wsl2_bridge::Backend`, for fast tests that don't
//! need a real WSL2 distribution installed, plus a forced-failure mode for error-path TORs.

use std::collections::VecDeque;
use wsl2_bridge::{Backend, BackendError};

/// TOR-02-yyvFKQN / TOR-02-eWkXWt8: configurable canned behavior so a fast test can prove the
/// progress-indicator and cancel-before-done paths deterministically, without a real process.
pub struct StubBackend {
    pub force_unreachable: Option<String>,
    output: Vec<String>,
    /// TOR-04-alxx3vv: when set, each `poll_output` call pops the next batch instead of
    /// returning `output` all at once — simulates residual lines streaming in over several
    /// frames. `try_wait` reports "still running" until every batch has been popped.
    output_per_poll: Option<VecDeque<Vec<String>>>,
    exit_code: i32,
    /// How many `try_wait` calls return "still running" before the configured exit happens.
    delay_polls: usize,
    polls_so_far: usize,
    cancelled: bool,
}

impl StubBackend {
    pub fn new() -> Self {
        Self {
            force_unreachable: None,
            output: Vec::new(),
            output_per_poll: None,
            exit_code: 0,
            delay_polls: 0,
            polls_so_far: 0,
            cancelled: false,
        }
    }

    pub fn forced_unreachable(distribution: impl Into<String>) -> Self {
        Self {
            force_unreachable: Some(distribution.into()),
            ..Self::new()
        }
    }

    /// The output lines `poll_output` returns (all at once) once the run finishes.
    pub fn with_output(mut self, lines: Vec<String>) -> Self {
        self.output = lines;
        self
    }

    /// The exit code `try_wait` reports once the run finishes.
    pub fn with_exit_code(mut self, code: i32) -> Self {
        self.exit_code = code;
        self
    }

    /// `try_wait` returns `None` ("still running") for this many calls before reporting the
    /// configured exit code — lets a test simulate a long-running mesh step without a real
    /// sleep, e.g. to exercise a progress indicator or a cancel-while-running path.
    pub fn with_delay_polls(mut self, n: usize) -> Self {
        self.delay_polls = n;
        self
    }

    /// Each `poll_output` call pops and returns the next batch (an empty `Vec` is a valid
    /// batch — "no new output that poll"); `try_wait` returns "still running" until every batch
    /// has been popped, then reports the configured exit code.
    pub fn with_output_per_poll(mut self, batches: Vec<Vec<String>>) -> Self {
        self.output_per_poll = Some(batches.into());
        self
    }
}

impl Default for StubBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl Backend for StubBackend {
    fn start(
        &mut self,
        distribution: &str,
        _program: &str,
        _args: &[String],
    ) -> Result<(), BackendError> {
        if let Some(forced) = &self.force_unreachable {
            return Err(BackendError::Unreachable {
                distribution: forced.clone(),
            });
        }
        let _ = distribution;
        self.polls_so_far = 0;
        self.cancelled = false;
        Ok(())
    }

    fn poll_output(&mut self) -> Vec<String> {
        if let Some(batches) = &mut self.output_per_poll {
            return batches.pop_front().unwrap_or_default();
        }
        if self.polls_so_far >= self.delay_polls {
            std::mem::take(&mut self.output)
        } else {
            Vec::new()
        }
    }

    fn try_wait(&mut self) -> Option<Result<i32, BackendError>> {
        if self.cancelled {
            return Some(Ok(-1));
        }
        if let Some(batches) = &self.output_per_poll {
            if !batches.is_empty() {
                return None;
            }
            return Some(Ok(self.exit_code));
        }
        if self.polls_so_far < self.delay_polls {
            self.polls_so_far += 1;
            return None;
        }
        Some(Ok(self.exit_code))
    }

    fn cancel(&mut self) -> Result<(), BackendError> {
        self.cancelled = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_forced_unreachable_returns_named_error() {
        let mut backend = StubBackend::forced_unreachable("Ubuntu");
        let result = backend.start("Ubuntu", "simpleFoam", &[]);
        assert_eq!(
            result,
            Err(BackendError::Unreachable {
                distribution: "Ubuntu".to_string()
            })
        );
    }

    #[test]
    fn test_default_succeeds() {
        let mut backend = StubBackend::new();
        assert!(backend.start("Ubuntu", "simpleFoam", &[]).is_ok());
    }

    /// TOR-02-yyvFKQN: `try_wait` reports "still running" for exactly `delay_polls` calls, then
    /// the configured exit code and output — the shape a caller polls every frame to drive a
    /// progress indicator.
    #[test]
    fn test_delayed_output_then_exit_code() {
        let mut backend = StubBackend::new()
            .with_delay_polls(2)
            .with_output(vec!["done".to_string()])
            .with_exit_code(0);
        backend.start("Ubuntu", "blockMesh", &[]).unwrap();

        assert_eq!(backend.try_wait(), None);
        assert_eq!(backend.poll_output(), Vec::<String>::new());
        assert_eq!(backend.try_wait(), None);
        assert_eq!(backend.try_wait(), Some(Ok(0)));
        assert_eq!(backend.poll_output(), vec!["done".to_string()]);
    }

    /// TOR-02-eWkXWt8: once cancelled, `try_wait` reports the process as gone instead of ever
    /// reaching the configured exit code — the shape `cancel_mesh` relies on to stop a run.
    #[test]
    fn test_cancel_stops_further_output() {
        let mut backend = StubBackend::new()
            .with_delay_polls(100)
            .with_output(vec!["should never arrive".to_string()]);
        backend.start("Ubuntu", "snappyHexMesh", &[]).unwrap();

        assert_eq!(backend.try_wait(), None);
        backend.cancel().unwrap();
        assert_eq!(backend.try_wait(), Some(Ok(-1)));
        assert_eq!(backend.poll_output(), Vec::<String>::new());
    }
}
