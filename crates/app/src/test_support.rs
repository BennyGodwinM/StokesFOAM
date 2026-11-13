//! Test-only fault/latency injection and data-reset switches. Read once at startup and
//! ignored entirely in a release build, so a packaged install can never be driven by them.

#[derive(Clone, Copy, Debug, Default)]
pub struct TestSwitches {
    pub fault: bool,
    pub latency_ms: u64,
}

impl TestSwitches {
    /// Reads `STOKESFOAM_TEST_FAULT` / `STOKESFOAM_TEST_LATENCY_MS`. Always returns the
    /// all-disabled default outside a debug build.
    pub fn from_env() -> Self {
        #[cfg(debug_assertions)]
        {
            let fault = std::env::var("STOKESFOAM_TEST_FAULT")
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false);
            let latency_ms = std::env::var("STOKESFOAM_TEST_LATENCY_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            Self { fault, latency_ms }
        }
        #[cfg(not(debug_assertions))]
        Self::default()
    }
}

/// Returns a project-storage directory override for tests (`STOKESFOAM_TEST_PROJECT_DIR`), so
/// empty/populated-state and autosave tests never touch a real user's data. Ignored outside a
/// debug build.
pub fn test_project_dir() -> Option<std::path::PathBuf> {
    #[cfg(debug_assertions)]
    {
        std::env::var("STOKESFOAM_TEST_PROJECT_DIR")
            .ok()
            .map(std::path::PathBuf::from)
    }
    #[cfg(not(debug_assertions))]
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_defaults_are_disabled() {
        // Clear any leftover env vars from a prior test run in this process.
        std::env::remove_var("STOKESFOAM_TEST_FAULT");
        std::env::remove_var("STOKESFOAM_TEST_LATENCY_MS");
        let switches = TestSwitches::from_env();
        assert!(!switches.fault);
        assert_eq!(switches.latency_ms, 0);
    }

    #[test]
    fn test_env_vars_are_honored_in_debug() {
        std::env::set_var("STOKESFOAM_TEST_FAULT", "1");
        std::env::set_var("STOKESFOAM_TEST_LATENCY_MS", "250");
        let switches = TestSwitches::from_env();
        #[cfg(debug_assertions)]
        {
            assert!(switches.fault);
            assert_eq!(switches.latency_ms, 250);
        }
        std::env::remove_var("STOKESFOAM_TEST_FAULT");
        std::env::remove_var("STOKESFOAM_TEST_LATENCY_MS");
    }
}
