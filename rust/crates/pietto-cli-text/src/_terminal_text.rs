//! Mirror of `pietto._terminal_text` (`src/pietto/_terminal_text.py`, 28 lines; Pietto 191f0eed).
//! Unicode controls that single-line terminal text shows as escapes.

/// py: `_terminal_text.py:8` — the `str.translate` table: C1 controls (NEL and CSI among them),
/// the Arabic letter mark, the left-to-right and right-to-left marks, the line and paragraph
/// separators, the bidi embeddings and overrides, and the bidi isolates.
pub fn _escapes(code: char) -> bool {
    matches!(
        u32::from(code),
        0x80..=0x9F | 0x061C | 0x200E | 0x200F | 0x2028..=0x202E | 0x2066..=0x2069
    )
}

/// py: `_terminal_text.py:21` — write each C1, separator or bidi control as `\uNNNN`.
///
/// Text presentation applies this after its own C0 and DEL escaping, so source text cannot
/// drive the terminal, break the line or reorder it.
pub fn escape_unicode_controls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for code in text.chars() {
        if _escapes(code) {
            out.push_str(&format!("\\u{:04x}", u32::from(code)));
        } else {
            out.push(code);
        }
    }
    out
}

/// `escape_unicode_controls` over a `str` that may hold lone surrogates, which `translate`
/// keeps as they are.
pub fn escape_unicode_controls_py(text: &pyvalue::PyStr) -> pyvalue::PyStr {
    let mut out = pyvalue::PyStr::new();
    for code in text.code_points() {
        if char::from_u32(code).is_some_and(_escapes) {
            out.push_str(&format!("\\u{code:04x}"));
        } else {
            out.push(code);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{escape_unicode_controls, escape_unicode_controls_py};

    #[test]
    fn surrogates_stay() {
        let text = pyvalue::PyStr::from_code_points([0x85, 0xDCFF, 0x61, 0xD800]).unwrap();
        let want = pyvalue::PyStr::from_code_points(
            "\\u0085"
                .chars()
                .map(u32::from)
                .chain([0xDCFF, 0x61, 0xD800]),
        )
        .unwrap();
        assert_eq!(escape_unicode_controls_py(&text), want);
    }

    #[test]
    fn table_edges() {
        let text: String = [
            '\u{7f}', '\u{80}', '\u{9f}', '\u{a0}', '\u{61c}', '\u{200d}', '\u{200e}', '\u{200f}',
            '\u{2027}', '\u{2028}', '\u{202e}', '\u{202f}', '\u{2065}', '\u{2066}', '\u{2069}',
            '\u{206a}',
        ]
        .into_iter()
        .collect();
        assert_eq!(
            escape_unicode_controls(&text),
            "\u{7f}\\u0080\\u009f\u{a0}\\u061c\u{200d}\\u200e\\u200f\u{2027}\\u2028\\u202e\u{202f}\
             \u{2065}\\u2066\\u2069\u{206a}"
        );
    }
}
