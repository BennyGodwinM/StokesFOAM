//! ParaView Catalyst in-situ coupling (S-04 "Catalyst live"): the solver hands every time step
//! to ParaView while it runs, through OpenFOAM's `catalyst` function object and a Catalyst 2
//! pipeline script, and a ParaView started with `--live=<port>` shows it as it is computed.
//!
//! What each version supports (named in every refusal):
//!
//! | OpenFOAM | Catalyst function object |
//! | --- | --- |
//! | v2406 (ESI) | yes — `libcatalystFoam`, built from OpenFOAM's `modules/catalyst` against a ParaView 5.10+ with Catalyst 2 |
//! | 11 (Foundation) | no — the Foundation release has no Catalyst adaptor |
//!
//! The function object is added through one `#include "stokesfoam-catalyst"` line inside the
//! case's `controlDict` `functions` block, so turning it off removes exactly that line and
//! leaves the user's own function objects untouched.

use crate::python::py_str;
use crate::version::Unavailable;
use crate::view::is_safe_name;
use wsl2_bridge::OpenFoamVersion;

/// The file (in `system/`) holding the function object entry.
pub const INCLUDE_FILE: &str = "stokesfoam-catalyst";
/// The Catalyst pipeline script (in `system/`).
pub const SCRIPT_FILE: &str = "stokesfoam-catalyst.py";
/// The line added to `controlDict`'s `functions` block.
pub const INCLUDE_LINE: &str = "#include \"stokesfoam-catalyst\"";
/// ParaView's default Catalyst Live port.
pub const DEFAULT_PORT: u16 = 22222;
/// The Catalyst channel (the function object's input name) the pipeline reads.
pub const CHANNEL: &str = "region";

/// Whether Catalyst coupling is possible with `openfoam`, and why not.
/// `adaptor`: whether `libcatalystFoam` was found in the OpenFOAM environment (`None`: not
/// checked yet).
pub fn availability(openfoam: OpenFoamVersion, adaptor: Option<bool>) -> Result<(), Unavailable> {
    match (openfoam, adaptor) {
        (OpenFoamVersion::V11, _) => Err(Unavailable::new(
            "OpenFOAM 11 (the OpenFOAM Foundation release) has no ParaView Catalyst function \
             object, so in-situ coupling is not available with it.",
            "Use Live reload in ParaView instead (it follows the solver's written time steps), \
             or choose an OpenFOAM v2406 installation in Settings > OpenFOAM.",
        )),
        (OpenFoamVersion::V2406, Some(false)) => Err(Unavailable::new(
            "OpenFOAM v2406 is installed without its Catalyst adaptor (libcatalystFoam was not \
             found).",
            "In WSL, build it with 'cd $WM_PROJECT_DIR/modules/catalyst && ./Allwmake' (it \
             needs ParaView 5.10 or later with Catalyst in the same distribution), then choose \
             Check again.",
        )),
        (OpenFoamVersion::V2406, None) => Err(Unavailable::new(
            "StokesFOAM has not checked yet whether this OpenFOAM v2406 has its Catalyst \
             adaptor.",
            "Choose Check to look for it.",
        )),
        (OpenFoamVersion::V2406, Some(true)) => Ok(()),
    }
}

/// The function object entry (the include file's whole content — no `FoamFile` header, as
/// it is included inside `functions`).
pub fn function_object(fields: &[String]) -> Result<String, Unavailable> {
    if let Some(bad) = fields.iter().find(|f| !is_safe_name(f)) {
        return Err(Unavailable::new(
            format!("'{bad}' is not an OpenFOAM field name."),
            "Choose fields from the list, then turn Catalyst on again.",
        ));
    }
    let fields = if fields.is_empty() {
        "(\".*\")".to_string()
    } else {
        format!("({})", fields.join(" "))
    };
    Ok(format!(
        "// Written by StokesFOAM: ParaView Catalyst in-situ coupling (Run & Monitor > Catalyst\n\
         // live). Turning it off there removes the #include line from controlDict.\n\
         stokesfoamCatalyst\n\
         {{\n    \
             type            catalyst;\n    \
             libs            (catalystFoam);\n    \
             executeControl  timeStep;\n    \
             executeInterval 1;\n    \
             writeControl    none;\n    \
             scripts         (\"<system>/{SCRIPT_FILE}\");\n    \
             inputs\n    \
             {{\n        \
                 {CHANNEL}\n        \
                 {{\n            \
                     regions     (\".*\");\n            \
                     internal    true;\n            \
                     boundary    false;\n            \
                     fields      {fields};\n        \
                 }}\n    \
             }}\n\
         }}\n"
    ))
}

/// Where the solver finds the ParaView that waits for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveHost {
    /// ParaView runs in the same WSL2 distribution as the solver: `localhost`.
    SameDistribution,
    /// ParaView runs on Windows: `localhost` under WSL's mirrored networking, else the Windows
    /// host's address (the default route's gateway under NAT networking). Decided by the
    /// script when the solver starts.
    WindowsHost,
}

/// The Catalyst 2 pipeline script (ParaView 5.10+): no extracts, only Catalyst Live, so the
/// solver's own output is unchanged. It runs inside the solver's Catalyst (ParaView's
/// Python), never inside StokesFOAM.
pub fn pipeline_script(host: LiveHost, port: u16) -> String {
    let host_code = match host {
        LiveHost::SameDistribution => "_host = \"localhost\"\n".to_string(),
        LiveHost::WindowsHost => "def _windows_host():\n    \
                 import subprocess\n    \
                 try:\n        \
                     mode = subprocess.run([\"wslinfo\", \"--networking-mode\"], capture_output=True, text=True, timeout=5).stdout.strip()\n        \
                     if mode == \"mirrored\":\n            \
                         return \"localhost\"\n    \
                 except Exception:\n        \
                     pass\n    \
                 try:\n        \
                     route = subprocess.run([\"ip\", \"route\", \"show\", \"default\"], capture_output=True, text=True, timeout=5).stdout.split()\n        \
                     return route[route.index(\"via\") + 1]\n    \
                 except Exception:\n        \
                     return \"localhost\"\n\
             _host = _windows_host()\n"
            .to_string(),
    };
    format!(
        "# Written by StokesFOAM: ParaView Catalyst (Catalyst 2) pipeline for OpenFOAM's catalyst\n\
         # function object. Catalyst Live only: connect with 'paraview --live={port}' (or\n\
         # Catalyst > Connect in ParaView) to see the solution while it is computed.\n\
         from paraview.simple import *\n\
         from paraview import catalyst\n\n\
         # The channel the function object's input '{CHANNEL}' feeds.\n\
         {CHANNEL} = TrivialProducer(registrationName={channel})\n\n\
         {host_code}\n\
         options = catalyst.Options()\n\
         options.GlobalTrigger = \"TimeStep\"\n\
         options.EnableCatalystLive = 1\n\
         options.CatalystLiveTrigger = \"TimeStep\"\n\
         options.CatalystLiveURL = \"%s:%d\" % (_host, {port})\n\n\
         def catalyst_execute(info):\n    \
             pass\n",
        channel = py_str(CHANNEL),
    )
}

/// Adds the include line to `controlDict` text (idempotent). `Err` when its `functions` entry
/// is not a `{…}` dictionary (an old list form StokesFOAM does not rewrite).
pub fn enable_in_control_dict(text: &str) -> Result<String, Unavailable> {
    if text.contains(INCLUDE_LINE) {
        return Ok(text.to_string());
    }
    match find_top_level_functions(text) {
        Some(FunctionsBlock::Dictionary { open_brace }) => {
            let mut out = String::with_capacity(text.len() + 40);
            out.push_str(&text[..=open_brace]);
            out.push_str("\n    ");
            out.push_str(INCLUDE_LINE);
            out.push_str(&text[open_brace + 1..]);
            Ok(out)
        }
        Some(FunctionsBlock::Other) => Err(Unavailable::new(
            "The case's controlDict lists its function objects in a form StokesFOAM does not \
             edit.",
            "Add the line #include \"stokesfoam-catalyst\" inside its functions block by hand, \
             or rewrite the case from Case Setup.",
        )),
        None => {
            let mut out = text.trim_end().to_string();
            out.push_str("\n\nfunctions\n{\n    ");
            out.push_str(INCLUDE_LINE);
            out.push_str("\n}\n");
            Ok(out)
        }
    }
}

/// Removes the include line (and nothing else).
pub fn disable_in_control_dict(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(INCLUDE_LINE) {
        // Drop the line's own leading whitespace and the newline before it.
        let before = &rest[..at];
        let trimmed = before.trim_end_matches([' ', '\t']);
        let trimmed = trimmed.strip_suffix('\n').unwrap_or(trimmed);
        out.push_str(trimmed);
        rest = &rest[at + INCLUDE_LINE.len()..];
    }
    out.push_str(rest);
    out
}

enum FunctionsBlock {
    Dictionary { open_brace: usize },
    Other,
}

/// The top-level `functions` keyword of a dictionary file, skipping comments, strings and
/// nested blocks (`FoamFile { … }`).
fn find_top_level_functions(text: &str) -> Option<FunctionsBlock> {
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        if c == b'"' {
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        match c {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0
            && text[i..].starts_with("functions")
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
            && !bytes
                .get(i + "functions".len())
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            let after = i + "functions".len();
            let next = text[after..].find(|ch: char| !ch.is_whitespace())? + after;
            return Some(if bytes[next] == b'{' {
                FunctionsBlock::Dictionary { open_brace: next }
            } else {
                FunctionsBlock::Other
            });
        }
        i += 1;
    }
    None
}

/// The fixed WSL script that looks for the Catalyst adaptor once the OpenFOAM environment
/// (`$1`) is loaded. Prints `ADAPTOR\t<path>` (empty when not found).
pub const ADAPTOR_PROBE_SCRIPT: &str = r#"__sf_env="$1"; set --; if [ -f "$__sf_env" ]; then . "$__sf_env" >/dev/null 2>&1; fi; __sf_found=""; for __sf_d in "$FOAM_USER_LIBBIN" "$FOAM_SITE_LIBBIN" "$FOAM_LIBBIN"; do if [ -n "$__sf_d" ] && [ -f "$__sf_d/libcatalystFoam.so" ]; then __sf_found="$__sf_d/libcatalystFoam.so"; break; fi; done; printf 'ADAPTOR\t%s\n' "$__sf_found""#;

/// The `wsl.exe` arguments of the adaptor probe.
pub fn adaptor_probe_argv(distribution: &str, openfoam_bashrc: &str) -> Vec<String> {
    vec![
        "-d".to_string(),
        distribution.to_string(),
        "--exec".to_string(),
        "bash".to_string(),
        "-c".to_string(),
        ADAPTOR_PROBE_SCRIPT.to_string(),
        "stokesfoam-catalyst-probe".to_string(),
        openfoam_bashrc.to_string(),
    ]
}

/// Whether the probe found the adaptor.
pub fn parse_adaptor_probe(text: &str) -> bool {
    text.lines().any(|l| {
        l.trim_end_matches('\r')
            .strip_prefix("ADAPTOR\t")
            .is_some_and(|p| p.trim().ends_with("libcatalystFoam.so"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTROL_DICT: &str = r#"FoamFile
{
    version 2.0; // functions { not this }
    object controlDict;
}
application simpleFoam;
/* functions { nor this } */
functions
{
    forces { type forces; }
}
"#;

    #[test]
    fn test_enable_adds_one_include_inside_functions_and_disable_restores() {
        let on = enable_in_control_dict(CONTROL_DICT).unwrap();
        assert_eq!(on.matches(INCLUDE_LINE).count(), 1);
        let at = on.find(INCLUDE_LINE).unwrap();
        assert!(on[..at].ends_with("functions\n{\n    "));
        assert_eq!(enable_in_control_dict(&on).unwrap(), on, "idempotent");
        assert_eq!(disable_in_control_dict(&on), CONTROL_DICT);
    }

    #[test]
    fn test_enable_appends_a_functions_block_when_there_is_none() {
        let text = "FoamFile { object controlDict; }\napplication simpleFoam;\n";
        let on = enable_in_control_dict(text).unwrap();
        assert!(on.ends_with("functions\n{\n    #include \"stokesfoam-catalyst\"\n}\n"));
        assert!(!disable_in_control_dict(&on).contains("stokesfoam"));
    }

    #[test]
    fn test_list_form_functions_is_refused() {
        let e = enable_in_control_dict("functions ( a b );\n").unwrap_err();
        assert!(e.next_action.contains("by hand"));
    }

    #[test]
    fn test_availability_per_version() {
        let e = availability(OpenFoamVersion::V11, Some(true)).unwrap_err();
        assert!(e.problem.contains("OpenFOAM 11") && e.next_action.contains("Live reload"));
        assert!(availability(OpenFoamVersion::V2406, Some(true)).is_ok());
        let e = availability(OpenFoamVersion::V2406, Some(false)).unwrap_err();
        assert!(e.next_action.contains("Allwmake"));
        assert!(availability(OpenFoamVersion::V2406, None).is_err());
    }

    #[test]
    fn test_function_object_and_pipeline() {
        let fo = function_object(&["U".into(), "p".into()]).unwrap();
        assert!(fo.contains("type            catalyst;"));
        assert!(fo.contains("libs            (catalystFoam);"));
        assert!(fo.contains("scripts         (\"<system>/stokesfoam-catalyst.py\");"));
        assert!(fo.contains("fields      (U p);"));
        assert!(!fo.contains("FoamFile"));
        assert!(function_object(&["a b".into()]).is_err());
        let s = pipeline_script(LiveHost::WindowsHost, 22222);
        assert!(s.contains("TrivialProducer(registrationName=\"region\")"));
        assert!(s.contains("options.EnableCatalystLive = 1"));
        assert!(s.contains("wslinfo"));
        assert!(pipeline_script(LiveHost::SameDistribution, 5).contains("_host = \"localhost\""));
    }

    #[test]
    fn test_adaptor_probe() {
        let argv = adaptor_probe_argv("Ubuntu", "/usr/lib/openfoam/openfoam2406/etc/bashrc");
        assert_eq!(argv[5], ADAPTOR_PROBE_SCRIPT);
        assert_eq!(argv[7], "/usr/lib/openfoam/openfoam2406/etc/bashrc");
        assert!(parse_adaptor_probe(
            "ADAPTOR\t/opt/of/platforms/lib/libcatalystFoam.so\n"
        ));
        assert!(!parse_adaptor_probe("ADAPTOR\t\n"));
    }
}
