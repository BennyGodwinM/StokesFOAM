//! A fake OpenFOAM backend implementing `wsl2_bridge::Backend`, for fast tests that don't
//! need a real WSL2 distribution installed, plus a forced-failure mode for error-path TORs.

use wsl2_bridge::{Backend, BackendError};

pub struct StubBackend {
    pub force_unreachable: Option<String>,
}

impl StubBackend {
    pub fn new() -> Self {
        Self {
            force_unreachable: None,
        }
    }

    pub fn forced_unreachable(distribution: impl Into<String>) -> Self {
        Self {
            force_unreachable: Some(distribution.into()),
        }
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
}
