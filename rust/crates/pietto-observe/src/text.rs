//! The canonical single-line text escape shared, byte for byte, by the flat
//! pure boundaries (`_escape_text` in package and capability,
//! `escape_pure_text` in module).

use std::fmt::Write as _;

use pyvalue::PyStr;

/// Escape `\\`, `\t`, `\n`, `\r`; other C0 controls and DEL as `\xNN`; lone
/// surrogates as `\uNNNN`. The result never holds a surrogate, so it is
/// plain UTF-8.
pub(crate) fn escape(value: &PyStr) -> String {
    let mut escaped = String::with_capacity(value.as_surrogatepass_bytes().len());
    for cp in value.code_points() {
        match cp {
            0x5C => escaped.push_str("\\\\"),
            0x09 => escaped.push_str("\\t"),
            0x0A => escaped.push_str("\\n"),
            0x0D => escaped.push_str("\\r"),
            0x00..0x20 | 0x7F => {
                let _ = write!(escaped, "\\x{cp:02x}");
            }
            0xD800..=0xDFFF => {
                let _ = write!(escaped, "\\u{cp:04x}");
            }
            _ => escaped.push(char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER)),
        }
    }
    escaped
}

/// Python `text == literal` for an ASCII or UTF-8 literal.
pub(crate) fn is(text: &PyStr, literal: &str) -> bool {
    text.as_surrogatepass_bytes() == literal.as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_like_the_python_loop() {
        let text = PyStr::from_code_points([0x5C, 0x09, 0x0A, 0x0D, 0x00, 0x1F, 0x7F, 0xE9, 0xDC80, 0x1F600])
            .expect("valid code points");
        assert_eq!(escape(&text), "\\\\\\t\\n\\r\\x00\\x1f\\x7f\u{e9}\\udc80\u{1f600}");
        assert!(is(&PyStr::from("root"), "root"));
        assert!(!is(&PyStr::from_code_points([0xDC80]).expect("valid"), "\u{fffd}"));
    }
}
