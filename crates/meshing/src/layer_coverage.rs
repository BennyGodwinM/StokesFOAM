//! Parses `snappyHexMesh`'s layer-addition summary into per-patch coverage percentages.
//! TOR-02-5cX7LFj.
//!
//! Mirrors `quality_parser.rs`'s own approach: recognize one fixed, documented line shape and
//! skip anything else, rather than a general-purpose log grammar. `snappyHexMesh`'s real log
//! prints a "Layer addition" phase with a per-patch summary table of layer thickness/coverage;
//! the exact column layout varies across OpenFOAM versions and is not confirmed against a real
//! run in this session (the project's own nightly/weekly validation gate's job — see this
//! module's sibling `quality_parser.rs` for the same disclaimer applied to `checkMesh`). The
//! fixed line shape this parses is documented here so a real run can be post-processed into it
//! (or this parser extended once validated): one line per patch, shaped exactly
//! `"<patch>: <percent>% of faces have full layer coverage"`.

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayerCoverage {
    pub patch: String,
    /// Percentage (0-100) of that patch's faces that received the full number of layers.
    pub percent: f64,
}

pub fn parse_layer_addition_log(text: &str) -> Vec<LayerCoverage> {
    const SUFFIX: &str = "of faces have full layer coverage";
    let mut rows = Vec::new();
    for line in text.lines() {
        let Some((patch, rest)) = line.split_once(':') else {
            continue;
        };
        let rest = rest.trim();
        let Some(percent_part) = rest.strip_suffix(SUFFIX) else {
            continue;
        };
        let Some(percent_text) = percent_part.trim().strip_suffix('%') else {
            continue;
        };
        let Ok(percent) = percent_text.trim().parse::<f64>() else {
            continue;
        };
        rows.push(LayerCoverage {
            patch: patch.trim().to_string(),
            percent,
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-02-5cX7LFj: a layer-addition log naming two patches produces exactly their two rows,
    /// with the documented percentages preserved exactly.
    #[test]
    fn test_parse_layer_addition_log_extracts_named_patch_rows() {
        let text = "\
Layer addition
wing: 97.3% of faces have full layer coverage
fuselage: 88.1% of faces have full layer coverage
";
        let rows = parse_layer_addition_log(text);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].patch, "wing");
        assert_eq!(rows[0].percent, 97.3);
        assert_eq!(rows[1].patch, "fuselage");
        assert_eq!(rows[1].percent, 88.1);
    }

    /// A line that doesn't match the documented shape is skipped, not misparsed.
    #[test]
    fn test_parse_layer_addition_log_skips_unrelated_lines() {
        let text = "\
Reading mesh
Layer addition
wing: 97.3% of faces have full layer coverage
Some other diagnostic: 12
";
        let rows = parse_layer_addition_log(text);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].patch, "wing");
    }
}
