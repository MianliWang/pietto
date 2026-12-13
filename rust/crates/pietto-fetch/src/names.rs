//! The name rule (draft section 1.5, widened by the lead's S2 rulings): the names fetch refuses
//! to create, on every platform, so a package placed here can be placed anywhere. The read side
//! (`check`) keeps its own rules.

/// Why fetch does not create the path component `name`, in TD2's order; `third_party` when a
/// package manifest, not the consumer, chose it (a transitive mount or an asset path).
pub(crate) fn name_refusal(name: &str, third_party: bool) -> Option<&'static str> {
    let stem = name.split('.').next().unwrap_or_default();
    if third_party && name.starts_with('.') {
        Some("a leading dot")
    } else if name.contains(':') {
        Some("a colon")
    } else if name.chars().any(control_or_bidirectional) {
        Some("a control or bidirectional character")
    } else if is_device(stem) {
        Some("a Windows device name")
    } else if name.ends_with(['.', ' ']) {
        Some("a trailing dot or space")
    } else if stem
        .rsplit_once('~')
        .is_some_and(|(_, digits)| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
    {
        Some("a short-name form")
    } else if name.contains(['<', '>', '"', '|', '?', '*']) {
        Some("a Windows reserved character")
    } else {
        None
    }
}

/// A C0 or C1 control (DEL included) or a bidirectional control.
fn control_or_bidirectional(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

/// `CON`, `PRN`, `AUX`, `NUL`, `COM1` to `COM9`, `COM¹` to `COM³`, `LPT1` to `LPT9` or `LPT¹` to
/// `LPT³`, in any case, also with spaces before the extension (`NUL .pietto`), which Windows drops.
fn is_device(stem: &str) -> bool {
    let upper = stem.trim_end_matches(' ').to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].into_iter().any(|port| {
            upper
                .strip_prefix(port)
                .is_some_and(|digit| digit.chars().count() == 1 && "123456789¹²³".contains(digit))
        })
}

#[cfg(test)]
mod tests {
    use super::name_refusal;

    #[test]
    fn each_reason_in_order() {
        let cases = [
            (".git", true, Some("a leading dot")),
            (".vendor", false, None),
            ("a:b", false, Some("a colon")),
            (".a:b", true, Some("a leading dot")),
            ("a\tb", false, Some("a control or bidirectional character")),
            (
                "a\u{7f}",
                false,
                Some("a control or bidirectional character"),
            ),
            (
                "a\u{85}",
                false,
                Some("a control or bidirectional character"),
            ),
            (
                "a\u{202e}b",
                false,
                Some("a control or bidirectional character"),
            ),
            (
                "a\u{2066}",
                false,
                Some("a control or bidirectional character"),
            ),
            ("con", false, Some("a Windows device name")),
            ("Nul.pietto", false, Some("a Windows device name")),
            ("com1.x.y", false, Some("a Windows device name")),
            ("LPT9", false, Some("a Windows device name")),
            ("com0", false, None),
            ("COM\u{b9}", false, Some("a Windows device name")),
            ("lpt\u{b3}.pietto", false, Some("a Windows device name")),
            ("COM\u{b9}\u{b2}", false, None),
            ("NUL .pietto", false, Some("a Windows device name")),
            ("aux  .x", false, Some("a Windows device name")),
            ("NUL ", false, Some("a Windows device name")),
            ("console", false, None),
            ("x.", false, Some("a trailing dot or space")),
            ("x ", false, Some("a trailing dot or space")),
            ("PROGRA~1", false, Some("a short-name form")),
            ("abc~12.pietto", false, Some("a short-name form")),
            ("a~b", false, None),
            ("a~", false, None),
            ("a<b", false, Some("a Windows reserved character")),
            ("a>b", false, Some("a Windows reserved character")),
            ("a\"b", false, Some("a Windows reserved character")),
            ("a|b", false, Some("a Windows reserved character")),
            ("a?.pietto", false, Some("a Windows reserved character")),
            ("*", false, Some("a Windows reserved character")),
            // The reasons keep their order: an earlier one wins.
            ("nul.a?", false, Some("a Windows device name")),
            ("x?.", false, Some("a trailing dot or space")),
            ("shop.pietto", true, None),
            ("caf\u{e9}", true, None),
        ];
        for (name, third_party, reason) in cases {
            assert_eq!(name_refusal(name, third_party), reason, "{name:?}");
        }
    }
}
