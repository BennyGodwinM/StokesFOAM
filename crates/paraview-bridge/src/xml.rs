//! The few XML helpers the `.pvsm` writer needs. Every value is escaped: a case path or patch
//! name can never close an attribute or inject an element.

/// `text` escaped for a double-quoted XML attribute value.
pub fn attr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            // XML 1.0 cannot carry other control characters at all; they are dropped.
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// A number as ParaView writes it: shortest round-tripping text, never `NaN`/`inf` (replaced by
/// 0, which no generated property relies on).
pub fn num(v: f64) -> String {
    if v.is_finite() {
        let s = format!("{v}");
        if s == "-0" {
            "0".to_string()
        } else {
            s
        }
    } else {
        "0".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_attr_escapes_markup_and_quotes() {
        assert_eq!(
            attr(r#"C:\a&b\"x"<y>'z'"#),
            r"C:\a&amp;b\&quot;x&quot;&lt;y&gt;&apos;z&apos;"
        );
        assert_eq!(attr("a\nb\u{1}c"), "a&#10;bc");
    }

    #[test]
    fn test_num_round_trips_and_cleans_non_finite() {
        assert_eq!(num(0.1), "0.1");
        assert_eq!(num(-0.0), "0");
        assert_eq!(num(1e-12), "0.000000000001");
        assert_eq!(num(f64::NAN), "0");
        assert_eq!(num(3.0), "3");
    }
}
