//! ParaView versions and what each can do.
//!
//! The capability table is deliberately conservative. Rows marked "checked" were run against a
//! real ParaView 5.11.2 (Ubuntu 24.04 package) by this crate's validation harness; the others
//! come from ParaView's own release notes and are documented as such in the user guide
//! (docs/user-guide/src/29-paraview.md, "Version matrix").

use serde::{Deserialize, Serialize};
use std::fmt;

/// A ParaView release number, e.g. 5.11.2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ParaViewVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

/// The oldest ParaView StokesFOAM drives: 5.10 brought the `--state`/`--script`/`--live`
/// command line in its current form, `patch/<name>` mesh-region names in the OpenFOAM reader,
/// and Catalyst 2.
pub const MINIMUM: ParaViewVersion = ParaViewVersion::new(5, 10, 0);

/// The version the generated `.pvsm` structure was validated against. A state file declares it,
/// so a newer ParaView converts it forward with its own state-version converters.
pub const STATE_FORMAT: ParaViewVersion = ParaViewVersion::new(5, 11, 2);

impl ParaViewVersion {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// Reads `paraview --version` / `pvpython --version` output ("paraview version 5.11.2",
    /// "paraview version 5.12.0-RC1"), a folder name ("ParaView 5.12.0-Windows-Python3.10-msvc2017-AMD64"),
    /// or a registry DisplayName ("ParaView 5.11.2"). `None` when no `<major>.<minor>` follows
    /// "version" or "ParaView".
    pub fn parse(text: &str) -> Option<Self> {
        let lower = text.to_ascii_lowercase();
        for key in ["version", "paraview-", "paraview "] {
            let mut search = lower.as_str();
            while let Some(at) = search.find(key) {
                let rest = search[at + key.len()..].trim_start();
                if let Some(v) = Self::leading_number(rest) {
                    return Some(v);
                }
                search = &search[at + key.len()..];
            }
        }
        None
    }

    /// `5.11.2...` at the start of `text`.
    fn leading_number(text: &str) -> Option<Self> {
        let digits: String = text
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let mut parts = digits.split('.').filter(|p| !p.is_empty());
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        // ParaView 3.x and 4.x use the same reader; anything below 3 is not ParaView.
        (major >= 3).then_some(Self::new(major, minor, patch))
    }

    pub fn is_supported(self) -> bool {
        self >= MINIMUM
    }
}

impl fmt::Display for ParaViewVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Why a feature is unavailable: the problem and the next action, as one sentence each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unavailable {
    pub problem: String,
    pub next_action: String,
}

impl Unavailable {
    pub fn new(problem: impl Into<String>, next_action: impl Into<String>) -> Self {
        Self {
            problem: problem.into(),
            next_action: next_action.into(),
        }
    }

    /// Problem and next action, as shown in a tooltip or banner.
    pub fn text(&self) -> String {
        format!("{} {}", self.problem, self.next_action)
    }
}

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}

/// What one ParaView installation can do, decided from its version and which of its programs
/// exist. Each `Err` names the problem and the next action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// `paraview --state=<file.pvsm>` (checked on 5.11.2).
    pub open_state: Result<(), Unavailable>,
    /// `paraview --script=<file.py>` — the live-reload starter (checked on 5.11.2).
    pub run_script: Result<(), Unavailable>,
    /// Reloading the reader while the solver writes (Live Programmable Source + ReloadFiles,
    /// both present since 5.6; needs ParaView's Python).
    pub live_reload: Result<(), Unavailable>,
    /// `paraview --live=<port>`: connect to a Catalyst Live session on start (checked on 5.11.2).
    pub catalyst_live: Result<(), Unavailable>,
    /// pvbatch / pvpython for rendering and CGNS export.
    pub batch: Result<(), Unavailable>,
    /// ParaView's own `CGNSWriter` (present in 5.11.2, checked).
    pub cgns_writer: Result<(), Unavailable>,
}

impl Capabilities {
    /// The capabilities of a ParaView of `version` (unknown if it could not be read) that has
    /// `pvpython`/`pvbatch` (`has_python`).
    pub fn for_install(version: Option<ParaViewVersion>, has_python: bool) -> Self {
        let too_old = |what: &str| -> Result<(), Unavailable> {
            match version {
                Some(v) if v < MINIMUM => Err(Unavailable::new(
                    format!("{what} needs ParaView {MINIMUM} or later; this is ParaView {v}."),
                    "Install a newer ParaView from https://www.paraview.org/download/, then \
                     choose Refresh in Settings > ParaView.",
                )),
                _ => Ok(()),
            }
        };
        let python =
            |what: &str| -> Result<(), Unavailable> {
                too_old(what)?;
                if has_python {
                    Ok(())
                } else {
                    Err(Unavailable::new(
                    format!("{what} needs ParaView's Python (pvpython and pvbatch), which this \
                         ParaView does not have."),
                    "Install the ParaView build that includes Python (the default download from \
                     paraview.org does), then choose Refresh in Settings > ParaView.",
                ))
                }
            };
        Self {
            open_state: too_old("Opening a StokesFOAM view"),
            run_script: python("Running a ParaView script"),
            live_reload: python("Live reload"),
            catalyst_live: too_old("Catalyst Live"),
            batch: python("Rendering images with ParaView"),
            cgns_writer: python("CGNS export"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parses_version_output_folder_names_and_display_names() {
        let v = |a, b, c| Some(ParaViewVersion::new(a, b, c));
        assert_eq!(
            ParaViewVersion::parse("paraview version 5.11.2\n"),
            v(5, 11, 2)
        );
        assert_eq!(
            ParaViewVersion::parse("paraview version 5.12.0-RC1"),
            v(5, 12, 0)
        );
        assert_eq!(
            ParaViewVersion::parse(
                r"C:\Program Files\ParaView 5.10.1-Windows-Python3.9-msvc2017-AMD64"
            ),
            v(5, 10, 1)
        );
        assert_eq!(ParaViewVersion::parse("ParaView 5.13"), v(5, 13, 0));
        assert_eq!(ParaViewVersion::parse("ParaView-5.9.1"), v(5, 9, 1));
        assert_eq!(ParaViewVersion::parse("no version here"), None);
        assert_eq!(ParaViewVersion::parse("version 1.2"), None);
    }

    #[test]
    fn test_ordering_and_support_floor() {
        assert!(ParaViewVersion::new(5, 9, 9) < MINIMUM);
        assert!(!ParaViewVersion::new(5, 9, 9).is_supported());
        assert!(ParaViewVersion::new(5, 10, 0).is_supported());
        assert!(ParaViewVersion::new(6, 0, 0).is_supported());
        assert_eq!(ParaViewVersion::new(5, 11, 2).to_string(), "5.11.2");
    }

    #[test]
    fn test_capabilities_name_problem_and_next_action() {
        let ok = Capabilities::for_install(Some(ParaViewVersion::new(5, 11, 2)), true);
        assert!(ok.open_state.is_ok() && ok.batch.is_ok() && ok.cgns_writer.is_ok());

        let old = Capabilities::for_install(Some(ParaViewVersion::new(5, 8, 0)), true);
        let e = old.open_state.unwrap_err();
        assert!(e.problem.contains("5.10.0") && e.problem.contains("5.8.0"));
        assert!(e.next_action.contains("Settings > ParaView"));

        let no_python = Capabilities::for_install(Some(ParaViewVersion::new(5, 12, 0)), false);
        assert!(no_python.open_state.is_ok());
        assert!(no_python.batch.unwrap_err().problem.contains("pvpython"));
        assert!(no_python.catalyst_live.is_ok());

        // An unreadable version is not held against the user.
        assert!(Capabilities::for_install(None, true).open_state.is_ok());
    }
}
