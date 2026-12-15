//! `json.loads(s)` for a `str` as CPython 3.13's C scanner (`_json.c`) reads
//! it: the same accepted documents, the same `JSONDecodeError` messages and
//! positions (code points), the same hook calls in the same order.
//!
//! The four hooks Pietto passes (`parse_float`, `parse_int`,
//! `parse_constant`, `object_pairs_hook`) are closures; their defaults are
//! Python's (`float`, `int` with the 4300-digit limit, `NaN`/`Infinity`/
//! `-Infinity`, and plain `dict` building: first position, last value).

use crate::json::{Key, MAX_DEPTH, Value};
use crate::{PyError, PyErrorKind, PyInt, PyStr};

/// A hook from the scanned text to a value (`parse_float`, `parse_int`,
/// `parse_constant`).
pub type TextHook<'a> = Box<dyn FnMut(&str) -> Result<Value, PyError> + 'a>;
/// `object_pairs_hook`: the pairs of one object, in document order.
pub type PairsHook<'a> = Box<dyn FnMut(Vec<(PyStr, Value)>) -> Result<Value, PyError> + 'a>;

/// The decoder hooks; `Hooks::default()` is `json.loads(s)` with no keywords.
pub struct Hooks<'a> {
    /// `parse_float`, called with the text of a number that has a fraction or
    /// an exponent.
    pub parse_float: TextHook<'a>,
    /// `parse_int`, called with the text of an integer.
    pub parse_int: TextHook<'a>,
    /// `parse_constant`, called with `NaN`, `Infinity` or `-Infinity`.
    pub parse_constant: TextHook<'a>,
    /// `object_pairs_hook`; `None` builds a dict.
    pub object_pairs_hook: Option<PairsHook<'a>>,
    /// What calling each hook costs CPython's C recursion budget, in the
    /// order `[parse_float, parse_int, parse_constant, object_pairs_hook]`.
    pub costs: [HookCost; 4],
}

/// The C recursion units CPython spends to call a hook at the innermost
/// level (measured on the oracle: under `n` open containers a call succeeds
/// while `n + units <= 9998`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookCost {
    /// Not called through the call protocol: `float`/`int` as `parse_*`
    /// (special-cased by `_json.c`), `list` as `object_pairs_hook`, or no hook.
    Free,
    /// A C callable called through `tp_call` or a builtin method, as the
    /// default `parse_constant` (`dict.__getitem__`) or a class: one unit,
    /// "... while calling a Python object".
    CCallable,
    /// A Python function (every hook Pietto passes): two units, and the bare
    /// "maximum recursion depth exceeded".
    PythonFunction,
}

impl HookCost {
    fn check(self, open: usize) -> Result<(), PyError> {
        let (units, what) = match self {
            Self::Free => return Ok(()),
            Self::CCallable => (1, " while calling a Python object"),
            Self::PythonFunction => (2, ""),
        };
        if open + units > MAX_DEPTH {
            return Err(PyError::new(PyErrorKind::RecursionError, format!("maximum recursion depth exceeded{what}")));
        }
        Ok(())
    }
}

impl Default for Hooks<'_> {
    fn default() -> Self {
        Self {
            costs: [HookCost::Free, HookCost::Free, HookCost::CCallable, HookCost::Free],
            parse_float: Box::new(|t| Ok(Value::Float(t.parse().unwrap_or(f64::NAN)))),
            parse_int: Box::new(default_int),
            parse_constant: Box::new(|t| {
                Ok(Value::Float(match t {
                    "NaN" => f64::NAN,
                    "Infinity" => f64::INFINITY,
                    _ => f64::NEG_INFINITY,
                }))
            }),
            object_pairs_hook: None,
        }
    }
}

/// `int(text)` for a JSON integer, with CPython's str-to-int digit limit.
fn default_int(t: &str) -> Result<Value, PyError> {
    let (neg, digits) = t.strip_prefix('-').map_or((false, t), |d| (true, d));
    if digits.len() > crate::int::INT_MAX_STR_DIGITS {
        return Err(PyError::new(
            PyErrorKind::ValueError,
            format!(
                "Exceeds the limit ({} digits) for integer string conversion: value has {} digits; \
                 use sys.set_int_max_str_digits() to increase the limit",
                crate::int::INT_MAX_STR_DIGITS,
                digits.len()
            ),
        ));
    }
    Ok(Value::Int(PyInt::from_decimal(neg, digits).unwrap_or_else(|| PyInt::from(0))))
}

/// A Python `dict` built from pairs: a repeated key keeps its first
/// position and takes its last value.
#[must_use]
pub fn dict_from_pairs(pairs: Vec<(PyStr, Value)>) -> Value {
    let mut index: std::collections::HashMap<PyStr, usize> = std::collections::HashMap::new();
    let mut out: Vec<(Key, Value)> = Vec::with_capacity(pairs.len());
    for (k, v) in pairs {
        if let Some(&i) = index.get(&k) {
            out[i].1 = v;
        } else {
            index.insert(k.clone(), out.len());
            out.push((Key::Str(k), v));
        }
    }
    Value::Object(out)
}

enum Fail {
    /// `StopIteration(pos)`: no value starts at `pos` ("Expecting value").
    Stop(usize),
    Raise(PyError),
}

impl From<PyError> for Fail {
    fn from(e: PyError) -> Self {
        Self::Raise(e)
    }
}

struct Doc<'s> {
    cps: &'s [u32],
}

impl Doc<'_> {
    fn at(&self, i: usize) -> Option<u32> {
        self.cps.get(i).copied()
    }
    fn is(&self, i: usize, c: char) -> bool {
        self.at(i) == Some(c as u32)
    }
    fn skip_ws(&self, mut i: usize) -> usize {
        while matches!(self.at(i), Some(0x20 | 0x09 | 0x0A | 0x0D)) {
            i += 1;
        }
        i
    }
    fn matches(&self, i: usize, word: &str) -> bool {
        word.chars().enumerate().all(|(k, c)| self.is(i + k, c))
    }
    /// `JSONDecodeError(msg, doc, pos)`.
    fn error(&self, msg: &str, pos: usize) -> PyError {
        let before = &self.cps[..pos.min(self.cps.len())];
        let lineno = before.iter().filter(|&&c| c == 0x0A).count() + 1;
        let colno = before.iter().rposition(|&c| c == 0x0A).map_or(pos + 1, |nl| pos - nl);
        PyError::new(PyErrorKind::JSONDecodeError, format!("{msg}: line {lineno} column {colno} (char {pos})"))
    }
    fn hex4(&self, from: usize) -> Option<u32> {
        (from..from + 4).try_fold(0u32, |acc, i| Some((acc << 4) | char::from_u32(self.at(i)?)?.to_digit(16)?))
    }

    /// `scanstring_unicode` with `strict=True`; `end` is just past the quote.
    fn scanstring(&self, end: usize) -> Result<(PyStr, usize), PyError> {
        let begin = end - 1;
        let len = self.cps.len();
        let mut out = PyStr::new();
        let mut end = end;
        loop {
            let mut next = end;
            while next < len && !matches!(self.cps[next], 0x22 | 0x5C) {
                if self.cps[next] <= 0x1F {
                    return Err(self.error("Invalid control character at", next));
                }
                out.push(self.cps[next]);
                next += 1;
            }
            if next >= len {
                return Err(self.error("Unterminated string starting at", begin));
            }
            next += 1;
            if self.cps[next - 1] == 0x22 {
                return Ok((out, next));
            }
            if next == len {
                return Err(self.error("Unterminated string starting at", begin));
            }
            let c = self.cps[next];
            if c != u32::from(b'u') {
                end = next + 1;
                let mapped = match char::from_u32(c) {
                    Some('"') => 0x22,
                    Some('\\') => 0x5C,
                    Some('/') => 0x2F,
                    Some('b') => 0x08,
                    Some('f') => 0x0C,
                    Some('n') => 0x0A,
                    Some('r') => 0x0D,
                    Some('t') => 0x09,
                    _ => return Err(self.error("Invalid \\escape", end - 2)),
                };
                out.push(mapped);
                continue;
            }
            next += 1;
            end = next + 4;
            if end >= len {
                return Err(self.error("Invalid \\uXXXX escape", next - 1));
            }
            let mut cp = self.hex4(next).ok_or_else(|| self.error("Invalid \\uXXXX escape", end - 5))?;
            if (0xD800..=0xDBFF).contains(&cp) && end + 6 < len && self.is(end, '\\') && self.is(end + 1, 'u') {
                let low = self.hex4(end + 2).ok_or_else(|| self.error("Invalid \\uXXXX escape", end + 1))?;
                if (0xDC00..=0xDFFF).contains(&low) {
                    cp = 0x10000 + ((cp - 0xD800) << 10) + (low - 0xDC00);
                    end += 6;
                }
            }
            out.push(cp);
        }
    }

    /// `_match_number_unicode`.
    fn number(&self, start: usize, open: usize, hooks: &mut Hooks<'_>) -> Result<(Value, usize), Fail> {
        let len = self.cps.len();
        let digit = |i: usize| self.at(i).is_some_and(|c| (0x30..=0x39).contains(&c));
        let mut idx = start;
        if self.is(idx, '-') {
            idx += 1;
            if idx >= len {
                return Err(Fail::Stop(start));
            }
        }
        if self.at(idx).is_some_and(|c| (0x31..=0x39).contains(&c)) {
            idx += 1;
            while digit(idx) {
                idx += 1;
            }
        } else if self.is(idx, '0') {
            idx += 1;
        } else {
            return Err(Fail::Stop(start));
        }
        let mut is_float = false;
        if idx + 1 < len && self.is(idx, '.') && digit(idx + 1) {
            is_float = true;
            idx += 2;
            while digit(idx) {
                idx += 1;
            }
        }
        if idx + 1 < len && (self.is(idx, 'e') || self.is(idx, 'E')) {
            let e_start = idx;
            idx += 1;
            if idx + 1 < len && (self.is(idx, '-') || self.is(idx, '+')) {
                idx += 1;
            }
            while digit(idx) {
                idx += 1;
            }
            if digit(idx - 1) {
                is_float = true;
            } else {
                idx = e_start;
            }
        }
        let text: String = self.cps[start..idx].iter().map(|&c| char::from(c as u8)).collect();
        let v = if is_float {
            hooks.costs[0].check(open)?;
            (hooks.parse_float)(&text)?
        } else {
            hooks.costs[1].check(open)?;
            (hooks.parse_int)(&text)?
        };
        Ok((v, idx))
    }
}

enum Frame {
    Array(Vec<Value>),
    Object(Vec<(PyStr, Value)>, PyStr),
}

fn recursion(what: &str) -> Fail {
    Fail::Raise(PyError::new(
        PyErrorKind::RecursionError,
        format!("maximum recursion depth exceeded while decoding a JSON {what} from a unicode string"),
    ))
}

/// `json.loads(s, ...)` with `hooks`.
///
/// # Errors
/// `JSONDecodeError` with CPython's message and position, `RecursionError`
/// past [`MAX_DEPTH`] containers, the `ValueError` of an integer over 4300
/// digits, or whatever a hook raises, in document order.
///
/// ```
/// use pyvalue::json::Value;
/// use pyvalue::json_read::{loads, Hooks};
/// use pyvalue::PyStr;
/// let e = loads(&PyStr::from("[1,]"), &mut Hooks::default()).unwrap_err();
/// assert_eq!(e.message, "Illegal trailing comma before end of array: line 1 column 3 (char 2)");
/// let v = loads(&PyStr::from("[NaN]"), &mut Hooks::default()).unwrap();
/// assert!(matches!(&v, Value::Array(a) if matches!(a[0], Value::Float(x) if x.is_nan())));
/// ```
pub fn loads(s: &PyStr, hooks: &mut Hooks<'_>) -> Result<Value, PyError> {
    if s.code_points().next() == Some(0xFEFF) {
        let doc = Doc { cps: &[0xFEFF] };
        return Err(doc.error("Unexpected UTF-8 BOM (decode using utf-8-sig)", 0));
    }
    decode_document(s, hooks)
}

/// Check one complete JSON value without converting numbers or building
/// containers. Database text can contain repeated keys and integer literals
/// wider than the interpreter's conversion limit. Callers retain the input.
#[must_use]
pub fn is_json_text(text: &str) -> bool {
    let mut hooks = Hooks {
        parse_int: Box::new(|_| Ok(Value::Null)),
        parse_float: Box::new(|_| Ok(Value::Null)),
        parse_constant: Box::new(|_| Err(PyError::new(PyErrorKind::ValueError, "Non-JSON constant".to_owned()))),
        ..Hooks::default()
    };
    let cps: Vec<u32> = text.chars().map(u32::from).collect();
    let doc = Doc { cps: &cps };
    scan::<false>(&doc, doc.skip_ws(0), &mut hooks).is_ok_and(|(_, end)| doc.skip_ws(end) == cps.len())
}

/// `json.loads(b, ...)` for `bytes`: `b.decode(json.detect_encoding(b),
/// "surrogatepass")`, then the `str` scanner without its BOM check.
///
/// ```
/// use pyvalue::json_read::{loads_bytes, Hooks};
/// assert!(loads_bytes(b"\xef\xbb\xbf[1]", &mut Hooks::default()).is_ok());
/// let e = loads_bytes(b"[\xff]", &mut Hooks::default()).unwrap_err();
/// assert_eq!(e.message, "'utf-8' codec can't decode byte 0xff in position 1: invalid start byte");
/// ```
///
/// # Errors
/// As [`loads`], plus the `UnicodeDecodeError` of the UTF-8 decode;
/// `KitUnsupported` for input `detect_encoding` reads as UTF-16 or UTF-32
/// (a BOM or a NUL in the first two bytes).
pub fn loads_bytes(b: &[u8], hooks: &mut Hooks<'_>) -> Result<Value, PyError> {
    let utf16_or_32 = b.starts_with(&[0xFF, 0xFE])
        || b.starts_with(&[0xFE, 0xFF])
        || b.starts_with(&[0, 0, 0xFE, 0xFF])
        || ((b.len() >= 4 || b.len() == 2) && (b[0] == 0 || b[1] == 0));
    if utf16_or_32 {
        return Err(PyError::new(PyErrorKind::KitUnsupported, "json.loads of UTF-16/UTF-32 bytes"));
    }
    let body = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    decode_document(&crate::codec::decode_utf8(body, crate::codec::Errors::SurrogatePass)?, hooks)
}

fn decode_document(s: &PyStr, hooks: &mut Hooks<'_>) -> Result<Value, PyError> {
    let cps: Vec<u32> = s.code_points().collect();
    let doc = Doc { cps: &cps };
    let start = doc.skip_ws(0);
    let (value, end) = match scan::<true>(&doc, start, hooks) {
        Ok(found) => found,
        Err(Fail::Stop(pos)) => return Err(doc.error("Expecting value", pos)),
        Err(Fail::Raise(e)) => return Err(e),
    };
    let end = doc.skip_ws(end);
    if end != cps.len() {
        return Err(doc.error("Extra data", end));
    }
    Ok(value)
}

/// Read `"key" :` at `i`, returning the key and the index after the colon's
/// whitespace.
fn read_key(doc: &Doc<'_>, i: usize) -> Result<(PyStr, usize), Fail> {
    if !doc.is(i, '"') {
        return Err(Fail::Raise(doc.error("Expecting property name enclosed in double quotes", i)));
    }
    let (key, i) = doc.scanstring(i + 1)?;
    let i = doc.skip_ws(i);
    if !doc.is(i, ':') {
        return Err(Fail::Raise(doc.error("Expecting ':' delimiter", i)));
    }
    Ok((key, doc.skip_ws(i + 1)))
}

fn close_object(pairs: Vec<(PyStr, Value)>, open: usize, hooks: &mut Hooks<'_>) -> Result<Value, PyError> {
    match hooks.object_pairs_hook.as_mut() {
        Some(hook) => {
            hooks.costs[3].check(open)?;
            hook(pairs)
        }
        None => Ok(dict_from_pairs(pairs)),
    }
}

fn constant(hooks: &mut Hooks<'_>, name: &str, open: usize) -> Result<Value, PyError> {
    hooks.costs[2].check(open)?;
    (hooks.parse_constant)(name)
}

/// `scan_once_unicode`, iteratively: one explicit frame per open container.
fn scan<const BUILD: bool>(doc: &Doc<'_>, start: usize, hooks: &mut Hooks<'_>) -> Result<(Value, usize), Fail> {
    let mut stack: Vec<Frame> = Vec::new();
    let mut idx = start;
    'scan: loop {
        let (mut val, mut next) = match doc.at(idx).and_then(char::from_u32) {
            None => return Err(Fail::Stop(idx)),
            Some('"') => {
                let (s, e) = doc.scanstring(idx + 1)?;
                (Value::Str(s), e)
            }
            Some('{') => {
                if stack.len() >= MAX_DEPTH {
                    return Err(recursion("object"));
                }
                let i = doc.skip_ws(idx + 1);
                if doc.is(i, '}') {
                    (close_object(Vec::new(), stack.len() + 1, hooks)?, i + 1)
                } else {
                    let (key, i) = read_key(doc, i)?;
                    stack.push(Frame::Object(Vec::new(), key));
                    idx = i;
                    continue 'scan;
                }
            }
            Some('[') => {
                if stack.len() >= MAX_DEPTH {
                    return Err(recursion("array"));
                }
                let i = doc.skip_ws(idx + 1);
                if doc.is(i, ']') {
                    (Value::Array(Vec::new()), i + 1)
                } else {
                    stack.push(Frame::Array(Vec::new()));
                    idx = i;
                    continue 'scan;
                }
            }
            Some('n') if doc.matches(idx, "null") => (Value::Null, idx + 4),
            Some('t') if doc.matches(idx, "true") => (Value::Bool(true), idx + 4),
            Some('f') if doc.matches(idx, "false") => (Value::Bool(false), idx + 5),
            Some('N') if doc.matches(idx, "NaN") => (constant(hooks, "NaN", stack.len())?, idx + 3),
            Some('I') if doc.matches(idx, "Infinity") => (constant(hooks, "Infinity", stack.len())?, idx + 8),
            Some('-') if doc.matches(idx, "-Infinity") => (constant(hooks, "-Infinity", stack.len())?, idx + 9),
            Some(_) => doc.number(idx, stack.len(), hooks)?,
        };
        loop {
            let (close, what) = match stack.last() {
                None => return Ok((val, next)),
                Some(Frame::Array(_)) => (']', "array"),
                Some(Frame::Object(..)) => ('}', "object"),
            };
            if BUILD {
                match stack.last_mut() {
                    Some(Frame::Array(items)) => items.push(val),
                    Some(Frame::Object(pairs, key)) => pairs.push((std::mem::take(key), val)),
                    None => unreachable!("checked above"),
                }
            }
            let i = doc.skip_ws(next);
            if doc.is(i, close) {
                let open = stack.len();
                val = match stack.pop() {
                    Some(Frame::Array(items)) => Value::Array(items),
                    Some(Frame::Object(pairs, _)) => close_object(pairs, open, hooks)?,
                    None => unreachable!("checked above"),
                };
                next = i + 1;
                continue;
            }
            if !doc.is(i, ',') {
                return Err(Fail::Raise(doc.error("Expecting ',' delimiter", i)));
            }
            let j = doc.skip_ws(i + 1);
            if doc.is(j, close) {
                return Err(Fail::Raise(doc.error(&format!("Illegal trailing comma before end of {what}"), i)));
            }
            if let Some(Frame::Object(_, key)) = stack.last_mut() {
                let (k, j) = read_key(doc, j)?;
                *key = k;
                idx = j;
            } else {
                idx = j;
            }
            continue 'scan;
        }
    }
}
