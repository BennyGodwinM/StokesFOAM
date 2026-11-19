//! Parses `snappyHexMesh`'s layer-addition summary table into per-patch Layer Coverage rows.
//! TOR-02-u3UOhXx.
//!
//! **Source format.** After layer addition `snappyHexMesh` prints one summary table
//! (`snappyLayerDriver::printLayerInfo`, `src/mesh/snappyHexMesh/snappyHexMeshDriver/
//! snappyLayerDriver.C` — the same layout in ESI OpenFOAM v2406 and Foundation OpenFOAM 11):
//!
//! ```text
//! patch     faces    layers   overall thickness
//!                             [m]       [%]
//! -----     -----    ------   ---       ---
//! wing      2264     2.97     0.0122    96.3
//! fuselage  5120     2.84     0.0215    88.9
//! ```
//!
//! one row per patch that requested layers: the patch name, its face count, the average number
//! of layers its faces received, the average overall layer thickness in metres, and that
//! thickness as a percentage of the thickness the requested layers would have — the per-patch
//! layer coverage percentage the log reports, which is what the Layer Coverage row shows
//! verbatim. (Before adding layers, snappyHexMesh also prints a shorter `patch faces layers`
//! table of the *requested* counts; it has no `overall thickness` header and is not parsed.)
//! When the table is printed more than once, the last one — the final mesh — is used. Every
//! other log line is skipped; a row that does not have exactly the five columns above ends the
//! table rather than being misread.

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayerCoverage {
    pub patch: String,
    /// The log's `[%]` column for the patch: the layer coverage percentage (0-100).
    pub percent: f64,
    /// The patch's face count (`faces` column).
    #[serde(default)]
    pub faces: u64,
    /// The average number of layers its faces received (`layers` column).
    #[serde(default)]
    pub average_layers: f64,
    /// The average overall layer thickness, metres (`[m]` column).
    #[serde(default)]
    pub thickness_m: f64,
}

fn is_summary_header(line: &str) -> bool {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    tokens == ["patch", "faces", "layers", "overall", "thickness"]
}

fn parse_row(line: &str) -> Option<LayerCoverage> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let [patch, faces, layers, thickness, percent] = tokens.as_slice() else {
        return None;
    };
    Some(LayerCoverage {
        patch: patch.to_string(),
        faces: faces.parse().ok()?,
        average_layers: layers.parse().ok()?,
        thickness_m: thickness.parse().ok()?,
        percent: percent.parse().ok()?,
    })
}

/// The rows of the last layer-addition summary table in `text`; empty if there is none.
pub fn parse_layer_addition_log(text: &str) -> Vec<LayerCoverage> {
    let lines: Vec<&str> = text.lines().collect();
    let Some(header) = lines.iter().rposition(|l| is_summary_header(l)) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let mut i = header + 1;
    // The units line ("[m] [%]") and the dashed underline.
    while i < lines.len() {
        let t = lines[i].trim();
        if t.starts_with('[') || (!t.is_empty() && t.split_whitespace().all(|w| w.starts_with('-')))
        {
            i += 1;
        } else {
            break;
        }
    }
    while i < lines.len() {
        match parse_row(lines[i]) {
            Some(row) => rows.push(row),
            None => break,
        }
        i += 1;
    }
    rows
}

/// The `nProcs : N` line of an OpenFOAM program's banner — how many processes the program
/// itself reports running on (TOR-02-beIdTso; a serial run prints `nProcs : 1`). `None` when
/// the text has no such line (the program never printed its banner).
pub fn parse_nprocs(text: &str) -> Option<u32> {
    text.lines().find_map(|l| {
        let (key, value) = l.split_once(':')?;
        (key.trim() == "nProcs").then(|| value.trim().parse().ok())?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\
Adding layers
Layer addition iteration 0
patch     faces    layers
-----     -----    ------
wing      2264     3
fuselage  5120     3
Extruding 7384 out of 7384 faces (100%). Removed extrusion at 0 faces.
Doing final balancing
---------------------

patch     faces    layers   overall thickness
                            [m]       [%]
-----     -----    ------   ---       ---
wing      2264     2.97     0.0122    96.3
fuselage  5120     2.84     0.0215    88.9

Layer mesh : cells:52211  faces:163334  points:58102
";

    /// TOR-02-u3UOhXx: the real summary table's per-patch rows, with the `[%]` column verbatim
    /// — and the earlier requested-layers table is not mistaken for it.
    #[test]
    fn test_parses_the_layer_summary_table() {
        let rows = parse_layer_addition_log(LOG);
        assert_eq!(
            rows,
            vec![
                LayerCoverage {
                    patch: "wing".to_string(),
                    percent: 96.3,
                    faces: 2264,
                    average_layers: 2.97,
                    thickness_m: 0.0122,
                },
                LayerCoverage {
                    patch: "fuselage".to_string(),
                    percent: 88.9,
                    faces: 5120,
                    average_layers: 2.84,
                    thickness_m: 0.0215,
                },
            ]
        );
    }

    /// No summary table (layer addition never ran) gives no rows, never invented ones.
    #[test]
    fn test_no_table_no_rows() {
        assert!(parse_layer_addition_log("Reading mesh\nwing: 97.3% of faces\n").is_empty());
    }

    /// TOR-02-beIdTso: the banner's own process count.
    #[test]
    fn test_parse_nprocs_from_banner() {
        assert_eq!(
            parse_nprocs("PID    : 4242\nnProcs : 4\nHosts  :\n"),
            Some(4)
        );
        assert_eq!(parse_nprocs("PID    : 4242\nCase   : /mnt/c/x\n"), None);
    }
}
