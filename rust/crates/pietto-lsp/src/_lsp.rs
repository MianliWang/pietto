//! py: `_lsp.py` — `pietto lsp`: Pietto check diagnostics and editor facts over the Language
//! Server Protocol, on standard input and output. The protocol layer: JSON-RPC framing on
//! standard input, message bytes on standard output, UTF-16 positions, lone surrogates as
//! U+FFFD, the nesting bound on bodies (C1), `file:` URIs as POSIX paths, and the message-shape
//! helpers; then the server (`serve`, `_Server`), which checks each open buffer as its own file
//! and each project root with its open buffers as overlays.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{self, ErrorKind, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, mpsc};

use indexmap::{IndexMap, IndexSet};
use pietto_package::py::StrOrPath as PackageStrOrPath;
use pietto_project::_editor_facts::{
    EditorDeclaration, EditorFacts, EditorLink, EditorUse, lower_file_relations, single_file_editor_facts,
};
use pietto_project::_project::check::{
    _PASS_FRAMES, ModuleParses, ProjectDiagnosticsReport, ProjectEditorDiagnostics, editor_diagnostics,
    selected_project_paths,
};
use pietto_project::_project_explain::lineage::Leaf;
use pietto_project::py::StrOrPath as ProjectStrOrPath;
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::type_aliases::with_caller_frames;
use pietto_semantic::semantic::typed_places::keeping_types;
use pietto_syntax::parser_api::parse_source;
use pietto_syntax::source_format::format_source;
use pyvalue::PyInt;

use crate::_editor_completion::completion_items;
use earlier::{Earlier, Scopes};
use fixes::{Fixes, quick_fixes, touches};

use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project_base::_project::project_compiled_schema::nests_within;
use pyvalue::codec::{Errors, decode_utf8, utf16_len};
use pyvalue::json::{DumpsOptions, Key, Value, dumps};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::path::{PurePath, PurePosixPath, PureWindowsPath};
use pyvalue::{PyError, PyStr, unicode};

/// py: `_MAX_HEADER`
pub const _MAX_HEADER: usize = 65536;
/// py: `_CHUNK`
pub const _CHUNK: usize = 65536;
/// py: `_MAX_NESTING`: the deepest nesting a body may have, below the lowest json limit of a
/// supported interpreter, so the interpreter never decides a body within it.
pub const _MAX_NESTING: i64 = 1000;
/// CPython's default `sys.get_int_max_str_digits()`, which `int(value)` of a header obeys.
const INT_MAX_STR_DIGITS: usize = 4300;

/// One item the reader queues: a decoded message, or py `_EOF`, `_FRAMING_ERROR`,
/// `_INVALID_JSON`.
#[derive(Clone, Debug, PartialEq)]
pub enum Inbound {
    /// A body that decoded to a JSON value.
    Message(Value),
    /// py: `_EOF`
    Eof,
    /// py: `_FRAMING_ERROR`
    FramingError,
    /// py: `_INVALID_JSON`
    InvalidJson,
}

/// py: `_read_frames`: pass each decoded message to `put`, then `Eof` or `FramingError`. Any
/// failure ends with a sentinel, so the server never waits on a dead reader.
pub fn _read_frames<R: Read>(mut stdin: R, mut put: impl FnMut(Inbound)) {
    if _read_messages(&mut stdin, &mut put).is_err() {
        put(Inbound::FramingError);
    }
}

/// `os.read(fd, n)`: at most `n` bytes, retried on `EINTR` (PEP 475).
fn os_read<R: Read>(stdin: &mut R, n: usize) -> io::Result<Vec<u8>> {
    let mut chunk = vec![0; n];
    loop {
        match stdin.read(&mut chunk) {
            Ok(got) => {
                chunk.truncate(got);
                return Ok(chunk);
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}

/// `bytes.split(b"\r\n")`.
fn split_crlf(bytes: &[u8]) -> Vec<&[u8]> {
    let mut parts = Vec::new();
    let mut rest = bytes;
    while let Some(at) = find(rest, b"\r\n") {
        parts.push(&rest[..at]);
        rest = &rest[at + 2..];
    }
    parts.push(rest);
    parts
}

/// `bytes.strip()`: ASCII whitespace at both ends.
fn strip(bytes: &[u8]) -> &[u8] {
    let space = |b: &u8| b" \t\n\r\x0b\x0c".contains(b);
    let start = bytes.iter().position(|b| !space(b)).unwrap_or(bytes.len());
    let end = bytes.iter().rposition(|b| !space(b)).map_or(start, |at| at + 1);
    &bytes[start..end]
}

/// A `Content-Length` header's `int(value) if value.strip().isdigit() else -1`: `Ok(None)` is
/// -1, a length past `usize` saturates (no stream reaches it), and `int` over the digit limit
/// is the `ValueError` that ends the reader.
fn header_length(value: &[u8]) -> io::Result<Option<usize>> {
    let digits = strip(value);
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return Ok(None);
    }
    if digits.len() > INT_MAX_STR_DIGITS {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Exceeds the limit (4300 digits) for integer string conversion",
        ));
    }
    Ok(Some(digits.iter().fold(0usize, |n, d| n.saturating_mul(10).saturating_add(usize::from(d - b'0')))))
}

/// py: `_read_messages`
fn _read_messages<R: Read>(stdin: &mut R, put: &mut impl FnMut(Inbound)) -> io::Result<()> {
    let mut buffer: Vec<u8> = Vec::new();
    loop {
        let end = loop {
            if let Some(end) = find(&buffer, b"\r\n\r\n") {
                break end;
            }
            let chunk = if buffer.len() < _MAX_HEADER { os_read(stdin, _CHUNK)? } else { Vec::new() };
            if chunk.is_empty() {
                put(if buffer.is_empty() { Inbound::Eof } else { Inbound::FramingError });
                return Ok(());
            }
            buffer.extend_from_slice(&chunk);
        };
        // `None` is no length, `Some(None)` is -1.
        let mut length: Option<Option<usize>> = None;
        for line in split_crlf(&buffer[..end]) {
            let Some(colon) = line.iter().position(|&b| b == b':') else {
                length = None;
                break;
            };
            if strip(&line[..colon]).eq_ignore_ascii_case(b"content-length") {
                length = Some(header_length(&line[colon + 1..])?);
            }
        }
        let start = end + 4;
        let Some(Some(length)) = length else {
            put(Inbound::FramingError);
            return Ok(());
        };
        let stop = start.saturating_add(length);
        // Read what arrives, never the declared length at once.
        while buffer.len() < stop {
            let chunk = os_read(stdin, (stop - buffer.len()).min(_CHUNK))?;
            if chunk.is_empty() {
                put(Inbound::FramingError);
                return Ok(());
            }
            buffer.extend_from_slice(&chunk);
        }
        let message = _decode_body(&buffer[start..stop]);
        buffer.drain(..stop);
        put(message);
    }
}

/// The message of one body: `json.loads(body.decode("utf-8"))` within the nesting bound, and
/// `_INVALID_JSON` for any failure.
#[must_use]
pub fn _decode_body(body: &[u8]) -> Inbound {
    if !nests_within(body, _MAX_NESTING) {
        return Inbound::InvalidJson;
    }
    decode_utf8(body, Errors::Strict)
        .and_then(|text| loads(&text, &mut Hooks::default()))
        .map_or(Inbound::InvalidJson, Inbound::Message)
}

/// py: `_Closed`: standard output is closed.
#[derive(Debug)]
pub struct _Closed(pub io::Error);

/// Why `_send` failed: `json.dumps` raised (an error inside Pietto), or the output is closed.
#[derive(Debug)]
pub enum SendError {
    /// The exception `json.dumps` raised.
    Encode(PyError),
    /// py: `raise _Closed from error`
    Closed(_Closed),
}

/// An exception other than OSError and ValueError from standard output's `write` or `flush`, in
/// the writer's `io::Error`: py `_send` turns only those two into `_Closed`, so this one is an
/// error inside Pietto. An `Exception` is survived as any other; a `BaseException` that is not
/// one passes every handler. Either one that leaves `_Server::run` is kept in `raised`.
#[derive(Debug)]
pub struct _Raised {
    /// The exception.
    pub error: Box<dyn std::error::Error + Send + Sync>,
    /// `isinstance(error, Exception)`
    pub exception: bool,
}

impl std::fmt::Display for _Raised {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for _Raised {}

/// The bytes `_Server._send` writes for `message`: its compact, ASCII `json.dumps` after a
/// `Content-Length` header.
///
/// # Errors
/// The exception `json.dumps` raises.
pub fn _message_bytes(message: &Value) -> Result<Vec<u8>, PyError> {
    let body = dumps(message, &DumpsOptions { compact: true, ..DumpsOptions::default() })?;
    let body = body.as_surrogatepass_bytes();
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body);
    Ok(out)
}

/// py: `_Server._send`: write one message and flush.
///
/// # Errors
/// [`SendError`].
pub fn _send<W: Write>(stdout: &mut W, message: &Value) -> Result<(), SendError> {
    let bytes = _message_bytes(message).map_err(SendError::Encode)?;
    stdout.write_all(&bytes).and_then(|()| stdout.flush()).map_err(|error| SendError::Closed(_Closed(error)))
}

/// An LSP position: a zero-based line and UTF-16 character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    /// `line`
    pub line: i64,
    /// `character`
    pub character: i64,
}

impl Position {
    /// `{"line": ..., "character": ...}`
    #[must_use]
    pub fn to_value(&self) -> Value {
        _object(vec![("line", Value::Int(self.line.into())), ("character", Value::Int(self.character.into()))])
    }
}

/// An LSP range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Range {
    /// `start`
    pub start: Position,
    /// `end`
    pub end: Position,
}

impl Range {
    /// `{"start": ..., "end": ...}`
    #[must_use]
    pub fn to_value(&self) -> Value {
        _object(vec![("start", self.start.to_value()), ("end", self.end.to_value())])
    }
}

/// py: `_LINE_BREAK.split(text)`: split at `\r\n`, `\r` and `\n`.
#[must_use]
pub fn _split_lines(text: &PyStr) -> Vec<PyStr> {
    let bytes = text.as_surrogatepass_bytes();
    let piece = |from: usize, to: usize| PyStr::from_surrogatepass_bytes(&bytes[from..to]).unwrap_or_default();
    let (mut lines, mut start, mut at) = (Vec::new(), 0, 0);
    while at < bytes.len() {
        let width = match (bytes[at], bytes.get(at + 1)) {
            (b'\r', Some(b'\n')) => 2,
            (b'\r' | b'\n', _) => 1,
            _ => {
                at += 1;
                continue;
            }
        };
        lines.push(piece(start, at));
        at += width;
        start = at;
    }
    lines.push(piece(start, bytes.len()));
    lines
}

fn utf16(text: &PyStr) -> Result<i64, PyError> {
    Ok(i64::try_from(utf16_len(text)?).unwrap_or(i64::MAX))
}

/// py: `_Lines`: converts Pietto locations (one-based lines, one-based code-point columns, a
/// leading BOM not counted) to LSP UTF-16 ranges in one text.
#[derive(Clone, Debug)]
pub struct _Lines {
    lines: Vec<PyStr>,
    shift: i64,
}

impl _Lines {
    /// py: `_Lines(text, open_buffer=...)`
    #[must_use]
    pub fn new(text: Option<&PyStr>, open_buffer: bool) -> Self {
        let empty = PyStr::new();
        let text = text.unwrap_or(&empty);
        let bom = text.code_points().next() == Some(0xFEFF);
        let lines = if bom { _split_lines(&text.code_points().skip(1).collect()) } else { _split_lines(text) };
        // An editor shows a disk file without its BOM, but an open buffer that starts with
        // U+FEFF holds it on line 1.
        Self { lines, shift: i64::from(bom && open_buffer) }
    }

    /// The text, without what ended each line.
    fn text(&self) -> Vec<char> {
        let line = |line: &PyStr| line.code_points().filter_map(char::from_u32).chain(['\n']).collect::<Vec<_>>();
        self.lines.iter().flat_map(line).collect()
    }

    /// The whole lines from `first` to `last`, each with its end.
    fn copied(&self, first: i64, last: i64) -> String {
        let count = usize::try_from(last - first + 1).unwrap_or_default();
        let lines = self.lines.iter().skip(usize::try_from(first - 1).unwrap_or_default()).take(count);
        lines.flat_map(|line| line.code_points().filter_map(char::from_u32).chain(['\n'])).collect()
    }

    /// py: `_Lines.range`
    ///
    /// # Errors
    /// The `UnicodeEncodeError` of a lone surrogate before a position.
    pub fn range(&self, location: &SourceLocation) -> Result<Range, PyError> {
        let start = self.position(location.line, location.column)?;
        let end = match (location.end_line, location.end_column) {
            (Some(line), Some(column)) => self.position(line, column)?,
            _ => start,
        };
        Ok(Range { start, end })
    }

    /// py: `_Lines.position`
    ///
    /// # Errors
    /// The `UnicodeEncodeError` of a lone surrogate in the counted prefix.
    pub fn position(&self, line: i64, column: i64) -> Result<Position, PyError> {
        let count = self.lines.len();
        let (index, character) = if usize::try_from(line).is_ok_and(|line| line > count) {
            (count - 1, utf16(&self.lines[count - 1])?)
        } else {
            let index = usize::try_from(line.max(1) - 1).unwrap_or(0);
            let columns = usize::try_from(column.max(1) - 1).unwrap_or(0);
            let line = &self.lines[index];
            // One line can hold thousands of places: a column of ASCII text is a UTF-16 unit.
            // shortcut: any other text is read again for each place behind it; keep the units of such
            // a line once if one ever holds thousands of places.
            let ascii = line.as_surrogatepass_bytes().get(..columns).is_some_and(<[u8]>::is_ascii);
            (index, if ascii { column.max(1) - 1 } else { utf16(&line.code_points().take(columns).collect())? })
        };
        let index = i64::try_from(index).unwrap_or(i64::MAX);
        Ok(Position { line: index, character: character + if index == 0 { self.shift } else { 0 } })
    }

    /// `location` with each `)` that follows it; None where the line has nothing after them.
    fn closed(&self, location: &SourceLocation) -> Option<SourceLocation> {
        let line = self.lines.get(usize::try_from(location.line - 1).ok()?)?;
        let mut end = location.end_column?;
        for (column, point) in (1..).zip(line.code_points()).skip(usize::try_from(end - 1).ok()?) {
            match char::from_u32(point) {
                Some(')') => end = column + 1,
                Some(' ') => {}
                _ => return Some(SourceLocation { end_column: Some(end), ..location.clone() }),
            }
        }
        None
    }

    /// Whether `location`, on one line, holds `read`: spaces do not count, nor do the quotes of
    /// `Decimal("0.5")` and parentheses that close where they open.
    fn holds(&self, location: &SourceLocation, read: &str) -> bool {
        let index = |number: i64| usize::try_from(number - 1).ok();
        let (Some(line), Some(start), Some(end)) =
            (index(location.line), index(location.column), location.end_column.and_then(index))
        else {
            return false;
        };
        let Some(line) = self.lines.get(line) else {
            return false;
        };
        let mut read = read.chars().filter(|character| !matches!(character, ' ' | '"' | '(' | ')'));
        let mut depth = 0_usize;
        for point in line.code_points().take(end).skip(start) {
            match char::from_u32(point) {
                Some(' ' | '"') => {}
                Some('(') => depth += 1,
                Some(')') if depth > 0 => depth -= 1,
                Some(character) if character != ')' && read.next() == Some(character) => {}
                _ => return false,
            }
        }
        depth == 0 && read.next().is_none()
    }

    /// `location` of this text in `new`, where its first line stands in the part that the two
    /// texts start or end with alike.
    fn moved(&self, new: &Self, location: &SourceLocation) -> Option<SourceLocation> {
        let start = self.lines.iter().zip(&new.lines).take_while(|(a, b)| a == b).count();
        let most = self.lines.len().min(new.lines.len()) - start;
        let end = self.lines.iter().rev().zip(new.lines.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
        let whole = |number: usize| i64::try_from(number).ok();
        let shift = whole(new.lines.len())? - whole(self.lines.len())?;
        let (above, below) = (whole(start)?, whole(self.lines.len() - end)?);
        let now = |line: i64| match line {
            line if line <= above => Some(line),
            line if line > below => Some(line + shift),
            _ => None,
        };
        let line = now(location.line)?;
        let last = location.end_line.and_then(now);
        let (end_line, end_column) = match last {
            Some(last) => (Some(last), location.end_column),
            None => (Some(line), Some(i64::MAX)),
        };
        Some(SourceLocation { line, end_line, end_column, ..location.clone() })
    }
}

/// py: `_end`: the LSP position after the last character of `text`, a leading U+FEFF included.
///
/// # Errors
/// The `UnicodeEncodeError` of a lone surrogate on the last line.
pub fn _end(text: &PyStr) -> Result<Position, PyError> {
    let lines = _split_lines(text);
    let line = i64::try_from(lines.len() - 1).unwrap_or(i64::MAX);
    Ok(Position { line, character: utf16(&lines[lines.len() - 1])? })
}

/// py: `_LONE_SURROGATE.sub("�", text)`. A JSON body decodes an escaped pair into one
/// code point, so every surrogate code point left is unpaired.
#[must_use]
pub fn _replace_lone_surrogates(text: &PyStr) -> PyStr {
    if !text.has_surrogates() {
        return text.clone();
    }
    text.code_points().map(|cp| if (0xD800..=0xDFFF).contains(&cp) { 0xFFFD } else { cp }).collect()
}

/// `_unquote_impl` of one ASCII run: `%` and two hex digits is that byte.
fn unquote_bytes(run: &[u8]) -> Vec<u8> {
    let hex = |b: u8| char::from(b).to_digit(16);
    let mut out = Vec::with_capacity(run.len());
    let mut at = 0;
    while at < run.len() {
        if run[at] == b'%'
            && let (Some(high), Some(low)) =
                (run.get(at + 1).and_then(|&b| hex(b)), run.get(at + 2).and_then(|&b| hex(b)))
        {
            out.push(u8::try_from(high * 16 + low).unwrap_or(0));
            at += 3;
        } else {
            out.push(run[at]);
            at += 1;
        }
    }
    out
}

/// `urllib.parse.unquote(text)`: each ASCII run percent-decoded as UTF-8 with `errors="replace"`
/// (one U+FFFD per maximal invalid subpart, as CPython's decoder), other code points kept.
fn unquote(text: &PyStr) -> PyStr {
    let bytes = text.as_surrogatepass_bytes();
    let mut out = PyStr::new();
    let mut at = 0;
    while at < bytes.len() {
        let ascii = bytes[at].is_ascii();
        let end = bytes[at..].iter().position(|b| b.is_ascii() != ascii).map_or(bytes.len(), |n| at + n);
        if ascii {
            out.push_str(&String::from_utf8_lossy(&unquote_bytes(&bytes[at..end])));
        } else {
            out.push_pystr(&PyStr::from_surrogatepass_bytes(&bytes[at..end]).unwrap_or_default());
        }
        at = end;
    }
    out
}

/// `urlsplit(uri)` of a `file:` URI: its netloc and path (query and fragment dropped), or `None`
/// for any other scheme.
fn split_file_uri(uri: &PyStr) -> Option<(Vec<u32>, Vec<u32>)> {
    // `urlsplit`: lstrip C0 controls and space, drop tab, CR and LF anywhere.
    let mut url: Vec<u32> =
        uri.code_points().skip_while(|&cp| cp <= 0x20).filter(|cp| ![0x09, 0x0A, 0x0D].contains(cp)).collect();
    let colon = url.iter().position(|&cp| cp == u32::from(b':'))?;
    let scheme_char = |cp: &u32| char::from_u32(*cp).is_some_and(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let has_scheme = colon > 0
        && char::from_u32(url[0]).is_some_and(|c| c.is_ascii_alphabetic())
        && url[..colon].iter().all(scheme_char);
    if !has_scheme
        || !url[..colon]
            .iter()
            .map(|&cp| char::from_u32(cp).map(|c| c.to_ascii_lowercase()))
            .eq("file".chars().map(Some))
    {
        return None;
    }
    url.drain(..=colon);
    let mut netloc: Vec<u32> = Vec::new();
    if url.starts_with(&[0x2F, 0x2F]) {
        let delim = url[2..].iter().position(|&cp| [0x2F, 0x3F, 0x23].contains(&cp)).map_or(url.len(), |n| n + 2);
        netloc = url[2..delim].to_vec();
        url.drain(..delim);
    }
    if let Some(hash) = url.iter().position(|&cp| cp == 0x23) {
        url.truncate(hash);
    }
    if let Some(question) = url.iter().position(|&cp| cp == 0x3F) {
        url.truncate(question);
    }
    Some((netloc, url))
}

fn text_of(cps: Vec<u32>) -> PyStr {
    PyStr::from_code_points(cps).unwrap_or_default()
}

/// `host` of `uri_to_path`: the unquoted netloc, empty for `localhost` in any case.
fn uri_host(netloc: Vec<u32>) -> PyStr {
    let host = unquote(&text_of(netloc));
    if unicode::lower(&host) == "localhost" { PyStr::new() } else { host }
}

/// py: `uri_to_path(uri, windows=False)`: the POSIX path of a `file:` URI, or `None` for any
/// other URI, one with a host other than `localhost`, or one `urlsplit` refuses. Any non-empty
/// netloc but `localhost` gives `None` whether or not `urlsplit` would refuse it, so its checks
/// need not run.
#[must_use]
pub fn uri_to_posix_path(uri: &PyStr) -> Option<PurePosixPath> {
    let (netloc, path) = split_file_uri(uri)?;
    uri_host(netloc).is_empty().then(|| PurePosixPath::new(&unquote(&text_of(path))))
}

/// py: `uri_to_path(uri, windows=True)`: a host names a UNC share, and `/C:` a drive.
#[must_use]
pub fn uri_to_windows_path(uri: &PyStr) -> Option<PureWindowsPath> {
    let (netloc, path) = split_file_uri(uri)?;
    _check_netloc(&netloc)?;
    let (host, path) = (uri_host(netloc), unquote(&text_of(path)));
    if !host.is_empty() {
        let mut unc = PyStr::from("//");
        unc.push_pystr(&host);
        unc.push_pystr(&path);
        return Some(PureWindowsPath::new(&unc));
    }
    // `_WINDOWS_DRIVE.match(path)`: `/`, an ASCII letter, `:`.
    let cps: Vec<u32> = path.code_points().collect();
    let drive = cps.len() >= 3
        && cps[0] == u32::from(b'/')
        && char::from_u32(cps[1]).is_some_and(|c| c.is_ascii_alphabetic())
        && cps[2] == u32::from(b':');
    Some(PureWindowsPath::new(&if drive { text_of(cps[1..].to_vec()) } else { path }))
}

/// `urlsplit`'s netloc checks (each failure its `ValueError`): brackets in pairs around a valid
/// IPv6 or IPvFuture host, and no `/?#@:` that NFKC normalization brings in.
fn _check_netloc(netloc: &[u32]) -> Option<()> {
    let (open, close) = (u32::from(b'['), u32::from(b']'));
    let (has_open, has_close) = (netloc.contains(&open), netloc.contains(&close));
    if has_open != has_close {
        return None;
    }
    if has_open {
        // `_check_bracketed_netloc`
        let host_and_port = netloc.rsplit(|&c| c == u32::from(b'@')).next().unwrap_or_default();
        let hostname = match host_and_port.iter().position(|&c| c == open) {
            Some(0) => {
                let bracketed = &host_and_port[1..];
                let end = bracketed.iter().position(|&c| c == close);
                let port = end.map_or(&[][..], |end| &bracketed[end + 1..]);
                if !port.is_empty() && port[0] != u32::from(b':') {
                    return None;
                }
                &bracketed[..end.unwrap_or(bracketed.len())]
            }
            Some(_) => return None,
            None => host_and_port.split(|&c| c == u32::from(b':')).next().unwrap_or_default(),
        };
        _check_bracketed_host(hostname)?;
    }
    if netloc.iter().all(|&c| c < 0x80) {
        return Some(());
    }
    let n: String = netloc
        .iter()
        .filter(|&&c| !"@:#?".chars().any(|d| u32::from(d) == c))
        .map(|&c| char::from_u32(c).unwrap_or('\u{FFFD}'))
        .collect();
    // shortcut: unicode-normalization's tables are Unicode 16, CPython 3.13's 15.1.
    let normalized: String = unicode_normalization::UnicodeNormalization::nfkc(n.as_str()).collect();
    (normalized == n || !normalized.contains(['/', '?', '#', '@', ':'])).then_some(())
}

/// `_check_bracketed_host`: `v` and an IPvFuture body, or an IPv6 address (`ipaddress`).
fn _check_bracketed_host(hostname: &[u32]) -> Option<()> {
    let ascii = |c: &u32| char::from_u32(*c).filter(char::is_ascii);
    if hostname.first() == Some(&u32::from(b'v')) {
        // `\Av[a-fA-F0-9]+\..+\Z`
        let hex = hostname[1..].iter().take_while(|c| ascii(c).is_some_and(|c| c.is_ascii_hexdigit())).count();
        let rest = &hostname[1 + hex..];
        return (hex > 0 && rest.first() == Some(&u32::from(b'.')) && rest.len() > 1).then_some(());
    }
    // `IPv6Address(text)`: a scope after the first `%` must be non-empty and hold no `%`.
    let (address, scope) = match hostname.iter().position(|&c| c == u32::from(b'%')) {
        Some(at) => (&hostname[..at], Some(&hostname[at + 1..])),
        None => (hostname, None),
    };
    if scope.is_some_and(|scope| scope.is_empty() || scope.contains(&u32::from(b'%'))) {
        return None;
    }
    let address: String = address.iter().map(|c| ascii(c).unwrap_or('\u{0}')).collect();
    (!address.contains('\0') && _ipv6(&address)).then_some(())
}

/// `IPv6Address._ip_int_from_string` succeeds (CPython 3.13.13 `ipaddress`).
fn _ipv6(text: &str) -> bool {
    let hextet = |part: &str| part.len() <= 4 && !part.is_empty() && part.chars().all(|c| c.is_ascii_hexdigit());
    // `IPv4Address`: four ASCII decimal octets, no leading zero, each at most 255.
    let octet = |part: &str| {
        !part.is_empty()
            && part.len() <= 3
            && part.chars().all(|c| c.is_ascii_digit())
            && (part == "0" || !part.starts_with('0'))
            && part.parse::<u16>().is_ok_and(|n| n <= 255)
    };
    if text.is_empty() || text.chars().count() > 45 {
        return false;
    }
    let mut parts: Vec<&str> = text.split(':').collect();
    if parts.len() < 3 {
        return false;
    }
    if parts.last().is_some_and(|last| last.contains('.')) {
        let v4 = parts.pop().unwrap_or_default();
        let octets: Vec<&str> = v4.split('.').collect();
        if octets.len() != 4 || !octets.iter().all(|o| octet(o)) {
            return false;
        }
        parts.extend(["0", "0"]); // two hextets in place of the IPv4 suffix
    }
    if parts.len() > 9 {
        return false;
    }
    let inner = &parts[1..parts.len() - 1];
    let skips: Vec<usize> = inner.iter().enumerate().filter(|(_, p)| p.is_empty()).map(|(i, _)| i + 1).collect();
    let (hi, lo) = match skips.as_slice() {
        [] => {
            if parts.len() != 8 || parts[0].is_empty() || parts[7].is_empty() {
                return false;
            }
            (8, 0)
        }
        [skip] => {
            let (mut hi, mut lo) = (*skip, parts.len() - skip - 1);
            if parts[0].is_empty() {
                hi -= 1;
                if hi > 0 {
                    return false;
                }
            }
            if parts[parts.len() - 1].is_empty() {
                lo -= 1;
                if lo > 0 {
                    return false;
                }
            }
            if hi + lo >= 8 {
                return false;
            }
            (hi, lo)
        }
        _ => return false,
    };
    parts[..hi].iter().chain(&parts[parts.len() - lo..]).all(|part| hextet(part))
}

/// py: `uri_to_path(uri)` on the platform Pietto runs on.
#[cfg(windows)]
#[must_use]
pub fn uri_to_path(uri: &PyStr) -> Option<PurePath> {
    uri_to_windows_path(uri)
}

/// py: `uri_to_path(uri)` on the platform Pietto runs on.
#[cfg(not(windows))]
#[must_use]
pub fn uri_to_path(uri: &PyStr) -> Option<PurePath> {
    uri_to_posix_path(uri)
}

/// py: `_absolute_uri_path`
#[must_use]
pub fn _absolute_uri_path(uri: &PyStr) -> Option<PurePath> {
    #[cfg(test)]
    seam::step("_absolute_uri_path", true, "");
    uri_to_path(uri).filter(PurePath::is_absolute)
}

static EMPTY: Value = Value::Object(Vec::new());

/// `value.get(name)` of a dict; `None` for a missing key or a value that is no dict.
#[must_use]
pub fn _get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(items) = value else { return None };
    items.iter().find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name))).map(|(_, value)| value)
}

/// py: `_field`: the dict at `names` below `value`, or an empty dict.
#[must_use]
pub fn _field<'a>(value: &'a Value, names: &[&str]) -> &'a Value {
    let mut value = Some(value);
    for name in names {
        value = value.and_then(|value| _get(value, name));
    }
    value.filter(|value| matches!(value, Value::Object(_))).unwrap_or(&EMPTY)
}

/// A JSON int as a non-negative position part: `None` for a negative or non-int value (a bool
/// is no int here, as `type(x) is int`). A value past `i64` saturates, which keeps every
/// comparison with a position of any text.
fn non_negative(value: Option<&Value>) -> Option<i64> {
    let Some(Value::Int(number)) = value else { return None };
    let digits = number.decimal_unlimited();
    if digits.starts_with('-') {
        return None;
    }
    Some(digits.parse().unwrap_or(i64::MAX))
}

/// py: `_position`: the request's `position`, or `None` unless both parts are ints `>= 0`.
#[must_use]
pub fn _position(params: &Value) -> Option<Position> {
    position_of(_field(params, &["position"]))
}

fn position_of(position: &Value) -> Option<Position> {
    let line = non_negative(_get(position, "line"));
    let character = non_negative(_get(position, "character"));
    Some(Position { line: line?, character: character? })
}

/// The request's `range`, or `None` unless both its ends are positions.
#[must_use]
pub fn _range(params: &Value) -> Option<Range> {
    let end = |name: &str| position_of(_field(params, &["range", name]));
    Some(Range { start: end("start")?, end: end("end")? })
}

/// py: `_contains`
#[must_use]
pub fn _contains(range: &Range, position: &Position) -> bool {
    range.start <= *position && *position < range.end
}

/// py: `text.translate(_ASCII_LOWER)`: ASCII letters lowered, nothing else changed.
#[must_use]
pub fn _ascii_lower(text: &PyStr) -> PyStr {
    text.code_points().map(|cp| if (0x41..=0x5A).contains(&cp) { cp + 0x20 } else { cp }).collect()
}

/// py: `_matches`: whether the characters of `query`, already lowered, appear in `name` in
/// order, an ASCII letter in either case.
#[must_use]
pub fn _matches(query: &PyStr, name: &PyStr) -> bool {
    let lowered = _ascii_lower(name);
    let mut letters = lowered.code_points();
    query.code_points().all(|character| letters.any(|letter| letter == character))
}

/// A dict of `str` keys, in order.
#[must_use]
pub fn _object(items: Vec<(&str, Value)>) -> Value {
    Value::Object(items.into_iter().map(|(key, value)| (Key::Str(PyStr::from(key)), value)).collect())
}

/// py: `_lsp_diagnostic`
#[must_use]
pub fn _lsp_diagnostic(diagnostic: &Diagnostic, range: &Range, related: &[Value]) -> Value {
    #[cfg(test)]
    seam::step("_lsp_diagnostic", true, "");
    let mut message = diagnostic.message.clone();
    // A hint that the message already carries is shown once.
    if let Some(suggestion) = &diagnostic.suggestion
        && !message.contains(suggestion)
    {
        message = pyvalue::pycat!(message, "\n", suggestion);
    }
    let mut items = vec![
        ("range", range.to_value()),
        ("severity", Value::Int(if diagnostic.severity == Severity::Error { 1 } else { 2 }.into())),
        ("code", Value::Str(PyStr::from(diagnostic.code.as_str()))),
        ("source", Value::Str(PyStr::from("pietto"))),
        ("message", Value::Str(message)),
    ];
    if !related.is_empty() {
        items.push(("relatedInformation", Value::Array(related.to_vec())));
    }
    _object(items)
}

/// py: `_alert`: the one error of a file that two or more roots, URIs or names share; `text`
/// holds two `{}`, for the count and the listed names.
///
/// # Panics
/// When `names` is empty (py: `IndexError`).
#[must_use]
pub fn _alert(text: &str, names: &[PyStr]) -> Value {
    let count = if names.len() == 2 { "two".to_owned() } else { names.len().to_string() };
    let (last, rest) = names.split_last().expect("_alert names a file's two or more owners");
    let mut listed = PyStr::new();
    for (index, name) in rest.iter().enumerate() {
        if index > 0 {
            listed.push_str(", ");
        }
        listed.push_pystr(name);
    }
    listed.push_str(" and ");
    listed.push_pystr(last);
    let (head, tail) = text.split_once("{}").unwrap_or((text, ""));
    let (middle, tail) = tail.split_once("{}").unwrap_or((tail, ""));
    let mut message = PyStr::from("This file ");
    message.push_str(head);
    message.push_str(&count);
    message.push_str(middle);
    message.push_pystr(&listed);
    message.push_str(tail);
    _editor_diagnostic(message)
}

/// py: `_editor_diagnostic`: an editor-only error at the file start, without a PIE code.
#[must_use]
pub fn _editor_diagnostic(message: PyStr) -> Value {
    let zero = Position { line: 0, character: 0 };
    _object(vec![
        ("range", Range { start: zero, end: zero }.to_value()),
        ("severity", Value::Int(1.into())),
        ("source", Value::Str(PyStr::from("pietto"))),
        ("message", Value::Str(message)),
    ])
}

// The server: `serve`, `_Server` and the module's other helpers.

/// py: `_ROOTS_ERROR`
pub const _ROOTS_ERROR: &str = "projectRoots must be a list of distinct absolute paths";
/// py: `_WHOLE_CHANGES`
pub const _WHOLE_CHANGES: &str = "Pietto needs whole-document changes; reopen this file.";
/// py: `_CONFIG`
pub const _CONFIG: &str = "pietto.toml";
/// The document events for which a change of a document that is not open is kept: as many files as
/// one edit can open and change at once.
const _EARLY: usize = 100;
/// The Python frames the server holds above `check`'s where `_check_text_with_editor_facts`
/// analyses a buffer, measured on CPython 3.13.13 (`tools/aliasbound/lsp_threshold.py`): its
/// alias chains are refused from 986 links, `check`'s from 988.
const ANALYZE_FRAMES: usize = 2;

/// py: `_Inbox`: where the server takes its messages from.
pub trait _Inbox {
    /// The next item, waiting for one.
    fn get(&mut self) -> Inbound;
    /// The next item already received, or `None` (py: `queue.Empty`).
    fn get_nowait(&mut self) -> Option<Inbound>;
}

/// The reader thread's queue.
struct Queue(mpsc::Receiver<Inbound>);

impl _Inbox for Queue {
    fn get(&mut self) -> Inbound {
        // The reader always ends with a sentinel; a reader that died without one is a framing
        // error, so the server never waits on a dead reader.
        self.0.recv().unwrap_or(Inbound::FramingError)
    }

    fn get_nowait(&mut self) -> Option<Inbound> {
        self.0.try_recv().ok()
    }
}

/// py: `serve`: serve one editor session and return the process exit code.
/// Reading on a thread lets the server see a newer change before it publishes; the thread is
/// left blocked at exit, as Python's daemon thread.
pub fn serve<R: Read + Send + 'static, W: Write>(stdin: R, stdout: W, version: &str) -> i64 {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        _read_frames(stdin, |item| {
            let _ = sender.send(item);
        });
    });
    _Server::new(Queue(receiver), stdout, io::stderr(), version).run()
}

/// py: `_Key`: a unit (`Root`, `File`) or another owner of a URI. The derived order is
/// `_unit_order` on units: roots by index, then files by URI code points.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum _Key {
    /// `("root", index)`
    Root(usize),
    /// `("file", uri)`
    File(PyStr),
    /// `("roots", indexes)`: a path two or more roots select.
    Roots(Vec<usize>),
    /// `("uris", uris)`: a selected path open under two or more URIs.
    Uris(Vec<PyStr>),
    /// `("refused", uri)`: a document whose change was refused.
    Refused(PyStr),
}

/// py: `_Document`
#[derive(Clone, Debug)]
pub struct _Document {
    /// `uri`
    pub uri: PyStr,
    /// `path`
    pub path: Option<PurePath>,
    /// `text`, unpaired surrogates as U+FFFD.
    pub text: String,
    /// `version`
    pub version: Option<PyInt>,
    /// `refused`
    pub refused: bool,
    /// `replaced`: the client's text had unpaired surrogates, so `text` is not its buffer.
    pub replaced: bool,
    /// `pietto.toml` of a root names the file as a contract or a snapshot, or a pattern that the
    /// server registered for a contract matches it: it is no Pietto source.
    pub contract: bool,
}

impl _Document {
    /// The path at which a root can select the document.
    fn source_path(&self) -> Option<&PurePath> {
        self.path.as_ref().filter(|_| !self.contract)
    }
}

type Tables = HashMap<Option<PurePath>, Arc<_Lines>>;

/// The paths that some of the roots select, each with the index of its root.
type Selections = Vec<(usize, HashSet<PurePath>)>;

/// py: `_EditorSnapshot`: facts for exactly one LSP unit and analysis epoch.
#[derive(Clone, Debug)]
pub struct _EditorSnapshot {
    /// `epoch`
    pub epoch: i64,
    /// `facts`, in order.
    pub facts: IndexMap<Option<PurePath>, Arc<EditorFacts>>,
    /// `tables`
    pub tables: Arc<Tables>,
    fixes: Fixes,
    unresolved: features::Unresolved,
    editable: bool,
}

/// A request held while an analysis it waits for is pending: id, method, document URI (or the
/// workspace symbol query), position (a code action's range), whether references include the
/// declaration, and the document's epoch.
#[derive(Clone, Debug)]
struct Held {
    id: Value,
    method: String,
    uri: PyStr,
    at: Option<Range>,
    declaration: bool,
    new_name: Option<String>,
    epoch: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    New,
    Running,
    Shutdown,
}

/// Why a step stopped: standard output is closed (py: `_Closed`), an error inside Pietto (any
/// other exception) that the session survives, or a [`_Raised`] from standard output.
#[derive(Debug)]
enum Fault {
    Closed,
    Internal,
    Raised(io::Error),
}

impl Fault {
    /// py `except Exception` in a handler.
    fn caught(&self) -> bool {
        match self {
            Self::Closed => false,
            Self::Internal => true,
            Self::Raised(error) => {
                error.get_ref().and_then(|error| error.downcast_ref::<_Raised>()).is_some_and(|raised| raised.exception)
            }
        }
    }
}

impl From<PyError> for Fault {
    fn from(_: PyError) -> Self {
        Self::Internal
    }
}

type Done<T = ()> = Result<T, Fault>;

/// py: `except Exception`: a panic inside Pietto is an internal error too.
fn guarded<T>(step: impl FnOnce() -> Done<T>) -> Done<T> {
    catch_unwind(AssertUnwindSafe(step)).unwrap_or(Err(Fault::Internal))
}

/// What an editor request answers with.
enum EditorValue {
    None,
    Facts(Arc<EditorFacts>),
    Use(Arc<EditorUse>),
}

/// py: `_Server`
pub struct _Server<I: _Inbox, W: Write, E: Write> {
    inbox: I,
    /// Standard output.
    pub stdout: W,
    /// Standard error, for `_report`.
    pub stderr: E,
    /// The [`_Raised`] that ended the session, if one did: py `run` raises it.
    pub raised: Option<io::Error>,
    version: String,
    state: State,
    exit_code: Option<i64>,
    roots: Vec<PurePath>,
    real_roots: Vec<PurePath>,
    parses: HashMap<usize, ModuleParses>,
    related: bool,
    hover_plaintext: bool,
    hierarchical_symbols: bool,
    /// The client takes `CodeAction` literals.
    code_actions: bool,
    /// The client applies a `WorkspaceEdit` that creates a file.
    creates_files: bool,
    /// The client registers more documents to send the events of.
    registers: bool,
    incremental: bool,
    features: features::Support,
    /// The contract files, relative to a root, whose events the client was asked to send, and the
    /// id of the request that it has not answered yet, with whether that is the last one: code
    /// actions wait for it.
    registered: Vec<String>,
    registering: Option<(Value, bool)>,
    documents: IndexMap<PyStr, _Document>,
    /// Pending changes before open, aged from the first required buffer. The
    /// standard client can let the first change overtake the open when it maps paths, and one edit
    /// of several files lets each of them.
    early: IndexMap<PyStr, (usize, Vec<Value>)>,
    dirty: BTreeSet<_Key>,
    epochs: HashMap<_Key, i64>,
    snapshots: BTreeMap<_Key, _EditorSnapshot>,
    /// The last facts of each open document, by the unit that checked it and its path.
    earlier: HashMap<(_Key, Option<PurePath>), Earlier>,
    /// The texts and the names of the modules of each root in its last analysis that ended. A change
    /// drops the root's snapshot, and an editor asks for a signature right after it.
    last: HashMap<_Key, (Arc<Tables>, Arc<Scopes>)>,
    held: Vec<Held>,
    selections: Vec<HashSet<PurePath>>,
    extras: Vec<HashSet<PurePath>>,
    published: IndexMap<PyStr, (_Key, Option<PurePath>)>,
    shown: HashMap<usize, String>,
}

fn reply(id: Value, result: Value) -> Value {
    _object(vec![("jsonrpc", text("2.0")), ("id", id), ("result", result)])
}

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn int(value: i64) -> Value {
    Value::Int(value.into())
}

/// `PurePath.is_relative_to`
fn is_relative_to(path: &PurePath, other: &PurePath) -> bool {
    path.is_relative_to(other)
}

/// `PurePath.relative_to` of a path [`is_relative_to`] `other` (Python raises otherwise).
fn relative_to(path: &PurePath, other: &PurePath) -> PurePath {
    path.relative_to(other).expect("a path under the other")
}

/// `base / relative`.
fn join_path(base: &PurePath, relative: &PurePath) -> PurePath {
    base.join(&relative.to_pystr())
}

/// py: `_join`: `root.joinpath(*relative.split("/"))`.
fn _join(root: &PurePath, relative: &PyStr) -> PurePath {
    relative.split_ascii(b'/').fold(root.clone(), |path, part| path.join(&part))
}

/// `Path(text)`
fn path_of(text: &PyStr) -> PurePath {
    PurePath::new(text)
}

/// `os.fsencode(str(path))` as a filesystem path; Err is its `UnicodeEncodeError`.
fn os_path(path: &PurePath) -> Result<std::path::PathBuf, PyError> {
    pyvalue::os::fsencode(&path.to_pystr())
}

/// `path.as_uri()`: Err is the `ValueError` of a relative path or the `UnicodeEncodeError` of one
/// the filesystem codec cannot encode, which reaches the server's `except Exception`.
fn as_uri(path: &PurePath) -> Result<PyStr, PyError> {
    path.as_uri()
}

/// `os.path.isabs(root)`.
fn os_isabs(root: &PyStr) -> bool {
    if cfg!(windows) { pyvalue::path::ntpath_isabs(root) } else { root.as_surrogatepass_bytes().starts_with(b"/") }
}

/// `os.path.normpath(root)`.
fn os_normpath(root: &PyStr) -> PyStr {
    if cfg!(windows) { pyvalue::path::ntpath_normpath(root) } else { normpath(root) }
}

/// `posixpath.normpath` of an absolute path.
fn normpath(path: &PyStr) -> PyStr {
    let bytes = path.as_surrogatepass_bytes();
    let slashes: usize = match bytes {
        [b'/', b'/', rest @ ..] if rest.first() != Some(&b'/') => 2,
        [b'/', ..] => 1,
        _ => 0,
    };
    let mut parts: Vec<&[u8]> = Vec::new();
    for part in bytes.split(|&byte| byte == b'/') {
        match part {
            b"" | b"." => {}
            b".." if slashes == 0 && (parts.is_empty() || parts.last() == Some(&&b".."[..])) => parts.push(part),
            b".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let mut out = b"/".repeat(slashes);
    out.extend_from_slice(&parts.join(&b'/'));
    if out.is_empty() {
        out.push(b'.');
    }
    PyStr::from_surrogatepass_bytes(&out).unwrap_or_default()
}

/// `Path.is_file()`: False on `ValueError` too.
fn is_file(path: &PurePath) -> bool {
    os_path(path).is_ok_and(|path| std::fs::metadata(path).is_ok_and(|meta| meta.is_file()))
}

/// `version <= other` of two ints.
fn int_le(version: &PyInt, other: &PyInt) -> bool {
    let (a, b) = (version.decimal_unlimited(), other.decimal_unlimited());
    match (a.strip_prefix('-'), b.strip_prefix('-')) {
        (None, None) => (a.len(), &a) <= (b.len(), &b),
        (Some(a), Some(b)) => (b.len(), b) <= (a.len(), a),
        (Some(_), None) => true,
        (None, Some(_)) => false,
    }
}

/// py: `_report`: write `text` to standard error; a standard error that cannot be written
/// changes no outcome.
///
/// shortcut: the traceback Python adds after an internal error is the panic message the hook
/// printed, if any, before the line.
fn _report(stderr: &mut impl Write, text: &str) {
    let _ = stderr.write_all(text.as_bytes()).and_then(|()| stderr.flush());
}

impl<I: _Inbox, W: Write, E: Write> _Server<I, W, E> {
    /// py: `_Server(inbox, stdout, version)`
    pub fn new(inbox: I, stdout: W, stderr: E, version: &str) -> Self {
        Self {
            inbox,
            stdout,
            stderr,
            raised: None,
            version: version.to_owned(),
            state: State::New,
            exit_code: None,
            roots: Vec::new(),
            real_roots: Vec::new(),
            parses: HashMap::new(),
            related: false,
            hover_plaintext: false,
            hierarchical_symbols: false,
            code_actions: false,
            creates_files: false,
            registers: false,
            incremental: false,
            features: features::Support::default(),
            registered: Vec::new(),
            registering: None,
            documents: IndexMap::new(),
            early: IndexMap::new(),
            dirty: BTreeSet::new(),
            epochs: HashMap::new(),
            snapshots: BTreeMap::new(),
            earlier: HashMap::new(),
            last: HashMap::new(),
            held: Vec::new(),
            selections: Vec::new(),
            extras: Vec::new(),
            published: IndexMap::new(),
            shown: HashMap::new(),
        }
    }

    /// py: `_Server.run`
    pub fn run(&mut self) -> i64 {
        match self.serve_messages() {
            Ok(()) => self.exit_code.expect("the loop ends with an exit code"),
            Err(Fault::Raised(error)) => {
                self.raised = Some(error);
                1
            }
            // An error raised outside every handler ends the process as Python's uncaught one.
            Err(_) => 1,
        }
    }

    fn serve_messages(&mut self) -> Done {
        while self.exit_code.is_none() {
            let message = self.inbox.get();
            self._handle(message)?;
            self._drain()?;
            while self.exit_code.is_none() && self.state == State::Running {
                let Some(unit) = self.dirty.first().cloned() else { break };
                match guarded(|| self._analyse(&unit)) {
                    Err(fault) if fault.caught() => self._failed(&unit)?,
                    other => other?,
                }
                if self.exit_code.is_none() {
                    self._answer_held()?;
                }
            }
        }
        Ok(())
    }

    fn _drain(&mut self) -> Done {
        while self.exit_code.is_none() {
            let Some(message) = self.inbox.get_nowait() else { return Ok(()) };
            self._handle(message)?;
        }
        Ok(())
    }

    // Messages.

    /// py: `_handle`: handle one message. An error inside Pietto ends neither the session nor,
    /// for a request, its answer; closed output still ends both.
    fn _handle(&mut self, message: Inbound) -> Done {
        // Only a valid request reaches a handler, so an id is its id.
        let request_id = match &message {
            Inbound::Message(message) => {
                _get(message, "id").filter(|id| matches!(id, Value::Int(_) | Value::Str(_) | Value::Bool(_))).cloned()
            }
            _ => None,
        };
        match guarded(|| self._receive(message)) {
            Err(fault) if fault.caught() => self._internal_error(request_id),
            other => other,
        }
    }

    fn _receive(&mut self, message: Inbound) -> Done {
        match message {
            Inbound::Eof => self.exit_code = Some(if self.state == State::Shutdown { 0 } else { 1 }),
            Inbound::FramingError => {
                _report(&mut self.stderr, "pietto lsp: invalid message header; stopping\n");
                self.exit_code = Some(1);
            }
            Inbound::InvalidJson => self._error(None, -32700, "Parse error")?,
            Inbound::Message(Value::Array(_)) => self._error(None, -32600, "Batch messages are not supported")?,
            Inbound::Message(message @ Value::Object(_)) => self._handle_object(&message)?,
            Inbound::Message(_) => self._error(None, -32600, "Invalid request")?,
        }
        Ok(())
    }

    fn _handle_object(&mut self, message: &Value) -> Done {
        let method = _get(message, "method");
        let params = _field(message, &["params"]);
        let Some(request_id) = _get(message, "id") else {
            match method {
                Some(Value::Str(method)) => self._notification(method, params, false)?,
                _ => self._error(None, -32600, "Invalid request")?,
            }
            return Ok(());
        };
        let Some(Value::Str(method)) = method else {
            if _get(message, "result").is_none() && _get(message, "error").is_none() {
                self._error(None, -32600, "Invalid request")?;
            } else if let Some(&(ref id, last)) = self.registering.as_ref()
                && id == request_id
            {
                self._registration_answered(last, _get(message, "error").is_none())?;
            }
            return Ok(());
        };
        let id = request_id.clone();
        let name = method.as_str().unwrap_or_default();
        if !matches!(request_id, Value::Int(_) | Value::Str(_)) {
            self._error(None, -32600, "Invalid request")
        } else if self.state == State::New {
            if name == "initialize" {
                self._initialize(id, params)
            } else {
                self._error(Some(id), -32002, "Server not initialized")
            }
        } else if self.state == State::Shutdown {
            self._error(Some(id), -32600, "Server is shut down")
        } else if name == "shutdown" {
            self.state = State::Shutdown;
            self.registering = None;
            self.dirty.clear();
            // Shutdown stops the analyses that a waiting request waits for.
            for held in std::mem::take(&mut self.held) {
                let result = self._editor_result(&held.method, &EditorValue::None, None, None)?;
                self._send(&reply(held.id, result))?;
            }
            self._send(&reply(id, Value::Null))
        } else if name == "textDocument/completion" || (name == "textDocument/signatureHelp" && self.features.signature)
        {
            // Answered at once: what the last good analysis of the document knows of the place,
            // the static vocabulary and the identifiers of the open buffer but the one being
            // typed. A refused document's text is no longer the editor's buffer.
            let uri = _get(_field(params, &["textDocument"]), "uri");
            match (uri, _position(params)) {
                (Some(Value::Str(uri)), Some(position)) => {
                    let result = self._assist(uri, &position, name == "textDocument/signatureHelp")?;
                    self._send(&reply(id, result))
                }
                _ => self._error(Some(id), -32602, "Invalid params"),
            }
        } else if name == "initialize" {
            self._error(Some(id), -32600, "Server is already initialized")
        } else if name == "textDocument/formatting" {
            #[cfg(test)]
            seam::step("_format", true, &self.seam_state());
            let done = self._format(id, params);
            #[cfg(test)]
            seam::step("_format", false, &self.seam_state());
            done
        } else if name == "workspace/symbol" {
            self._workspace_symbol(id, params)
        } else if matches!(
            name,
            "textDocument/hover"
                | "textDocument/definition"
                | "textDocument/references"
                | "textDocument/documentSymbol"
                | "textDocument/documentLink"
                | "textDocument/codeAction"
        ) || self.features.supports(name)
        {
            self._editor_request(id, name, params)
        } else {
            let mut message = PyStr::from("Method not found: ");
            message.push_pystr(method);
            self._error_message(Some(id), -32601, message)
        }
    }

    fn sync_kind(&self) -> Value {
        int(if self.incremental { 2 } else { 1 })
    }

    fn _initialize(&mut self, request_id: Value, params: &Value) -> Done {
        // No options, or no projectRoots, is no roots; any other shape fails.
        let roots: Option<&[Value]> = match _get(params, "initializationOptions") {
            None | Some(Value::Null) => Some(&[]),
            Some(options @ Value::Object(_)) => match _get(options, "projectRoots") {
                None => Some(&[]),
                Some(Value::Array(roots)) => Some(roots),
                Some(_) => None,
            },
            Some(_) => None,
        };
        let roots: Option<Vec<&PyStr>> = roots.and_then(|roots| {
            roots
                .iter()
                .map(|root| match root {
                    Value::Str(root) if os_isabs(root) => Some(root),
                    _ => None,
                })
                .collect()
        });
        let Some(roots) = roots else { return self._error(Some(request_id), -32602, _ROOTS_ERROR) };
        let normalized: Vec<PurePath> = roots.iter().map(|root| PurePath::new(&os_normpath(root))).collect();
        // Two spellings of one directory, as through a symbolic link, are one. A path no file
        // can have, as with a NUL, is Python's ValueError: no real paths.
        let real: Vec<PurePath> = normalized
            .iter()
            .map(|root| realpath(&root.to_pystr()).ok().map(|real| path_of(&real)))
            .collect::<Option<_>>()
            .unwrap_or_default();
        if real.iter().collect::<HashSet<_>>().len() != roots.len() {
            return self._error(Some(request_id), -32602, _ROOTS_ERROR);
        }
        self.selections = vec![HashSet::new(); normalized.len()];
        self.extras = vec![HashSet::new(); normalized.len()];
        let count = normalized.len();
        self.roots = normalized;
        self.real_roots = real;
        let capability = |names: &[&str], name: &str| _get(_field(params, names), name);
        self.related = matches!(
            capability(&["capabilities", "textDocument", "publishDiagnostics"], "relatedInformation"),
            Some(Value::Bool(true))
        );
        self.hover_plaintext = matches!(
            capability(&["capabilities", "textDocument", "hover"], "contentFormat"),
            Some(Value::Array(formats)) if formats.contains(&text("plaintext"))
        );
        self.hierarchical_symbols = matches!(
            capability(&["capabilities", "textDocument", "documentSymbol"], "hierarchicalDocumentSymbolSupport"),
            Some(Value::Bool(true))
        );
        self.code_actions = matches!(
            capability(&["capabilities", "textDocument", "codeAction"], "codeActionLiteralSupport"),
            Some(Value::Object(_))
        );
        let edits = ["capabilities", "workspace", "workspaceEdit"];
        self.creates_files = matches!(capability(&edits, "documentChanges"), Some(Value::Bool(true)))
            && matches!(
                capability(&edits, "resourceOperations"),
                Some(Value::Array(operations)) if operations.contains(&text("create"))
            );
        self.registers = matches!(
            capability(&["capabilities", "textDocument", "synchronization"], "dynamicRegistration"),
            Some(Value::Bool(true))
        );
        self.incremental =
            matches!(_get(_field(params, &["initializationOptions"]), "incrementalSync"), Some(Value::Bool(true)));
        self.state = State::Running;
        let mut providers = vec![
            ("positionEncoding", text("utf-16")),
            ("textDocumentSync", _object(vec![("openClose", Value::Bool(true)), ("change", self.sync_kind())])),
            ("completionProvider", _object(vec![("triggerCharacters", Value::Array(vec![text(".")]))])),
            ("hoverProvider", Value::Bool(true)),
            ("definitionProvider", Value::Bool(true)),
            ("referencesProvider", Value::Bool(true)),
            ("documentSymbolProvider", Value::Bool(true)),
            ("documentFormattingProvider", Value::Bool(true)),
            ("workspaceSymbolProvider", Value::Bool(true)),
            ("documentLinkProvider", _object(vec![("resolveProvider", Value::Bool(false))])),
            ("codeActionProvider", Value::Bool(true)),
        ];
        self.features = features::Support::negotiate(params, &mut providers);
        let capabilities = _object(providers);
        let server_info = _object(vec![("name", text("pietto")), ("version", text(&self.version))]);
        self._send(&reply(request_id, _object(vec![("capabilities", capabilities), ("serverInfo", server_info)])))?;
        self.dirty.extend((0..count).map(_Key::Root));
        Ok(())
    }

    /// Takes one notification, or a `replayed` change, which came before the open of its document
    /// and is no event of its own.
    fn _notification(&mut self, method: &PyStr, params: &Value, replayed: bool) -> Done {
        let method = method.as_str().unwrap_or_default();
        if method == "exit" {
            self.exit_code = Some(if self.state == State::Shutdown { 0 } else { 1 });
            return Ok(());
        }
        if self.state != State::Running {
            return Ok(());
        }
        let item = _field(params, &["textDocument"]);
        let Some(Value::Str(uri)) = _get(item, "uri") else { return Ok(()) };
        let version = match _get(item, "version") {
            Some(Value::Int(version)) => Some(version.clone()),
            _ => None,
        };
        if !replayed {
            self.early.retain(|_, (events, _)| {
                *events += 1;
                *events <= _EARLY
            });
        }
        match method {
            "textDocument/didOpen" => {
                if let Some(Value::Str(text)) = _get(item, "text") {
                    self.documents.shift_remove(uri);
                    let path = _absolute_uri_path(uri).map(|path| self._root_spelling(path));
                    self._forget(uri, path.as_ref());
                    let contract = path.as_ref().is_some_and(|path| self._is_contract_file(path));
                    let document = _Document {
                        uri: uri.clone(),
                        path,
                        text: _replace_lone_surrogates(text).as_str().expect("replaced").to_owned(),
                        version,
                        refused: false,
                        replaced: text.has_surrogates(),
                        contract,
                    };
                    self.documents.insert(uri.clone(), document);
                    self._touch(uri);
                    if let Some((_, early)) = self.early.shift_remove(uri) {
                        for change in early {
                            self._notification(&PyStr::from("textDocument/didChange"), &change, true)?;
                        }
                    }
                }
            }
            "textDocument/didChange" if !self.documents.contains_key(uri) => {
                // The next range addresses the result of the previous change. A full-sync
                // client supplies an independent replacement, so only the last one matters.
                if self.incremental {
                    self.early.entry(uri.clone()).or_default().1.push(params.clone());
                } else {
                    self.early.insert(uri.clone(), (0, vec![params.clone()]));
                }
            }
            "textDocument/didChange" => {
                let Some(document) = self.documents.get_mut(uri).filter(|document| !document.refused) else {
                    return Ok(());
                };
                if let (Some(version), Some(current)) = (&version, &document.version)
                    && int_le(version, current)
                {
                    return Ok(());
                }
                if let Some(version) = &version {
                    document.version = Some(version.clone());
                }
                if let Some((new, replaced)) = changes::apply(document, params, self.incremental) {
                    let old = std::mem::replace(&mut document.text, new.clone());
                    document.replaced = replaced;
                    let path = document.path.clone();
                    self._edited(uri, path.as_ref(), &old, &new);
                } else {
                    document.refused = true;
                    if !document.contract {
                        let path = document.path.clone();
                        let reason = if self.incremental {
                            "Pietto could not apply these edits. Reopen this file."
                        } else {
                            _WHOLE_CHANGES
                        };
                        let diagnostics = vec![_editor_diagnostic(PyStr::from(reason))];
                        let version = document.version.clone();
                        self._publish(uri, _Key::Refused(uri.clone()), path, diagnostics, version)?;
                    }
                }
                self._touch(uri);
            }
            "textDocument/didClose" => {
                self.early.shift_remove(uri);
                if let Some(document) = self.documents.shift_remove(uri) {
                    self._forget(uri, document.path.as_ref());
                    self._touch_document(&document.uri, document.source_path());
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// py: `_root_spelling`: `path` under a root's spelling where it lies under that root's real
    /// path and under no root as spelled, as a file an editor opens through a root's symbolic link
    /// target. Only the root is resolved, never the file's own links; a path under two roots'
    /// real paths keeps its spelling.
    fn _root_spelling(&self, path: PurePath) -> PurePath {
        if self.roots.iter().any(|root| is_relative_to(&path, root)) {
            return path;
        }
        let spelled: Vec<PurePath> = self
            .roots
            .iter()
            .zip(&self.real_roots)
            .filter(|(_, real)| is_relative_to(&path, real))
            .map(|(root, real)| join_path(root, &relative_to(&path, real)))
            .collect();
        if let [one] = &spelled[..] { one.clone() } else { path }
    }

    /// py: `_touch` of the open document at `uri`.
    fn _touch(&mut self, uri: &PyStr) {
        let path = self.documents.get(uri).and_then(|document| document.source_path().cloned());
        self._touch_document(uri, path.as_ref());
    }

    /// py: `_touch`: mark the units a document event can change, and make any analysis of them
    /// running now stale.
    fn _touch_document(&mut self, uri: &PyStr, path: Option<&PurePath>) {
        #[cfg(test)]
        seam::step("_touch", true, "");
        for unit in self._units(uri, path) {
            *self.epochs.entry(unit.clone()).or_insert(0) += 1;
            self.snapshots.remove(&unit);
            self.dirty.insert(unit);
        }
    }

    /// py: `_units`: the units whose analysis can change what `uri` shows: its own file unit,
    /// whose epoch counts the document events at `uri`, and each root that contains `path`.
    fn _units(&self, uri: &PyStr, path: Option<&PurePath>) -> Vec<_Key> {
        let mut units = vec![_Key::File(uri.clone())];
        if let Some(path) = path {
            units.extend(
                (0..self.roots.len()).filter(|&index| is_relative_to(path, &self.roots[index])).map(_Key::Root),
            );
        }
        units
    }

    // Analysis.

    fn epoch(&self, unit: &_Key) -> i64 {
        self.epochs.get(unit).copied().unwrap_or(0)
    }

    /// py: `_analyse`: check one unit, then publish its result unless a message received
    /// meanwhile made it stale. The unit stays dirty until an analysis of its current epoch
    /// ends, so that a request received meanwhile waits for it.
    fn _analyse(&mut self, unit: &_Key) -> Done {
        #[cfg(test)]
        seam::step("_analyse", true, "");
        let epoch = self.epoch(unit);
        match unit {
            _Key::Root(index) => {
                let (checked, selections) = self._check_root(*index);
                self._drain()?;
                if self._current(unit, epoch) {
                    self._set_root_snapshot(unit, epoch, *index, checked.as_deref());
                    self._publish_root(*index, checked.as_ref().map(|checked| &*checked.report), selections)?;
                }
            }
            _Key::File(uri) => {
                let document = match self.documents.get(uri).cloned() {
                    Some(document) if self._owner(uri, document.path.as_ref())?.as_ref() == Some(unit) => {
                        Some(document)
                    }
                    _ => None,
                };
                let Some(document) = document else {
                    self.dirty.remove(unit);
                    return self._sweep();
                };
                let path = document.path.as_ref().map(PurePath::to_pystr);
                let (diagnostics, facts) = _check_text_with_editor_facts(&document.text, path.as_ref());
                self._drain()?;
                if self._current(unit, epoch) {
                    let buffer = PyStr::from(document.text.as_str());
                    let table = Arc::new(_Lines::new(Some(&buffer), true));
                    let tables = Arc::new(Tables::from([(document.path.clone(), table.clone())]));
                    #[cfg(test)]
                    seam::step("_EditorSnapshot", true, "");
                    let editable = !diagnostics.iter().any(|diagnostic| diagnostic.severity == Severity::Error);
                    if editable {
                        self._keep((unit, uri), (&facts, true), &tables, &Arc::default());
                    }
                    let mut fixes = Vec::new();
                    let mut unresolved = features::Unresolved::new();
                    let diagnostics = diagnostics
                        .iter()
                        .map(|diagnostic| {
                            let range = table.range(&diagnostic.location)?;
                            let related = diagnostic.related.iter().filter(|_| self.related).map(|location| {
                                Ok(_object(vec![
                                    ("location", _location_at(uri, &table.range(location)?)),
                                    ("message", text("Related location")),
                                ]))
                            });
                            let related: Vec<Value> = related.collect::<Result<_, PyError>>()?;
                            let shown = _lsp_diagnostic(diagnostic, &range, &related);
                            self.features.track_unknown(&mut unresolved, &document.path, &table, diagnostic)?;
                            fixes.extend(quick_fixes(diagnostic, range, &shown, &table)?);
                            Ok(shown)
                        })
                        .collect::<Result<_, PyError>>()?;
                    let facts = IndexMap::from([(document.path.clone(), facts)]);
                    let fixes = Fixes::from([(document.path.clone(), fixes)]);
                    self.snapshots
                        .insert(unit.clone(), _EditorSnapshot { epoch, facts, tables, fixes, unresolved, editable });
                    self._publish(uri, unit.clone(), document.path.clone(), diagnostics, document.version.clone())?;
                    self._sweep()?;
                }
            }
            _ => unreachable!("only a root or a file is a unit"),
        }
        Ok(())
    }

    /// py: `_failed`: end an analysis, or the storing or publishing of its result, that an error
    /// inside Pietto stopped: the unit keeps no facts and clears every diagnostic set it
    /// published, so no older result stays on newer text, and the session goes on.
    fn _failed(&mut self, unit: &_Key) -> Done {
        self._internal_error(None)?;
        self.dirty.remove(unit);
        self.snapshots.remove(unit);
        self.last.remove(unit);
        self.earlier.retain(|(key, _), _| key != unit);
        for (uri, (key, path)) in self.published.clone() {
            if key == *unit {
                let version = self.documents.get(&uri).and_then(|document| document.version.clone());
                self._publish(&uri, key, path, Vec::new(), version)?;
            }
        }
        Ok(())
    }

    /// py: `_internal_error`: report an error inside Pietto that the session survives, and
    /// answer the request it stopped, if any.
    fn _internal_error(&mut self, request_id: Option<Value>) -> Done {
        _report(&mut self.stderr, "pietto lsp: internal error; continuing\n");
        match request_id {
            Some(id) => self._error(Some(id), -32603, "Internal error"),
            None => Ok(()),
        }
    }

    fn _current(&mut self, unit: &_Key, epoch: i64) -> bool {
        if self.exit_code.is_some() || self.state != State::Running || self.epoch(unit) != epoch {
            return false;
        }
        self.dirty.remove(unit);
        true
    }

    /// py: `_check_root`. A buffer is keyed by the selected entry its path matches, as a URI may
    /// spell it in another letter case where paths ignore case. A path open under two or more
    /// URIs has no one buffer: it is checked from the disk, and each URI gets only the alias
    /// error. A path that two entries name is checked from the disk too, and gets only the
    /// names error. The selections are those of the root and of each root above or below it: another
    /// one selects none of its files, and its own analysis reads its selection.
    fn _check_root(&mut self, index: usize) -> (Option<Arc<ProjectEditorDiagnostics>>, Selections) {
        let root = &self.roots[index];
        let overlays = self._overlays(index);
        // shortcut: Python's `except OSError` (no result) waits for lane pbase's signature of
        // `check_project_editor_diagnostics`; its `ValueError` is a root the codec cannot encode.
        let checked = os_path(root).ok().map(|root| {
            #[cfg(test)]
            let _step = seam::Step::enter("check_project_editor_diagnostics", &seam::overlays(&overlays));
            editor_diagnostics(&ProjectStrOrPath::Path(root), &overlays, self.parses.entry(index).or_default())
        });
        let real = &self.real_roots;
        let selections = (0..self.roots.len())
            .filter(|&other| is_relative_to(&real[other], &real[index]) || is_relative_to(&real[index], &real[other]))
            .map(|other| match &checked {
                Some(checked) if other == index => {
                    (other, checked.report.paths.iter().map(|path| _join(root, path)).collect())
                }
                _ => (other, _entries(&self.roots[other]).into_keys().collect()),
            })
            .collect();
        (checked, selections)
    }

    /// The open buffers that stand in for the selected files of one root, by the names of its
    /// entries. The check lists the root again and may find a file that this listing misses, as while
    /// another program changes the directory: such a buffer goes by its own path.
    fn _overlays(&self, index: usize) -> IndexMap<PyStr, String> {
        let root = &self.roots[index];
        let entries = _entries(root);
        let mut overlays: IndexMap<PyStr, String> = IndexMap::new();
        for document in self.documents.values() {
            let Some(path) = document.source_path().filter(|_| !document.refused) else { continue };
            let entry = match entries.get(path) {
                Some(entry) => entry.clone(),
                None => is_relative_to(path, root).then(|| relative_to(path, root).as_posix()),
            };
            if let Some(entry) = entry
                && self._uris(path).len() == 1
            {
                overlays.insert(entry, document.text.clone());
            }
        }
        overlays
    }

    fn _set_root_snapshot(
        &mut self,
        unit: &_Key,
        epoch: i64,
        index: usize,
        checked: Option<&ProjectEditorDiagnostics>,
    ) {
        let Some(checked) = checked else {
            self.snapshots.remove(unit);
            self.last.remove(unit);
            return;
        };
        let root = &self.roots[index];
        let report = &checked.report;
        let mut tables = Tables::new();
        let mut facts = IndexMap::new();
        let mut path_counts: HashMap<PurePath, usize> = HashMap::new();
        for relative in &report.paths {
            *path_counts.entry(_join(root, relative)).or_insert(0) += 1;
        }
        let mut scopes = Scopes::new();
        let mut open = Vec::new();
        for (relative, text) in &report.texts {
            let path = _join(root, relative);
            if path_counts.get(&path) != Some(&1) {
                continue;
            }
            let uris = self._uris(&path);
            let document = if let [uri] = &uris[..] { self.documents.get(uri) } else { None };
            let shown = document.filter(|document| !document.refused);
            let table = _Lines::new(Some(&PyStr::from(text.as_str())), shown.is_some());
            tables.insert(Some(path.clone()), Arc::new(table));
            // A module with an error has no facts, but another's can still lead into its text.
            let Some(item) = checked.facts.get(relative) else { continue };
            let item = Arc::new(_root_editor_facts(item, root, &path_counts));
            scopes.insert(path.clone(), Arc::clone(&item.scope));
            if let Some(document) = shown {
                open.push((document.uri.clone(), Arc::clone(&item)));
            }
            facts.insert(Some(path), item);
        }
        let (tables, scopes) = (Arc::new(tables), Arc::new(scopes));
        // Whether every module that the document's facts can lead to has facts of its own.
        let whole = |found: &EditorFacts| {
            let mut seen: HashSet<PurePath> = HashSet::new();
            let mut left: Vec<&Arc<EditorLink>> = found.links.iter().collect();
            while let Some(link) = left.pop() {
                let path = path_of(&link.target);
                if seen.contains(&path) {
                    continue;
                }
                match facts.get(&Some(path.clone())) {
                    Some(facts) => left.extend(&facts.links),
                    None => return false,
                }
                seen.insert(path);
            }
            true
        };
        for (uri, found) in &open {
            let whole = whole(found);
            self._keep((unit, uri), (found, whole), &tables, &scopes);
        }
        self.earlier.retain(|(key, path), _| {
            key != unit || path.as_ref().is_some_and(|path| path_counts.get(path) == Some(&1))
        });
        self.last.insert(unit.clone(), (Arc::clone(&tables), scopes));
        // `_publish_root` adds the quick fixes with the ranges of the diagnostics that it shows.
        self.snapshots.insert(
            unit.clone(),
            _EditorSnapshot {
                editable: checked.editable && facts.len() == report.paths.len(),
                epoch,
                facts,
                tables,
                fixes: Fixes::new(),
                unresolved: features::Unresolved::new(),
            },
        );
    }

    fn _publish_root(
        &mut self,
        index: usize,
        report: Option<&ProjectDiagnosticsReport>,
        selections: Selections,
    ) -> Done {
        let root = self.roots[index].clone();
        let config = _join(&root, &PyStr::from(_CONFIG));
        let documents: Vec<_> = self.documents.values().map(|item| (item.uri.clone(), item.path.clone())).collect();
        let owners: Vec<_> =
            documents.iter().map(|(uri, path)| self._owner(uri, path.as_ref())).collect::<Result<_, _>>()?;
        for (other, selection) in selections {
            // The other root has not checked its new files. Or this listing met a change that another
            // program was making: then that root's own analysis gives it its files back.
            if other != index && self.selections[other] != selection {
                self.dirty.insert(_Key::Root(other));
            }
            self.selections[other] = selection;
        }
        let mut found: IndexMap<PurePath, Vec<Value>> =
            report.iter().flat_map(|report| &report.paths).map(|path| (_join(&root, path), Vec::new())).collect();
        let mut root_errors: Vec<String> = Vec::new();
        let mut fixes = Fixes::new();
        let mut unresolved = features::Unresolved::new();
        match report {
            None => root_errors.push("project error: project_root: Project root could not be pinned.".to_owned()),
            Some(report) => {
                for error in &report.errors {
                    let text = format!("project error: {}: {}", error.kind.value(), error.message);
                    match &error.path {
                        None => root_errors.push(text),
                        Some(path) => {
                            found.entry(_join(&root, path)).or_default().push(_editor_diagnostic(PyStr::from(text)));
                        }
                    }
                }
                let mut tables: HashMap<PurePath, _Lines> = HashMap::new();
                for diagnostic in &report.diagnostics {
                    let target =
                        diagnostic.location.path.as_ref().map_or_else(|| config.clone(), |path| _join(&root, path));
                    let mut related = Vec::new();
                    if self.related {
                        for location in report.related_locations.get(diagnostic).unwrap_or(&diagnostic.related) {
                            if location.path.is_some() {
                                related.push(_object(vec![
                                    ("location", self._location(&root, report, location)?),
                                    ("message", text("Related location")),
                                ]));
                            }
                        }
                    }
                    let table = self._table(&root, report, &target, &mut tables);
                    let range = table.range(&diagnostic.location)?;
                    let shown = _lsp_diagnostic(diagnostic, &range, &related);
                    self.features.track_unknown(&mut unresolved, &Some(target.clone()), table, diagnostic)?;
                    let offered = quick_fixes(diagnostic, range, &shown, table)?;
                    fixes.entry(Some(target.clone())).or_default().extend(offered);
                    found.entry(target).or_default().push(shown);
                }
                // A module that partial analysis left out says why, at its import.
                for (location, message) in &report.not_checked {
                    let target = _join(&root, location.path.as_ref().expect("a left-out module has a path"));
                    let range = self._table(&root, report, &target, &mut tables).range(location)?;
                    found.entry(target).or_default().push(_object(vec![
                        ("range", range.to_value()),
                        ("severity", int(3)),
                        ("source", text("pietto")),
                        ("message", Value::Str(message.clone())),
                    ]));
                }
                // Names that differ only in letter case, where paths ignore case, name one file
                // to the editor: it shows neither file's diagnostics.
                let mut names: IndexMap<PurePath, Vec<&PyStr>> = IndexMap::new();
                for path in &report.paths {
                    names.entry(_join(&root, path)).or_default().push(path);
                }
                for (path, mut named) in names {
                    if named.len() > 1 {
                        named.sort();
                        let named: Vec<PyStr> = named.into_iter().cloned().collect();
                        let alert = _alert(
                            "is selected under {} names that differ only in letter case: {}. Rename one of them.",
                            &named,
                        );
                        found.insert(path, vec![alert]);
                    }
                }
            }
        }
        if let Some(snapshot) = self.snapshots.get_mut(&_Key::Root(index)) {
            snapshot.fixes = fixes;
            snapshot.unresolved = unresolved;
        }
        let mut message = root_errors.join("\n");
        if !root_errors.is_empty() && is_file(&config) {
            let errors = root_errors.into_iter().map(|text| _editor_diagnostic(PyStr::from(text)));
            found.entry(config.clone()).or_default().extend(errors);
            message.clear();
        }
        if !message.is_empty() && self.shown.get(&index) != Some(&message) {
            let mut shown = PyStr::from("Pietto project root ");
            shown.push_pystr(&root.to_pystr());
            shown.push_str(": ");
            shown.push_str(&message);
            self._send(&_object(vec![
                ("jsonrpc", text("2.0")),
                ("method", text("window/showMessage")),
                ("params", _object(vec![("type", int(1)), ("message", Value::Str(shown))])),
            ]))?;
        }
        self.shown.insert(index, message);
        for (key, path) in self.published.values() {
            if *key == _Key::Root(index)
                && let Some(path) = path
            {
                found.entry(path.clone()).or_default();
            }
        }
        // A root keeps an unselected path only while it has diagnostics there; a path left with
        // none is cleared and handed on by `_sweep`.
        let mut extras: HashSet<PurePath> =
            found.iter().filter(|(_, diagnostics)| !diagnostics.is_empty()).map(|(path, _)| path.clone()).collect();
        extras.insert(config);
        self.extras[index] = extras.difference(&self.selections[index]).cloned().collect();
        for (path, diagnostics) in found {
            let mut uris = self._uris(&path);
            if uris.is_empty() {
                uris.push(as_uri(&path)?);
            }
            for uri in uris {
                let owner = self._owner(&uri, Some(&path))?;
                let document = self.documents.get(&uri);
                let version = document.and_then(|document| document.version.clone());
                if owner == Some(_Key::Root(index))
                    && (!diagnostics.is_empty() || self.published.contains_key(&uri) || document.is_some())
                {
                    self._publish(&uri, _Key::Root(index), Some(path.clone()), diagnostics.clone(), version)?;
                } else if let Some(owner @ (_Key::Roots(_) | _Key::Uris(_))) = owner {
                    self._publish_alert(&uri, owner, Some(path.clone()))?;
                }
            }
        }
        self._sweep()?;
        // `_sweep` hands on what shows a diagnostic; an open document that shows none can have a new
        // owner too, which has not checked it.
        for (before, (uri, path)) in owners.into_iter().zip(documents) {
            let now = self._owner(&uri, path.as_ref())?;
            if now == before || now == Some(_Key::Root(index)) {
                continue;
            }
            match now {
                Some(owner @ (_Key::Root(_) | _Key::File(_))) => {
                    self.dirty.insert(owner);
                }
                Some(owner @ (_Key::Roots(_) | _Key::Uris(_))) => self._publish_alert(&uri, owner, path)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// py: `_sweep`: clear each published URI whose owner changed and hand it to its new owner,
    /// so that no unit overwrites or clears another's.
    fn _sweep(&mut self) -> Done {
        for (uri, (key, path)) in self.published.clone() {
            let owner = self._owner(&uri, path.as_ref())?;
            // or cleared meanwhile
            if owner.as_ref() == Some(&key) || !self.published.contains_key(&uri) {
                continue;
            }
            if let Some(owner @ (_Key::Roots(_) | _Key::Uris(_))) = owner {
                self._publish_alert(&uri, owner, path)?;
                continue;
            }
            let version = self.documents.get(&uri).and_then(|document| document.version.clone());
            self._publish(&uri, key, path, Vec::new(), version)?;
            if let Some(owner @ (_Key::Root(_) | _Key::File(_))) = owner {
                self.dirty.insert(owner);
            }
        }
        Ok(())
    }

    /// py: `_publish_alert`: publish the one error of a path that two or more roots select, or
    /// that is open under two or more URIs; neither picks a winner.
    fn _publish_alert(&mut self, uri: &PyStr, owner: _Key, path: Option<PurePath>) -> Done {
        if self.published.get(uri).map(|(key, _)| key) == Some(&owner) {
            return Ok(());
        }
        let (names, message): (Vec<PyStr>, &str) = match &owner {
            _Key::Roots(members) => (
                members.iter().map(|&index| self.roots[index].to_pystr()).collect(),
                "belongs to {} project roots: {}. Keep one of them in projectRoots.",
            ),
            _Key::Uris(members) => (members.clone(), "is open under {} URIs: {}. Keep one of them open."),
            _ => unreachable!("an alert's owner is roots or URIs"),
        };
        let version = self.documents.get(uri).and_then(|document| document.version.clone());
        self._publish(uri, owner, path, vec![_alert(message, &names)], version)
    }

    fn _owner(&self, uri: &PyStr, path: Option<&PurePath>) -> Result<Option<_Key>, PyError> {
        let document = self.documents.get(uri).filter(|document| !document.contract);
        if document.is_some_and(|document| document.refused) {
            return Ok(Some(_Key::Refused(uri.clone())));
        }
        if let Some(path) = path {
            let mut indexes = self._selecting(path);
            if indexes.is_empty() {
                indexes.extend(self.extras.iter().position(|extra| extra.contains(path)));
            }
            if !indexes.is_empty() {
                let uris = self._uris(path);
                if uris.len() > 1 {
                    return Ok(uris.contains(uri).then_some(_Key::Uris(uris)));
                }
                if *uri != self._uri(path)? {
                    return Ok(None);
                }
                return Ok(Some(if let [index] = indexes[..] { _Key::Root(index) } else { _Key::Roots(indexes) }));
            }
        }
        Ok(document.map(|_| _Key::File(uri.clone())))
    }

    /// py: `_selecting`: the roots that select the file at `path`, each under its own spelling.
    /// Only the roots are resolved: `path` under a root as spelled is that root's real path
    /// joined with the rest, so a root nested in another through a symbolic link selects the
    /// other's file too.
    fn _selecting(&self, path: &PurePath) -> Vec<usize> {
        if !self.selections.iter().any(|selection| selection.contains(path)) {
            return Vec::new();
        }
        let reals: Vec<PurePath> = self
            .roots
            .iter()
            .zip(&self.real_roots)
            .filter(|(root, _)| is_relative_to(path, root))
            .map(|(root, real)| join_path(real, &relative_to(path, root)))
            .collect();
        (0..self.roots.len())
            .filter(|&index| {
                let (root, real) = (&self.roots[index], &self.real_roots[index]);
                reals.iter().any(|item| {
                    is_relative_to(item, real)
                        && self.selections[index].contains(&join_path(root, &relative_to(item, real)))
                })
            })
            .collect()
    }

    /// py: `_uris`: the URIs of the open documents at `path`, in code-point order.
    fn _uris(&self, path: &PurePath) -> Vec<PyStr> {
        let mut uris: Vec<PyStr> = self
            .documents
            .iter()
            .filter(|(_, document)| document.path.as_ref() == Some(path))
            .map(|(uri, _)| uri.clone())
            .collect();
        uris.sort();
        uris
    }

    /// py: `_uri`: the URI of the one open document at `path`, or else the file URI.
    fn _uri(&self, path: &PurePath) -> Result<PyStr, PyError> {
        match &self._uris(path)[..] {
            [uri] => Ok(uri.clone()),
            _ => as_uri(path),
        }
    }

    fn _table<'t>(
        &self,
        root: &PurePath,
        report: &ProjectDiagnosticsReport,
        path: &PurePath,
        tables: &'t mut HashMap<PurePath, _Lines>,
    ) -> &'t _Lines {
        tables.entry(path.clone()).or_insert_with(|| {
            let relative = if path == root { PyStr::new() } else { relative_to(path, root).as_posix() };
            let uris = self._uris(path);
            let document = if let [uri] = &uris[..] { self.documents.get(uri) } else { None };
            let text = report.texts.get(&relative).map(|text| PyStr::from(text.as_str()));
            _Lines::new(text.as_ref(), document.is_some_and(|document| !document.refused))
        })
    }

    fn _location(
        &self,
        root: &PurePath,
        report: &ProjectDiagnosticsReport,
        location: &SourceLocation,
    ) -> Result<Value, PyError> {
        let path = _join(root, location.path.as_ref().expect("a related location has a path"));
        let range = self._table(root, report, &path, &mut HashMap::new()).range(location)?;
        Ok(_object(vec![("uri", Value::Str(self._uri(&path)?)), ("range", range.to_value())]))
    }

    fn _editor_request(&mut self, request_id: Value, method: &str, params: &Value) -> Done {
        let Some(Value::Str(uri)) = _get(_field(params, &["textDocument"]), "uri") else {
            return self._error(Some(request_id), -32602, "Invalid params");
        };
        let at = match method {
            "textDocument/hover"
            | "textDocument/definition"
            | "textDocument/references"
            | "textDocument/prepareRename"
            | "textDocument/rename" => _position(params).map(|position| Some(Range { start: position, end: position })),
            "textDocument/codeAction" => _range(params).map(Some),
            "textDocument/inlayHint" => _range(params).filter(|range| range.start <= range.end).map(Some),
            _ => Some(None),
        };
        let declaration = match _get(_field(params, &["context"]), "includeDeclaration") {
            Some(Value::Bool(declaration)) => Some(*declaration),
            _ => (method != "textDocument/references").then_some(false),
        };
        let (Some(at), Some(declaration)) = (at, declaration) else {
            return self._error(Some(request_id), -32602, "Invalid params");
        };
        let new_name = if method == "textDocument/rename" {
            let Some(Value::Str(name)) = _get(params, "newName") else {
                return self._error(Some(request_id), -32602, "Invalid params");
            };
            let Some(name) = name.as_str() else {
                return self._error(Some(request_id), -32602, "Invalid params");
            };
            Some(name.to_owned())
        } else {
            None
        };
        if method == "textDocument/codeAction" {
            if !self._wants_quick_fixes(params) {
                return self._send(&reply(request_id, Value::Array(Vec::new())));
            }
            self._register_contracts()?;
        }
        let epoch = self.epoch(&_Key::File(uri.clone()));
        self._answer(Held {
            id: request_id,
            method: method.to_owned(),
            uri: uri.clone(),
            at,
            declaration,
            new_name,
            epoch,
        })
    }

    /// py: `_answer`: answer from the current snapshot, or hold the request while an analysis
    /// that can change its document's facts is pending. A request whose document changed since
    /// `epoch` has a stale position. A workspace symbol request holds its query in `uri`.
    fn _answer(&mut self, request: Held) -> Done {
        #[cfg(test)]
        let _step = seam::Step::enter("_answer", "");
        if request.method == "workspace/symbol" {
            return self._answer_symbols(request.id, request.uri);
        }
        let result = self._answer_value(&request)?;
        match result {
            Some(result) => self._send(&reply(request.id, result)),
            None => {
                self.held.push(request);
                Ok(())
            }
        }
    }

    /// The result `_answer` sends, or `None` to hold the request.
    fn _answer_value(&self, request: &Held) -> Result<Option<Value>, PyError> {
        let (method, uri) = (request.method.as_str(), &request.uri);
        let none = || self._editor_result(method, &EditorValue::None, None, Some(uri)).map(Some);
        if self.epoch(&_Key::File(uri.clone())) != request.epoch {
            return none();
        }
        let path = match self.documents.get(uri) {
            Some(document) => document.path.clone(),
            None => _absolute_uri_path(uri),
        };
        if self._units(uri, path.as_ref()).iter().any(|unit| self.dirty.contains(unit))
            || (method == "textDocument/codeAction" && self.registering.is_some())
        {
            return Ok(None);
        }
        let Some(owner @ (_Key::File(_) | _Key::Root(_))) = self._owner(uri, path.as_ref())? else { return none() };
        let snapshot = self.snapshots.get(&owner).filter(|snapshot| snapshot.epoch == self.epoch(&owner));
        if method == "textDocument/codeAction" {
            let (Some(snapshot), Some(range)) = (snapshot, &request.at) else { return none() };
            return self._code_actions(&owner, snapshot, (&path, uri), range).map(Some);
        }
        let facts = snapshot.and_then(|snapshot| snapshot.facts.get(&path));
        if method == "textDocument/semanticTokens/full" {
            let Some(snapshot) = snapshot else { return none() };
            let Some(table) = snapshot.tables.get(&path) else { return none() };
            let errors = snapshot.unresolved.get(&path).map(Vec::as_slice).unwrap_or_default();
            return self.features.tokens(facts.map(Arc::as_ref), table, errors).map(Some);
        }
        if method == "textDocument/inlayHint" {
            let table = snapshot.and_then(|snapshot| snapshot.tables.get(&path));
            let (Some(facts), Some(table), Some(at)) = (facts, table, &request.at) else { return none() };
            return features::hints(facts, table, at).map(Some);
        }
        if matches!(method, "textDocument/prepareRename" | "textDocument/rename") {
            let (Some(snapshot), Some(at)) = (snapshot, &request.at) else { return none() };
            return self.rename(&owner, snapshot, uri, &at.start, request.new_name.as_deref()).map(Some);
        }
        // A word that the current analysis cannot name, as every one of a document with an error,
        // answers from the last analysis that could.
        let earlier = |at: &Position| {
            let found = self._earlier_answer(method, &owner, uri, at)?;
            Ok(Some(found.unwrap_or(Value::Null)))
        };
        let (Some(snapshot), Some(facts)) = (snapshot, facts) else {
            return match &request.at {
                Some(at) if matches!(method, "textDocument/hover" | "textDocument/definition") => earlier(&at.start),
                _ => none(),
            };
        };
        if method == "textDocument/documentSymbol" {
            return self
                ._editor_result(method, &EditorValue::Facts(facts.clone()), Some(&snapshot.tables), Some(uri))
                .map(Some);
        }
        if method == "textDocument/documentLink" {
            let mut links = Vec::new();
            for link in &facts.links {
                if let Some(range) = _fact_range(&link.location, &snapshot.tables)?
                    && let Some(target) = self._module_uri(link, &owner)?
                {
                    links.push(_object(vec![("range", range.to_value()), ("target", Value::Str(target))]));
                }
            }
            return Ok(Some(Value::Array(links)));
        }
        let position = request.at.expect("a positioned request has a position").start;
        let Some(table) = snapshot.tables.get(&path) else { return none() };
        if method == "textDocument/references" {
            let fields = _fields_at(facts, table, &position)?;
            return self._references(&fields, request.declaration, &owner, snapshot).map(Some);
        }
        let mut found = self._use_at(&owner, facts, table, &position)?;
        if found.is_none() {
            return earlier(&position);
        }
        let mut target_uri = None;
        if let Some(target) = found.as_ref().and_then(|found| found.target.as_ref()) {
            target_uri = self._target_uri(target.location.path.as_ref().map(path_of), &owner, snapshot)?;
            if target_uri.is_none() {
                found = None;
            }
        }
        if method == "textDocument/hover" {
            found = self._with_columns(found, &owner)?;
        }
        let value = found.map_or(EditorValue::None, EditorValue::Use);
        self._editor_result(method, &value, Some(&snapshot.tables), target_uri.as_ref()).map(Some)
    }

    /// The use at `position` of a document of `owner`, with the paths of the root.
    fn _use_at(
        &self,
        owner: &_Key,
        facts: &EditorFacts,
        lines: &_Lines,
        position: &Position,
    ) -> Result<Option<Arc<EditorUse>>, PyError> {
        let found = _editor_use_at(facts, lines, position)?;
        Ok(found.map(|found| match owner {
            _Key::Root(index) => _root_editor_use(&found, &self.roots[*index]),
            _ => found,
        }))
    }

    fn _workspace_symbol(&mut self, request_id: Value, params: &Value) -> Done {
        let Some(Value::Str(query)) = _get(params, "query") else {
            return self._error(Some(request_id), -32602, "Invalid params");
        };
        self._answer_symbols(request_id, query.clone())
    }

    /// py: `_answer_symbols`: answer from every current snapshot once no analysis is pending,
    /// or hold the request: each retained declaration whose name holds the characters of
    /// `query` in order, an ASCII letter in either case. Roots come in `projectRoots` order with
    /// their modules in selection order, then the documents checked as their own files in URI
    /// code-point order, each in source order. A module shown under no URI of its own, as in a
    /// root, URI or name conflict, lists nothing.
    fn _answer_symbols(&mut self, request_id: Value, query: PyStr) -> Done {
        #[cfg(test)]
        let _step = seam::Step::enter("_answer_symbols", "");
        if !self.dirty.is_empty() {
            let method = "workspace/symbol".to_owned();
            self.held.push(Held {
                id: request_id,
                method,
                uri: query,
                at: None,
                declaration: false,
                new_name: None,
                epoch: 0,
            });
            return Ok(());
        }
        let wanted = _ascii_lower(&query);
        let mut symbols = Vec::new();
        for (unit, snapshot) in &self.snapshots {
            if snapshot.epoch != self.epoch(unit) {
                continue;
            }
            for (path, facts) in &snapshot.facts {
                let uri = match unit {
                    _Key::File(uri) => uri.clone(),
                    _ => self._uri(path.as_ref().expect("a root module has a path"))?,
                };
                if self._owner(&uri, path.as_ref())?.as_ref() != Some(unit) {
                    continue;
                }
                for item in &facts.declarations {
                    if _matches(&wanted, &PyStr::from(item.name.as_str()))
                        && let Some(range) = _fact_range(&item.location, &snapshot.tables)?
                    {
                        symbols.push(_object(vec![
                            ("name", text(&item.name)),
                            ("kind", int(item.kind)),
                            ("location", _object(vec![("uri", Value::Str(uri.clone())), ("range", range.to_value())])),
                        ]));
                    }
                }
            }
        }
        self._send(&reply(request_id, Value::Array(symbols)))
    }

    /// py: `_format`: answer at once with the open buffer as `pietto fmt` formats it: one edit
    /// of the whole document, none when it is formatted, or no result when it is refused. No
    /// analysis holds it, and its options are ignored.
    fn _format(&mut self, request_id: Value, params: &Value) -> Done {
        let Some(Value::Str(uri)) = _get(_field(params, &["textDocument"]), "uri") else {
            return self._error(Some(request_id), -32602, "Invalid params");
        };
        let document = self.documents.get(uri);
        let formatted = document
            .filter(|document| !document.refused && !document.replaced)
            .and_then(|document| formatted(&document.text));
        let result = match (document, formatted) {
            (Some(document), Some(formatted)) => {
                let mut edits = Vec::new();
                if formatted != document.text {
                    let start = Position { line: 0, character: 0 };
                    let end = _end(&PyStr::from(document.text.as_str()))?;
                    edits
                        .push(_object(vec![("range", Range { start, end }.to_value()), ("newText", text(&formatted))]));
                }
                Value::Array(edits)
            }
            _ => Value::Null,
        };
        self._send(&reply(request_id, result))
    }

    /// py: `_answer_held`: answer each held request that no longer waits, in arrival order.
    fn _answer_held(&mut self) -> Done {
        for request in std::mem::take(&mut self.held) {
            let id = request.id.clone();
            match guarded(|| self._answer(request)) {
                Err(fault) if fault.caught() => self._internal_error(Some(id))?,
                other => other?,
            }
        }
        Ok(())
    }

    /// Each place of `owner`'s snapshot that reads one of `fields`, once: modules in snapshot
    /// order, each in source order. With `declaration`, the shape fields that declare one come
    /// before their module's reads. A module shown under no URI of its own lists none. The read of
    /// a member of a model stands in the module of the model, whichever module reads the member.
    fn _references(
        &self,
        fields: &HashSet<&Leaf>,
        declaration: bool,
        owner: &_Key,
        snapshot: &_EditorSnapshot,
    ) -> Result<Value, PyError> {
        let mut readers: HashMap<_, BTreeSet<&Arc<SourceLocation>>> = HashMap::new();
        for (path, facts) in &snapshot.facts {
            for item in facts.readers.iter().filter(|item| fields.contains(&*item.field)) {
                let module = match (owner, &item.location.path) {
                    (_Key::Root(index), Some(module)) => Some(_join(&self.roots[*index], module)),
                    _ => path.clone(),
                };
                readers.entry(module).or_default().insert(&item.location);
            }
        }
        let mut found = Vec::new();
        for (path, facts) in &snapshot.facts {
            let declared = facts
                .fields
                .iter()
                .filter(|item| declaration && item.declaration)
                .filter(|item| item.fields.iter().any(|field| fields.contains(&**field)))
                .map(|item| &item.location);
            let readers = readers.remove(path).unwrap_or_default();
            let locations: IndexSet<&Arc<SourceLocation>> = declared.chain(readers).collect();
            if locations.is_empty() {
                continue;
            }
            let Some(uri) = self._target_uri(path.clone(), owner, snapshot)? else { continue };
            let Some(table) = snapshot.tables.get(path) else { continue };
            for location in locations {
                let range = table.range(location)?.to_value();
                found.push(_object(vec![("uri", Value::Str(uri.clone())), ("range", range)]));
            }
        }
        Ok(Value::Array(found))
    }

    /// py: `_target_uri`: the URI of the target document `path` that `owner`'s snapshot holds, or
    /// `None`. A file unit is one open document under one URI, and so is its target.
    fn _target_uri(
        &self,
        path: Option<PurePath>,
        owner: &_Key,
        snapshot: &_EditorSnapshot,
    ) -> Result<Option<PyStr>, PyError> {
        if !snapshot.facts.contains_key(&path) {
            return Ok(None);
        }
        if let _Key::File(uri) = owner {
            return Ok(Some(uri.clone()));
        }
        let path = path.expect("a root module has a path");
        let uri = self._uri(&path)?;
        Ok((self._owner(&uri, Some(&path))?.as_ref() == Some(owner)).then_some(uri))
    }

    /// py: `_module_uri`: the URI of the module that a link of `owner`, a root, resolves to, or
    /// `None` where that root does not own the module's URI, as in a root or URI conflict.
    fn _module_uri(&self, link: &EditorLink, owner: &_Key) -> Result<Option<PyStr>, PyError> {
        let path = path_of(&link.target);
        let uri = self._uri(&path)?;
        Ok((self._owner(&uri, Some(&path))?.as_ref() == Some(owner)).then_some(uri))
    }

    /// py: `_send_editor_result`'s result: `uri` is the document's for symbols, and the
    /// target's for a definition.
    fn _editor_result(
        &self,
        method: &str,
        value: &EditorValue,
        tables: Option<&Tables>,
        uri: Option<&PyStr>,
    ) -> Result<Value, PyError> {
        let empty = Tables::new();
        let tables = tables.unwrap_or(&empty);
        Ok(match (method, value) {
            ("textDocument/documentSymbol", EditorValue::Facts(facts)) => {
                _document_symbols(facts, self.hierarchical_symbols, tables, uri)?
            }
            ("textDocument/documentSymbol", _) => {
                _document_symbols(&EditorFacts::default(), self.hierarchical_symbols, tables, uri)?
            }
            ("textDocument/hover", EditorValue::Use(found)) => _hover(found, self.hover_plaintext, tables)?,
            ("textDocument/definition", EditorValue::Use(found)) => _definition(found, tables, uri)?,
            (
                "textDocument/hover"
                | "textDocument/definition"
                | "textDocument/prepareRename"
                | "textDocument/rename"
                | "textDocument/semanticTokens/full",
                _,
            ) => Value::Null,
            // A document link, references, code action or workspace symbol request without a snapshot.
            _ => Value::Array(Vec::new()),
        })
    }

    // Output.

    fn _publish(
        &mut self,
        uri: &PyStr,
        owner: _Key,
        path: Option<PurePath>,
        diagnostics: Vec<Value>,
        version: Option<PyInt>,
    ) -> Done {
        if !diagnostics.is_empty()
            && let Some(path) = &path
        {
            // A client may take another URI of this path for the same file, so a set that no
            // unit owns there (never an open one) is cleared first, never after.
            let others = self
                .published
                .iter()
                .filter(|(other, (_, other_path))| *other != uri && other_path.as_ref() == Some(path));
            let others: Vec<_> = others.map(|(other, (key, _))| (other.clone(), key.clone())).collect();
            for (other, key) in others {
                if self._owner(&other, Some(path))?.is_none() {
                    self._publish(&other, key, Some(path.clone()), Vec::new(), None)?;
                }
            }
        }
        let published = !diagnostics.is_empty();
        let mut params = vec![("uri", Value::Str(uri.clone())), ("diagnostics", Value::Array(diagnostics))];
        if let Some(version) = version {
            params.push(("version", Value::Int(version)));
        }
        self._send(&_object(vec![
            ("jsonrpc", text("2.0")),
            ("method", text("textDocument/publishDiagnostics")),
            ("params", _object(params)),
        ]))?;
        if published {
            self.published.insert(uri.clone(), (owner, path));
        } else {
            self.published.shift_remove(uri);
        }
        Ok(())
    }

    /// The state a formatting must keep, for the seam: the counts the Python test's `seen` takes
    /// (snapshots, published, selected and extra paths, shown messages), then its `kept` state.
    #[cfg(test)]
    fn seam_state(&self) -> String {
        let seen = (
            self.snapshots.len(),
            self.published.len(),
            self.selections.iter().map(HashSet::len).sum::<usize>(),
            self.extras.iter().map(HashSet::len).sum::<usize>(),
            self.shown.len(),
        );
        let kept = (
            &self.documents,
            &self.epochs,
            &self.dirty,
            &self.held,
            &self.snapshots,
            &self.selections,
            &self.extras,
            &self.published,
            &self.shown,
        );
        format!("{seen:?}\n{kept:?}")
    }

    fn _error(&mut self, request_id: Option<Value>, code: i64, message: &str) -> Done {
        self._error_message(request_id, code, PyStr::from(message))
    }

    fn _error_message(&mut self, request_id: Option<Value>, code: i64, message: PyStr) -> Done {
        let error = _object(vec![("code", int(code)), ("message", Value::Str(message))]);
        self._send(&_object(vec![
            ("jsonrpc", text("2.0")),
            ("id", request_id.unwrap_or(Value::Null)),
            ("error", error),
        ]))
    }

    fn _send(&mut self, message: &Value) -> Done {
        let bytes = _message_bytes(message)?;
        #[cfg(test)]
        seam::step("_send", true, &String::from_utf8_lossy(&bytes));
        match self.stdout.write_all(&bytes).and_then(|()| self.stdout.flush()) {
            Ok(()) => Ok(()),
            Err(error) if error.get_ref().is_some_and(|error| error.is::<_Raised>()) => Err(Fault::Raised(error)),
            Err(_) => Err(Fault::Closed),
        }
    }
}

/// `format_source(text).source`, or `None` where `pietto fmt` refuses the buffer
/// (`FormatRefusedError`).
fn formatted(text: &str) -> Option<String> {
    #[cfg(test)]
    seam::step("format_source", true, text);
    #[cfg(test)]
    let result = seam::format(text).unwrap_or_else(|| format_source(text, None));
    #[cfg(not(test))]
    let result = format_source(text, None);
    result.ok().and_then(|result| result.source)
}

/// py: `_check_text_with_editor_facts`: check one buffer once and retain facts only on
/// semantic success.
#[must_use]
pub fn _check_text_with_editor_facts(text: &str, path: Option<&PyStr>) -> (Vec<Arc<Diagnostic>>, Arc<EditorFacts>) {
    #[cfg(test)]
    let _step = seam::Step::enter("_check_text_with_editor_facts", text);
    let has_error =
        |diagnostics: &[Arc<Diagnostic>]| diagnostics.iter().any(|diagnostic| diagnostic.severity == Severity::Error);
    #[cfg(test)]
    seam::step("parse_source", true, "");
    let parsed = parse_source(text, None);
    let Some(script) = parsed.ast.filter(|_| !has_error(&parsed.diagnostics)) else {
        return (parsed.diagnostics, Arc::default());
    };
    let mut nodes = parsed.nodes;
    #[cfg(test)]
    seam::step("analyze", true, "");
    let mut diagnostics = parsed.diagnostics;
    let file = match lower_file_relations(&mut nodes, script) {
        Ok(file) => file,
        Err(errors) => {
            diagnostics.extend(errors);
            return (diagnostics, Arc::default());
        }
    };
    let (semantic, types) =
        keeping_types(|| with_caller_frames(ANALYZE_FRAMES, || analyze(&mut nodes, file.script, None)));
    diagnostics.extend(semantic.diagnostics.iter().cloned());
    file.semantic_diagnostics(&mut diagnostics);
    if has_error(&diagnostics) {
        return (diagnostics, Arc::default());
    }
    let facts = single_file_editor_facts(&nodes, (script, &parsed.changes, text), (&*semantic, &types), path);
    (diagnostics, facts)
}

/// py: `_editor_use_at`
fn _editor_use_at(facts: &EditorFacts, lines: &_Lines, position: &Position) -> Result<Option<Arc<EditorUse>>, PyError> {
    #[cfg(test)]
    seam::step("_editor_use_at", true, "");
    let mut matches = Vec::new();
    // Each use is a word of one line, and they stand in source order.
    let line = position.line.saturating_add(1);
    let first = facts.uses.partition_point(|found| found.location.line < line);
    let here = facts.uses.iter().skip(first).take_while(|found| found.location.line == line);
    for found in here {
        if _contains(&lines.range(&found.location)?, position) {
            matches.push(found.clone());
        }
    }
    Ok(if matches.len() == 1 { matches.pop() } else { None })
}

/// The source fields that the innermost place at `position` names, none where none does.
fn _fields_at<'f>(facts: &'f EditorFacts, lines: &_Lines, position: &Position) -> Result<HashSet<&'f Leaf>, PyError> {
    let mut holding = Vec::new();
    for item in &facts.fields {
        if _contains(&lines.range(&item.location)?, position) {
            holding.push(item);
        }
    }
    let innermost = holding
        .iter()
        .map(|item| &item.location)
        .max_by_key(|at| (at.line, at.column, Reverse((at.end_line, at.end_column))));
    let innermost = holding.iter().filter(|item| Some(&item.location) == innermost);
    Ok(innermost.flat_map(|item| item.fields.iter().map(|field| &**field)).collect())
}

/// py: `_hover`
fn _hover(found: &EditorUse, plaintext: bool, tables: &Tables) -> Result<Value, PyError> {
    let Some(range) = _fact_range(&found.location, tables)? else { return Ok(Value::Null) };
    Ok(_hover_at(&found.text(), plaintext, &range))
}

fn _hover_at(detail: &str, plaintext: bool, range: &Range) -> Value {
    let contents = if plaintext {
        _object(vec![("kind", text("plaintext")), ("value", text(detail))])
    } else {
        _object(vec![("language", text("pietto")), ("value", text(detail))])
    };
    _object(vec![("contents", contents), ("range", range.to_value())])
}

/// py: `_definition`
fn _definition(found: &EditorUse, tables: &Tables, target_uri: Option<&PyStr>) -> Result<Value, PyError> {
    let Some(target) = &found.target else { return Ok(Value::Null) };
    let Some(range) = _fact_range(&target.location, tables)? else { return Ok(Value::Null) };
    let Some(target_uri) = target_uri else { return Ok(Value::Null) };
    Ok(_location_at(target_uri, &range))
}

fn _location_at(uri: &PyStr, range: &Range) -> Value {
    _object(vec![("uri", Value::Str(uri.clone())), ("range", range.to_value())])
}

/// py: `_document_symbols`
fn _document_symbols(
    facts: &EditorFacts,
    hierarchical: bool,
    tables: &Tables,
    uri: Option<&PyStr>,
) -> Result<Value, PyError> {
    let mut symbols = Vec::new();
    for item in &facts.declarations {
        if hierarchical {
            if let Some(range) = _fact_range(&item.location, tables)? {
                symbols.push(_object(vec![
                    ("name", text(&item.name)),
                    ("detail", text(&item.detail)),
                    ("kind", int(item.kind)),
                    ("range", range.to_value()),
                    ("selectionRange", range.to_value()),
                ]));
            }
        } else if let Some(uri) = uri
            && let Some(range) = _fact_range(&item.location, tables)?
        {
            symbols.push(_object(vec![
                ("name", text(&item.name)),
                ("kind", int(item.kind)),
                ("location", _object(vec![("uri", Value::Str(uri.clone())), ("range", range.to_value())])),
            ]));
        }
    }
    Ok(Value::Array(symbols))
}

/// py: `_fact_range`
fn _fact_range(location: &SourceLocation, tables: &Tables) -> Result<Option<Range>, PyError> {
    tables.get(&location.path.as_ref().map(path_of)).map(|table| table.range(location)).transpose()
}

/// py: `_root_editor_facts`: attach one selected root while retaining each exact relative
/// occurrence. The places of source fields are their own document's, so they keep no root, and a use
/// gets it when a request asks for it ([`_root_editor_use`]). A link
/// to a path that two selected names share leads to no one module, so it is left out.
fn _root_editor_facts(facts: &EditorFacts, root: &PurePath, path_counts: &HashMap<PurePath, usize>) -> EditorFacts {
    #[cfg(test)]
    seam::step("_root_editor_facts", true, "");
    EditorFacts {
        declarations: facts.declarations.iter().map(|item| Arc::new(_root_editor_declaration(item, root))).collect(),
        uses: facts.uses.clone(),
        fields: facts.fields.clone(),
        readers: facts.readers.clone(),
        scope: Arc::clone(&facts.scope),
        links: facts
            .links
            .iter()
            .filter_map(|item| {
                let target = _join(root, &item.target);
                (path_counts.get(&target) == Some(&1)).then(|| {
                    Arc::new(EditorLink {
                        location: Arc::new(_root_location(&item.location, root)),
                        target: target.to_pystr(),
                        written: item.written.clone(),
                    })
                })
            })
            .collect(),
    }
}

fn _root_editor_use(item: &EditorUse, root: &PurePath) -> Arc<EditorUse> {
    Arc::new(EditorUse {
        location: Arc::new(_root_location(&item.location, root)),
        detail: Arc::clone(&item.detail),
        lines: item.lines.clone(),
        hint: item.hint.clone(),
        target: item.target.as_ref().map(|target| Arc::new(_root_editor_declaration(target, root))),
    })
}

fn _root_editor_declaration(item: &EditorDeclaration, root: &PurePath) -> EditorDeclaration {
    EditorDeclaration {
        location: Arc::new(_root_location(&item.location, root)),
        name: item.name.clone(),
        kind: item.kind,
        detail: item.detail.clone(),
        connector: item.connector.clone(),
        role: item.role,
    }
}

fn _root_location(location: &SourceLocation, root: &PurePath) -> SourceLocation {
    SourceLocation { path: location.path.as_ref().map(|path| _join(root, path).to_pystr()), ..location.clone() }
}

/// py: `_entries`: each path that `check --project` selects at `root`, mapped to its selected
/// entry, or to `None` where two entries name one path (spellings that differ only in letter
/// case, where paths ignore case).
fn _entries(root: &PurePath) -> IndexMap<PurePath, Option<PyStr>> {
    // `except (OSError, ValueError)`: a root the codec cannot encode selects nothing.
    let Ok(os_root) = os_path(root) else { return IndexMap::new() };
    let paths = {
        #[cfg(test)]
        let _step = seam::Step::enter("selected_project_paths", "");
        // As deep as the check of the root, which must select the same paths.
        selected_project_paths(&PackageStrOrPath::Path(os_root), _PASS_FRAMES)
    };
    let mut entries = IndexMap::new();
    for path in paths {
        let joined = _join(root, &path);
        let entry = if entries.contains_key(&joined) { None } else { Some(path) };
        entries.insert(joined, entry);
    }
    entries
}

/// `os.path.realpath(path, strict=False)` as CPython 3.13.13's `ntpath` resolves it
/// (`Path.resolve()`): the final path name of the longest prefix that resolves
/// (`std::fs::canonicalize`, `GetFinalPathNameByHandleW`) joined with the rest, its `\\?\` prefix
/// dropped when the input had none and the shorter name resolves to the same final path. The
/// CLI's same-file check uses it too.
///
/// shortcut: `_readlink_deep` (a link the OS cannot follow, read by hand) and the error codes
/// that end `_getfinalpathname_nonstrict` early (it walks up on any); upgrade with the Windows
/// parity run.
#[cfg(windows)]
#[allow(clippy::missing_errors_doc)]
pub fn realpath(filename: &PyStr) -> std::io::Result<PyStr> {
    use pyvalue::os::{fsdecode, fsencode};
    use pyvalue::path::{ntpath_isabs, ntpath_join, ntpath_normpath, ntpath_split};
    let final_name = |path: &PyStr| -> std::io::Result<PyStr> {
        if path.code_points().any(|c| c == 0) {
            return Err(std::io::Error::from(ErrorKind::InvalidInput));
        }
        let os = fsencode(path).map_err(|_| std::io::Error::from(ErrorKind::InvalidInput))?;
        Ok(fsdecode(std::fs::canonicalize(os)?.as_os_str()))
    };
    let mut path = ntpath_normpath(filename);
    if unicode::lower(&path) == "nul" {
        return Ok(PyStr::from(r"\\.\NUL"));
    }
    let had_prefix = path.as_surrogatepass_bytes().starts_with(br"\\?\");
    if !had_prefix && !ntpath_isabs(&path) {
        let cwd = std::env::current_dir()?;
        path = ntpath_join(&fsdecode(cwd.as_os_str()), &path);
    }
    if path.code_points().any(|c| c == 0) {
        return Ok(ntpath_normpath(&path)); // `ValueError`: the path as it is, made absolute
    }
    let (mut path, initial) = match final_name(&path) {
        Ok(resolved) => (resolved, None),
        Err(error) => {
            // `_getfinalpathname_nonstrict`: resolve what exists and join the rest back on.
            let initial = error.raw_os_error();
            let mut tail = PyStr::new();
            let resolved = loop {
                if path.is_empty() {
                    break tail;
                }
                if let Ok(resolved) = final_name(&path) {
                    break if tail.is_empty() { resolved } else { ntpath_join(&resolved, &tail) };
                }
                let (head, name) = ntpath_split(&path);
                if !head.is_empty() && name.is_empty() {
                    let mut whole = head;
                    whole.push_pystr(&tail);
                    break whole;
                }
                tail = if tail.is_empty() { name } else { ntpath_join(&name, &tail) };
                path = head;
            };
            (resolved, initial)
        }
    };
    let text = path.as_surrogatepass_bytes();
    if !had_prefix && text.starts_with(br"\\?\") {
        let spath = match text.strip_prefix(br"\\?\UNC\") {
            Some(rest) => [&br"\\"[..], rest].concat(),
            None => text[4..].to_vec(),
        };
        let spath = PyStr::from_surrogatepass_bytes(&spath).unwrap_or_default();
        match final_name(&spath) {
            Ok(again) if again == path => path = spath,
            Err(error) if error.raw_os_error() == initial && initial.is_some() => path = spath,
            _ => {}
        }
    }
    Ok(path)
}

/// `os.path.realpath(path, strict=False)` exactly as CPython 3.13.13's `posixpath` walks it
/// (`Path.resolve()`). The CLI's same-file check uses it too.
///
/// # Errors
/// `os.getcwd()`'s, and `InvalidInput` for Python's `ValueError`: `os.lstat` of a name with a
/// NUL or one the filesystem codec cannot encode.
#[cfg(not(windows))]
pub fn realpath(filename: &PyStr) -> std::io::Result<PyStr> {
    use pyvalue::os::{fsdecode, fsencode};
    use std::collections::HashMap;
    enum Part {
        Name(PyStr),
        Resolved(PyStr),
    }
    // Splitting and cutting at the ASCII '/' keeps generalized UTF-8 whole.
    let cut = |path: &PyStr| {
        let bytes = path.as_surrogatepass_bytes();
        let end = bytes.iter().rposition(|&byte| byte == b'/').unwrap_or(0);
        PyStr::from_surrogatepass_bytes(&bytes[..end]).expect("cut at an ASCII '/'")
    };
    let encode = |path: &PyStr| {
        fsencode(path)
            .ok()
            .filter(|_| !path.code_points().any(|c| c == 0))
            .ok_or_else(|| std::io::Error::from(ErrorKind::InvalidInput))
    };
    let names = |text: &PyStr| -> Vec<Part> {
        text.split_ascii(b'/').map(Part::Name).collect::<Vec<_>>().into_iter().rev().collect()
    };
    let mut rest = names(filename);
    let mut part_count = rest.len();
    let mut path =
        if filename.starts_with("/") { PyStr::from("/") } else { fsdecode(std::env::current_dir()?.as_os_str()) };
    let mut seen: HashMap<PyStr, Option<PyStr>> = HashMap::new();
    while part_count > 0 {
        let name = match rest.pop() {
            Some(Part::Name(name)) => name,
            Some(Part::Resolved(link)) => {
                seen.insert(link, Some(path.clone()));
                continue;
            }
            None => break,
        };
        part_count -= 1;
        if name.is_empty() || name == "." {
            continue;
        }
        if name == ".." {
            path = cut(&path);
            if path.is_empty() {
                path = PyStr::from("/");
            }
            continue;
        }
        let newpath = if path == "/" { pyvalue::pycat!("/", name) } else { pyvalue::pycat!(path, "/", name) };
        let Ok(meta) = std::fs::symlink_metadata(encode(&newpath)?) else {
            path = newpath;
            continue;
        };
        if !meta.file_type().is_symlink() {
            path = newpath;
            continue;
        }
        if let Some(resolved) = seen.get(&newpath) {
            path = resolved.clone().unwrap_or(newpath);
            continue;
        }
        let Ok(target) = std::fs::read_link(encode(&newpath)?) else {
            path = newpath;
            continue;
        };
        let target = fsdecode(target.as_os_str());
        if target.starts_with("/") {
            path = PyStr::from("/");
        }
        seen.insert(newpath.clone(), None);
        rest.push(Part::Resolved(newpath));
        let parts = names(&target);
        part_count += parts.len();
        rest.extend(parts);
    }
    Ok(path)
}

/// Test-only step seam (L5-FORGE-INDEX Q2 (b), as pietto-cli-core's `cli::seam`): the Python
/// tests monkeypatch `_lsp`'s functions and `_Server`'s methods to watch, stall or fail a step;
/// here each such step calls [`seam::step`], whose hook a test sets. A hook that panics fails the
/// step as a patched function that raises. Only `cargo test` compiles it; release builds are
/// unchanged.
#[cfg(test)]
pub(crate) mod seam {
    use std::cell::RefCell;

    use indexmap::IndexMap;
    use pietto_syntax::source_format::{FormatRefusedError, FormatResult};
    use pyvalue::PyStr;
    use pyvalue::json::{DumpsOptions, Key, Value, dumps};

    /// `(step, entering, detail)`.
    pub(crate) type Hook = Box<dyn FnMut(&'static str, bool, &str)>;
    /// A stand-in for `format_source`.
    pub(crate) type Format = Box<dyn Fn(&str) -> Result<FormatResult, FormatRefusedError>>;

    thread_local! {
        static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
        static FORMAT: RefCell<Option<Format>> = const { RefCell::new(None) };
    }

    /// Set the hook, or clear it with `None`.
    pub(crate) fn hook(hook: Option<Hook>) {
        HOOK.with(|slot| *slot.borrow_mut() = hook);
    }

    /// Set the `format_source` stand-in, or clear it with `None`.
    pub(crate) fn stub_format(stub: Option<Format>) {
        FORMAT.with(|slot| *slot.borrow_mut() = stub);
    }

    pub(crate) fn step(name: &'static str, entering: bool, detail: &str) {
        HOOK.with(|slot| {
            if let Some(hook) = slot.borrow_mut().as_mut() {
                hook(name, entering, detail);
            }
        });
    }

    pub(crate) fn format(text: &str) -> Option<Result<FormatResult, FormatRefusedError>> {
        FORMAT.with(|slot| slot.borrow().as_ref().map(|stub| stub(text)))
    }

    /// The overlays a root check gets, as a JSON object.
    pub(crate) fn overlays(overlays: &IndexMap<PyStr, String>) -> String {
        let pairs =
            overlays.iter().map(|(name, text)| (Key::Str(name.clone()), Value::Str(PyStr::from(text.as_str()))));
        let text = dumps(&Value::Object(pairs.collect()), &DumpsOptions::default()).expect("JSON");
        text.as_str().expect("UTF-8").to_owned()
    }

    /// A step entered now and left when dropped (not while a panic unwinds).
    pub(crate) struct Step(&'static str);

    impl Step {
        pub(crate) fn enter(name: &'static str, detail: &str) -> Self {
            step(name, true, detail);
            Self(name)
        }
    }

    impl Drop for Step {
        fn drop(&mut self) {
            if !std::thread::panicking() {
                step(self.0, false, "");
            }
        }
    }
}

mod changes;
mod contract;
mod earlier;
mod features;
mod fixes;
mod rename;

#[cfg(test)]
mod forge_l5fp_front1;

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, line: i64, column: i64, open_buffer: bool) -> (i64, i64) {
        let p = _Lines::new(Some(&PyStr::from(text)), open_buffer).position(line, column).unwrap();
        (p.line, p.character)
    }

    #[test]
    fn positions_count_utf16_units_against_the_shown_text() {
        assert_eq!(at("ab\u{1f600}c", 1, 4, true), (0, 4));
        assert_eq!(at("\u{feff}ab", 1, 2, true), (0, 2));
        assert_eq!(at("\u{feff}ab", 1, 2, false), (0, 1));
        assert_eq!(at("\u{feff}a\nb", 2, 2, true), (1, 1));
        assert_eq!(at("a\r\nb\rc\nd", 4, 1, true), (3, 0));
        assert_eq!(at("ab", 1, 99, true), (0, 2));
        assert_eq!(at("ab\ncd", 9, 1, true), (1, 2));
        // The text before a place decides, not the rest of its line.
        assert_eq!([3, 4, 5, 9].map(|column| at("ab\u{1f600}c", 1, column, true).1), [2, 4, 5, 5]);
        assert_eq!(at("\u{e9}\u{4e2d}b", 1, 3, true), (0, 2));
        let full = SourceLocation { path: None, line: 1, column: 1, end_line: Some(1), end_column: Some(3) };
        let range = _Lines::new(Some(&PyStr::from("ab")), true).range(&full).unwrap();
        assert_eq!(
            ((range.start.line, range.start.character), (range.end.line, range.end.character)),
            ((0, 0), (0, 2))
        );
    }

    #[test]
    fn file_uris_map_to_posix_paths() {
        let path = |uri: &str| uri_to_posix_path(&PyStr::from(uri)).map(|p| p.to_pystr());
        assert_eq!(path("file:///srv/ada/a%23b.pietto"), Some(PyStr::from("/srv/ada/a#b.pietto")));
        assert_eq!(path("file://localhost/srv/ada/a.pietto"), Some(PyStr::from("/srv/ada/a.pietto")));
        assert_eq!(path("file://server/home/a.pietto"), None);
        assert_eq!(path("file://[::1/x.pietto"), None);
        assert_eq!(path("untitled:Untitled-1"), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn realpath_without_links() {
        let real = |text: &str| realpath(&PyStr::from(text));
        assert_eq!(real("/a/./b/../c//d").unwrap(), "/a/c/d");
        assert_eq!(real("/..").unwrap(), "/");
        assert_eq!(real("/a\0b").unwrap_err().kind(), ErrorKind::InvalidInput);
        let unencodable = PyStr::from_code_points("/a".chars().map(u32::from).chain([0xD800])).unwrap();
        assert_eq!(realpath(&unencodable).unwrap_err().kind(), ErrorKind::InvalidInput);
        let escaped = PyStr::from_code_points("/a".chars().map(u32::from).chain([0xDCFF])).unwrap();
        assert_eq!(realpath(&escaped).unwrap(), escaped);
    }

    #[cfg(not(windows))]
    #[test]
    fn paths_join_and_normalize_as_pathlib() {
        let p = |text: &str| path_of(&PyStr::from(text));
        assert_eq!(normpath(&PyStr::from("/w/b/../a/./")), PyStr::from("/w/a"));
        assert_eq!(normpath(&PyStr::from("//w/..")), PyStr::from("//"));
        assert_eq!(normpath(&PyStr::from("///w")), PyStr::from("/w"));
        assert!(is_relative_to(&p("/w/a/b"), &p("/w/a")) && is_relative_to(&p("/w"), &p("/")));
        assert!(!is_relative_to(&p("/w/ab"), &p("/w/a")) && !is_relative_to(&p("/w"), &p("//w")));
        assert_eq!(relative_to(&p("/w/a/b"), &p("/w")), p("a/b"));
        assert_eq!(join_path(&p("/"), &relative_to(&p("/w"), &p("/w"))), p("/"));
        assert_eq!(_join(&p("/"), &PyStr::from("a/b.pietto")), p("/a/b.pietto"));
        assert_eq!(_join(&p("/r"), &PyStr::new()), p("/r"));
        assert_eq!(as_uri(&p("/w/q\u{e9} x#.pietto")).unwrap(), PyStr::from("file:///w/q%C3%A9%20x%23.pietto"));
        let dcff = PyStr::from_code_points([0xDCFF].into_iter().chain(".pietto".chars().map(u32::from))).unwrap();
        assert_eq!(as_uri(&_join(&p("/r"), &dcff)).unwrap(), PyStr::from("file:///r/%FF.pietto"));
        assert_eq!(as_uri(&p("/r\u{10dc80}")).unwrap(), PyStr::from("file:///r%F4%8D%B2%80"));
        let int = |text: &str| PyInt::parse(&PyStr::from(text)).unwrap();
        assert!(int_le(&int("-12"), &int("-3")) && int_le(&int("9"), &int("10")) && !int_le(&int("10"), &int("9")));
    }

    #[test]
    fn raised_output_is_an_error_inside_pietto() {
        struct Raising(bool);
        impl Write for Raising {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other(_Raised { error: "no".into(), exception: self.0 }))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        // An Exception: reported, and raised again by the error answer; a BaseException passes.
        for (exception, stderr) in [(true, &b"pietto lsp: internal error; continuing\n"[..]), (false, b"")] {
            let (sender, receiver) = mpsc::channel();
            sender.send(_decode_body(br#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}"#)).unwrap();
            let mut server = _Server::new(Queue(receiver), Raising(exception), Vec::new(), "0");
            assert_eq!(server.run(), 1);
            assert_eq!(server.stderr, stderr);
            assert!(server.raised.is_some());
        }
    }

    #[test]
    fn frames_end_with_a_sentinel() {
        let mut items = Vec::new();
        _read_frames(&b"Content-Length: 2\r\n\r\n{}Content-Length: x\r\n\r\n"[..], |item| items.push(item));
        assert_eq!(items, [Inbound::Message(Value::Object(Vec::new())), Inbound::FramingError]);
        let mut out = Vec::new();
        _send(&mut out, &_object(vec![("id", Value::Null)])).unwrap();
        assert_eq!(out, b"Content-Length: 11\r\n\r\n{\"id\":null}");
    }

    /// The definition of a member is one text for all its readers, and so are the plan of a measure and
    /// the fields that an output reads: a file can read a long one often.
    #[test]
    fn the_readers_of_a_member_share_its_text() {
        let text = "shape Order:
    id: Int
    code: Text
    order_key = unique(id)
source orders: Order = postgres.table(\"shop.orders\")
model orders:
    same = orders on same.id == orders.id
    marked = code == \"a long text\"
    marks = sum(1 if code == \"a long text\" else 0)
query q:
    from orders
    where marked and same.marked and orders.marked
    group by id
    select:
        id
        n = marks
        m = marks + orders.marks
    having n > 0
    order by n
";
        let (diagnostics, facts) = _check_text_with_editor_facts(text, None);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let shown = |kind: &str| facts.uses.iter().filter(|found| found.detail.starts_with(kind)).collect::<Vec<_>>();
        // The name in the model, two reads of one type and the one over the path.
        let [_, first, over, last] = shown("dimension marked: ")[..] else { panic!("{:?}", shown("dimension")) };
        assert!(Arc::ptr_eq(&first.detail, &last.detail) && over.detail.contains("marked: Bool | None = "));
        let [_, reads @ ..] = &shown("measure marks: ")[..] else { panic!("no measure") };
        assert_eq!(reads.len(), 3);
        for read in reads {
            assert!(Arc::ptr_eq(&read.detail, &reads[0].detail));
            assert!(read.lines.len() == 1 && Arc::ptr_eq(&read.lines[0], &reads[0].lines[0]), "{:?}", read.lines);
        }
        let outputs = shown("output n: ");
        assert!(outputs.len() == 3 && outputs.iter().all(|read| Arc::ptr_eq(&read.lines[0], &outputs[0].lines[0])));
        assert!(outputs[0].text().ends_with("\nreads: orders.code"), "{}", outputs[0].text());
    }

    /// Each name of a relationship, of a def and of the query that calls them has its use where it is
    /// written; the copies that expanding the relationship or inlining the def adds have none.
    #[test]
    fn single_file_copies_that_inlining_adds_have_no_use() {
        let text = "shape Order:
    id: Int
    customer_id: Int
shape Customer:
    id: Int
    code: Text
source orders: Order = postgres.table(\"shop.orders\")
source customers: Customer = postgres.table(\"shop.customers\")
relationship order_customer(order: Order, customer: Customer):
    Text(order.customer_id) == customer.code
def label(n: Int) -> Text: return Text(n)

query labels:
    from orders
    let buyer = customers
    inner join buyer on order_customer(orders, buyer)
    select:
        order_id = orders.id
        tag = label(orders.customer_id)
";
        let (diagnostics, facts) = _check_text_with_editor_facts(text, None);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let uses: Vec<_> = facts
            .uses
            .iter()
            .filter(|found| found.location.line >= 9)
            .map(|found| (found.location.line, found.location.column, found.detail.lines().next().unwrap_or_default()))
            .collect();
        assert_eq!(
            uses,
            [
                (9, 14, "relationship order_customer(order: Order, customer: Customer)"),
                (9, 29, "row order of shape Order"),
                (9, 36, "shape Order"),
                (9, 43, "row customer of shape Customer"),
                (9, 53, "shape Customer"),
                (10, 5, "Text(x: Int) -> Text"),
                (10, 10, "row order of shape Order"),
                (10, 16, "field customer_id: Int"),
                (10, 32, "row customer of shape Customer"),
                (10, 41, "field code: Text"),
                (11, 5, "def label(n: Int) -> Text"),
                (11, 11, "parameter n: Int"),
                (11, 14, "builtin Int"),
                (11, 22, "builtin Text"),
                (11, 35, "Text(x: Int) -> Text"),
                (11, 40, "parameter n: Int"),
                (13, 7, "query labels"),
                (14, 10, "source orders"),
                (15, 9, "row buyer of source customers"),
                (15, 17, "source customers"),
                (16, 16, "row buyer of source customers"),
                (16, 25, "relationship order_customer(order: Order, customer: Customer)"),
                (16, 40, "source orders"),
                (16, 48, "row buyer of source customers"),
                (18, 9, "output order_id: Int"),
                (18, 20, "source orders"),
                (18, 27, "field id: Int"),
                (19, 9, "output tag: Text"),
                (19, 15, "def label(n: Int) -> Text"),
                (19, 21, "source orders"),
                (19, 28, "field customer_id: Int")
            ]
        );
    }
}
