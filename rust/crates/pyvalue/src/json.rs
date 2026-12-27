//! `json.dumps` as CPython 3.13's C encoder writes it, for every argument set
//! Pietto passes: `ensure_ascii`, `sort_keys`, `allow_nan` and the default or
//! compact `separators`, never `indent`, `default`, `cls` or `skipkeys`.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use crate::{PyError, PyErrorKind, PyInt, PyStr, float};

/// A JSON-serializable Python value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `None`.
    Null,
    /// `bool`.
    Bool(bool),
    /// `int`.
    Int(PyInt),
    /// `float`.
    Float(f64),
    /// `str`.
    Str(PyStr),
    /// `list` or `tuple`.
    Array(Vec<Value>),
    /// `dict`, in insertion order. Keys are unique, as in a Python dict.
    Object(Vec<(Key, Value)>),
}

/// A dict key: `json.dumps` accepts `str`, `int`, `float`, `bool` and `None`.
#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    /// `str`.
    Str(PyStr),
    /// `int`, written as `int.__repr__`.
    Int(PyInt),
    /// `float`, written as `float.__repr__` (or `NaN`/`Infinity`).
    Float(f64),
    /// `True` / `False`, written as `"true"` / `"false"`.
    Bool(bool),
    /// `None`, written as `"null"`.
    Null,
}

/// The `json.dumps` keyword arguments Pietto varies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DumpsOptions {
    /// `ensure_ascii` (default `True`).
    pub ensure_ascii: bool,
    /// `sort_keys` (default `False`).
    pub sort_keys: bool,
    /// `allow_nan` (default `True`).
    pub allow_nan: bool,
    /// `separators=(",", ":")` instead of the default `(", ", ": ")`.
    pub compact: bool,
}

impl Default for DumpsOptions {
    fn default() -> Self {
        Self { ensure_ascii: true, sort_keys: false, allow_nan: true, compact: false }
    }
}

/// The deepest container nesting CPython 3.13's encoder accepts when called
/// from ordinary Python code (measured on the oracle: 9998 succeeds, 9999
/// raises `RecursionError`). The real bound is the C recursion budget left at
/// the call site, so a call made under deeper C frames fails sooner.
pub const MAX_DEPTH: usize = 9998;

fn recursion() -> PyError {
    PyError::new(PyErrorKind::RecursionError, "maximum recursion depth exceeded while encoding a JSON object")
}

const HEX: &[u8; 16] = b"0123456789abcdef";

fn push_u_escape(out: &mut Vec<u8>, unit: u32) {
    out.extend_from_slice(b"\\u");
    for shift in [12, 8, 4, 0] {
        out.push(HEX[((unit >> shift) & 0xF) as usize]);
    }
}

/// Write `s` as a JSON string literal (CPython's `encoder_encode_string`).
fn write_str(out: &mut Vec<u8>, s: &PyStr, ensure_ascii: bool) {
    out.push(b'"');
    let bytes = s.as_surrogatepass_bytes();
    // Most texts are printable ASCII without an escape: copied whole.
    if bytes.iter().all(|b| matches!(b, 0x20..=0x7E) && !matches!(b, b'"' | b'\\')) {
        out.extend_from_slice(bytes);
        out.push(b'"');
        return;
    }
    let mut i = 0;
    for cp in s.code_points() {
        let width = match cp {
            0..=0x7F => 1,
            0x80..=0x7FF => 2,
            0x800..=0xFFFF => 3,
            _ => 4,
        };
        match cp {
            0x22 => out.extend_from_slice(b"\\\""),
            0x5C => out.extend_from_slice(b"\\\\"),
            0x08 => out.extend_from_slice(b"\\b"),
            0x0C => out.extend_from_slice(b"\\f"),
            0x0A => out.extend_from_slice(b"\\n"),
            0x0D => out.extend_from_slice(b"\\r"),
            0x09 => out.extend_from_slice(b"\\t"),
            0..=0x1F => push_u_escape(out, cp),
            0x20..=0x7E => out.push(cp as u8),
            _ if !ensure_ascii => out.extend_from_slice(&bytes[i..i + width]),
            0x10000.. => {
                let v = cp - 0x10000;
                push_u_escape(out, 0xD800 | (v >> 10));
                push_u_escape(out, 0xDC00 | (v & 0x3FF));
            }
            _ => push_u_escape(out, cp),
        }
        i += width;
    }
    out.push(b'"');
}

enum Frame<'a> {
    Array(std::slice::Iter<'a, Value>, bool),
    Object(Vec<&'a (Key, Value)>, usize),
}

/// `json.dumps(value, ...)` with `opts`.
///
/// The result is a `str` (a [`PyStr`]): with `ensure_ascii=False` it can
/// hold a lone surrogate, which only the later `.encode` decides about.
///
/// # Errors
/// The exception `json.dumps` raises first, in encoding order: a non-finite
/// float with `allow_nan=False`, an int over 4300 digits, nesting deeper than
/// [`MAX_DEPTH`]; `KitUnsupported` for `sort_keys` over a non-`str` key.
pub fn dumps(value: &Value, opts: &DumpsOptions) -> Result<PyStr, PyError> {
    let (item_sep, key_sep): (&[u8], &[u8]) = if opts.compact { (b",", b":") } else { (b", ", b": ") };
    let mut out: Vec<u8> = Vec::new();
    let mut stack: Vec<Frame<'_>> = Vec::new();
    let mut next = Some(value);
    loop {
        if let Some(v) = next.take() {
            match v {
                Value::Null => out.extend_from_slice(b"null"),
                Value::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
                Value::Int(n) => out.extend_from_slice(n.repr()?.as_bytes()),
                Value::Float(x) => out.extend_from_slice(float::json_float(*x, opts.allow_nan)?.as_bytes()),
                Value::Str(s) => write_str(&mut out, s, opts.ensure_ascii),
                Value::Array(items) => {
                    if stack.len() >= MAX_DEPTH {
                        return Err(recursion());
                    }
                    if items.is_empty() {
                        out.extend_from_slice(b"[]");
                    } else {
                        out.push(b'[');
                        stack.push(Frame::Array(items.iter(), true));
                    }
                }
                Value::Object(pairs) => {
                    if stack.len() >= MAX_DEPTH {
                        return Err(recursion());
                    }
                    if pairs.is_empty() {
                        out.extend_from_slice(b"{}");
                    } else {
                        let mut items: Vec<&(Key, Value)> = pairs.iter().collect();
                        if opts.sort_keys {
                            sort_items(&mut items)?;
                        }
                        out.push(b'{');
                        stack.push(Frame::Object(items, 0));
                    }
                }
            }
        }
        let Some(top) = stack.last_mut() else { break };
        match top {
            Frame::Array(iter, first) => match iter.next() {
                Some(v) => {
                    if !*first {
                        out.extend_from_slice(item_sep);
                    }
                    *first = false;
                    next = Some(v);
                }
                None => {
                    out.push(b']');
                    stack.pop();
                }
            },
            Frame::Object(items, pos) => match items.get(*pos) {
                Some((k, v)) => {
                    let text = match k {
                        Key::Str(s) => s,
                        Key::Int(n) => &PyStr::from(n.repr()?),
                        Key::Float(x) => &PyStr::from(float::json_float(*x, opts.allow_nan)?),
                        Key::Bool(b) => &PyStr::from(if *b { "true" } else { "false" }),
                        Key::Null => &PyStr::from("null"),
                    };
                    if *pos > 0 {
                        out.extend_from_slice(item_sep);
                    }
                    *pos += 1;
                    write_str(&mut out, text, opts.ensure_ascii);
                    out.extend_from_slice(key_sep);
                    next = Some(v);
                }
                None => {
                    out.push(b'}');
                    stack.pop();
                }
            },
        }
    }
    match String::from_utf8(out) {
        Ok(text) => Ok(PyStr::from(text)),
        Err(error) => PyStr::from_surrogatepass_bytes(error.as_bytes())
            .map_err(|_| PyError::new(PyErrorKind::UnicodeDecodeError, "invalid surrogatepass bytes in JSON output")),
    }
}

/// `project_sql_emission_contract.canonical(value)`: `json.dumps(value,
/// ensure_ascii=False, sort_keys=True, separators=(",", ":"),
/// allow_nan=False).encode("utf-8")`. Both layers call it here (crate-dag
/// inversion "pyvalue").
///
/// # Errors
/// What [`dumps`] raises with those options, then `UnicodeEncodeError` for a
/// lone surrogate.
///
/// ```
/// use pyvalue::{json::{dumps_canonical, Key, Value}, PyStr};
/// let s = |t: &str| PyStr::from(t);
/// let doc = Value::Object(vec![(Key::Str(s("b")), Value::Float(1.5)), (Key::Str(s("a")), Value::Str(s("é")))]);
/// assert_eq!(dumps_canonical(&doc).unwrap(), "{\"a\":\"é\",\"b\":1.5}".as_bytes());
/// let e = dumps_canonical(&Value::Float(f64::NAN)).unwrap_err();
/// assert_eq!(e.message, "Out of range float values are not JSON compliant: nan");
/// ```
pub fn dumps_canonical(value: &Value) -> Result<Vec<u8>, PyError> {
    let opts = DumpsOptions { ensure_ascii: false, sort_keys: true, allow_nan: false, compact: true };
    crate::codec::encode_utf8(&dumps(value, &opts)?, crate::codec::Errors::Strict)
}

/// `sorted(d.items())` for `str` keys: code point order.
fn sort_items(items: &mut [&(Key, Value)]) -> Result<(), PyError> {
    if items.iter().any(|(key, _)| !matches!(key, Key::Str(_))) {
        return Err(PyError::new(PyErrorKind::KitUnsupported, "sort_keys over a non-str key"));
    }
    items.sort_by(|a, b| match (&a.0, &b.0) {
        (Key::Str(x), Key::Str(y)) => x.cmp(y),
        _ => std::cmp::Ordering::Equal,
    });
    Ok(())
}
