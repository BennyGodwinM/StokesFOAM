//! Exports for other tools (MSH-35, PST-13, INT-10):
//!
//! - **VTK** through OpenFOAM's own `foamToVTK`, run by the OpenFOAM bridge with an argument
//!   list built per dialect (ESI v2406 and Foundation OpenFOAM 11 spell the options
//!   differently), with progress from its `Time: <t>` lines.
//! - **CGNS** through the user's ParaView (`pvpython` and its `CGNSWriter`): neither OpenFOAM
//!   v2406 nor OpenFOAM 11 ships a `foamToCGNS`, so without a ParaView that has Python the
//!   export is disabled with that reason.

use crate::job::{Finisher, JobOutcome, Progress, ProgressParser};
use crate::python::{py_num, py_str};
use crate::version::Unavailable;
use crate::view::{is_safe_name, CaseType};
use wsl2_bridge::OpenFoamVersion;

/// Which times to export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimeSelection {
    /// The newest time only (`-latestTime`).
    Latest,
    /// Every time the run wrote (and `0` when `include_zero`).
    All,
    /// These time directory names.
    Times(Vec<String>),
    /// The mesh alone, no fields (MSH-35).
    MeshOnly,
}

/// What `foamToVTK` writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VtkExportOptions {
    pub times: TimeSelection,
    /// Fields to write; empty: all.
    pub fields: Vec<String>,
    /// Boundary patches to write; empty: all of them.
    pub patches: Vec<String>,
    /// Every patch of the case (needed to express a selection on OpenFOAM 11, which can only
    /// exclude patches).
    pub all_patches: Vec<String>,
    /// Write the cells (the internal mesh).
    pub internal: bool,
    /// Write the boundary patches.
    pub boundary: bool,
    /// Legacy `.vtk` instead of XML `.vtu`/`.vtp` (v2406; OpenFOAM 11 always writes legacy).
    pub legacy: bool,
    pub include_zero: bool,
}

impl Default for VtkExportOptions {
    fn default() -> Self {
        Self {
            times: TimeSelection::Latest,
            fields: Vec::new(),
            patches: Vec::new(),
            all_patches: Vec::new(),
            internal: true,
            boundary: true,
            legacy: false,
            include_zero: false,
        }
    }
}

/// A field name no case has: selecting only it writes the mesh with no fields, in both
/// dialects (an empty `-fields ()` means "all" in some versions).
pub const MESH_ONLY_FIELD: &str = "stokesfoamMeshOnly";

/// Whether `-legacy` can be chosen, and why not.
pub fn legacy_toggle(version: OpenFoamVersion) -> Result<(), Unavailable> {
    match version {
        OpenFoamVersion::V2406 => Ok(()),
        OpenFoamVersion::V11 => Err(Unavailable::new(
            "OpenFOAM 11's foamToVTK always writes legacy .vtk files.",
            "Nothing to choose: the export is legacy VTK, which every ParaView reads.",
        )),
    }
}

fn word_list(names: &[String]) -> String {
    format!("({})", names.join(" "))
}

/// The `foamToVTK` arguments (after the program name) for the case at `case_wsl` (its path
/// inside WSL). Every name is checked to be an OpenFOAM word first.
pub fn foam_to_vtk_args(
    version: OpenFoamVersion,
    case_wsl: &str,
    options: &VtkExportOptions,
) -> Result<Vec<String>, Unavailable> {
    let bad = options
        .fields
        .iter()
        .chain(&options.patches)
        .chain(&options.all_patches)
        .find(|n| !is_safe_name(n));
    if let Some(bad) = bad {
        return Err(Unavailable::new(
            format!("'{bad}' is not an OpenFOAM name, so it cannot be exported."),
            "Rename the field or patch in the case files, then export again.",
        ));
    }
    if !options.internal && !options.boundary {
        return Err(Unavailable::new(
            "Nothing to export: both the cells and the boundary patches are off.",
            "Turn on Cells or Boundary patches, then export again.",
        ));
    }
    let mut args = vec!["-case".to_string(), case_wsl.to_string()];
    match &options.times {
        TimeSelection::Latest | TimeSelection::MeshOnly => args.push("-latestTime".into()),
        TimeSelection::All => {
            if !options.include_zero {
                args.push("-noZero".into());
            }
        }
        TimeSelection::Times(names) => {
            if names.is_empty() {
                return Err(Unavailable::new(
                    "No time is selected.",
                    "Choose at least one time, or Latest, then export again.",
                ));
            }
            if let Some(bad) = names
                .iter()
                .find(|n| crate::foam_case::time_value(n).is_none())
            {
                return Err(Unavailable::new(
                    format!("'{bad}' is not a time of this case."),
                    "Choose times from the list, then export again.",
                ));
            }
            args.push("-time".into());
            args.push(names.join(","));
        }
    }
    if options.times == TimeSelection::MeshOnly {
        args.push("-fields".into());
        args.push(format!("({MESH_ONLY_FIELD})"));
    } else if !options.fields.is_empty() {
        args.push("-fields".into());
        args.push(word_list(&options.fields));
    }
    match version {
        OpenFoamVersion::V2406 => {
            if !options.internal {
                args.push("-no-internal".into());
            }
            if !options.boundary {
                args.push("-no-boundary".into());
            } else if !options.patches.is_empty() {
                args.push("-patches".into());
                args.push(word_list(&options.patches));
            }
            if options.legacy {
                args.push("-legacy".into());
            }
        }
        OpenFoamVersion::V11 => {
            if !options.internal {
                args.push("-noInternal".into());
            }
            if !options.boundary {
                args.push("-excludePatches".into());
                args.push("(\".*\")".into());
            } else if !options.patches.is_empty() {
                let excluded: Vec<String> = options
                    .all_patches
                    .iter()
                    .filter(|p| !options.patches.contains(p))
                    .cloned()
                    .collect();
                if !excluded.is_empty() {
                    args.push("-excludePatches".into());
                    args.push(word_list(&excluded));
                }
            }
        }
    }
    Ok(args)
}

/// How many times an export writes (for the progress bar), given the case's time names.
pub fn time_count(options: &VtkExportOptions, available: &[(String, f64)]) -> u32 {
    let n = match &options.times {
        TimeSelection::Latest | TimeSelection::MeshOnly => 1,
        TimeSelection::All => available
            .iter()
            .filter(|t| options.include_zero || t.1 != 0.0)
            .count()
            .max(1),
        TimeSelection::Times(names) => names.len(),
    };
    n as u32
}

/// Progress from `foamToVTK`'s `Time: <t>` lines.
pub struct FoamToVtkProgress {
    pub total: u32,
    done: u32,
}

impl FoamToVtkProgress {
    pub fn new(total: u32) -> Self {
        Self { total, done: 0 }
    }
}

impl ProgressParser for FoamToVtkProgress {
    fn line(&mut self, line: &str) -> Option<Progress> {
        let time = line.trim().strip_prefix("Time: ")?.trim();
        self.done += 1;
        Some(Progress {
            done: self.done,
            total: self.total.max(self.done),
            message: format!("Writing time {time}"),
        })
    }
}

/// The outcome of a finished `foamToVTK`: success names where the files are; a failure quotes
/// OpenFOAM's own `FOAM FATAL` message.
pub fn foam_to_vtk_finisher(output_label: String) -> Finisher {
    Box::new(move |code, tail| match code {
        Some(0) => {
            let written = tail
                .iter()
                .filter(|l| {
                    let l = l.trim_start();
                    l.starts_with("Internal") || l.starts_with("Boundary") || l.starts_with("Patch")
                })
                .count();
            JobOutcome::Succeeded {
                summary: format!(
                    "Exported {written} VTK file{} to {output_label}. Open them in ParaView with \
                     File > Open.",
                    if written == 1 { "" } else { "s" }
                ),
            }
        }
        other => {
            let fatal = tail
                .iter()
                .position(|l| l.contains("FOAM FATAL"))
                .and_then(|i| tail[i + 1..].iter().find(|l| !l.trim().is_empty()))
                .map(|l| l.trim().to_string());
            JobOutcome::Failed {
                problem: match (fatal, other) {
                    (Some(msg), _) => format!("foamToVTK stopped with an error: {msg}"),
                    (None, Some(code)) => format!("foamToVTK exited with code {code}."),
                    (None, None) => "foamToVTK ended unexpectedly.".to_string(),
                },
                next_action: "Open the export log for foamToVTK's full output, fix the case, \
                              then export again."
                    .to_string(),
            }
        }
    })
}

/// What the CGNS export writes.
#[derive(Clone, Debug, PartialEq)]
pub struct CgnsExportOptions {
    /// The `.foam` marker, in ParaView's path space.
    pub foam_file: String,
    pub case_type: CaseType,
    /// Times to write (one `.cgns` file each).
    pub times: Vec<f64>,
    /// Fields to write; empty: all.
    pub fields: Vec<String>,
    /// The output folder, in ParaView's path space.
    pub output_dir: String,
    /// File name stem (`<stem>_<time>.cgns`).
    pub stem: String,
}

/// Whether CGNS export is possible with `paraview` (its capabilities) — the reason names the
/// fix when not.
pub fn cgns_available(
    capabilities: Option<&crate::version::Capabilities>,
) -> Result<(), Unavailable> {
    match capabilities {
        None => Err(Unavailable::new(
            "CGNS export needs ParaView: neither OpenFOAM v2406 nor OpenFOAM 11 includes \
             foamToCGNS.",
            "Install ParaView 5.10 or later (with Python) from https://www.paraview.org/download/, \
             then choose Refresh in Settings > ParaView.",
        )),
        Some(c) => c.cgns_writer.clone(),
    }
}

/// The pvpython script that writes the CGNS files: the cells of each time, merged into one
/// unstructured grid, through ParaView's `CGNSWriter`. Prints progress markers and, per
/// file, `STOKESFOAM_CELLS <time> <cells>` (checked by the validation harness).
pub fn cgns_script(options: &CgnsExportOptions) -> Result<String, Unavailable> {
    if let Some(bad) = options.fields.iter().find(|n| !is_safe_name(n)) {
        return Err(Unavailable::new(
            format!("'{bad}' is not an OpenFOAM name, so it cannot be exported."),
            "Rename the field in the case files, then export again.",
        ));
    }
    if !options
        .stem
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        || options.stem.is_empty()
    {
        return Err(Unavailable::new(
            "The CGNS file name may hold only letters, digits, '.', '_' and '-'.",
            "Choose another name, then export again.",
        ));
    }
    let times: Vec<String> = options.times.iter().map(|t| py_num(*t)).collect();
    let fields: Vec<String> = options.fields.iter().map(|f| py_str(f)).collect();
    Ok(format!(
        r#"# Written by StokesFOAM: CGNS export through ParaView's CGNSWriter. Runs in pvpython.
import os, sys
from paraview.simple import *
times = [{times}]
os.makedirs({out}, exist_ok=True)
case = OpenFOAMReader(FileName={foam})
case.CaseType = {case_type}
case.MeshRegions = ["internalMesh"]
fields = [{fields}]
if fields:
    case.CellArrays = fields
case.SkipZeroTime = 0
case.UpdatePipelineInformation()
merged = MergeBlocks(Input=case)
for i, t in enumerate(times):
    print("STOKESFOAM_PROGRESS %d %d Writing time %g" % (i, len(times), t), flush=True)
    merged.UpdatePipeline(t)
    name = os.path.join({out}, "%s_%g.cgns" % ({stem}, t))
    SaveData(name, proxy=merged)  # the .cgns extension selects CGNSWriter
    cells = merged.GetDataInformation().GetNumberOfCells()
    print("STOKESFOAM_CELLS %g %d %s" % (t, cells, os.path.basename(name)), flush=True)
print("STOKESFOAM_PROGRESS %d %d Done" % (len(times), len(times)), flush=True)
"#,
        times = times.join(", "),
        out = py_str(&options.output_dir),
        foam = py_str(&options.foam_file),
        case_type = py_str(options.case_type.python_text()),
        fields = fields.join(", "),
        stem = py_str(&options.stem),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> VtkExportOptions {
        VtkExportOptions {
            all_patches: vec!["inlet".into(), "outlet".into(), "walls".into()],
            ..VtkExportOptions::default()
        }
    }

    #[test]
    fn test_v2406_arguments() {
        let mut o = opts();
        o.times = TimeSelection::Times(vec!["0.5".into(), "1".into()]);
        o.fields = vec!["p".into(), "U".into()];
        o.patches = vec!["inlet".into()];
        o.legacy = true;
        let a = foam_to_vtk_args(OpenFoamVersion::V2406, "/mnt/c/my case", &o).unwrap();
        assert_eq!(
            a,
            vec![
                "-case",
                "/mnt/c/my case",
                "-time",
                "0.5,1",
                "-fields",
                "(p U)",
                "-patches",
                "(inlet)",
                "-legacy"
            ]
        );
        o.boundary = false;
        o.legacy = false;
        o.times = TimeSelection::All;
        let a = foam_to_vtk_args(OpenFoamVersion::V2406, "/c", &o).unwrap();
        assert_eq!(
            a,
            vec!["-case", "/c", "-noZero", "-fields", "(p U)", "-no-boundary"]
        );
    }

    #[test]
    fn test_v11_arguments_express_patch_choice_by_exclusion() {
        let mut o = opts();
        o.patches = vec!["walls".into()];
        o.internal = false;
        let a = foam_to_vtk_args(OpenFoamVersion::V11, "/c", &o).unwrap();
        assert_eq!(
            a,
            vec![
                "-case",
                "/c",
                "-latestTime",
                "-noInternal",
                "-excludePatches",
                "(inlet outlet)"
            ]
        );
        assert!(legacy_toggle(OpenFoamVersion::V11).is_err());
        assert!(legacy_toggle(OpenFoamVersion::V2406).is_ok());
    }

    #[test]
    fn test_mesh_only_selects_no_field() {
        let mut o = opts();
        o.times = TimeSelection::MeshOnly;
        let a = foam_to_vtk_args(OpenFoamVersion::V2406, "/c", &o).unwrap();
        assert_eq!(
            a,
            vec![
                "-case",
                "/c",
                "-latestTime",
                "-fields",
                "(stokesfoamMeshOnly)"
            ]
        );
    }

    #[test]
    fn test_refusals_name_the_fix() {
        let mut o = opts();
        o.fields = vec!["p; rm".into()];
        assert!(foam_to_vtk_args(OpenFoamVersion::V2406, "/c", &o)
            .unwrap_err()
            .next_action
            .contains("Rename"));
        let mut o = opts();
        o.internal = false;
        o.boundary = false;
        assert!(foam_to_vtk_args(OpenFoamVersion::V2406, "/c", &o).is_err());
        let mut o = opts();
        o.times = TimeSelection::Times(vec!["latest".into()]);
        assert!(foam_to_vtk_args(OpenFoamVersion::V2406, "/c", &o).is_err());
    }

    #[test]
    fn test_progress_and_outcome_parsing() {
        let mut p = FoamToVtkProgress::new(2);
        assert_eq!(p.line("Create mesh for time = 1"), None);
        let a = p.line("Time: 0.5").unwrap();
        assert_eq!((a.done, a.total), (1, 2));
        assert_eq!(a.message, "Writing time 0.5");
        let tail: Vec<String> = [
            "Time: 1",
            "    Internal  : \"VTK/c_0.vtk\"",
            "    Boundary  : \"VTK/inlet/inlet_0.vtk\"",
        ]
        .map(String::from)
        .to_vec();
        match (foam_to_vtk_finisher("<case>/VTK".into()))(Some(0), &tail) {
            JobOutcome::Succeeded { summary } => {
                assert!(summary.starts_with("Exported 2 VTK files to <case>/VTK."))
            }
            o => panic!("{o:?}"),
        }
        let tail: Vec<String> = ["--> FOAM FATAL ERROR: ", "", "    Cannot find patch xyz"]
            .map(String::from)
            .to_vec();
        match (foam_to_vtk_finisher("x".into()))(Some(1), &tail) {
            JobOutcome::Failed { problem, .. } => assert!(problem.contains("Cannot find patch")),
            o => panic!("{o:?}"),
        }
        let avail = vec![("0".to_string(), 0.0), ("1".to_string(), 1.0)];
        let mut o = opts();
        o.times = TimeSelection::All;
        assert_eq!(time_count(&o, &avail), 1);
        o.include_zero = true;
        assert_eq!(time_count(&o, &avail), 2);
    }

    #[test]
    fn test_cgns_script_and_availability() {
        let s = cgns_script(&CgnsExportOptions {
            foam_file: r"C:\c\c.foam".into(),
            case_type: CaseType::Reconstructed,
            times: vec![1.0, 2.5],
            fields: vec!["p".into()],
            output_dir: r"C:\c\CGNS".into(),
            stem: "c".into(),
        })
        .unwrap();
        assert!(s.contains("times = [1.0, 2.5]"));
        assert!(s.contains(r#"FileName="C:\\c\\c.foam""#));
        assert!(s.contains("SaveData(name, proxy=merged)"));
        let e = cgns_available(None).unwrap_err();
        assert!(e.problem.contains("foamToCGNS") && e.next_action.contains("Settings > ParaView"));
    }
}
