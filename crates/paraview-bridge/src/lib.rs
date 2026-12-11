//! StokesFOAM's bridge to ParaView (INT-01, MSH-35, PST-03, PST-13, INT-10).
//!
//! ParaView (BSD-3-Clause, Kitware) is an **external program the user installs**, exactly like
//! OpenFOAM: StokesFOAM never bundles it, never links it, and contains no Python of its own
//! (ARC-01). This crate is the pure logic of driving it:
//!
//! - [`discovery`]: finding ParaView on Windows (Program Files, the registry's App Paths and
//!   Uninstall keys, `PATH`), inside WSL2 distributions (`paraview`, `pvpython`, `pvbatch`,
//!   `paraFoam`), or at a path the user picked; reading its version.
//! - [`view`], [`pvsm`], [`python`]: a description of the app's current view and the two text
//!   files that reproduce it in ParaView — a `.pvsm` state file (plain XML, no Python needed)
//!   and an optional `paraview.simple` script for users who want to tinker.
//! - [`foam_case`], [`paths`]: the `<case>.foam` marker, time and layout detection, and the
//!   translation of a case path into the path space of the chosen ParaView (Windows or WSL).
//! - [`export`]: `foamToVTK` argument lists per OpenFOAM dialect with progress parsing, and
//!   the CGNS export capability check.
//! - [`vtk_legacy`]: a native legacy-VTK writer for the app's own cell selections (S-02's failed
//!   cells), so highlighting needs neither OpenFOAM nor ParaView's Python.
//! - [`catalyst`]: ParaView Catalyst in-situ coupling (OpenFOAM v2406's `catalyst` function
//!   object, its Catalyst 2 pipeline script) with capability checks per version.
//! - [`render`]: pvbatch batch-rendering scripts and their progress protocol.
//! - [`launch`], [`job`]: argument-list launches (never a shell string) and cancellable
//!   background jobs with progress.
//!
//! **Security:** every external program is started with a separate argument per value; case
//! paths and user text never reach a shell. Every generated file escapes what it embeds (XML
//! attribute escaping for `.pvsm`, Python string-literal escaping for `.py`).

pub mod catalyst;
pub mod colour;
pub mod discovery;
pub mod export;
pub mod foam_case;
pub mod job;
pub mod launch;
pub mod paths;
pub mod pvsm;
pub mod python;
pub mod render;
pub mod version;
pub mod view;
pub mod vtk_legacy;
mod xml;

pub use discovery::{InstallLocation, InstallSource, ParaViewInstall};
pub use version::{Capabilities, ParaViewVersion};
pub use view::ViewSpec;

/// The page users download ParaView from — shown as text and opened only when the user clicks
/// it (INT-22: no network access the user did not ask for).
pub const DOWNLOAD_URL: &str = "https://www.paraview.org/download/";

/// What every ParaView feature shows when no ParaView was found.
pub const INSTALL_PROMPT: &str = "Install ParaView to use this. Download it from \
     https://www.paraview.org/download/ (ParaView 5.10 or later), then open Settings > ParaView \
     and choose Refresh.";

/// The licence line for the About window and the bill of materials (INT-01).
pub const LICENCE_NOTICE: &str = "ParaView is © Kitware, Inc. and contributors, distributed \
     under the BSD 3-Clause licence. StokesFOAM starts the ParaView you installed as a separate \
     program; it does not include or link it.";
