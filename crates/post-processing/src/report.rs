//! TOR-05-7Bqk6Wh: a plain-text report containing the case name, mesh cell count, and the
//! displayed field values — opening with the S-05 wireframe's Report Preview line
//! ("Case: plane.stl, simpleFoam, 842,114 cells.") and its run metadata.

use std::io;
use std::path::Path;

/// Everything Post-Processing (S-05) is displaying when the user exports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReportContent {
    pub case_name: String,
    /// The `application` entry of the case's `system/controlDict`.
    pub solver: String,
    pub cell_count: usize,
    /// e.g. "Run 3 · Converged at iteration 1,204".
    pub run_line: String,
    /// The final time directory's name, e.g. "1000".
    pub final_time: String,
    /// Whether the run this report describes is recorded as converged.
    pub converged: bool,
    /// The cut plane's description, e.g. "z = 0.5 m", if one was added.
    pub cut_plane: Option<String>,
    /// One line per field, e.g. "p: min -142.3 · max 10 · mean -66.2 Pa".
    pub field_summary: Vec<String>,
    /// The point readout line, if a point was picked.
    pub point_readout: Option<String>,
}

/// The wireframe's Report Preview opening line.
pub fn case_line(case_name: &str, solver: &str, cell_count: usize) -> String {
    format!(
        "Case: {case_name}, {solver}, {} cells.",
        format_thousands(cell_count)
    )
}

pub fn generate_report_text(content: &ReportContent) -> String {
    let mut text = String::from("StokesFOAM post-processing report\n");
    text.push_str(&case_line(
        &content.case_name,
        &content.solver,
        content.cell_count,
    ));
    text.push('\n');
    text.push_str(&format!("{}\n", content.run_line));
    text.push_str(&format!("Final time directory: {}\n", content.final_time));
    if content.converged {
        text.push_str("Residuals converged.\n");
    }
    match &content.cut_plane {
        Some(plane) => text.push_str(&format!("Cut plane: {plane}\n")),
        None => text.push_str("Cut plane: none added.\n"),
    }
    text.push_str("Field summary (cell values; unweighted mean over cells):\n");
    for line in &content.field_summary {
        text.push_str(&format!("  {line}\n"));
    }
    match &content.point_readout {
        Some(line) => text.push_str(&format!("{line}\n")),
        None => text.push_str("Point readout: no point picked on the cut plane.\n"),
    }
    text
}

pub fn format_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out.chars().rev().collect()
}

pub fn write_report(path: &Path, text: &str) -> io::Result<()> {
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_report_text_contains_case_name_cell_count_and_field_values() {
        let text = generate_report_text(&ReportContent {
            case_name: "plane.stl".to_string(),
            solver: "simpleFoam".to_string(),
            cell_count: 842_114,
            run_line: "Run 21 · Converged at iteration 1,204".to_string(),
            final_time: "1204".to_string(),
            converged: true,
            cut_plane: Some("z = 0.35 m".to_string()),
            field_summary: vec!["p: min -142.3 · max 10 · mean -66.2 Pa".to_string()],
            point_readout: Some(
                "Point (1.20, 0.00, 0.35) · p = -142.3 Pa · U = (18.1, 0.2, -0.4) m/s".to_string(),
            ),
        });
        assert!(text.contains("Case: plane.stl, simpleFoam, 842,114 cells.\n"));
        assert!(text.contains("Run 21 · Converged at iteration 1,204\n"));
        assert!(text.contains("Residuals converged.\n"));
        assert!(text.contains("  p: min -142.3 · max 10 · mean -66.2 Pa\n"));
        assert!(text.contains("p = -142.3 Pa · U = (18.1, 0.2, -0.4) m/s"));
    }

    /// No picked point is labelled as such — never a fabricated origin.
    #[test]
    fn test_report_without_a_picked_point_says_so() {
        let text = generate_report_text(&ReportContent::default());
        assert!(text.contains("Point readout: no point picked on the cut plane.\n"));
        assert!(!text.contains("Point ("));
    }

    #[test]
    fn test_format_thousands() {
        assert_eq!(format_thousands(842_114), "842,114");
        assert_eq!(format_thousands(5), "5");
        assert_eq!(format_thousands(1000), "1,000");
    }
}
