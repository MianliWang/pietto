//! `mysql.connector.connection.MySQLConnection` (26.10.0, the pure Python
//! connection), its network layer (`MySQLTCPSocket` over
//! `NetworkBrokerPlain`), the `caching_sha2_password` authenticator and
//! `MySQLCursor`, as Pietto's `mysql_rows` route drives them
//! (`project_execution_mysql_native.connect`, `read_control`,
//! `NativeStatement`): the same packets on the wire in the same order, the
//! same Python values, the same exception classes.
//!
//! The connection is the one `connect()` configures: `charset="utf8mb4"`,
//! `collation="utf8mb4_0900_bin"`, `autocommit=True`, the default client flags
//! less `CONNECT_ARGS`, TLS required (see [`super::tls`]),
//! `auth_plugin="caching_sha2_password"`, `get_warnings=False`,
//! `raise_on_warnings=False`, `consume_results=False`,
//! `allow_local_infile=False`, and Pietto's `_switch_auth_strategy` guard (a
//! switch to anything but `caching_sha2_password` with the first password is
//! `ExecutionError("MYSQL_AUTHENTICATION_PROFILE")`).
//!
//! One thing differs: a read or write that times out closes the socket, as the
//! error's text says. Python's decorator for it (`handle_read_write_timeout`)
//! tests for `TimeoutError`, which the driver's errors are not, so there the
//! next command waits for the busy session, or reads its late reply.

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pyvalue::PyStr;
use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};

use super::conversion::{Field, row_to_python};
use super::errors::MyError;
use super::protocol::{parse_binary_values, read_lc_string};
use super::tls;
use crate::handshake::{Until, handshake, read_tls};
use crate::value::Value;

// ClientFlag.
const CONNECT_WITH_DB: u32 = 1 << 3;
const SSL: u32 = 1 << 11;
const SECURE_CONNECTION: u32 = 1 << 15;
const PLUGIN_AUTH: u32 = 1 << 19;
const CLIENT_QUERY_ATTRIBUTES: u32 = 1 << 27;
const MULTI_FACTOR_AUTHENTICATION: u32 = 1 << 28;
/// `ClientFlag.get_default()` less `CONNECT_ARGS` (`client_flags=[-CONNECT_ARGS]`).
const DEFAULT_FLAGS: u32 = 0x0023_A20D;
const MAX_ALLOWED_PACKET: u32 = 1 << 30;
const MAX_PAYLOAD_LENGTH: usize = 16_777_215;
// ServerCmd.
const QUIT: u8 = 1;
const QUERY: u8 = 3;
const PING: u8 = 14;
const STMT_PREPARE: u8 = 22;
const STMT_EXECUTE: u8 = 23;
const STMT_CLOSE: u8 = 25;
// ServerFlag.
const STATUS_IN_TRANS: u16 = 1;
const MORE_RESULTS_EXISTS: u16 = 8;
const NO_BACKSLASH_ESCAPES: &str = "NO_BACKSLASH_ESCAPES";

/// What a connect needs from Pietto's `MySQLAccess` and the owner's timeouts.
#[derive(Clone, Debug)]
pub struct ConnectParams<'a> {
    /// `host`.
    pub host: &'a str,
    /// `port`.
    pub port: u16,
    /// `database` (empty: none).
    pub database: &'a str,
    /// `user`.
    pub user: &'a str,
    /// `password`.
    pub password: &'a str,
    /// `connection_timeout` in seconds.
    pub connection_timeout: u64,
    /// `read_timeout` in seconds.
    pub read_timeout: u64,
    /// `write_timeout` in seconds.
    pub write_timeout: u64,
    /// `ssl_ca`.
    pub ssl_ca: &'a str,
    /// `ssl_verify_identity`.
    pub verify_identity: bool,
}

/// An OK packet (`parse_ok`) or an EOF packet (`parse_eof`), with the keys in
/// the order the Python dict has them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// `{"field_count", "affected_rows", "insert_id", "status_flag", "warning_count"[, "info_msg"]}`.
    Ok {
        /// `field_count`.
        field_count: u8,
        /// `affected_rows` (`None` for a NULL length-coded int).
        affected_rows: Option<u64>,
        /// `insert_id`.
        insert_id: Option<u64>,
        /// `status_flag`.
        status_flag: u16,
        /// `warning_count`.
        warning_count: u16,
        /// `info_msg`, present when the packet carries one.
        info_msg: Option<String>,
    },
    /// `{"warning_count", "status_flag"}`.
    Eof {
        /// `warning_count`.
        warning_count: u16,
        /// `status_flag`.
        status_flag: u16,
    },
}

impl Status {
    /// `packet["status_flag"]`.
    #[must_use]
    pub fn status_flag(&self) -> u16 {
        match self {
            Status::Ok { status_flag, .. } | Status::Eof { status_flag, .. } => *status_flag,
        }
    }

    /// `packet["warning_count"]`.
    #[must_use]
    pub fn warning_count(&self) -> u16 {
        match self {
            Status::Ok { warning_count, .. } | Status::Eof { warning_count, .. } => *warning_count,
        }
    }
}

/// `cmd_stmt_prepare`'s dict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    /// `statement_id`.
    pub statement_id: u32,
    /// `num_columns`.
    pub num_columns: u16,
    /// `num_params`.
    pub num_params: u16,
    /// `warning_count`.
    pub warning_count: u16,
    /// `columns`.
    pub columns: Vec<Field>,
    /// `parameters`.
    pub parameters: Vec<Field>,
}

/// `cmd_stmt_execute`'s result: an OK/EOF dict, or `(column_count, columns, eof)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BinaryResult {
    /// No result set.
    Status(Status),
    /// A result set's metadata; rows follow through [`Connection::get_rows`].
    Rows(u64, Vec<Field>, Status),
}

/// `cmd_query`'s result: an OK/EOF dict or `{"columns", "eof"}`.
enum QueryResult {
    Status(Status),
    Columns(Vec<Field>),
}

/// One row as `get_rows` returns it: text rows converted by `row_to_python`,
/// binary rows parsed by `_parse_binary_values`.
pub type Row = Vec<Value>;

enum Stream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Stream {
    fn tcp(&self) -> &TcpStream {
        match self {
            Stream::Plain(s) => s,
            Stream::Tls(s) => s.get_ref(),
        }
    }
}

/// `MySQLTCPSocket`: `stream` is `None` once closed (the Python object stays).
struct Socket {
    stream: Option<Stream>,
    /// A TLS read failed (a ragged EOF or a bad record): OpenSSL is back "in
    /// init" after its fatal error, so `SSLSocket.version()` is `None`.
    tls_failed: bool,
    pktnr: u8,
    /// When a connection that is still being made fails.
    connecting: Option<Instant>,
    address: String,
}

impl Socket {
    fn shutdown(&mut self) {
        if let Some(stream) = self.stream.take() {
            let _ = stream.tcp().shutdown(Shutdown::Both);
        }
    }
}

#[derive(Clone, Debug)]
struct Handshake {
    server_threadid: u32,
    auth_data: Vec<u8>,
    capabilities: u32,
    server_version: (u32, u32, u32),
}

fn error(class: &'static str, errno: i32, message: impl Into<String>) -> MyError {
    MyError::client(class, Some(errno), message)
}

fn not_available() -> MyError {
    error("OperationalError", -1, "MySQL Connection not available")
}

fn unread_found() -> MyError {
    error("InternalError", -1, "Unread result found")
}

/// What is left until `until`: a socket takes no timeout of zero.
fn left(until: Instant) -> Duration {
    (until.saturating_duration_since(Instant::now())).max(Duration::from_millis(1))
}

fn is_timeout(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

fn strerror(e: &io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => format!(
            "{code} {}",
            e.to_string().split(" (os error").next().unwrap_or_default()
        ),
        None => e.to_string(),
    }
}

/// `MySQLConnection.converter_class`'s errors are not `mysql.connector.Error`s;
/// `get_rows` clears `unread_result` only for these.
fn is_driver_error(e: &MyError) -> bool {
    matches!(
        e.class,
        "Error"
            | "InterfaceError"
            | "DatabaseError"
            | "InternalError"
            | "OperationalError"
            | "ProgrammingError"
            | "IntegrityError"
            | "DataError"
            | "NotSupportedError"
            | "PoolError"
            | "ConnectionTimeoutError"
            | "ReadTimeoutError"
            | "WriteTimeoutError"
    )
}

/// `errors.get_exception(packet)` (raised, as every caller does).
fn get_exception(packet: &[u8]) -> MyError {
    let Some(&status) = packet.get(4) else {
        return error(
            "InterfaceError",
            -1,
            "Failed getting Error information (index out of range)",
        );
    };
    if status != 255 {
        return MyError::client("ValueError", None, "Packet is not an error packet");
    }
    let rest = &packet[5..];
    let Some(code) = rest.get(..2) else {
        return error(
            "InterfaceError",
            -1,
            "Failed getting Error information (index out of range)",
        );
    };
    let errno = i32::from(u16::from_le_bytes([code[0], code[1]]));
    let rest = &rest[2..];
    let Some(&marker) = rest.first() else {
        return error(
            "InterfaceError",
            -1,
            "Failed getting Error information (index out of range)",
        );
    };
    let (state, message) = if marker == b'#' {
        let state = rest.get(1..6).unwrap_or(&rest[1..]);
        (Some(state), rest.get(6..).unwrap_or(&[]))
    } else {
        (None, rest)
    };
    let decode = |b: &[u8]| {
        pyvalue::codec::decode_utf8(b, pyvalue::codec::Errors::Strict)
            .map(|s| s.as_str().unwrap_or_default().to_owned())
    };
    match (state.map(decode).transpose(), decode(message)) {
        (Ok(state), Ok(mut message)) => {
            // Error.__init__: an empty msg outside the client range (2000-2999) is "Unknown error".
            if message.is_empty() && !(2000..3000).contains(&errno) {
                message = "Unknown error".to_owned();
            }
            let mut e = MyError::from_server(errno, state.as_deref(), message);
            if errno == 0 {
                e.errno = Some(-1);
            }
            e
        }
        (Err(e), _) | (_, Err(e)) => error(
            "InterfaceError",
            -1,
            format!("Failed getting Error information ({})", e.message),
        ),
    }
}

/// `utils.read_lc_int`.
fn read_lc_int(buf: &mut &[u8]) -> Result<Option<u64>, MyError> {
    let failed = || MyError::client("ValueError", None, "Failed reading length encoded integer");
    let Some(&first) = buf.first() else {
        return Err(MyError::client("ValueError", None, "Empty buffer."));
    };
    let (value, used) = match first {
        251 => (None, 1),
        0..=250 => (Some(u64::from(first)), 1),
        252..=254 => {
            let width = match first {
                252 => 2,
                253 => 3,
                _ => 8,
            };
            let bytes = buf
                .get(1..=width)
                .ok_or_else(|| MyError::client("error", None, "unpack requires a buffer"))?;
            let mut v = 0u64;
            for (i, b) in bytes.iter().enumerate() {
                v |= u64::from(*b) << (8 * i);
            }
            (Some(v), 1 + width)
        }
        255 => return Err(failed()),
    };
    *buf = &buf[used..];
    Ok(value)
}

/// `utils.lc_int`.
fn lc_int(n: usize) -> Vec<u8> {
    let n = n as u64;
    if n < 251 {
        vec![n as u8]
    } else if n < 1 << 16 {
        let mut v = vec![252];
        v.extend_from_slice(&n.to_le_bytes()[..2]);
        v
    } else if n < 1 << 24 {
        let mut v = vec![253];
        v.extend_from_slice(&n.to_le_bytes()[..3]);
        v
    } else {
        let mut v = vec![254];
        v.extend_from_slice(&n.to_le_bytes());
        v
    }
}

/// `MySQLProtocol.parse_ok`.
fn parse_ok(packet: &[u8]) -> Result<Status, MyError> {
    if packet.get(4) != Some(&0) {
        return Err(error(
            "InterfaceError",
            -1,
            "Failed parsing OK packet (invalid).",
        ));
    }
    let invalid = |_| error("InterfaceError", -1, "Failed parsing OK packet.");
    let mut rest = &packet[5..];
    let affected_rows = read_lc_int(&mut rest).map_err(invalid)?;
    let insert_id = read_lc_int(&mut rest).map_err(invalid)?;
    let head = rest
        .get(..4)
        .ok_or_else(|| MyError::client("error", None, "unpack requires a buffer of 4 bytes"))?;
    let status_flag = u16::from_le_bytes([head[0], head[1]]);
    let warning_count = u16::from_le_bytes([head[2], head[3]]);
    let mut rest = &rest[4..];
    let info_msg = if rest.is_empty() {
        None
    } else {
        let raw = read_lc_string(&mut rest)?.ok_or_else(|| {
            MyError::client(
                "AttributeError",
                None,
                "'NoneType' object has no attribute 'decode'",
            )
        })?;
        Some(
            String::from_utf8(raw.to_vec())
                .map_err(|_| MyError::client("UnicodeDecodeError", None, "invalid utf-8"))?,
        )
    };
    Ok(Status::Ok {
        field_count: 0,
        affected_rows,
        insert_id,
        status_flag,
        warning_count,
        info_msg,
    })
}

/// `MySQLProtocol.parse_eof`.
fn parse_eof(packet: &[u8]) -> Result<Status, MyError> {
    if packet.get(4) == Some(&0) {
        return parse_ok(packet);
    }
    let failed = || error("InterfaceError", -1, "Failed parsing EOF packet.");
    if packet.len() != 9 || packet[4] != 254 {
        return Err(failed());
    }
    Ok(Status::Eof {
        warning_count: u16::from_le_bytes([packet[5], packet[6]]),
        status_flag: u16::from_le_bytes([packet[7], packet[8]]),
    })
}

/// `MySQLProtocol.parse_column(packet, "utf8")`.
fn parse_column(packet: &[u8]) -> Result<Field, MyError> {
    let mut rest = packet.get(4..).unwrap_or(&[]);
    let mut name = None;
    for i in 0..6 {
        let value = read_lc_string(&mut rest)?;
        if i == 4 {
            name = Some(value);
        }
    }
    let name = name.flatten().ok_or_else(|| {
        MyError::client(
            "AttributeError",
            None,
            "'NoneType' object has no attribute 'decode'",
        )
    })?;
    let name = String::from_utf8(name.to_vec())
        .map_err(|_| MyError::client("UnicodeDecodeError", None, "invalid utf-8"))?;
    if rest.len() != 13 {
        return Err(error(
            "InterfaceError",
            -1,
            "Failed parsing column information",
        ));
    }
    let charset = u16::from_le_bytes([rest[1], rest[2]]);
    let type_code = rest[7];
    let flags = u16::from_le_bytes([rest[8], rest[9]]);
    Ok(Field {
        name,
        type_code,
        null_ok: !flags & 1,
        flags,
        charset,
        column_length: u32::from_le_bytes([rest[3], rest[4], rest[5], rest[6]]),
        decimals: rest[10],
    })
}

/// `MySQLProtocol.parse_column_count`.
fn parse_column_count(packet: &[u8]) -> Result<Option<u64>, MyError> {
    let mut rest = packet.get(4..).unwrap_or(&[]);
    read_lc_int(&mut rest).map_err(|_| error("InterfaceError", -1, "Failed parsing column count"))
}

/// `utils.read_lc_string_list`.
fn read_lc_string_list(buf: &[u8]) -> Option<Vec<Option<Vec<u8>>>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < buf.len() {
        let first = buf[pos];
        match first {
            255 => return None,
            251 => {
                out.push(None);
                pos += 1;
            }
            0..=250 => {
                let len = usize::from(first);
                out.push(Some(
                    buf[(pos + 1).min(buf.len())..(pos + 1 + len).min(buf.len())].to_vec(),
                ));
                pos += 1 + len;
            }
            _ => {
                let size = match first {
                    252 => 2,
                    253 => 3,
                    _ => 8,
                };
                let mut len = 0usize;
                for (i, b) in buf[(pos + 1).min(buf.len())..(pos + 1 + size).min(buf.len())]
                    .iter()
                    .enumerate()
                {
                    len |= usize::from(*b) << (8 * i);
                }
                let start = (pos + 1 + size).min(buf.len());
                out.push(Some(
                    buf[start..start.saturating_add(len).min(buf.len())].to_vec(),
                ));
                pos = pos.saturating_add(1 + size).saturating_add(len);
            }
        }
    }
    Some(out)
}

/// `MySQLCachingSHA2PasswordAuthPlugin._scramble`.
#[must_use]
pub fn scramble(password: &str, nonce: &[u8]) -> Vec<u8> {
    if password.is_empty() {
        return Vec::new();
    }
    let sha = |parts: &[&[u8]]| {
        let mut ctx = aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA256);
        for p in parts {
            ctx.update(p);
        }
        ctx.finish()
    };
    let hash1 = sha(&[password.as_bytes()]);
    let hash2 = sha(&[sha(&[hash1.as_ref()]).as_ref(), nonce]);
    hash1
        .as_ref()
        .iter()
        .zip(hash2.as_ref())
        .map(|(a, b)| a ^ b)
        .collect()
}

/// `MySQLCachingSHA2PasswordAuthPlugin.auth_response`.
fn auth_response(password: &str, auth_data: &[u8]) -> Option<Vec<u8>> {
    match auth_data {
        [] => None,
        [4] => {
            let mut v = password.as_bytes().to_vec();
            v.push(0);
            Some(v)
        }
        [_] => None,
        _ => Some(scramble(password, auth_data)),
    }
}

/// `utils.read_string(buf, end=b"\x00")`.
fn read_string(buf: &[u8]) -> Result<(&[u8], &[u8]), MyError> {
    let at = buf
        .iter()
        .position(|b| *b == 0)
        .ok_or_else(|| MyError::client("ValueError", None, "subsection not found"))?;
    Ok((&buf[at + 1..], &buf[..at]))
}

/// `MySQLProtocol.parse_handshake`.
fn parse_handshake(packet: &[u8]) -> Result<Handshake, MyError> {
    let protocol = *packet
        .get(4)
        .ok_or_else(|| MyError::client("error", None, "unpack requires a buffer of 5 bytes"))?;
    if protocol != 10 {
        return Err(error(
            "DatabaseError",
            -1,
            format!("Protocol mismatch; server version = {protocol}, client version = 10"),
        ));
    }
    let (rest, version) = read_string(&packet[5..])?;
    let version = String::from_utf8_lossy(version).into_owned();
    let head = rest
        .get(..31)
        .ok_or_else(|| MyError::client("error", None, "unpack requires a buffer of 31 bytes"))?;
    let server_threadid = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let auth_data1 = &head[4..12];
    let capabilities = u32::from_le_bytes([head[13], head[14], head[18], head[19]]);
    let auth_data_length = head[20];
    let mut rest = &rest[31..];
    let mut auth_data = auth_data1.to_vec();
    if capabilities & SECURE_CONNECTION != 0 {
        let size = if auth_data_length == 0 {
            13
        } else {
            usize::from(auth_data_length).saturating_sub(8).min(13)
        };
        let mut part = &rest[..size.min(rest.len())];
        rest = &rest[size.min(rest.len())..];
        if part.last() == Some(&0) {
            part = &part[..part.len() - 1];
        }
        auth_data.extend_from_slice(part);
    }
    // 5.5.8 may send the plugin name without its terminator.
    if capabilities & PLUGIN_AUTH != 0 && (rest.contains(&0) || !version.starts_with("5.5.8")) {
        let (_, plugin) = read_string(rest)?;
        std::str::from_utf8(plugin)
            .map_err(|_| MyError::client("UnicodeDecodeError", None, "invalid utf-8"))?;
    }
    Ok(Handshake {
        server_threadid,
        auth_data,
        capabilities,
        server_version: check_server_version(&version)?,
    })
}

/// `MySQLConnectionAbstract._check_server_version`.
fn check_server_version(version: &str) -> Result<(u32, u32, u32), MyError> {
    let unsupported = || {
        error(
            "InterfaceError",
            -1,
            format!("MySQL Version '{version}' is not supported."),
        )
    };
    let mut parts = [0u32; 3];
    let mut chars = version.chars().peekable();
    for (i, part) in parts.iter_mut().enumerate() {
        let digits: String = std::iter::from_fn(|| chars.next_if(char::is_ascii_digit)).collect();
        *part = digits.parse().map_err(|_| unsupported())?;
        if i < 2 && chars.next() != Some('.') {
            return Err(unsupported());
        }
    }
    if (parts[0], parts[1]) < (4, 1) {
        return Err(unsupported());
    }
    Ok((parts[0], parts[1], parts[2]))
}

/// `MySQLConverter.escape` (bytes) then `quote`.
fn escape_quote(value: &[u8], sql_mode: &str) -> Vec<u8> {
    let mut out = vec![b'\''];
    if sql_mode.contains(NO_BACKSLASH_ESCAPES) {
        for &b in value {
            if b == b'\'' {
                out.push(b'\'');
            }
            out.push(b);
        }
    } else {
        for &b in value {
            match b {
                b'\\' => out.extend_from_slice(b"\\\\"),
                b'\n' => out.extend_from_slice(b"\\n"),
                b'\r' => out.extend_from_slice(b"\\r"),
                b'\'' | b'"' | 0x1a => out.extend_from_slice(&[b'\\', b]),
                _ => out.push(b),
            }
        }
    }
    out.push(b'\'');
    out
}

fn encode(s: &PyStr) -> Result<&str, MyError> {
    s.as_str().ok_or_else(|| {
        MyError::client(
            "UnicodeEncodeError",
            None,
            "'utf-8' codec can't encode character: surrogates not allowed",
        )
    })
}

fn int_of(v: &pyvalue::PyInt) -> Option<i128> {
    v.decimal_unlimited().parse().ok()
}

/// `to_mysql` -> `escape` -> `quote` for one format parameter.
fn text_param(value: &Value, sql_mode: &str) -> Result<Vec<u8>, MyError> {
    Ok(match value {
        Value::None => b"NULL".to_vec(),
        Value::Bool(b) => {
            if *b {
                b"1".to_vec()
            } else {
                b"0".to_vec()
            }
        }
        Value::Int(i) => i.decimal_unlimited().into_bytes(),
        Value::Float(f) if f.is_nan() => b"NULL".to_vec(),
        Value::Float(f) => pyvalue::float::repr(*f).into_bytes(),
        Value::Decimal(d) => d.to_sci_string().into_bytes(),
        Value::Str(s) => escape_quote(encode(s)?.as_bytes(), sql_mode),
        Value::Bytes(b) => escape_quote(b, sql_mode),
        Value::Date(d) => escape_quote(
            format!("{:04}-{:02}-{:02}", d.year, d.month, d.day).as_bytes(),
            sql_mode,
        ),
        Value::Datetime(t, _) => {
            let mut s = format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                t.date.year, t.date.month, t.date.day, t.hour, t.minute, t.second
            );
            if t.microsecond != 0 {
                s += &format!(".{:06}", t.microsecond);
            }
            escape_quote(s.as_bytes(), sql_mode)
        }
        Value::Timedelta {
            days,
            seconds,
            microseconds,
        } => {
            let mut total = (days * 86_400 + seconds).unsigned_abs();
            let mcs = if *microseconds != 0 && *days < 0 {
                total -= 1;
                1_000_000 - microseconds
            } else {
                *microseconds
            };
            let sign = if *days < 0 { "-" } else { "" };
            let mut s = format!(
                "{sign}{:02}:{:02}:{:02}",
                total / 3600,
                total % 3600 / 60,
                total % 60
            );
            if *microseconds != 0 {
                s += &format!(".{mcs:06}");
            }
            escape_quote(s.as_bytes(), sql_mode)
        }
        // A type without a `_<name>_to_mysql` passes through to quote(): str(value) in quotes.
        other => {
            return Err(MyError::client(
                "TypeError",
                None,
                format!("unported text parameter {}", other.repr()),
            ));
        }
    })
}

/// `MySQLProtocol.prepare_binary_integer`.
fn binary_integer(value: i128) -> Result<(Vec<u8>, u8, u8), MyError> {
    let range = || MyError::client("error", None, "argument out of range");
    Ok(if value < 0 {
        if value >= -128 {
            ((value as i8).to_le_bytes().to_vec(), 1, 0)
        } else if value >= -32768 {
            ((value as i16).to_le_bytes().to_vec(), 2, 0)
        } else if value >= -2_147_483_648 {
            ((value as i32).to_le_bytes().to_vec(), 3, 0)
        } else {
            (
                i64::try_from(value)
                    .map_err(|_| range())?
                    .to_le_bytes()
                    .to_vec(),
                8,
                0,
            )
        }
    } else if value <= 255 {
        (vec![value as u8], 1, 128)
    } else if value <= 65535 {
        ((value as u16).to_le_bytes().to_vec(), 2, 128)
    } else if value <= 4_294_967_295 {
        ((value as u32).to_le_bytes().to_vec(), 3, 128)
    } else {
        (
            u64::try_from(value)
                .map_err(|_| range())?
                .to_le_bytes()
                .to_vec(),
            8,
            128,
        )
    })
}

fn class_name(value: &Value) -> &'static str {
    match value {
        Value::None => "NoneType",
        Value::Bool(_) => "bool",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::Str(_) => "str",
        Value::Decimal(_) => "Decimal",
        Value::Date(_) => "date",
        Value::Datetime(..) => "datetime",
        Value::Uuid(_) => "UUID",
        Value::Bytes(_) => "bytes",
        Value::List(_) => "list",
        Value::Timedelta { .. } => "timedelta",
        Value::Set(_) => "set",
        Value::Unported { .. } => "object",
    }
}

/// `MySQLProtocol.make_stmt_execute` with `query_attrs=[]` (the server
/// supports query attributes), no long data, `converter_str_fallback=False`.
fn make_stmt_execute(
    statement_id: u32,
    data: &[Value],
    parameters: usize,
    flags: u8,
    query_attrs: bool,
) -> Result<Vec<u8>, MyError> {
    let mut null_bitmap = vec![0u8; data.len().div_ceil(8)];
    let mut types: Vec<[u8; 2]> = Vec::new();
    let mut values: Vec<u8> = Vec::new();
    if parameters > 0 || !data.is_empty() {
        if data.len() != parameters {
            return Err(error(
                "InterfaceError",
                -1,
                "Failed executing prepared statement: data values does not match number of parameters",
            ));
        }
        for (pos, value) in data.iter().enumerate() {
            let (field_type, field_flags) = match value {
                Value::None => {
                    null_bitmap[pos / 8] |= 1 << (pos % 8);
                    types.push([6, 0]);
                    continue;
                }
                Value::Bool(b) => {
                    let (packed, t, f) = binary_integer(i128::from(*b))?;
                    values.extend(packed);
                    (t, f)
                }
                Value::Int(i) => {
                    let (packed, t, f) =
                        binary_integer(int_of(i).ok_or_else(|| {
                            MyError::client("error", None, "argument out of range")
                        })?)?;
                    values.extend(packed);
                    (t, f)
                }
                Value::Str(s) => {
                    let b = encode(s)?.as_bytes();
                    values.extend(lc_int(b.len()));
                    values.extend_from_slice(b);
                    (254, 0)
                }
                Value::Bytes(b) => {
                    values.extend(lc_int(b.len()));
                    values.extend_from_slice(b);
                    (254, 0)
                }
                Value::Decimal(d) => {
                    let s = d.to_sci_string();
                    values.extend(lc_int(s.len()));
                    values.extend_from_slice(s.as_bytes());
                    (0, 0)
                }
                Value::Float(f) => {
                    values.extend_from_slice(&f.to_le_bytes());
                    (5, 0)
                }
                Value::Date(d) => {
                    let year = u16::try_from(d.year)
                        .map_err(|_| MyError::client("error", None, "argument out of range"))?;
                    let mut packed = year.to_le_bytes().to_vec();
                    packed.extend([d.month as u8, d.day as u8]);
                    values.push(packed.len() as u8);
                    values.extend(packed);
                    (10, 0)
                }
                Value::Datetime(t, _) => {
                    let year = u16::try_from(t.date.year)
                        .map_err(|_| MyError::client("error", None, "argument out of range"))?;
                    let mut packed = year.to_le_bytes().to_vec();
                    packed.extend([
                        t.date.month as u8,
                        t.date.day as u8,
                        t.hour as u8,
                        t.minute as u8,
                        t.second as u8,
                    ]);
                    if t.microsecond > 0 {
                        packed.extend(t.microsecond.to_le_bytes());
                    }
                    values.push(packed.len() as u8);
                    values.extend(packed);
                    (12, 0)
                }
                Value::Timedelta {
                    days,
                    seconds,
                    microseconds,
                } => {
                    let mut packed = vec![u8::from(*days < 0)];
                    let days = u32::try_from(days.unsigned_abs())
                        .map_err(|_| MyError::client("error", None, "argument out of range"))?;
                    packed.extend(days.to_le_bytes());
                    packed.extend([
                        (seconds / 3600) as u8,
                        (seconds % 3600 / 60) as u8,
                        (seconds % 60) as u8,
                    ]);
                    if *microseconds != 0 {
                        packed.extend((*microseconds as u32).to_le_bytes());
                    }
                    values.push(packed.len() as u8);
                    values.extend(packed);
                    (11, 0)
                }
                other => {
                    return Err(error(
                        "ProgrammingError",
                        -1,
                        format!(
                            "MySQL binary protocol can not handle '{}' objects",
                            class_name(other)
                        ),
                    ));
                }
            };
            types.push([field_type, field_flags]);
        }
    }
    let mut packet = statement_id.to_le_bytes().to_vec();
    packet.push(flags);
    packet.extend(1u32.to_le_bytes());
    if !data.is_empty() {
        if query_attrs {
            packet.extend(lc_int(data.len()));
        }
        packet.extend(&null_bitmap);
        packet.push(1);
        for t in &types {
            packet.extend(t);
            if query_attrs {
                packet.push(0);
            }
        }
        packet.extend(values);
    }
    Ok(packet)
}

/// A pure `MySQLConnection` as Pietto configures it.
pub struct Connection {
    socket: Option<Socket>,
    handshake: Option<Handshake>,
    client_flags: u32,
    unread_result: bool,
    /// Whether a text row gives the text of a date that no calendar has.
    pub lost_dates: bool,
    in_transaction: bool,
    have_next_result: bool,
    ssl_active: bool,
    auth_strategy: Option<&'static str>,
    sql_mode: Option<String>,
    columns_desc: Vec<Field>,
    read_timeout: Option<u64>,
    write_timeout: Option<u64>,
    trace: Option<Vec<Vec<u8>>>,
}

impl Default for Connection {
    fn default() -> Self {
        Self::new()
    }
}

impl Connection {
    /// `MySQLConnection()` (not connected).
    #[must_use]
    pub fn new() -> Self {
        Self {
            socket: None,
            handshake: None,
            client_flags: DEFAULT_FLAGS,
            unread_result: false,
            lost_dates: false,
            in_transaction: false,
            have_next_result: false,
            ssl_active: false,
            auth_strategy: None,
            sql_mode: None,
            columns_desc: Vec::new(),
            read_timeout: None,
            write_timeout: None,
            trace: None,
        }
    }

    /// Record every framed packet written (before TLS) for differential traces.
    pub fn set_trace(&mut self, on: bool) {
        self.trace = on.then(Vec::new);
    }

    /// The packets recorded since the last call.
    pub fn take_trace(&mut self) -> Vec<Vec<u8>> {
        self.trace.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// The greeting's nonce (`handshake["auth_data"]`), for trace masking.
    #[must_use]
    pub fn nonce(&self) -> Option<&[u8]> {
        self.handshake.as_ref().map(|h| h.auth_data.as_slice())
    }

    /// `unread_result`.
    #[must_use]
    pub fn unread_result(&self) -> bool {
        self.unread_result
    }

    /// `unread_result = value` (NativeStatement's bookkeeping after `cmd_stmt_execute`).
    pub fn set_unread_result(&mut self, value: bool) {
        self.unread_result = value;
    }

    /// `in_transaction`.
    #[must_use]
    pub fn in_transaction(&self) -> bool {
        self.in_transaction
    }

    /// `connection_id`.
    #[must_use]
    pub fn connection_id(&self) -> Option<u32> {
        self.handshake.as_ref().map(|h| h.server_threadid)
    }

    /// `_ssl_active`.
    #[must_use]
    pub fn ssl_active(&self) -> bool {
        self.ssl_active
    }

    /// `_socket.sock.version()` for a TLS socket.
    #[must_use]
    pub fn tls_version(&self) -> Option<&'static str> {
        let socket = self.socket.as_ref().filter(|s| !s.tls_failed)?;
        match socket.stream.as_ref()? {
            Stream::Tls(s) => match s.conn.protocol_version()? {
                rustls::ProtocolVersion::TLSv1_3 => Some("TLSv1.3"),
                rustls::ProtocolVersion::TLSv1_2 => Some("TLSv1.2"),
                _ => None,
            },
            Stream::Plain(_) => None,
        }
    }

    /// `_authenticator._auth_strategy.name`.
    #[must_use]
    pub fn auth_strategy(&self) -> Option<&'static str> {
        self.auth_strategy
    }

    // ---- MySQLSocket / NetworkBrokerPlain ----

    fn set_timeout(&mut self, seconds: Option<u64>) {
        if let Some(socket) = self.socket.as_mut()
            && let Some(stream) = socket.stream.as_ref()
        {
            let d = match socket.connecting {
                Some(until) => Some(left(until)),
                None => seconds.filter(|s| *s > 0).map(Duration::from_secs),
            };
            let _ = stream.tcp().set_read_timeout(d);
            let _ = stream.tcp().set_write_timeout(d);
        }
    }

    fn send(
        &mut self,
        payload: &[u8],
        packet_number: Option<u8>,
        write_timeout: Option<u64>,
    ) -> Result<(), MyError> {
        self.set_timeout(write_timeout);
        let trace = &mut self.trace;
        let socket = self
            .socket
            .as_mut()
            .ok_or_else(|| error("OperationalError", 2006, "MySQL server has gone away"))?;
        socket.pktnr = packet_number.unwrap_or(socket.pktnr.wrapping_add(1));
        let mut rest = payload;
        let mut frames = Vec::new();
        while rest.len() >= MAX_PAYLOAD_LENGTH {
            let mut frame = vec![0xff, 0xff, 0xff, socket.pktnr];
            frame.extend_from_slice(&rest[..MAX_PAYLOAD_LENGTH]);
            frames.push(frame);
            socket.pktnr = socket.pktnr.wrapping_add(1);
            rest = &rest[MAX_PAYLOAD_LENGTH..];
        }
        let mut frame = (rest.len() as u32).to_le_bytes()[..3].to_vec();
        frame.push(socket.pktnr);
        frame.extend_from_slice(rest);
        frames.push(frame);
        for frame in frames {
            if let Some(t) = trace.as_mut() {
                t.push(frame.clone());
            }
            let result = match socket.stream.as_mut() {
                None => Err(io::Error::from_raw_os_error(9)),
                Some(Stream::Plain(s)) => s.write_all(&frame).and_then(|()| s.flush()),
                Some(Stream::Tls(s)) => s.write_all(&frame).and_then(|()| s.flush()),
            };
            result.map_err(|e| {
                if is_timeout(&e) {
                    socket.shutdown();
                    write_timeout_error()
                } else {
                    error(
                        "OperationalError",
                        2055,
                        format!(
                            "Lost connection to MySQL server at '{}', system error: {}",
                            socket.address,
                            strerror(&e)
                        ),
                    )
                }
            })?;
        }
        Ok(())
    }

    fn recv_chunk(socket: &mut Socket, size: usize) -> Result<Vec<u8>, MyError> {
        let mut buf = vec![0u8; size];
        let mut filled = 0;
        while filled < size {
            // One deadline for the whole connection, not one wait for each part of a packet.
            let until = socket.connecting;
            let read = match socket.stream.as_mut() {
                None => Err(io::Error::from_raw_os_error(9)),
                Some(Stream::Plain(s)) => Until(s, until).read(&mut buf[filled..]),
                // A ragged EOF reads as 0 (`suppress_ragged_eofs=True`).
                Some(Stream::Tls(s)) => match read_tls(s, &mut buf[filled..], until) {
                    Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
                        socket.tls_failed = true;
                        Ok(0)
                    }
                    Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                        socket.tls_failed = true;
                        Err(e)
                    }
                    other => other,
                },
            };
            match read {
                Ok(0) => {
                    return Err(error(
                        "InterfaceError",
                        2013,
                        "Lost connection to MySQL server during query",
                    ));
                }
                Ok(n) => filled += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if is_timeout(&e) => {
                    socket.shutdown();
                    return Err(read_timeout_error());
                }
                Err(e) => {
                    return Err(error(
                        "OperationalError",
                        2055,
                        format!(
                            "Lost connection to MySQL server at '{}', system error: {}",
                            socket.address,
                            strerror(&e)
                        ),
                    ));
                }
            }
        }
        Ok(buf)
    }

    fn recv(&mut self, read_timeout: Option<u64>) -> Result<Vec<u8>, MyError> {
        self.set_timeout(read_timeout);
        let socket = self.socket.as_mut().ok_or_else(not_available)?;
        let mut packet = Self::recv_chunk(socket, 4)?;
        let len =
            usize::from(packet[0]) | usize::from(packet[1]) << 8 | usize::from(packet[2]) << 16;
        socket.pktnr = packet[3];
        packet.extend(Self::recv_chunk(socket, len)?);
        Ok(packet)
    }

    fn close_socket(&mut self) {
        if let Some(socket) = self.socket.as_mut() {
            socket.stream = None;
        }
    }

    // ---- connect ----

    /// `connect(**kwargs)` as `project_execution_mysql_native.connect` calls it.
    ///
    /// # Errors
    /// The exception `connect` raises; the socket is closed (the object stays,
    /// as Python's does, so a later [`Connection::close`] attempts a QUIT).
    pub fn connect(&mut self, params: &ConnectParams<'_>) -> Result<(), MyError> {
        self.close();
        self.client_flags = DEFAULT_FLAGS;
        self.read_timeout = Some(params.read_timeout);
        self.write_timeout = Some(params.write_timeout);
        let (stored_read, stored_write) = (self.read_timeout, self.write_timeout);
        self.read_timeout = None;
        self.write_timeout = None;
        let opened = self.open_connection(params);
        self.read_timeout = stored_read;
        self.write_timeout = stored_write;
        if let Err(e) = opened {
            self.close_socket();
            return Err(match e.class {
                "ReadTimeoutError" | "WriteTimeoutError" => MyError {
                    class: "ConnectionTimeoutError",
                    errno: e.errno,
                    sqlstate: None,
                    message: e.message,
                },
                _ => e,
            });
        }
        // _post_connection: set_charset_collation(309), autocommit = True.
        self.execute_query(b"SET NAMES 'utf8mb4' COLLATE 'utf8mb4_0900_bin'")?;
        self.cmd_query(b"SET @@session.autocommit = ON", None, None)?;
        if let Some(socket) = self.socket.as_mut() {
            socket.connecting = None;
        }
        Ok(())
    }

    fn open_connection(&mut self, params: &ConnectParams<'_>) -> Result<(), MyError> {
        let until = Instant::now() + Duration::from_secs(params.connection_timeout.max(1));
        self.socket = Some(Socket {
            stream: None,
            tls_failed: false,
            pktnr: 255,
            connecting: Some(until),
            address: format!("{}:{}", params.host, params.port),
        });
        let refused = |e: &io::Error| {
            error(
                "InterfaceError",
                2003,
                format!(
                    "Can't connect to MySQL server on '{}:{}' ({})",
                    params.host,
                    params.port,
                    strerror(e)
                ),
            )
        };
        let addrs: Vec<SocketAddr> = (params.host, params.port)
            .to_socket_addrs()
            .map_err(|e| refused(&e))?
            .collect();
        let addr = addrs
            .iter()
            .find(|a| a.is_ipv4())
            .or(addrs.first())
            .copied()
            .ok_or_else(|| {
                error(
                    "InterfaceError",
                    2003,
                    format!(
                        "Can't connect to MySQL server on '{}:{}'",
                        params.host, params.port
                    ),
                )
            })?;
        let tcp = TcpStream::connect_timeout(&addr, left(until)).map_err(|e| {
            if is_timeout(&e) {
                error(
                    "ConnectionTimeoutError",
                    2003,
                    format!(
                        "Can't connect to MySQL server on '{}:{}' (timed out)",
                        params.host, params.port
                    ),
                )
            } else {
                refused(&e)
            }
        })?;
        let _ = tcp.set_nodelay(true);
        if let Some(socket) = self.socket.as_mut() {
            socket.stream = Some(Stream::Plain(tcp));
        }
        self.do_handshake()?;
        self.do_auth(params)
    }

    fn do_handshake(&mut self) -> Result<(), MyError> {
        let packet = self.recv(None)?;
        if packet.get(4) == Some(&255) {
            return Err(get_exception(&packet));
        }
        self.handshake = None;
        let handshake = parse_handshake(&packet)?;
        if handshake.capabilities & SSL == 0 {
            return Err(error(
                "InterfaceError",
                2026,
                "SSL is required but the server doesn't support it",
            ));
        }
        self.client_flags |= SSL;
        for flag in [
            PLUGIN_AUTH,
            CLIENT_QUERY_ATTRIBUTES,
            MULTI_FACTOR_AUTHENTICATION,
        ] {
            if handshake.capabilities & flag != 0 {
                self.client_flags |= flag;
            }
        }
        self.handshake = Some(handshake);
        Ok(())
    }

    /// `_charset_id` before `connect` pins 309: the default utf8mb4 collation
    /// of the server's generation (`set_mysql_version`).
    fn handshake_charset(&self) -> u8 {
        match &self.handshake {
            Some(h) if h.server_version.0 >= 8 => 255,
            _ => 45,
        }
    }

    fn do_auth(&mut self, params: &ConnectParams<'_>) -> Result<(), MyError> {
        self.ssl_active = false;
        let charset = self.handshake_charset();
        let mut head = self.client_flags.to_le_bytes().to_vec();
        head.extend(MAX_ALLOWED_PACKET.to_le_bytes());
        head.push(charset);
        head.extend([0u8; 23]);
        // setup_ssl: the SSL request, then the context, then the handshake.
        self.send(&head, None, None)?;
        let config = tls::client_config(params.ssl_ca, params.verify_identity)?;
        let address = self
            .socket
            .as_ref()
            .map(|s| s.address.clone())
            .unwrap_or_default();
        let lost = |detail: String| {
            error(
                "InterfaceError",
                2055,
                format!("Lost connection to MySQL server at '{address}', system error: {detail}"),
            )
        };
        let name = ServerName::try_from(params.host.to_owned()).map_err(|e| lost(e.to_string()))?;
        let socket = self.socket.as_mut().ok_or_else(not_available)?;
        let Some(Stream::Plain(tcp)) = socket.stream.take() else {
            return Err(not_available());
        };
        let mut conn =
            ClientConnection::new(Arc::clone(&config), name).map_err(|e| lost(e.to_string()))?;
        handshake(&mut conn, &tcp, socket.connecting).map_err(|e| {
            if is_timeout(&e) {
                read_timeout_error()
            } else {
                lost(e.to_string())
            }
        })?;
        let tls = StreamOwned::new(conn, tcp);
        socket.stream = Some(Stream::Tls(Box::new(tls)));
        self.ssl_active = true;

        // MySQLProtocol.make_auth with the caching_sha2_password strategy.
        let nonce = self
            .handshake
            .as_ref()
            .map(|h| h.auth_data.clone())
            .unwrap_or_default();
        let response = auth_response(params.password, &nonce).ok_or_else(|| {
            error(
                "InterfaceError",
                -1,
                "Got NULL auth response while authenticating with plugin caching_sha2_password",
            )
        })?;
        let mut payload = head;
        payload.extend_from_slice(params.user.as_bytes());
        payload.push(0);
        payload.extend(lc_int(response.len()));
        payload.extend(response);
        if self.client_flags & CONNECT_WITH_DB != 0 && !params.database.is_empty() {
            payload.extend_from_slice(params.database.as_bytes());
        }
        payload.push(0);
        if self.client_flags & PLUGIN_AUTH != 0 {
            payload.extend_from_slice(b"caching_sha2_password\0");
        }
        self.auth_strategy = Some("caching_sha2_password");
        self.send(&payload, None, None)?;
        let mut packet = self.recv(None)?;

        // MySQLAuthenticator._handle_server_response.
        if packet.get(4) == Some(&254) && packet.len() == 5 {
            return Err(error(
                "NotSupportedError",
                -1,
                "Authentication with old (insecure) passwords is not supported. For more information, lookup Password Hashing in the latest MySQL manual",
            ));
        }
        if packet.get(4) == Some(&254) {
            let (rest, plugin) = read_string(&packet[5..])?;
            let mut data = rest.to_vec();
            if data.last() == Some(&0) {
                data.pop();
            }
            if plugin != b"caching_sha2_password" {
                return Err(MyError::client(
                    "ExecutionError",
                    None,
                    "MYSQL_AUTHENTICATION_PROFILE",
                ));
            }
            let response = auth_response(params.password, &data)
                .ok_or_else(|| error("InterfaceError", -1, "Got a NULL auth response"))?;
            self.send(&response, None, None)?;
            packet = self.recv(None)?;
        }
        if packet.get(4) == Some(&1) {
            if let Some(response) =
                auth_response(params.password, &packet[5..]).filter(|r| !r.is_empty())
            {
                self.send(&response, None, None)?;
            }
            packet = self.recv(None)?;
        }
        match packet.get(4) {
            Some(0) => {}
            // MFA: the second factor's switch is refused by Pietto's guard.
            Some(2) => {
                return Err(MyError::client(
                    "ExecutionError",
                    None,
                    "MYSQL_AUTHENTICATION_PROFILE",
                ));
            }
            Some(255) => return Err(get_exception(&packet)),
            _ => return Err(error("InterfaceError", -1, "Got a NULL ok_pkt")),
        }
        self.handle_ok(&packet)?;
        Ok(())
    }

    // ---- commands ----

    fn handle_server_status(&mut self, flags: u16) {
        self.have_next_result = flags & MORE_RESULTS_EXISTS != 0;
        self.in_transaction = flags & STATUS_IN_TRANS != 0;
    }

    fn handle_ok(&mut self, packet: &[u8]) -> Result<Status, MyError> {
        match packet.get(4) {
            Some(0) => {
                let ok = parse_ok(packet)?;
                self.handle_server_status(ok.status_flag());
                Ok(ok)
            }
            Some(255) => Err(get_exception(packet)),
            _ => Err(error("InterfaceError", -1, "Expected OK packet")),
        }
    }

    fn handle_eof(&mut self, packet: &[u8]) -> Result<Status, MyError> {
        match packet.get(4) {
            Some(254) => {
                let eof = parse_eof(packet)?;
                self.handle_server_status(eof.status_flag());
                Ok(eof)
            }
            Some(255) => Err(get_exception(packet)),
            _ => Err(error("InterfaceError", -1, "Expected EOF packet")),
        }
    }

    fn handle_unread_result(&self) -> Result<(), MyError> {
        if self.unread_result {
            Err(unread_found())
        } else {
            Ok(())
        }
    }

    fn send_cmd(
        &mut self,
        command: u8,
        argument: &[u8],
        expect_response: bool,
        read_timeout: Option<u64>,
        write_timeout: Option<u64>,
    ) -> Result<Option<Vec<u8>>, MyError> {
        self.handle_unread_result()?;
        if self.socket.is_none() {
            return Err(not_available());
        }
        let mut packet = vec![command];
        packet.extend_from_slice(argument);
        self.send(&packet, Some(0), write_timeout.or(self.write_timeout))?;
        if expect_response {
            self.recv(read_timeout.or(self.read_timeout)).map(Some)
        } else {
            Ok(None)
        }
    }

    fn read_columns(
        &mut self,
        count: u64,
        read_timeout: Option<u64>,
    ) -> Result<Vec<Field>, MyError> {
        let mut columns = Vec::new();
        for _ in 0..count {
            let packet = self.recv(read_timeout.or(self.read_timeout))?;
            columns.push(parse_column(&packet)?);
        }
        Ok(columns)
    }

    fn execute_query(&mut self, query: &[u8]) -> Result<(), MyError> {
        self.handle_unread_result()?;
        self.cmd_query(query, None, None).map(|_| ())
    }

    fn cmd_query(
        &mut self,
        query: &[u8],
        read_timeout: Option<u64>,
        write_timeout: Option<u64>,
    ) -> Result<QueryResult, MyError> {
        let mut packet = Vec::new();
        if self.client_flags & CLIENT_QUERY_ATTRIBUTES != 0 {
            packet.extend([0, 1]);
        }
        packet.extend_from_slice(query);
        let response = self
            .send_cmd(QUERY, &packet, true, read_timeout, write_timeout)?
            .unwrap_or_default();
        if response.len() < 4 {
            return Err(error("InterfaceError", -1, "Empty response"));
        }
        match response.get(4) {
            Some(0) => return self.handle_ok(&response).map(QueryResult::Status),
            // shortcut: a LOCAL INFILE request is refused before any file is read (Python
            // first matches the file name against the query text); Pietto never sends LOAD DATA.
            Some(251) => {
                return Err(error(
                    "InterfaceError",
                    -1,
                    "LOAD DATA LOCAL INFILE file request rejected",
                ));
            }
            Some(254) => return self.handle_eof(&response).map(QueryResult::Status),
            Some(255) => return Err(get_exception(&response)),
            _ => {}
        }
        let count = match parse_column_count(&response)? {
            Some(n) if n > 0 => n,
            _ => return Err(error("InterfaceError", -1, "Illegal result set")),
        };
        let columns = self.read_columns(count, read_timeout)?;
        let eof = self.recv(read_timeout.or(self.read_timeout))?;
        self.handle_eof(&eof)?;
        self.columns_desc.clone_from(&columns);
        self.unread_result = true;
        Ok(QueryResult::Columns(columns))
    }

    /// `cmd_ping()`, with `read_timeout` or else the connection's.
    ///
    /// # Errors
    /// The packet layer's or the server's error.
    pub fn cmd_ping(&mut self, read_timeout: Option<u64>) -> Result<Status, MyError> {
        let packet = self
            .send_cmd(PING, &[], true, read_timeout, None)?
            .unwrap_or_default();
        self.handle_ok(&packet)
    }

    /// `get_rows(count, binary, columns, read_timeout)`.
    ///
    /// # Errors
    /// `InternalError` without an unread result; the server's ERR or a parse
    /// error (only `mysql.connector` errors clear `unread_result`).
    pub fn get_rows(
        &mut self,
        count: Option<usize>,
        binary: bool,
        columns: &[Field],
        read_timeout: Option<u64>,
    ) -> Result<(Vec<Row>, Option<Status>), MyError> {
        if !self.unread_result {
            return Err(error("InternalError", -1, "No result set available"));
        }
        let read = if binary {
            self.read_binary_result(columns, count, read_timeout)
        } else {
            self.read_text_result(count, read_timeout)
        };
        let (rows, eof) = match read {
            Ok(r) => r,
            Err(e) => {
                if is_driver_error(&e) {
                    self.unread_result = false;
                }
                return Err(e);
            }
        };
        let rows = if binary {
            rows.into_iter().map(|r| r.unwrap_or_default()).collect()
        } else {
            let desc = self.columns_desc.clone();
            rows.into_iter()
                .map(|r| match r {
                    Ok(values) => Ok(values),
                    Err(cells) => row_to_python(&cells, &desc, self.lost_dates),
                })
                .collect::<Result<Vec<_>, _>>()?
        };
        if let Some(eof) = &eof {
            self.handle_server_status(eof.status_flag());
            self.unread_result = false;
        }
        Ok((rows, eof))
    }

    #[allow(clippy::type_complexity)]
    fn read_text_result(
        &mut self,
        count: Option<usize>,
        read_timeout: Option<u64>,
    ) -> Result<(Vec<Result<Row, Vec<Option<Vec<u8>>>>>, Option<Status>), MyError> {
        let timeout = read_timeout.or(self.read_timeout);
        let mut rows = Vec::new();
        let mut eof = None;
        let mut i = 0usize;
        while eof.is_none() && Some(i) != count {
            let packet = self.recv(timeout)?;
            let rowdata = if packet.starts_with(&[0xff, 0xff, 0xff]) {
                let mut data = packet[4..].to_vec();
                let mut next = self.recv(timeout)?;
                while next.starts_with(&[0xff, 0xff, 0xff]) {
                    data.extend_from_slice(&next[4..]);
                    next = self.recv(timeout)?;
                }
                data.extend_from_slice(&next[4..]);
                read_lc_string_list(&data)
            } else if packet.get(4) == Some(&254) && packet[0] < 7 {
                eof = Some(parse_eof(&packet)?);
                None
            } else {
                read_lc_string_list(packet.get(4..).unwrap_or(&[]))
            };
            match (eof.is_none(), rowdata) {
                (true, Some(row)) => rows.push(Err(row)),
                (true, None) => return Err(get_exception(&packet)),
                _ => {}
            }
            i += 1;
        }
        Ok((rows, eof))
    }

    #[allow(clippy::type_complexity)]
    fn read_binary_result(
        &mut self,
        columns: &[Field],
        count: Option<usize>,
        read_timeout: Option<u64>,
    ) -> Result<(Vec<Result<Row, Vec<Option<Vec<u8>>>>>, Option<Status>), MyError> {
        let timeout = read_timeout.or(self.read_timeout);
        let mut rows = Vec::new();
        let mut eof = None;
        // `values` survives the loop: a packet that is neither a row nor an EOF after a
        // row appends that row again (the pinned read_binary_result's behaviour).
        let mut values: Option<Row> = None;
        let mut i = 0usize;
        while eof.is_none() && Some(i) != count {
            let packet = self.recv(timeout)?;
            if packet.starts_with(&[0xff, 0xff, 0xff]) {
                // A row that goes on in further packets: 16 MiB pass every `batch_bytes`.
                let limit = "EXECUTION_RESOURCE_LIMIT";
                return Err(MyError::client("ExecutionError", None, limit));
            }
            match packet.get(4) {
                Some(254) => {
                    eof = Some(parse_eof(&packet)?);
                    values = None;
                }
                Some(0) => values = Some(parse_binary_values(columns, &packet[5..])?),
                _ => {}
            }
            match (&eof, &values) {
                (None, Some(v)) => rows.push(Ok(v.clone())),
                (None, None) => return Err(get_exception(&packet)),
                _ => {}
            }
            i += 1;
        }
        Ok((rows, eof))
    }

    /// `cmd_stmt_prepare(statement, read_timeout=, write_timeout=)`.
    ///
    /// # Errors
    /// The server's ERR or a protocol error.
    pub fn cmd_stmt_prepare(
        &mut self,
        statement: &[u8],
        read_timeout: Option<u64>,
        write_timeout: Option<u64>,
    ) -> Result<Prepared, MyError> {
        let packet = self
            .send_cmd(STMT_PREPARE, statement, true, read_timeout, write_timeout)?
            .unwrap_or_default();
        match packet.get(4) {
            Some(0) => {}
            Some(255) => return Err(get_exception(&packet)),
            _ => return Err(error("InterfaceError", -1, "Expected Binary OK packet")),
        }
        let failed = || error("InterfaceError", -1, "Failed parsing Binary OK packet");
        let int = |at: usize, n: usize| -> Result<u64, MyError> {
            let b = packet.get(at..at + n).ok_or_else(failed)?;
            Ok(b.iter().rev().fold(0u64, |acc, x| acc << 8 | u64::from(*x)))
        };
        let mut prepared = Prepared {
            statement_id: int(5, 4)? as u32,
            num_columns: int(9, 2)? as u16,
            num_params: int(11, 2)? as u16,
            warning_count: int(14, 2)? as u16,
            columns: Vec::new(),
            parameters: Vec::new(),
        };
        if prepared.num_params > 0 {
            prepared.parameters =
                self.read_columns(u64::from(prepared.num_params), read_timeout)?;
            let eof = self.recv(read_timeout.or(self.read_timeout))?;
            self.handle_eof(&eof)?;
        }
        if prepared.num_columns > 0 {
            prepared.columns = self.read_columns(u64::from(prepared.num_columns), read_timeout)?;
            let eof = self.recv(read_timeout.or(self.read_timeout))?;
            self.handle_eof(&eof)?;
        }
        Ok(prepared)
    }

    /// `cmd_stmt_execute(statement_id, data=, parameters=, flags=, read_timeout=, write_timeout=)`.
    ///
    /// # Errors
    /// A parameter the binary protocol cannot carry, the server's ERR or a protocol error.
    pub fn cmd_stmt_execute(
        &mut self,
        statement_id: u32,
        data: &[Value],
        parameters: usize,
        flags: u8,
        read_timeout: Option<u64>,
        write_timeout: Option<u64>,
    ) -> Result<BinaryResult, MyError> {
        let packet = make_stmt_execute(
            statement_id,
            data,
            parameters,
            flags,
            self.client_flags & CLIENT_QUERY_ATTRIBUTES != 0,
        )?;
        let response = self
            .send_cmd(STMT_EXECUTE, &packet, true, read_timeout, write_timeout)?
            .unwrap_or_default();
        if response.len() < 4 {
            return Err(error("InterfaceError", -1, "Empty response"));
        }
        match response.get(4) {
            Some(0) => return self.handle_ok(&response).map(BinaryResult::Status),
            Some(254) => return self.handle_eof(&response).map(BinaryResult::Status),
            Some(255) => return Err(get_exception(&response)),
            _ => {}
        }
        let count = match parse_column_count(&response)? {
            Some(n) if n > 0 => n,
            _ => return Err(error("InterfaceError", -1, "Illegal result set.")),
        };
        let columns = self.read_columns(count, read_timeout)?;
        let eof = self.recv(read_timeout.or(self.read_timeout))?;
        let eof = self.handle_eof(&eof)?;
        Ok(BinaryResult::Rows(count, columns, eof))
    }

    /// `cmd_stmt_close(statement_id, read_timeout=, write_timeout=)`: no response is read.
    ///
    /// # Errors
    /// `InternalError` with an unread result; the packet layer's error.
    pub fn cmd_stmt_close(
        &mut self,
        statement_id: u32,
        read_timeout: Option<u64>,
        write_timeout: Option<u64>,
    ) -> Result<(), MyError> {
        self.send_cmd(
            STMT_CLOSE,
            &statement_id.to_le_bytes(),
            false,
            read_timeout,
            write_timeout,
        )
        .map(|_| ())
    }

    /// `cursor(read_timeout=, write_timeout=)`: checks for an unread result and pings, within the
    /// cursor's own `read_timeout` where it is the shorter one.
    ///
    /// # Errors
    /// `InternalError` with an unread result; `OperationalError` when the ping fails, but its
    /// timeout, which closes the connection, as it is.
    pub fn cursor(
        &mut self,
        read_timeout: Option<u64>,
        write_timeout: Option<u64>,
    ) -> Result<Cursor, MyError> {
        self.handle_unread_result()?;
        let shorter = [read_timeout, self.read_timeout]
            .into_iter()
            .flatten()
            .min();
        match self.cmd_ping(shorter) {
            Err(e) if is_driver_error(&e) && !e.class.ends_with("TimeoutError") => {
                return Err(not_available());
            }
            Err(e) => return Err(e),
            Ok(_) => {}
        }
        Ok(Cursor::new(read_timeout, write_timeout))
    }

    /// `sql_mode`: `SELECT @@session.sql_mode` through a buffered `info_query`, cached.
    fn sql_mode(&mut self) -> Result<String, MyError> {
        if let Some(mode) = &self.sql_mode {
            return Ok(mode.clone());
        }
        let mut cursor = self.cursor(self.read_timeout, self.write_timeout)?;
        cursor.execute(self, "SELECT @@session.sql_mode", &[])?;
        let rows = self.get_rows(None, false, &[], cursor.read_timeout)?;
        if let Some(eof) = &rows.1 {
            cursor.handle_eof(eof);
        }
        let mode = match rows.0.first().and_then(|r| r.first()) {
            Some(Value::Str(s)) => s.as_str().unwrap_or_default().to_owned(),
            _ => {
                return Err(MyError::client(
                    "TypeError",
                    None,
                    "'NoneType' object is not subscriptable",
                ));
            }
        };
        self.sql_mode = Some(mode.clone());
        Ok(mode)
    }

    /// `shutdown()`: closes the socket without a QUIT.
    pub fn shutdown(&mut self) {
        if let Some(socket) = self.socket.as_mut() {
            socket.shutdown();
        }
    }

    /// Whether the socket is open: [`Connection::shutdown`] and a timeout close it.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.socket.as_ref().is_some_and(|s| s.stream.is_some())
    }

    /// A clone of the socket for `shutdown(SHUT_RDWR)` from another thread (Pietto's control
    /// thread calls `MySQLConnection.shutdown()` while the data thread may be blocked on it).
    #[must_use]
    pub fn shutdown_handle(&self) -> Option<TcpStream> {
        self.socket
            .as_ref()?
            .stream
            .as_ref()?
            .tcp()
            .try_clone()
            .ok()
    }

    /// `close()`: a QUIT when no result is unread (errors swallowed), then the socket closes.
    pub fn close(&mut self) {
        if self.socket.is_none() {
            return;
        }
        if self.handle_unread_result().is_ok() {
            let _ = self.send(&[QUIT], Some(0), self.write_timeout);
        }
        self.close_socket();
        self.handshake = None;
    }
}

fn read_timeout_error() -> MyError {
    error(
        "ReadTimeoutError",
        3024,
        "\n    The Read Operation timed out. As a consequence the current connection has been closed to avoid\n    any unstable behaviour, consider using the reconnect() option and continue with the current\n    session's workflow.\n    ",
    )
}

fn write_timeout_error() -> MyError {
    error(
        "WriteTimeoutError",
        3024,
        "\n    The Write Operation timed out. As a consequence the current connection has been closed to avoid\n    any unstable behaviour, consider using the reconnect() option to continue with the current\n    session's workflow.\n    ",
    )
}

/// `MySQLCursor` (unbuffered, tuples) over a [`Connection`] passed per call.
#[derive(Clone, Debug)]
pub struct Cursor {
    read_timeout: Option<u64>,
    write_timeout: Option<u64>,
    description: Option<Vec<Field>>,
    executed: bool,
    nextrow: (Option<Row>, Option<Status>),
    rowcount: i64,
    warning_count: u16,
    closed: bool,
}

impl Cursor {
    fn new(read_timeout: Option<u64>, write_timeout: Option<u64>) -> Self {
        Self {
            read_timeout,
            write_timeout,
            description: None,
            executed: false,
            nextrow: (None, None),
            rowcount: -1,
            warning_count: 0,
            closed: false,
        }
    }

    /// `description` (`None` without a result set).
    #[must_use]
    pub fn description(&self) -> Option<&[Field]> {
        self.description.as_deref()
    }

    /// `warning_count`.
    #[must_use]
    pub fn warning_count(&self) -> u16 {
        self.warning_count
    }

    fn reset(&mut self) {
        self.rowcount = -1;
        self.nextrow = (None, None);
        self.warning_count = 0;
        self.description = None;
        self.executed = false;
    }

    fn handle_eof(&mut self, eof: &Status) {
        self.nextrow = (None, None);
        self.warning_count = eof.warning_count();
    }

    /// `execute(operation, params)` with format (`%s`) parameters.
    ///
    /// # Errors
    /// `ProgrammingError` for parameter trouble; the connection's errors.
    pub fn execute(
        &mut self,
        conn: &mut Connection,
        operation: &str,
        params: &[Value],
    ) -> Result<(), MyError> {
        if operation.is_empty() {
            return Ok(());
        }
        if self.closed {
            return Err(error("ProgrammingError", -1, "Cursor is not connected"));
        }
        conn.handle_unread_result()?;
        self.reset();
        let mut stmt = operation.as_bytes().to_vec();
        if !params.is_empty() {
            // Its own failure is the connection's, not one of a parameter.
            let mode = conn.sql_mode()?;
            let processed = (params.iter().map(|p| text_param(p, &mode)))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| {
                    error(
                        "ProgrammingError",
                        -1,
                        format!("Failed processing format-parameters; {}", e.message),
                    )
                })?;
            let mut out = Vec::with_capacity(stmt.len());
            let mut used = 0usize;
            let mut i = 0usize;
            while i < stmt.len() {
                if stmt[i..].starts_with(b"%s") {
                    let value = processed.get(used).ok_or_else(|| {
                        error(
                            "ProgrammingError",
                            -1,
                            "Not enough parameters for the SQL statement",
                        )
                    })?;
                    out.extend_from_slice(value);
                    used += 1;
                    i += 2;
                } else {
                    out.push(stmt[i]);
                    i += 1;
                }
            }
            if used != processed.len() {
                return Err(error(
                    "ProgrammingError",
                    -1,
                    "Not all parameters were used in the SQL statement",
                ));
            }
            stmt = out;
        }
        // shortcut: split_multi_statement(map_results=False) returns the statement
        // unchanged unless it holds a client-side DELIMITER; Pietto's control SQL never does.
        self.executed = true;
        match conn.cmd_query(&stmt, self.read_timeout, self.write_timeout)? {
            QueryResult::Columns(columns) => {
                self.description = Some(columns);
                conn.unread_result = true;
            }
            QueryResult::Status(status @ Status::Ok { .. }) => {
                conn.unread_result = false;
                self.warning_count = status.warning_count();
                if let Status::Ok { affected_rows, .. } = status {
                    self.rowcount = affected_rows.map_or(-1, |n| n as i64);
                }
            }
            QueryResult::Status(Status::Eof { .. }) => {
                return Err(error("InterfaceError", -1, "Invalid result"));
            }
        }
        Ok(())
    }

    fn fetch_row(&mut self, conn: &mut Connection) -> Result<Option<Row>, MyError> {
        if !conn.unread_result {
            return Ok(None);
        }
        let columns = self.description.clone().unwrap_or_default();
        let (row, mut eof) = match std::mem::take(&mut self.nextrow) {
            (None, None) => {
                let (mut rows, eof) = conn.get_rows(Some(1), false, &columns, self.read_timeout)?;
                (rows.pop(), eof)
            }
            next => next,
        };
        if row.as_ref().is_some_and(|r| !r.is_empty()) {
            let (mut rows, next_eof) =
                conn.get_rows(Some(1), false, &columns, self.read_timeout)?;
            self.nextrow = (rows.pop(), next_eof.clone());
            eof = next_eof;
            if let Some(e) = &eof {
                self.handle_eof(e);
            }
            self.rowcount = if self.rowcount == -1 {
                1
            } else {
                self.rowcount + 1
            };
        }
        if let Some(e) = &eof {
            self.handle_eof(e);
        }
        Ok(row)
    }

    /// `fetchone()`.
    ///
    /// # Errors
    /// `InterfaceError` before any execute; the connection's errors.
    pub fn fetchone(&mut self, conn: &mut Connection) -> Result<Option<Row>, MyError> {
        if !self.executed {
            return Err(error("InterfaceError", -1, "No result set to fetch from"));
        }
        self.fetch_row(conn)
    }

    /// `fetchmany(size)`.
    ///
    /// # Errors
    /// As [`Cursor::fetchone`].
    pub fn fetchmany(&mut self, conn: &mut Connection, size: usize) -> Result<Vec<Row>, MyError> {
        if !self.executed {
            return Err(error("InterfaceError", -1, "No result set to fetch from"));
        }
        let mut out = Vec::new();
        let mut cnt = if size == 0 { 1 } else { size };
        while cnt > 0 && conn.unread_result {
            cnt -= 1;
            if let Some(row) = self.fetchone(conn)? {
                out.push(row);
            }
        }
        Ok(out)
    }

    /// `fetchall()`.
    ///
    /// # Errors
    /// As [`Cursor::fetchone`].
    pub fn fetchall(&mut self, conn: &mut Connection) -> Result<Vec<Row>, MyError> {
        if !self.executed {
            return Err(error("InterfaceError", -1, "No result set to fetch from"));
        }
        if !conn.unread_result {
            return Ok(Vec::new());
        }
        let columns = self.description.clone().unwrap_or_default();
        let (mut rows, eof) = conn.get_rows(None, false, &columns, self.read_timeout)?;
        if let Some(first) = self.nextrow.0.take() {
            rows.insert(0, first);
        }
        if let Some(e) = &eof {
            self.handle_eof(e);
        }
        Ok(rows)
    }

    /// `close()`: refuses with an unread result, else detaches.
    ///
    /// # Errors
    /// `InternalError("Unread result found")`.
    pub fn close(&mut self, conn: &mut Connection) -> Result<bool, MyError> {
        if self.closed {
            return Ok(false);
        }
        conn.handle_unread_result()?;
        self.reset();
        self.closed = true;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "conn_tests.rs"]
mod tests;
