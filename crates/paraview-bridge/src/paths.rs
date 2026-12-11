//! Case paths in the path space of the ParaView that opens them.
//!
//! - **Windows ParaView** opens the case exactly where Windows sees it: `C:\…` for a case on a
//!   local drive, `\\wsl.localhost\<distribution>\…` (or the older `\\wsl$\…`) for a case kept
//!   inside a WSL2 distribution.
//! - **WSL ParaView** opens a local-drive case through WSL's automount (`/mnt/c/…`, the same
//!   translation the OpenFOAM bridge uses) and a case inside its own distribution at its Linux
//!   path. A case inside a *different* distribution is refused with a named next action.

use crate::discovery::InstallLocation;
use std::path::Path;

/// Why a path cannot be given to the chosen ParaView.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathError {
    /// The case is in WSL distribution `case_distribution`, ParaView in another one.
    OtherDistribution {
        case_distribution: String,
        paraview_distribution: String,
    },
    /// `windows_to_wsl_path` refused it (network path, relative path, unsafe characters).
    NotReachable(String),
}

impl std::fmt::Display for PathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PathError::OtherDistribution {
                case_distribution,
                paraview_distribution,
            } => write!(
                f,
                "The case is inside WSL distribution '{case_distribution}', but the chosen \
                 ParaView runs in '{paraview_distribution}', which cannot open it. Choose a \
                 Windows ParaView or one in '{case_distribution}' in Settings > ParaView."
            ),
            PathError::NotReachable(why) => write!(f, "ParaView in WSL2 cannot open {why}"),
        }
    }
}

/// `path` (a Windows-side path the app holds) as the ParaView at `location` must be given it.
pub fn for_paraview(path: &Path, location: &InstallLocation) -> Result<String, PathError> {
    match location {
        InstallLocation::Native { .. } => Ok(path.to_string_lossy().into_owned()), // path-ok: handed to ParaView, never logged
        InstallLocation::Wsl { distribution, .. } => {
            if let Ok((case_distribution, linux)) =
                wsl2_bridge::installation::wsl_unc_to_distro_path(path)
            {
                return if case_distribution.eq_ignore_ascii_case(distribution) {
                    Ok(linux)
                } else {
                    Err(PathError::OtherDistribution {
                        case_distribution,
                        paraview_distribution: distribution.clone(),
                    })
                };
            }
            // A Linux path the app was given directly (tests, or a Linux build): as is.
            let text = path.to_string_lossy(); // path-ok: translated, never logged
            if text.starts_with('/') {
                return Ok(text.into_owned());
            }
            wsl2_bridge::windows_to_wsl_path(path)
                .map_err(|e| PathError::NotReachable(e.to_string()))
        }
    }
}

/// Paths written *into* generated files are relative to nothing the user did not choose: the
/// case folder and files inside it. This strips a path to its form relative to `case_dir`
/// when it lies inside it (for display and logs, Security Baseline: no user names).
pub fn display_relative(path: &Path, case_dir: &Path) -> String {
    match path.strip_prefix(case_dir) {
        Ok(rel) => format!("<case>/{}", rel.to_string_lossy().replace('\\', "/")), // path-ok: case-relative
        Err(_) => path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned()) // path-ok: the file's own name
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn wsl(d: &str) -> InstallLocation {
        InstallLocation::Wsl {
            distribution: d.into(),
            bin_dir: "/usr/bin".into(),
        }
    }

    #[test]
    fn test_native_paraview_gets_the_windows_path() {
        let native = InstallLocation::Native {
            bin_dir: PathBuf::from(r"C:\Program Files\ParaView 5.12.0\bin"),
        };
        assert_eq!(
            for_paraview(Path::new(r"C:\cases\wing\wing.foam"), &native).unwrap(),
            r"C:\cases\wing\wing.foam"
        );
        assert_eq!(
            for_paraview(Path::new(r"\\wsl.localhost\Ubuntu\home\u\c.foam"), &native).unwrap(),
            r"\\wsl.localhost\Ubuntu\home\u\c.foam"
        );
    }

    #[test]
    fn test_wsl_paraview_gets_automount_or_its_own_linux_path() {
        assert_eq!(
            for_paraview(Path::new(r"C:\cases\wing\wing.foam"), &wsl("Ubuntu")).unwrap(),
            "/mnt/c/cases/wing/wing.foam"
        );
        assert_eq!(
            for_paraview(
                Path::new(r"\\wsl.localhost\Ubuntu\home\u\c.foam"),
                &wsl("Ubuntu")
            )
            .unwrap(),
            "/home/u/c.foam"
        );
        assert_eq!(
            for_paraview(Path::new(r"\\wsl$\Ubuntu\home\u\c.foam"), &wsl("ubuntu")).unwrap(),
            "/home/u/c.foam"
        );
        let e =
            for_paraview(Path::new(r"\\wsl.localhost\Debian\c.foam"), &wsl("Ubuntu")).unwrap_err();
        assert!(e.to_string().contains("Settings > ParaView"));
        let e = for_paraview(Path::new(r"\\server\share\c.foam"), &wsl("Ubuntu")).unwrap_err();
        assert!(matches!(e, PathError::NotReachable(_)));
    }

    #[test]
    fn test_display_relative_hides_the_user_folder() {
        let case = Path::new("/home/someone/cases/wing");
        assert_eq!(
            display_relative(&case.join("StokesFOAM/view.pvsm"), case),
            "<case>/StokesFOAM/view.pvsm"
        );
        assert_eq!(
            display_relative(Path::new("/elsewhere/x.png"), case),
            "x.png"
        );
    }
}
