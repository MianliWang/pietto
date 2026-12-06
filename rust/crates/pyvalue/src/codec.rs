//! `str.encode` and `bytes.decode` for UTF-8 (and UTF-16-LE length), with the
//! error handlers Pietto's streams and calls use, and CPython's exact error
//! ranges and messages.
//!
//! Under the corpus environment E0 (`LANG=C.UTF-8`) CPython 3.13 opens
//! `sys.stdout` as UTF-8 with `surrogateescape` and `sys.stderr` as UTF-8 with
//! `backslashreplace`; argv and paths are decoded with `surrogateescape`.

use crate::{PyError, PyErrorKind, PyStr};

/// A codec error handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Errors {
    /// `"strict"`.
    Strict,
    /// `"surrogateescape"` (`sys.stdout` under E0; `os.fsdecode`).
    SurrogateEscape,
    /// `"backslashreplace"` (`sys.stderr` under E0).
    BackslashReplace,
    /// `"surrogatepass"`.
    SurrogatePass,
}

fn is_surrogate(cp: u32) -> bool {
    (0xD800..=0xDFFF).contains(&cp)
}

fn char_escape(cp: u32) -> String {
    if cp <= 0xFF {
        format!("\\x{cp:02x}")
    } else if cp <= 0xFFFF {
        format!("\\u{cp:04x}")
    } else {
        format!("\\U{cp:08x}")
    }
}

/// `str(UnicodeEncodeError(...))` for the code points `[start, end)` of `cps`.
pub(crate) fn encode_error(encoding: &str, cps: &[u32], start: usize, end: usize, reason: &str) -> PyError {
    let message = if end - start == 1 {
        format!("'{encoding}' codec can't encode character '{}' in position {start}: {reason}", char_escape(cps[start]))
    } else {
        format!("'{encoding}' codec can't encode characters in position {start}-{}: {reason}", end - 1)
    };
    PyError::new(PyErrorKind::UnicodeEncodeError, message)
}

/// `s.encode("utf-8", errors)`.
///
/// CPython's encoder takes a whole run of consecutive surrogates as one error
/// range; `surrogateescape` writes the U+DC80..=U+DCFF prefix of the run and
/// then raises over the rest of it.
///
/// # Errors
/// `UnicodeEncodeError` for a surrogate the handler cannot write.
///
/// ```
/// use pyvalue::{codec::{encode_utf8, Errors}, PyStr};
/// let s = PyStr::from_code_points([0x61, 0xDC80, 0x62]).unwrap();
/// assert_eq!(encode_utf8(&s, Errors::SurrogateEscape).unwrap(), b"a\x80b");
/// assert_eq!(encode_utf8(&s, Errors::BackslashReplace).unwrap(), b"a\\udc80b");
/// let e = encode_utf8(&s, Errors::Strict).unwrap_err();
/// assert_eq!(e.message, "'utf-8' codec can't encode character '\\udc80' in position 1: surrogates not allowed");
/// ```
pub fn encode_utf8(s: &PyStr, errors: Errors) -> Result<Vec<u8>, PyError> {
    if !s.has_surrogates() || errors == Errors::SurrogatePass {
        return Ok(s.as_surrogatepass_bytes().to_vec());
    }
    let cps: Vec<u32> = s.code_points().collect();
    let mut out = Vec::with_capacity(cps.len());
    let mut i = 0;
    while i < cps.len() {
        let cp = cps[i];
        if !is_surrogate(cp) {
            let mut one = PyStr::new();
            one.push(cp);
            out.extend_from_slice(one.as_surrogatepass_bytes());
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i + 1;
        while end < cps.len() && is_surrogate(cps[end]) {
            end += 1;
        }
        match errors {
            Errors::Strict | Errors::SurrogatePass => {
                return Err(encode_error("utf-8", &cps, start, end, "surrogates not allowed"));
            }
            Errors::BackslashReplace => {
                for &c in &cps[start..end] {
                    out.extend_from_slice(char_escape(c).as_bytes());
                }
            }
            Errors::SurrogateEscape => {
                let mut k = start;
                while k < end && (0xDC80..=0xDCFF).contains(&cps[k]) {
                    out.push((cps[k] & 0xFF) as u8);
                    k += 1;
                }
                if k < end {
                    return Err(encode_error("utf-8", &cps, k, end, "surrogates not allowed"));
                }
            }
        }
        i = end;
    }
    Ok(out)
}

/// `len(s.encode("utf-16-le")) // 2`: the UTF-16 code units (LSP positions).
///
/// # Errors
/// `UnicodeEncodeError` at the first surrogate.
pub fn utf16_len(s: &PyStr) -> Result<usize, PyError> {
    let cps: Vec<u32> = s.code_points().collect();
    let mut n = 0;
    for (i, &cp) in cps.iter().enumerate() {
        if is_surrogate(cp) {
            return Err(encode_error("utf-16-le", &cps, i, i + 1, "surrogates not allowed"));
        }
        n += if cp >= 0x10000 { 2 } else { 1 };
    }
    Ok(n)
}

/// How one step of CPython's UTF-8 decoder (`stringlib/codecs.h`) ends.
enum Step {
    Char(u32, usize),
    /// `unexpected end of data`: the rest of the input is the error range.
    End,
    /// `invalid start byte` (range 1) or `invalid continuation byte` (range n).
    Invalid(&'static str, usize),
}

fn decode_step(b: &[u8]) -> Step {
    let c = |i: usize| b.get(i).copied();
    let is_cont = |x: Option<u8>| x.is_some_and(|x| (0x80..=0xBF).contains(&x));
    let ch = b[0];
    if ch < 0x80 {
        return Step::Char(u32::from(ch), 1);
    }
    let bad_start = Step::Invalid("invalid start byte", 1);
    let cont = |n| Step::Invalid("invalid continuation byte", n);
    if ch < 0xE0 {
        if ch < 0xC2 {
            return bad_start;
        }
        if b.len() < 2 {
            return Step::End;
        }
        if !is_cont(c(1)) {
            return cont(1);
        }
        return Step::Char((u32::from(ch & 0x1F) << 6) | u32::from(b[1] & 0x3F), 2);
    }
    if ch < 0xF0 {
        let bad2 = |x: u8| !(0x80..=0xBF).contains(&x) || if x < 0xA0 { ch == 0xE0 } else { ch == 0xED };
        if b.len() < 3 {
            if b.len() >= 2 && bad2(b[1]) {
                return cont(1);
            }
            return Step::End;
        }
        if bad2(b[1]) {
            return cont(1);
        }
        if !is_cont(c(2)) {
            return cont(2);
        }
        let cp = (u32::from(ch & 0x0F) << 12) | (u32::from(b[1] & 0x3F) << 6) | u32::from(b[2] & 0x3F);
        return Step::Char(cp, 3);
    }
    if ch < 0xF5 {
        let bad2 = |x: u8| !(0x80..=0xBF).contains(&x) || if x < 0x90 { ch == 0xF0 } else { ch == 0xF4 };
        if b.len() < 4 {
            if b.len() >= 2 && bad2(b[1]) {
                return cont(1);
            }
            if b.len() >= 3 && !is_cont(c(2)) {
                return cont(2);
            }
            return Step::End;
        }
        if bad2(b[1]) {
            return cont(1);
        }
        if !is_cont(c(2)) {
            return cont(2);
        }
        if !is_cont(c(3)) {
            return cont(3);
        }
        let cp = (u32::from(ch & 0x07) << 18)
            | (u32::from(b[1] & 0x3F) << 12)
            | (u32::from(b[2] & 0x3F) << 6)
            | u32::from(b[3] & 0x3F);
        return Step::Char(cp, 4);
    }
    bad_start
}

fn decode_error(b: &[u8], start: usize, end: usize, reason: &str) -> PyError {
    let message = if end - start == 1 {
        format!("'utf-8' codec can't decode byte 0x{:02x} in position {start}: {reason}", b[start])
    } else {
        format!("'utf-8' codec can't decode bytes in position {start}-{}: {reason}", end - 1)
    };
    PyError::new(PyErrorKind::UnicodeDecodeError, message)
}

/// `b.decode("utf-8", errors)` for `strict`, `surrogateescape` and `surrogatepass`.
///
/// # Errors
/// `UnicodeDecodeError` (strict, or surrogatepass on anything but an encoded
/// surrogate), with CPython's range and reason; `BackslashReplace` is
/// `KitUnsupported`.
///
/// ```
/// use pyvalue::codec::{decode_utf8, Errors};
/// let e = decode_utf8(b"ab\xe2\x82", Errors::Strict).unwrap_err();
/// assert_eq!(e.message, "'utf-8' codec can't decode bytes in position 2-3: unexpected end of data");
/// let s = decode_utf8(b"a\xffb", Errors::SurrogateEscape).unwrap();
/// assert_eq!(s.code_points().collect::<Vec<_>>(), [0x61, 0xDCFF, 0x62]);
/// ```
pub fn decode_utf8(b: &[u8], errors: Errors) -> Result<PyStr, PyError> {
    if errors == Errors::BackslashReplace {
        return Err(PyError::new(PyErrorKind::KitUnsupported, "decode handler"));
    }
    let mut out = PyStr::new();
    let mut i = 0;
    while i < b.len() {
        let (reason, end) = match decode_step(&b[i..]) {
            Step::Char(cp, n) => {
                out.push(cp);
                i += n;
                continue;
            }
            Step::End => ("unexpected end of data", b.len()),
            Step::Invalid(reason, n) => (reason, i + n),
        };
        if errors == Errors::SurrogatePass {
            // PyCodec_SurrogatePassErrors: one three-byte encoded surrogate at the error start, else the error.
            let p = &b[i..];
            let surrogate = (p.len() >= 3 && p[0] & 0xF0 == 0xE0 && p[1] & 0xC0 == 0x80 && p[2] & 0xC0 == 0x80)
                .then(|| (u32::from(p[0] & 0x0F) << 12) | (u32::from(p[1] & 0x3F) << 6) | u32::from(p[2] & 0x3F))
                .filter(|cp| (0xD800..=0xDFFF).contains(cp));
            let Some(cp) = surrogate else {
                return Err(decode_error(b, i, end, reason));
            };
            out.push(cp);
            i += 3;
            continue;
        }
        if errors == Errors::Strict {
            return Err(decode_error(b, i, end, reason));
        }
        for &x in &b[i..end] {
            out.push(0xDC00 | u32::from(x));
        }
        i = end;
    }
    Ok(out)
}
