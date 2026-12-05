//! `shutil.get_terminal_size().columns`, which `argparse.HelpFormatter`
//! reads (less 2) as its width each time it builds one.

use pyvalue::PyStr;
use pyvalue::unicode::{is_decimal, is_space};

/// The decimal value of a `str.isdecimal()` code point: Unicode encodes
/// decimal digits in contiguous runs that start at zero.
fn decimal_value(cp: u32) -> u8 {
    let run = (1..=cp).take_while(|k| is_decimal(cp - k)).count();
    u8::try_from(run % 10).unwrap_or(0)
}

/// `int(s)` (base 10) as CPython 3.13 reads a `str`, saturated to `i64`;
/// `None` where it raises `ValueError`.
#[must_use]
pub fn py_int(s: &PyStr) -> Option<i64> {
    // _PyUnicode_TransformDecimalAndSpaceToASCII, then PyLong_FromString.
    let mut ascii = Vec::with_capacity(s.len());
    for cp in s.code_points() {
        ascii.push(match cp {
            0..=126 => u8::try_from(cp).ok()?,
            _ if is_space(cp) => b' ',
            _ if is_decimal(cp) => b'0' + decimal_value(cp),
            _ => return None,
        });
    }
    let is_py_space = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r');
    let start = ascii.iter().position(|b| !is_py_space(b)).unwrap_or(ascii.len());
    let text = &ascii[start..];
    let (negative, digits) = match text.first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let mut value: i128 = 0;
    let mut previous_digit = false;
    let mut end = digits.len();
    for (i, &b) in digits.iter().enumerate() {
        match b {
            b'0'..=b'9' => {
                value = value.saturating_mul(10).saturating_add(i128::from(b - b'0')).min(1 << 64);
                previous_digit = true;
            }
            b'_' if previous_digit && digits.get(i + 1).is_some_and(u8::is_ascii_digit) => previous_digit = false,
            _ => {
                end = i;
                break;
            }
        }
    }
    if end == 0 || !digits[end..].iter().all(is_py_space) {
        return None;
    }
    let value = if negative { -value } else { value };
    Some(i64::try_from(value).unwrap_or(if negative { i64::MIN } else { i64::MAX }))
}

/// `shutil.get_terminal_size().columns` from the `COLUMNS` value (as
/// `os.environ` decodes it) and `os.get_terminal_size(sys.__stdout__)`
/// (`terminal`, `None` where it raises), with the fallback 80.
#[must_use]
pub fn terminal_columns(columns_env: Option<&PyStr>, terminal: impl FnOnce() -> Option<u64>) -> i64 {
    let columns = columns_env.and_then(py_int).unwrap_or(0);
    if columns > 0 {
        return columns;
    }
    match terminal() {
        Some(0) | None => 80,
        Some(n) => i64::try_from(n).unwrap_or(i64::MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(s: &str) -> Option<i64> {
        py_int(&PyStr::from(s))
    }

    #[test]
    fn reads_like_python_int() {
        assert_eq!(int("80"), Some(80));
        assert_eq!(int(" \t80\n"), Some(80));
        assert_eq!(int("+0_8_0"), Some(80));
        assert_eq!(int("-3"), Some(-3));
        assert_eq!(int("\u{0668}\u{0660}"), Some(80));
        assert_eq!(int("\u{2003}12\u{3000}"), Some(12));
        for bad in ["", " ", "8_", "_8", "8__0", "1e3", "0x50", "8 0", "\x1c8", "8\0", "\u{7f}8", "- 8"] {
            assert_eq!(int(bad), None, "{bad:?}");
        }
        assert_eq!(int("99999999999999999999999"), Some(i64::MAX));
    }

    #[test]
    fn falls_back_like_shutil() {
        assert_eq!(terminal_columns(Some(&PyStr::from("120")), || panic!("not asked")), 120);
        assert_eq!(terminal_columns(Some(&PyStr::from("0")), || Some(100)), 100);
        assert_eq!(terminal_columns(Some(&PyStr::from("x")), || None), 80);
        assert_eq!(terminal_columns(None, || Some(0)), 80);
    }
}
