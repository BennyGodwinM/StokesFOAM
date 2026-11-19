//! TOR-05-7Bqk6Wh: a plain-text report containing the case name, mesh cell count, and the
//! displayed field values — matching the S-05 wireframe's Report Preview shape exactly
//! ("Case: plane.stl, simpleFoam, 842,114 cells.").

use std::io;
use std::path::Path;

pub fn generate_report_text(
    case_name: &str,
    solver: &str,
    cell_count: usize,
    point: [f64; 3],
    field_values: &[(String, String)],
) -> String {
    let mut text = format!(
        "Case: {case_name}, {solver}, {} cells.\n",
        format_thousands(cell_count)
    );
    text.push_str(&format!(
        "Point ({:.2}, {:.2}, {:.2})\n",
        point[0], point[1], point[2]
    ));
    for (name, value) in field_values {
        text.push_str(&format!("{name} = {value}\n"));
    }
    text
}

fn format_thousands(n: usize) -> String {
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

/// TOR-07-6iiNBJ9: appends an attached credibility record (one line per item, from
/// `numerical_trust::credibility::CredibilityRecord::report_lines`) to the report text, after a
/// blank line. The lines are passed in rather than the record itself so this crate does not
/// depend on `numerical-trust` (which depends on this crate).
pub fn append_credibility_section(report_text: &str, credibility_lines: &[String]) -> String {
    let mut text = report_text.to_string();
    if credibility_lines.is_empty() {
        return text;
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push('\n');
    for line in credibility_lines {
        text.push_str(line);
        text.push('\n');
    }
    text
}

pub fn write_report(path: &Path, text: &str) -> io::Result<()> {
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_report_text_contains_case_name_cell_count_and_field_values() {
        let text = generate_report_text(
            "plane.stl",
            "simpleFoam",
            842_114,
            [1.20, 0.00, 0.35],
            &[
                ("p".to_string(), "-142.3 Pa".to_string()),
                ("U".to_string(), "(18.1, 0.2, -0.4) m/s".to_string()),
            ],
        );
        assert!(text.contains("Case: plane.stl, simpleFoam, 842,114 cells."));
        assert!(text.contains("p = -142.3 Pa"));
        assert!(text.contains("U = (18.1, 0.2, -0.4) m/s"));
    }

    #[test]
    fn test_format_thousands() {
        assert_eq!(format_thousands(842_114), "842,114");
        assert_eq!(format_thousands(5), "5");
        assert_eq!(format_thousands(1000), "1,000");
    }

    /// TOR-07-6iiNBJ9: an attached credibility record appears in full in the report text,
    /// after the case and field-value lines.
    #[test]
    fn test_tor_07_6iinbj9_report_text_includes_attached_credibility_record() {
        let base = generate_report_text("plane.stl", "simpleFoam", 842_114, [0.0; 3], &[]);
        let lines = vec![
            "Credibility record — run run-1".to_string(),
            "Mesh convergence (GCI): Done — 1.8% (Cd), verdict Pass (tolerance 3%)".to_string(),
            "Validation basis: Not Done".to_string(),
        ];
        let text = append_credibility_section(&base, &lines);
        assert!(text.starts_with(&base));
        for line in &lines {
            assert!(text.contains(line.as_str()), "missing {line}");
        }
        assert_eq!(append_credibility_section(&base, &[]), base);
    }
}
