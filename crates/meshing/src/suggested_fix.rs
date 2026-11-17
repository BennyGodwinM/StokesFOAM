//! A documented, deterministic failure-pattern-to-remedy rule table — not geometric
//! sharp-feature analysis, which no TOR requires. TOR-02-tJ0k0k0.

use crate::quality_parser::QualityCheck;

#[derive(Clone, Debug, PartialEq)]
pub struct SuggestedFix {
    pub remedy: String,
}

/// Returns a documented remedy when the failed checks match a known pattern, or `None`
/// otherwise. The only documented pattern so far: non-orthogonality failing alone (the
/// wireframe's own example) suggests a local refinement bump.
pub fn suggest_fix(checks: &[QualityCheck]) -> Option<SuggestedFix> {
    let failed: Vec<&str> = checks
        .iter()
        .filter(|c| !c.passed)
        .map(|c| c.name.as_str())
        .collect();

    if failed == ["Non-orthogonality"] {
        return Some(SuggestedFix {
            remedy: "Add a refinement level near the wing trailing edge (level 5 → 6).".to_string(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str, passed: bool) -> QualityCheck {
        QualityCheck {
            name: name.to_string(),
            passed,
            ..QualityCheck::default()
        }
    }

    /// TOR-02-tJ0k0k0: a mesh failing exactly the documented pattern (non-orthogonality alone)
    /// gets a named, documented remedy.
    #[test]
    fn test_known_failure_pattern_names_documented_remedy() {
        let checks = vec![
            check("Non-orthogonality", false),
            check("Skewness", true),
            check("Aspect ratio", true),
        ];
        let fix = suggest_fix(&checks).expect("should match the documented pattern");
        assert!(fix.remedy.contains("refinement level"));
    }

    #[test]
    fn test_unmatched_pattern_returns_none() {
        let checks = vec![check("Skewness", false), check("Aspect ratio", false)];
        assert_eq!(suggest_fix(&checks), None);
    }
}
