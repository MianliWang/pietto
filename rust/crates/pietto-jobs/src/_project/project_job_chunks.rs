//! Mirror of `pietto._project.project_job_chunks` (`src/pietto/_project/project_job_chunks.py`, 455 lines; Pietto 191f0eed).
//!
//! Bounded immutable result chunk files inside a v2 job workspace. A chunk file is one fixed
//! frame: header, canonical descriptor and the unchanged private result IPC frame. Descriptors
//! are JSON values ([`pyvalue::json::Value`], a Python `dict` in insertion order).

use std::cell::RefCell;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use pyvalue::json::{Key, Value};
use rustix::fs::{AtFlags, FileType, FlockOperation, Mode, OFlags, Stat};

use crate::_project::project_job_workspace::{
    CHUNKS, JobError, JobResult, STAGING, Workspace, admit, disk_full, stat_at, valid_identity,
};

/// py: `_project/project_job_chunks.py:37`
pub const LEASE: &str = ".life";

/// py: `_project/project_job_chunks.py:38`
pub const MAX_LEASE_WAIT: f64 = 30.0;

/// py: `_project/project_job_chunks.py:40`
pub const FORMAT: &str = "pietto.result-chunk.v1";

/// py: `_project/project_job_chunks.py:41`
pub const COORDINATES: &str = "pietto.coordinate-atoms.v1";

/// py: `_project/project_job_chunks.py:42` (`HEADER = struct.Struct(">16sQQ32s")`): its size.
pub const HEADER_SIZE: usize = 16 + 8 + 8 + 32;

/// py: `_project/project_job_chunks.py:43`
pub const MAGIC: &[u8; 16] = b"PIETTO-CHUNK1\x00\x00\x00";

/// py: `_project/project_job_chunks.py:44`
pub const MAX_FILE_BYTES: i64 = 16 * 1024 * 1024;

/// py: `_project/project_job_chunks.py:45`
pub const MAX_DESCRIPTOR_BYTES: i64 = 2 * 1024 * 1024;

/// py: `_project/project_job_chunks.py:46`
pub const MAX_FRAME_BYTES: i64 = MAX_FILE_BYTES - HEADER_SIZE as i64 - MAX_DESCRIPTOR_BYTES;

/// py: `_project/project_job_chunks.py:47`
pub const MAX_ROWS: i64 = 4096;

/// py: `_project/project_job_chunks.py:48`
pub const SUFFIX: &str = ".chunk";

/// py: `_project/project_job_chunks.py:49`
pub const STAGED: &str = ".staging";

/// py: `_project/project_job_chunks.py:50`
pub const FIELDS: &[&str] = &[
    "attempt",
    "batches",
    "binding",
    "chunk",
    "contract",
    "coordinates",
    "format",
    "frame_bytes",
    "frame_sha256",
    "generation",
    "job",
    "kind",
    "rows",
    "start",
    "stop",
    "terminal",
    "workspace",
];

fn chunk_error(category: &str) -> JobError {
    JobError::store(category)
}

/// py: `_project/project_job_chunks.py:73`
/// `json.dumps(value, ensure_ascii=True, sort_keys=True, separators=(",", ":"), allow_nan=False)`.
pub fn canonical(value: &Value) -> Result<String, pyvalue::PyError> {
    let options = pyvalue::json::DumpsOptions {
        sort_keys: true,
        compact: true,
        allow_nan: false,
        ..Default::default()
    };
    let text = pyvalue::json::dumps(value, &options)?;
    Ok(text
        .as_str()
        .expect("ensure_ascii output is ASCII")
        .to_owned())
}

/// py: `_project/project_job_chunks.py:79` (`object_pairs_hook`): a repeated key refuses.
pub fn _unique(items: Vec<(pyvalue::PyStr, Value)>) -> Result<Value, pyvalue::PyError> {
    let mut seen = std::collections::HashSet::new();
    for (key, _) in &items {
        if !seen.insert(key.clone()) {
            return Err(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::ValueError,
                message: "CHUNK_FORMAT".to_owned(),
            });
        }
    }
    Ok(Value::Object(
        items.into_iter().map(|(k, v)| (Key::Str(k), v)).collect(),
    ))
}

/// A Python value `atom` accepts (`project_refinement_enumeration.atom`'s exact types).
#[derive(Debug, Clone, PartialEq)]
pub enum Coordinate {
    None,
    Bool(bool),
    Int(pyvalue::PyInt),
    Float(f64),
    Str(pyvalue::PyStr),
    Bytes(Vec<u8>),
    Decimal(pyvalue::decimal::DecimalValue),
    Date(pyvalue::datetime::Date),
    Datetime {
        value: pyvalue::datetime::Datetime,
        fold: u8,
    },
    /// An `Instant`: its time in UTC, without an offset.
    Instant(pyvalue::datetime::Datetime),
    /// A `Duration` in microseconds.
    Duration(i64),
    Uuid(u128),
}

fn hex_text(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// py: `_project/project_job_chunks.py:87`
/// S06 coordinate atoms as JSON: float bits, Decimal tuple, dates and UUID bytes.
// shortcut: `atom(value)` is inlined over `Coordinate` (pietto-exec's `atom` is still a skeleton
// and depending on it pulls the whole compile chain); call it once store/capture depend on exec.
pub fn coordinate_wire(value: &Coordinate) -> Value {
    use pyvalue::decimal::DecimalValue;
    let s = |t: &str| Value::Str(pyvalue::PyStr::from(t));
    let int = |i: i64| Value::Int(pyvalue::PyInt::from(i));
    let digits = |d: &str| Value::Array(d.bytes().map(|b| int(i64::from(b - b'0'))).collect());
    Value::Array(match value {
        Coordinate::Float(f) => vec![s("float"), s(&pyvalue::float::hex(*f))],
        Coordinate::Decimal(d) => {
            let (negative, coefficient, exponent) = match d {
                DecimalValue::Finite(f) => {
                    let (sign, digits_of, exponent) = f.as_tuple();
                    let text: String = digits_of.iter().map(|d| char::from(b'0' + d)).collect();
                    (sign == 1, digits(&text), int(exponent))
                }
                DecimalValue::Infinite { negative } => (*negative, digits("0"), s("F")),
                DecimalValue::NaN {
                    negative,
                    signaling,
                    payload,
                } => (
                    *negative,
                    digits(payload),
                    s(if *signaling { "N" } else { "n" }),
                ),
            };
            vec![
                s("decimal"),
                int(i64::from(negative)),
                coefficient,
                exponent,
            ]
        }
        Coordinate::Date(d) => vec![s("date"), s(&d.isoformat())],
        Coordinate::Datetime { value, fold } => vec![
            s("datetime"),
            s(&value.isoformat('T', pyvalue::datetime::Timespec::Auto)),
            int(i64::from(*fold)),
        ],
        Coordinate::Instant(value) => vec![
            s("datetime_utc"),
            s(&format!(
                "{}+00:00",
                value.isoformat('T', pyvalue::datetime::Timespec::Auto)
            )),
        ],
        Coordinate::Duration(microseconds) => vec![s("timedelta"), int(*microseconds)],
        Coordinate::Uuid(u) => vec![s("uuid"), s(&hex_text(&u.to_be_bytes()))],
        Coordinate::Bytes(b) => vec![s("bytes"), s(&hex_text(b))],
        Coordinate::Int(i) => vec![s("int"), Value::Int(i.clone())],
        Coordinate::Bool(b) => vec![s("bool"), Value::Bool(*b)],
        Coordinate::Str(t) => vec![s("str"), Value::Str(t.clone())],
        Coordinate::None => vec![s("NoneType"), Value::Null],
    })
}

/// Python `a == b` over JSON values (`1 == True == 1.0`, lists element-wise).
pub fn py_eq(a: &Value, b: &Value) -> bool {
    let number = |v: &Value| match v {
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::Int(i) => i.decimal_unlimited().parse::<i64>().ok().map(|i| i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    };
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.decimal_unlimited() == y.decimal_unlimited(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| py_eq(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.iter().any(|(l, w)| k == l && py_eq(v, w)))
        }
        (Value::Null, Value::Null) => true,
        (Value::Str(x), Value::Str(y)) => x == y,
        _ => match (number(a), number(b)) {
            // shortcut: an int past i64 against a float compares through f64.
            (Some(x), Some(y)) => x == y,
            _ => false,
        },
    }
}

/// `bytes.fromhex(text)`: pairs of hex digits, ASCII whitespace allowed between pairs.
fn fromhex_bytes(text: &pyvalue::PyStr) -> Option<Vec<u8>> {
    let text = text.as_str()?;
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            chars.next();
        }
        let Some(high) = chars.next() else {
            return Some(out);
        };
        let low = chars.next()?;
        out.push(u8::try_from(high.to_digit(16)? * 16 + low.to_digit(16)?).ok()?);
    }
}

/// Python `int` value of a JSON number that `PyLong_Check` accepts (`int` or `bool`).
fn long_of(value: &Value) -> Option<Option<i64>> {
    match value {
        Value::Int(i) => Some(i.decimal_unlimited().parse().ok()),
        Value::Bool(b) => Some(Some(i64::from(*b))),
        _ => None,
    }
}

/// `Decimal((sign, tuple(digits), exponent))`: `Ok(None)` for the `TypeError`/`ValueError`/
/// `OverflowError` it raises, `Err` for its `InvalidOperation` (an exponent past the exact
/// conversion's maximum context).
fn decimal_from_wire(
    sign: &Value,
    digits: &Value,
    exponent: &Value,
) -> Result<Option<pyvalue::decimal::DecimalValue>, pyvalue::PyError> {
    decimal_checked(sign, digits, exponent).unwrap_or(Ok(None))
}

fn decimal_checked(
    sign: &Value,
    digits: &Value,
    exponent: &Value,
) -> Option<Result<Option<pyvalue::decimal::DecimalValue>, pyvalue::PyError>> {
    use pyvalue::decimal::{DecimalValue, PyDecimal};
    // `tuple(x)`: a list, a str (its characters) or a dict (its keys); a str digit is refused.
    let digits: Vec<&Value> = match digits {
        Value::Array(items) => items.iter().collect(),
        Value::Str(s) if s.is_empty() => Vec::new(),
        Value::Object(items) if items.is_empty() => Vec::new(),
        _ => return None,
    };
    let negative = match long_of(sign)? {
        Some(0) => false,
        Some(1) => true,
        _ => return None,
    };
    let special = match exponent {
        Value::Str(s) => Some(match s.as_str()? {
            "F" => "F",
            "n" => "n",
            "N" => "N",
            _ => return None,
        }),
        _ => None,
    };
    if special == Some("F") {
        return Some(Ok(Some(DecimalValue::Infinite { negative })));
    }
    let mut text = String::new();
    for digit in digits {
        match long_of(digit)? {
            Some(d @ 0..=9) => text.push(char::from(b'0' + d as u8)),
            _ => return None,
        }
    }
    match special {
        Some(kind) => {
            let payload = text.trim_start_matches('0').to_owned();
            Some(Ok(Some(DecimalValue::NaN {
                negative,
                signaling: kind == "N",
                payload,
            })))
        }
        None => {
            let exponent = long_of(exponent)??;
            let finite = PyDecimal::from_tuple(negative, &text, exponent)?;
            let length = text.trim_start_matches('0').len().max(1) as i128;
            // libmpdec's maximum context: emax 10**18 - 1, etiny 2 - 2 * 10**18 + 1.
            if i128::from(exponent) + length - 1 > 999_999_999_999_999_999
                || i128::from(exponent) < -1_999_999_999_999_999_997
            {
                return Some(Err(pyvalue::PyError {
                    kind: pyvalue::PyErrorKind::InvalidOperation,
                    message: "[<class 'decimal.InvalidOperation'>]".to_owned(),
                }));
            }
            Some(Ok(Some(DecimalValue::Finite(finite))))
        }
    }
}

/// py: `_project/project_job_chunks.py:104`
/// Closed inverse of `coordinate_wire`; the round trip must be exact.
pub fn read_coordinate(wire: &Value) -> JobResult<Coordinate> {
    let refused = || chunk_error("CHUNK_COORDINATE");
    let items: &[Value] = match wire {
        Value::Array(items) => items,
        Value::Object(_) => {
            // `wire[0]` on a dict with str keys.
            return Err(JobError::Py(pyvalue::PyError {
                kind: pyvalue::PyErrorKind::KitUnsupported,
                message: "KeyError: 0".to_owned(),
            }));
        }
        _ => return Err(refused()),
    };
    let kind = match items.first() {
        Some(Value::Str(k)) => k.as_str().unwrap_or(""),
        _ => return Err(refused()),
    };
    let text = |i: usize| match items.get(i) {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    };
    let value = match (kind, items.len()) {
        ("float", 2) => Coordinate::Float(
            text(1)
                .and_then(|t| pyvalue::float::fromhex(&t).ok())
                .ok_or_else(refused)?,
        ),
        ("decimal", 4) => Coordinate::Decimal(
            decimal_from_wire(&items[1], &items[2], &items[3])?.ok_or_else(refused)?,
        ),
        ("datetime", 3) => {
            let value = text(1)
                .and_then(|t| pyvalue::datetime::Datetime::fromisoformat(&t).ok())
                .ok_or_else(refused)?;
            let fold = match long_of(&items[2]) {
                Some(Some(f @ 0..=1)) => f as u8,
                _ => return Err(refused()),
            };
            Coordinate::Datetime { value, fold }
        }
        ("datetime_utc", 2) => Coordinate::Instant(
            text(1)
                .and_then(|t| {
                    let naive = t.as_str()?.strip_suffix("+00:00")?;
                    pyvalue::datetime::Datetime::fromisoformat(&naive.into()).ok()
                })
                .filter(|time| time.utcoffset.is_none())
                .ok_or_else(refused)?,
        ),
        ("timedelta", 2) => match &items[1] {
            Value::Int(microseconds) => {
                let microseconds = microseconds.decimal_unlimited().parse();
                Coordinate::Duration(microseconds.map_err(|_| refused())?)
            }
            _ => return Err(refused()),
        },
        ("date", 2) => Coordinate::Date(
            text(1)
                .and_then(|t| pyvalue::datetime::Date::fromisoformat(&t).ok())
                .ok_or_else(refused)?,
        ),
        ("uuid", 2) => {
            let bytes = text(1)
                .and_then(|t| fromhex_bytes(&t))
                .ok_or_else(refused)?;
            let bytes: [u8; 16] = bytes.try_into().map_err(|_| refused())?;
            Coordinate::Uuid(u128::from_be_bytes(bytes))
        }
        ("bytes", 2) => Coordinate::Bytes(
            text(1)
                .and_then(|t| fromhex_bytes(&t))
                .ok_or_else(refused)?,
        ),
        ("NoneType", 2) if items[1] == Value::Null => Coordinate::None,
        ("int" | "bool" | "str", 2) => match &items[1] {
            Value::Int(i) => Coordinate::Int(i.clone()),
            Value::Bool(b) => Coordinate::Bool(*b),
            Value::Str(s) => Coordinate::Str(s.clone()),
            Value::Float(f) => Coordinate::Float(*f),
            Value::Null => Coordinate::None,
            _ => return Err(refused()),
        },
        _ => return Err(refused()),
    };
    if !py_eq(&coordinate_wire(&value), wire) {
        return Err(refused());
    }
    Ok(value)
}

/// The keys of a JSON object, or `None` for any other value.
pub fn keys(value: &Value) -> Option<Vec<&str>> {
    let Value::Object(items) = value else {
        return None;
    };
    Some(
        items
            .iter()
            .map(|(k, _)| match k {
                Key::Str(k) => k.as_str().unwrap_or("\u{fffd}"),
                _ => "\u{fffd}",
            })
            .collect(),
    )
}

/// `descriptor[name]` of a JSON object.
pub fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(items) = value else {
        return None;
    };
    items
        .iter()
        .find_map(|(k, v)| matches!(k, Key::Str(k) if k.as_str() == Some(name)).then_some(v))
}

/// `set(keys) == set(expected)` for keys that are unique.
fn same_keys(keys: &[&str], expected: &[&str]) -> bool {
    keys.len() == expected.len() && expected.iter().all(|e| keys.contains(e))
}

/// Python `value == n` for a JSON value and an `int`.
pub fn equals_int(value: &Value, n: i64) -> bool {
    match value {
        Value::Int(i) => i.decimal_unlimited() == n.to_string(),
        Value::Bool(b) => i64::from(*b) == n,
        Value::Float(f) => *f == n as f64,
        _ => false,
    }
}

/// Python `value == text` for a JSON value and a `str`.
pub fn equals_str(value: &Value, text: &str) -> bool {
    matches!(value, Value::Str(s) if s.as_str() == Some(text))
}

/// py: `_project/project_job_chunks.py:130`
pub fn encode_chunk(descriptor: &Value, frame: &[u8]) -> JobResult<(String, Vec<u8>)> {
    let expected: Vec<&str> = FIELDS
        .iter()
        .copied()
        .filter(|f| !["format", "frame_bytes", "frame_sha256"].contains(f))
        .collect();
    let Some(names) = keys(descriptor) else {
        return Err(chunk_error("CHUNK_FORMAT"));
    };
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    if !same_keys(&unique, &expected) {
        return Err(chunk_error("CHUNK_FORMAT"));
    }
    if frame.len() as i64 > MAX_FRAME_BYTES {
        return Err(chunk_error("CHUNK_LIMIT"));
    }
    let Value::Object(items) = descriptor else {
        unreachable!("keys() checked an object")
    };
    let s = |t: &str| pyvalue::PyStr::from(t);
    let mut document = items.clone();
    document.push((Key::Str(s("format")), Value::Str(s(FORMAT))));
    document.push((
        Key::Str(s("frame_bytes")),
        Value::Int(pyvalue::PyInt::from(frame.len())),
    ));
    document.push((
        Key::Str(s("frame_sha256")),
        Value::Str(s(&pyvalue::hashlib::sha256_hexdigest(frame))),
    ));
    let text = canonical(&Value::Object(document))?;
    let raw = text.as_bytes();
    if raw.len() as i64 > MAX_DESCRIPTOR_BYTES {
        return Err(chunk_error("CHUNK_LIMIT"));
    }
    let mut body = Vec::with_capacity(raw.len() + frame.len());
    body.extend_from_slice(raw);
    body.extend_from_slice(frame);
    let mut data = Vec::with_capacity(HEADER_SIZE + body.len());
    data.extend_from_slice(MAGIC);
    data.extend_from_slice(&(raw.len() as u64).to_be_bytes());
    data.extend_from_slice(&(frame.len() as u64).to_be_bytes());
    data.extend_from_slice(&pyvalue::hashlib::sha256_digest(&body));
    data.extend_from_slice(&body);
    Ok((text, data))
}

/// py: `_project/project_job_chunks.py:151`
/// Outer frame, canonical descriptor and frame correspondence; no values decoded.
pub fn decode_chunk(data: &[u8]) -> JobResult<(String, Value, Vec<u8>)> {
    let format_error = || chunk_error("CHUNK_FORMAT");
    if data.len() < HEADER_SIZE {
        return Err(format_error());
    }
    let size = u64::from_be_bytes(data[16..24].try_into().expect("8 bytes"));
    let frame_size = u64::from_be_bytes(data[24..32].try_into().expect("8 bytes"));
    if &data[..16] != MAGIC
        || size > MAX_DESCRIPTOR_BYTES as u64
        || frame_size > MAX_FRAME_BYTES as u64
        || HEADER_SIZE as u64 + size + frame_size != data.len() as u64
    {
        return Err(format_error());
    }
    let body = &data[HEADER_SIZE..];
    if pyvalue::hashlib::sha256_digest(body)[..] != data[32..64] {
        return Err(format_error());
    }
    let size = size as usize;
    let raw = &body[..size];
    if !raw.is_ascii() {
        return Err(format_error());
    }
    let text = std::str::from_utf8(raw).expect("ASCII").to_owned();
    let mut hooks = pyvalue::json_read::Hooks {
        object_pairs_hook: Some(Box::new(_unique)),
        costs: [
            pyvalue::json_read::HookCost::Free,
            pyvalue::json_read::HookCost::Free,
            pyvalue::json_read::HookCost::CCallable,
            pyvalue::json_read::HookCost::PythonFunction,
        ],
        ..Default::default()
    };
    let descriptor = pyvalue::json_read::loads(&pyvalue::PyStr::from(text.as_str()), &mut hooks)
        .map_err(|_| format_error())?;
    let frame = body[size..].to_vec();
    let valid = keys(&descriptor).is_some_and(|names| same_keys(&names, FIELDS))
        && canonical(&descriptor)? == text
        && field(&descriptor, "format").is_some_and(|v| equals_str(v, FORMAT))
        && field(&descriptor, "frame_bytes").is_some_and(|v| equals_int(v, frame.len() as i64))
        && field(&descriptor, "frame_sha256")
            .is_some_and(|v| equals_str(v, &pyvalue::hashlib::sha256_hexdigest(&frame)));
    if !valid {
        return Err(format_error());
    }
    Ok((text, descriptor, frame))
}

/// py: `_project/project_job_chunks.py:190`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileFacts {
    pub name: String,
    pub size: i64,
    pub digest: String,
    pub device: u64,
    pub inode: u64,
    /// Inode numbers are reused at once after unlink; ctime separates a recreation.
    pub changed: i64,
}

/// `os.stat_result.st_ctime_ns`.
#[allow(clippy::unnecessary_cast)] // `st_ctime_nsec` is unsigned on Linux, `i64` on macOS
pub fn ctime_ns(state: &Stat) -> i64 {
    state.st_ctime * 1_000_000_000 + state.st_ctime_nsec as i64
}

/// py: `_project/project_job_chunks.py:201`
pub fn _write_all(fd: BorrowedFd<'_>, data: &[u8]) -> std::io::Result<()> {
    #[cfg(test)]
    if crate::_project::project_job_workspace::cut::at("K1_partial_write") {
        let _ = rustix::io::write(fd, &data[..data.len() / 2]);
        crate::_project::project_job_workspace::cut::hold();
    }
    #[cfg(test)]
    if fault::at("full_disk") {
        return Err(rustix::io::Errno::NOSPC.into());
    }
    let mut view = data;
    while !view.is_empty() {
        #[cfg(test)]
        let written = if fault::at("short_write") {
            0
        } else {
            rustix::io::write(fd, view)?
        };
        #[cfg(not(test))]
        let written = rustix::io::write(fd, view)?;
        if written == 0 {
            return Err(std::io::Error::from_raw_os_error(
                rustix::io::Errno::IO.raw_os_error(),
            ));
        }
        view = &view[written..];
    }
    Ok(())
}

/// py: `_project/project_job_chunks.py:210`
pub fn _sync(fd: BorrowedFd<'_>) -> std::io::Result<()> {
    #[cfg(test)]
    if crate::_project::project_job_workspace::cut::at("K2_complete_before_file_fsync") {
        crate::_project::project_job_workspace::cut::hold();
    }
    #[cfg(test)]
    {
        let calls = fault::SYNCS.get() + 1;
        fault::SYNCS.set(calls);
        if (fault::at("file_fsync") && calls == 1)
            || (fault::at("directory_fsync") && calls == 2)
            || fault::at("sync")
        {
            return Err(std::io::Error::from_raw_os_error(
                rustix::io::Errno::IO.raw_os_error(),
            ));
        }
    }
    Ok(rustix::fs::fsync(fd)?)
}

/// Test-only fault seam (L5 ruling Q2(b): Python patches `os.write`, `_sync` and `_link`):
/// the armed fault fails this thread's chunk file step with EIO (`short_write`: write(2)
/// returns 0; `file_fsync`/`directory_fsync`: the first/second `_sync`; `sync`: every
/// `_sync`; `link`; `unlink`) or ENOSPC (`full_disk`), or (`record_removals`) collection's
/// removal record with STORE_FULL.
#[cfg(test)]
pub(crate) mod fault {
    use std::cell::Cell;
    thread_local! {
        pub(crate) static ARMED: Cell<Option<&'static str>> = const { Cell::new(None) };
        /// `_sync` calls of this thread since the test reset it.
        pub(crate) static SYNCS: Cell<usize> = const { Cell::new(0) };
    }

    /// Whether `fault` is armed in this thread.
    pub(crate) fn at(fault: &str) -> bool {
        ARMED.get() == Some(fault)
    }
}

/// py: `_project/project_job_chunks.py:214`
/// link(2) never replaces an existing name: EEXIST is the no-clobber check.
pub fn _link(
    staged: &str,
    r#final: &str,
    staging: BorrowedFd<'_>,
    chunks: BorrowedFd<'_>,
) -> rustix::io::Result<()> {
    #[cfg(test)]
    if crate::_project::project_job_workspace::cut::at("K3_file_fsync_before_link") {
        crate::_project::project_job_workspace::cut::hold();
    }
    #[cfg(test)]
    if fault::at("link") {
        return Err(rustix::io::Errno::IO);
    }
    rustix::fs::linkat(staging, staged, chunks, r#final, AtFlags::empty())
}

/// py: `_project/project_job_chunks.py:219`
pub fn _unlink(name: &str, directory: BorrowedFd<'_>) -> std::io::Result<()> {
    #[cfg(test)]
    if fault::at("unlink") {
        return Err(std::io::Error::from_raw_os_error(
            rustix::io::Errno::IO.raw_os_error(),
        ));
    }
    Ok(rustix::fs::unlinkat(directory, name, AtFlags::empty())?)
}

/// py: `_project/project_job_chunks.py:222`
/// One generation's v7 lifetime lock on its stable `locks/<gen>.life` file: SHARED around any
/// chunk file use, EXCLUSIVE (never waiting) around a collection decision and its deletions.
/// Each lease is its own open file description; the lock file is never deleted.
#[derive(Debug)]
pub struct Lease {
    pub generation: String,
    pub exclusive: bool,
    pub(crate) _fd: RefCell<Option<OwnedFd>>,
    _pid: rustix::process::Pid,
}

impl PartialEq for Lease {
    /// Python identity (a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Lease {}

impl Lease {
    /// py: line 231
    pub fn new(
        workspace: &Workspace,
        generation: &str,
        exclusive: bool,
        wait: f64,
    ) -> JobResult<Self> {
        if !valid_identity(generation, "gen") {
            return Err(chunk_error("GENERATION_UNKNOWN"));
        }
        if !(0.0..=MAX_LEASE_WAIT).contains(&wait) {
            return Err(chunk_error("LEASE_WAIT_BOUND"));
        }
        let locks = workspace.locks_fd()?;
        let name = format!("{generation}{LEASE}");
        let fd = rustix::fs::openat(
            &*locks,
            name.as_str(),
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )?;
        let state = rustix::fs::fstat(&fd)?;
        if !_private_file(&state) || state.st_nlink != 1 {
            return Err(chunk_error("LEASE_OBJECT"));
        }
        let mode = if exclusive {
            FlockOperation::NonBlockingLockExclusive
        } else {
            FlockOperation::NonBlockingLockShared
        };
        let deadline = std::time::Instant::now()
            + std::time::Duration::from_secs_f64(if exclusive { 0.0 } else { wait });
        loop {
            match rustix::fs::flock(&fd, mode) {
                Ok(()) => break,
                Err(rustix::io::Errno::WOULDBLOCK) => {
                    if std::time::Instant::now() >= deadline {
                        return Err(chunk_error("LEASE_BUSY"));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(error) => return Err(error.into()),
            }
        }
        if !_same(
            &stat_at(locks.as_fd(), &name)?,
            crate::_project::project_job_workspace::identity_of(&state),
        ) {
            return Err(chunk_error("LEASE_OBJECT"));
        }
        Ok(Self {
            generation: generation.to_owned(),
            exclusive,
            _fd: RefCell::new(Some(fd)),
            _pid: rustix::process::getpid(),
        })
    }

    /// py: line 274
    pub fn __repr__(&self) -> String {
        format!(
            "Lease(generation={}, exclusive={})",
            pyvalue::repr::repr_str(&pyvalue::PyStr::from(self.generation.as_str())),
            if self.exclusive { "True" } else { "False" }
        )
    }

    /// py: line 285
    /// Close this description once; an inherited copy may still hold it.
    pub fn close(&self) {
        if self._pid == rustix::process::getpid() {
            drop(self._fd.borrow_mut().take());
        }
    }
}

impl Drop for Lease {
    /// `with Lease(...)`: `__exit__` closes. A forked child never closes its parent's lease.
    fn drop(&mut self) {
        if self._pid != rustix::process::getpid() {
            std::mem::forget(self._fd.borrow_mut().take());
        }
    }
}

/// py: `_project/project_job_chunks.py:292`
pub fn _same(state: &Stat, identity: (u64, u64)) -> bool {
    crate::_project::project_job_workspace::identity_of(state) == identity
}

/// py: `_project/project_job_chunks.py:296`
pub fn _private_file(state: &Stat) -> bool {
    FileType::from_raw_mode(state.st_mode) == FileType::RegularFile
        && state.st_uid == rustix::process::geteuid().as_raw()
        && state.st_mode & 0o077 == 0
}

const NEW_FILE: OFlags = OFlags::WRONLY
    .union(OFlags::CREATE)
    .union(OFlags::EXCL)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

/// py: `_project/project_job_chunks.py:304`
/// Exclusive staging, fsync, no-clobber link, owned unlink, directory fsync.
pub fn write_chunk(workspace: &Workspace, identity: &str, data: &[u8]) -> JobResult<FileFacts> {
    if data.len() as i64 > MAX_FILE_BYTES {
        return Err(chunk_error("CHUNK_LIMIT"));
    }
    admit(workspace, data.len() as i64, false)?;
    let staged = format!("{identity}{STAGED}");
    let r#final = format!("{identity}{SUFFIX}");
    let mut staging: Option<OwnedFd> = None;
    let mut created: Option<(u64, u64)> = None;
    let mut linked = false;
    let result = (|| -> JobResult<FileFacts> {
        let staging_fd: &OwnedFd = staging.insert(workspace.directory(STAGING)?);
        let staging = staging_fd.as_fd();
        let chunks = workspace.directory(CHUNKS)?;
        let fd = match rustix::fs::openat(
            staging,
            staged.as_str(),
            NEW_FILE,
            Mode::from_raw_mode(0o600),
        ) {
            Err(rustix::io::Errno::EXIST) => return Err(chunk_error("CHUNK_COLLISION")),
            other => other?,
        };
        let state = rustix::fs::fstat(&fd)?;
        let identity = *created.insert(crate::_project::project_job_workspace::identity_of(&state));
        if !_private_file(&state) || state.st_nlink != 1 {
            return Err(chunk_error("CHUNK_OBJECT"));
        }
        _write_all(fd.as_fd(), data)?;
        _sync(fd.as_fd())?;
        drop(fd);
        match _link(&staged, &r#final, staging, chunks.as_fd()) {
            Err(rustix::io::Errno::EXIST) => return Err(chunk_error("CHUNK_COLLISION")),
            other => other?,
        }
        linked = true;
        if _same(&stat_at(staging, &staged)?, identity) {
            _unlink(&staged, staging)?;
        }
        let state = stat_at(chunks.as_fd(), &r#final)?;
        if !_same(&state, identity)
            || !_private_file(&state)
            || state.st_nlink != 1
            || state.st_size != data.len() as i64
        {
            return Err(chunk_error("CHUNK_OBJECT"));
        }
        _sync(chunks.as_fd())?;
        _sync(staging)?;
        Ok(FileFacts {
            name: r#final.clone(),
            size: data.len() as i64,
            digest: pyvalue::hashlib::sha256_hexdigest(data),
            device: identity.0,
            inode: identity.1,
            changed: ctime_ns(&state),
        })
    })();
    match result {
        Ok(facts) => Ok(facts),
        Err(primary) => {
            // Only this call's own staging name is removed (inode-checked); a linked final file
            // stays as an unreferenced orphan, never deleted.
            if let (Some(identity), Some(staging)) = (created, staging.as_ref())
                && stat_at(staging.as_fd(), &staged).is_ok_and(|s| _same(&s, identity))
            {
                let _ = _unlink(&staged, staging.as_fd());
            }
            Err(match primary {
                full if disk_full(&full) => JobError::store("STORE_FULL"),
                JobError::Os(_) => chunk_error(if linked {
                    "CHUNK_ORPHANED_IO"
                } else {
                    "CHUNK_IO"
                }),
                other => other,
            })
        }
    }
}

/// py: `_project/project_job_chunks.py:376`
/// Cheap object check (no content read) of a staged or committed final name.
pub fn file_identity(chunks: BorrowedFd<'_>, facts: &FileFacts) -> JobResult<()> {
    let state = match stat_at(chunks, &facts.name) {
        Err(rustix::io::Errno::NOENT) => return Err(chunk_error("CHUNK_MISSING")),
        other => other?,
    };
    if !_same(&state, (facts.device, facts.inode))
        || ctime_ns(&state) != facts.changed
        || !_private_file(&state)
        || state.st_nlink != 1
        || state.st_size != facts.size
    {
        return Err(chunk_error("CHUNK_OBJECT"));
    }
    Ok(())
}

/// py: `_project/project_job_chunks.py:393`
/// Bounded before allocation; the exact committed size and digest are required.
pub fn read_chunk_file(
    chunks: BorrowedFd<'_>,
    name: &str,
    size: i64,
    digest: &str,
) -> JobResult<Vec<u8>> {
    if name.contains('/')
        || !name.ends_with(SUFFIX)
        || !(HEADER_SIZE as i64..=MAX_FILE_BYTES).contains(&size)
    {
        return Err(chunk_error("CHUNK_OBJECT"));
    }
    let fd = match rustix::fs::openat(
        chunks,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return Err(chunk_error("CHUNK_MISSING")),
        Err(_) => return Err(chunk_error("CHUNK_OBJECT")),
    };
    let read = || -> JobResult<Vec<u8>> {
        let state = rustix::fs::fstat(&fd)?;
        if !_private_file(&state) || state.st_nlink != 1 {
            return Err(chunk_error("CHUNK_OBJECT"));
        }
        if state.st_size != size {
            return Err(chunk_error("CHUNK_SIZE"));
        }
        let mut data = Vec::with_capacity(size as usize);
        let mut remaining = size as usize;
        let mut buffer = vec![0u8; remaining.min(1 << 20)];
        while remaining > 0 {
            let want = remaining.min(1 << 20);
            let count = rustix::io::read(&fd, &mut buffer[..want])?;
            if count == 0 {
                return Err(chunk_error("CHUNK_SIZE"));
            }
            data.extend_from_slice(&buffer[..count]);
            remaining -= count;
        }
        if rustix::io::read(&fd, &mut [0u8; 1][..])? != 0 {
            return Err(chunk_error("CHUNK_SIZE"));
        }
        Ok(data)
    };
    let data = read().map_err(|error| match error {
        JobError::Os(_) => chunk_error("CHUNK_IO"),
        other => other,
    })?;
    if pyvalue::hashlib::sha256_hexdigest(&data) != digest {
        return Err(chunk_error("CHUNK_DIGEST"));
    }
    Ok(data)
}

/// py: `_project/project_job_chunks.py:439`
/// Names and object kinds only; nothing is opened, adopted or removed.
pub fn list_names(workspace: &Workspace, directory: &str) -> JobResult<Vec<(String, String)>> {
    let fd = workspace.directory(directory)?;
    let mut names = Vec::new();
    for name in crate::_project::project_job_workspace::list_names(fd.as_fd())? {
        let kind = if _private_file(&stat_at(fd.as_fd(), &name)?) {
            "file"
        } else {
            "foreign"
        };
        names.push((name, kind.to_owned()));
    }
    names.sort();
    Ok(names)
}
