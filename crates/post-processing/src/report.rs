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
}
