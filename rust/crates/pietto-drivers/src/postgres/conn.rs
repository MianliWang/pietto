//! A synchronous PostgreSQL client shaped like psycopg 3.3.9 over libpq 18.6
//! as Pietto's `postgres_rows` route drives it: `psycopg.connect(...,
//! autocommit=True, cursor_factory=RawCursor)`, client-side cursors over
//! fully buffered text results, `cancel_safe`, `close`.
//!
//! The wire traffic is libpq's for the same calls: SSLRequest then TLS,
//! the StartupMessage parameters in libpq's order, SCRAM-SHA-256(-PLUS) only
//! (`require_auth=scram-sha-256`: no password leaves for any other request,
//! and an `AuthenticationOk` or a session before SCRAM finished is refused),
//! `Query` for an execution without parameters, `Parse`/`Bind`/`Describe`/
//! `Execute`/`Sync` with them, `Parse`+`Sync` then `Bind`... for a prepared one
//! (psycopg's `PrepareManager`), `Close` for an evicted name, `Terminate`
//! and a TLS close_notify on close, and the libpq 17+ encrypted cancel
//! connection for `cancel_safe`.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::BytesMut;
use postgres_protocol::IsNull;
use postgres_protocol::authentication::sasl::{ChannelBinding, ScramSha256};
use postgres_protocol::message::backend::{ErrorFields, Header, Message, ParameterStatusBody};
use postgres_protocol::message::frontend;
use rustls::{ClientConnection, StreamOwned};

use super::adapt::{self, Dumped, Param, Tz, Value};
use super::errors::PgError;
use super::preparing::{Key, Outcome, Prepare, PrepareManager};
use super::tls;
use crate::handshake::{Until, handshake, read_tls};

/// The `sslmode` values Pietto passes (`require`, `disable`; `verify-full`
/// when the caller gives a CA file).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SslMode {
    /// No TLS (Pietto allows it on loopback only).
    Disable,
    /// TLS without verification.
    Require,
    /// TLS, chain and host name verified against the CA file.
    VerifyFull,
}

/// The connection keywords of `project_execution_postgres._connect`. The fixed
/// ones are not fields: no CRL, client certificate or key, no GSSAPI, no
/// passfile, `sslcertmode=disable`.
#[derive(Clone, Debug)]
pub struct ConnectParams {
    /// `host`.
    pub host: String,
    /// `port`.
    pub port: u16,
    /// `dbname`.
    pub dbname: String,
    /// `user`.
    pub user: String,
    /// `password`.
    pub password: String,
    /// `sslmode`.
    pub sslmode: SslMode,
    /// `sslrootcert` when it names a real file (only with `VerifyFull`).
    pub ca_file: Option<String>,
    /// `channel_binding=require` (else `disable`).
    pub channel_binding_required: bool,
    /// `require_auth=scram-sha-256` (Pietto always sets it).
    pub require_scram: bool,
    /// `connect_timeout` in seconds (0: none).
    pub connect_timeout: u32,
    /// `options`.
    pub options: String,
    /// `application_name`.
    pub application_name: String,
}

/// `psycopg.pq.TransactionStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionStatus {
    /// 0.
    Idle = 0,
    /// 1.
    Active = 1,
    /// 2.
    InTrans = 2,
    /// 3.
    InError = 3,
    /// 4.
    Unknown = 4,
}

/// `psycopg.pq.ExecStatus` values a result can have here.
pub mod exec_status {
    /// `EMPTY_QUERY`.
    pub const EMPTY_QUERY: i32 = 0;
    /// `COMMAND_OK`.
    pub const COMMAND_OK: i32 = 1;
    /// `TUPLES_OK`.
    pub const TUPLES_OK: i32 = 2;
    /// `COPY_OUT`.
    pub const COPY_OUT: i32 = 3;
    /// `COPY_IN`.
    pub const COPY_IN: i32 = 4;
    /// `FATAL_ERROR`.
    pub const FATAL_ERROR: i32 = 7;
    /// `COPY_BOTH`.
    pub const COPY_BOTH: i32 = 8;
}
use exec_status::*;

/// One `RowDescription` field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// `fname`.
    pub name: String,
    /// `ftype`.
    pub type_oid: u32,
    /// `fsize`.
    pub type_size: i16,
    /// `fmod`.
    pub type_modifier: i32,
}

/// A `PGresult`: fully buffered, cells as the server sent them (text format).
#[derive(Clone, Debug)]
pub struct PgResult {
    /// `status`.
    pub status: i32,
    /// The fields (empty without a `RowDescription`).
    pub fields: Vec<Field>,
    /// The rows; `None` is NULL.
    pub rows: Vec<Vec<Option<Vec<u8>>>>,
    /// `command_status`.
    pub command_status: Option<Vec<u8>>,
    /// The error of a `FATAL_ERROR` result.
    pub error: Option<PgError>,
}

impl PgResult {
    fn new(status: i32) -> Self {
        // libpq's PQcmdStatus is "" for a result without a CommandComplete tag.
        Self {
            status,
            fields: Vec::new(),
            rows: Vec::new(),
            command_status: Some(Vec::new()),
            error: None,
        }
    }

    /// `ntuples`.
    #[must_use]
    pub fn ntuples(&self) -> usize {
        self.rows.len()
    }
}

/// `psycopg.Column` (`cursor.description[i]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// `name`.
    pub name: String,
    /// `type_code`.
    pub type_code: u32,
    /// `display_size`.
    pub display_size: Option<i32>,
    /// `internal_size`.
    pub internal_size: Option<i16>,
    /// `precision`.
    pub precision: Option<i32>,
    /// `scale`.
    pub scale: Option<i32>,
}

impl Column {
    /// `null_ok`: psycopg never knows it.
    #[must_use]
    pub fn null_ok(&self) -> Option<bool> {
        None
    }
}

enum Stream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Stream {
    fn socket(&self) -> &TcpStream {
        match self {
            Stream::Plain(s) => s,
            Stream::Tls(s) => &s.sock,
        }
    }

    /// One read that waits as long as the socket's timeout, or until `deadline`.
    fn read(&mut self, buf: &mut [u8], deadline: Option<Instant>) -> io::Result<usize> {
        match self {
            Stream::Plain(s) => Until(s, deadline).read(buf),
            Stream::Tls(s) => read_tls(s, buf, deadline),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(s) => s.write(buf),
            Stream::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Stream::Plain(s) => s.flush(),
            Stream::Tls(s) => s.flush(),
        }
    }
}

/// What a cancel needs, shared with the thread that cancels.
#[derive(Debug)]
pub struct CancelHandle {
    addr: SocketAddr,
    host: String,
    tls: Option<TlsSetup>,
    pid: i32,
    key: i32,
    closed: Arc<AtomicBool>,
    socket: Mutex<Option<TcpStream>>,
    /// A call on the connection has sent a statement and not read all of its answer.
    waiting: AtomicBool,
    /// The rows of [`Cursor::execute_rows`] are not all read.
    rows_open: AtomicBool,
}

fn operational(message: impl Into<String>) -> PgError {
    PgError::client("OperationalError", message)
}

fn timed_out() -> PgError {
    PgError::client("ConnectionTimeout", "connection timeout expired")
}

fn error_text(fields: &mut ErrorFields<'_>) -> (String, String) {
    use postgres_protocol::message::backend::ErrorField;
    let (mut code, mut severity, mut message) = (String::new(), String::new(), String::new());
    while let Ok(Some(field)) = fallible_next(fields) {
        let field: ErrorField<'_> = field;
        match field.type_() {
            b'C' => code = String::from_utf8_lossy(field.value_bytes()).into_owned(),
            b'S' => severity = String::from_utf8_lossy(field.value_bytes()).into_owned(),
            b'M' => message = String::from_utf8_lossy(field.value_bytes()).into_owned(),
            _ => {}
        }
    }
    (code, format!("{severity}:  {message}"))
}

fn fallible_next<'a>(
    fields: &mut ErrorFields<'a>,
) -> io::Result<Option<postgres_protocol::message::backend::ErrorField<'a>>> {
    use fallible_iterator::FallibleIterator;
    fields.next()
}

/// The deadline of one connection attempt (psycopg's `timeout`, at least 2 s).
fn attempt_timeout(seconds: u32) -> Option<Duration> {
    (seconds > 0).then(|| Duration::from_secs(u64::from(seconds.max(2))))
}

fn remaining(deadline: Option<Instant>) -> Result<Option<Duration>, PgError> {
    match deadline {
        None => Ok(None),
        Some(d) => {
            let left = d.saturating_duration_since(Instant::now());
            if left.is_zero() {
                Err(timed_out())
            } else {
                Ok(Some(left))
            }
        }
    }
}

/// A connection (`psycopg.Connection` with `autocommit=True`).
pub struct Connection {
    stream: Option<Stream>,
    buf: BytesMut,
    parameters: Vec<(String, String)>,
    pid: i32,
    status: TransactionStatus,
    prepared: PrepareManager,
    cancel: Arc<CancelHandle>,
    closed: Arc<AtomicBool>,
    /// The bytes that the values of a result may hold ([`Cursor::execute_within`]).
    most_bytes: Option<usize>,
    /// When a call gives the server up ([`Connection::answer_by`]).
    until: Option<Instant>,
}

/// A row of [`Cursor::execute_rows`] as the server sent it; [`Cursor::value`] and
/// [`Cursor::elements`] load its cells.
#[derive(Debug)]
pub struct Row {
    data: Vec<u8>,
    cells: Vec<Option<Range<usize>>>,
}

impl Row {
    /// The cells of the message that `data` is without its length; `None` for a malformed one.
    fn of(data: Vec<u8>) -> Option<Self> {
        let count = u16::from_be_bytes(data.get(..2)?.try_into().ok()?);
        let mut at = 2;
        let mut cells = Vec::with_capacity(count.into());
        for _ in 0..count {
            let length = i32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?);
            at += 4;
            cells.push(if length == -1 {
                None
            } else {
                let cell = at..at + usize::try_from(length).ok()?;
                data.get(cell.clone())?;
                at = cell.end;
                Some(cell)
            });
        }
        (at == data.len()).then_some(Self { data, cells })
    }

    /// The bytes of the message, as [`Connection::row_size`] tells them.
    #[must_use]
    pub fn size(&self) -> usize {
        self.data.len()
    }

    /// The number of cells.
    #[must_use]
    pub fn width(&self) -> usize {
        self.cells.len()
    }

    /// The text of a cell; `None` is NULL.
    #[must_use]
    pub fn cell(&self, index: usize) -> Option<&[u8]> {
        self.cells.get(index)?.clone().map(|cell| &self.data[cell])
    }
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("pid", &self.pid)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

/// The most bytes that a message of a server states before its AuthenticationOk: libpq's bound for
/// an error, its widest one.
const LOGIN_BYTES: i32 = 30_000;

/// The next message; each read waits as long as the socket's timeout, or until `deadline`. One
/// that states more than `most` bytes fails before it is read or given room.
fn read_message(
    stream: &mut Stream,
    buf: &mut BytesMut,
    deadline: Option<Instant>,
    most: i32,
) -> io::Result<Message> {
    loop {
        if Header::parse(buf)?.is_some_and(|header| header.len() > most) {
            return Err(io::Error::other("invalid message"));
        }
        if let Some(message) = Message::parse(buf)? {
            return Ok(message);
        }
        let mut chunk = [0u8; 16 * 1024];
        let n = stream.read(&mut chunk, deadline)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "server closed the connection unexpectedly",
            ));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

fn io_failed(context: &str, error: &io::Error) -> PgError {
    if matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    ) {
        return timed_out();
    }
    operational(format!("{context}: {error}"))
}

/// TCP connect, then the TLS negotiation of `sslmode`.
fn open_stream(
    addr: SocketAddr,
    host: &str,
    tls: Option<&TlsSetup>,
    deadline: Option<Instant>,
) -> Result<Stream, PgError> {
    let mut tcp = match remaining(deadline)? {
        Some(left) => TcpStream::connect_timeout(&addr, left),
        None => TcpStream::connect(addr),
    }
    .map_err(|e| {
        io_failed(
            &format!(
                "connection failed: connection to server at \"{}\", port {} failed",
                addr.ip(),
                addr.port()
            ),
            &e,
        )
    })?;
    let _ = tcp.set_nodelay(true);
    let left = remaining(deadline)?;
    let _ = tcp.set_read_timeout(left);
    let _ = tcp.set_write_timeout(left);
    let Some(config) = tls else {
        return Ok(Stream::Plain(tcp));
    };
    let mut request = BytesMut::new();
    frontend::ssl_request(&mut request);
    tcp.write_all(&request)
        .map_err(|e| io_failed("connection failed", &e))?;
    let mut answer = [0u8; 1];
    tcp.read_exact(&mut answer)
        .map_err(|e| io_failed("connection failed: SSL negotiation", &e))?;
    match answer[0] {
        b'S' => {}
        b'N' => {
            return Err(operational(
                "connection failed: server does not support SSL, but SSL was required",
            ));
        }
        _ => {
            return Err(operational(
                "connection failed: received invalid response to SSL negotiation",
            ));
        }
    }
    let started = (|| {
        let config = tls::client_config(config.ca_file.as_deref())?;
        let name = tls::server_name(host)?;
        ClientConnection::new(config, name)
            .map_err(|e| operational(format!("connection failed: {e}")))
    })();
    let mut client = match started {
        Ok(client) => client,
        Err(error) => {
            // libpq gives up after the server's 'S', before any handshake byte.
            let _ = tcp.shutdown(Shutdown::Both);
            return Err(error);
        }
    };
    handshake(&mut client, &tcp, deadline)
        .map_err(|e| io_failed("connection failed: SSL error", &e))?;
    Ok(Stream::Tls(Box::new(StreamOwned::new(client, tcp))))
}

/// libpq's `pgtls_close` on a failed attempt: close_notify, then the socket.
fn drop_stream(mut stream: Stream) {
    if let Stream::Tls(tls_stream) = &mut stream {
        tls_stream.conn.send_close_notify();
        let _ = tls_stream.flush();
    }
    let _ = stream.socket().shutdown(Shutdown::Both);
}

/// The TLS settings of `sslmode`: `ca_file` `None` for `require`.
#[derive(Clone, Debug)]
struct TlsSetup {
    ca_file: Option<String>,
}

fn resolve(host: &str, port: u16) -> Result<Vec<SocketAddr>, PgError> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    (host, port)
        .to_socket_addrs()
        .map(Iterator::collect)
        .map_err(|e| {
            operational(format!(
                "connection failed: could not translate host name \"{host}\" to address: {e}"
            ))
        })
}

impl Connection {
    /// `psycopg.connect(...)`: one attempt per resolved address, each under
    /// the connect timeout; the last failure's class wins.
    ///
    /// # Errors
    /// `OperationalError` (no SQLSTATE) for any refused or failed attempt,
    /// `ConnectionTimeout` for an attempt past its deadline.
    pub fn connect(params: &ConnectParams) -> Result<Self, PgError> {
        let tls = match params.sslmode {
            SslMode::Disable => None,
            SslMode::Require => Some(TlsSetup { ca_file: None }),
            SslMode::VerifyFull => Some(TlsSetup {
                ca_file: params.ca_file.clone(),
            }),
        };
        let mut errors = Vec::new();
        for addr in resolve(&params.host, params.port)? {
            let deadline = attempt_timeout(params.connect_timeout).map(|t| Instant::now() + t);
            match Self::attempt(params, addr, tls.as_ref(), deadline) {
                Ok(connection) => return Ok(connection),
                Err(error) => errors.push(error),
            }
        }
        let count = errors.len();
        let mut last = errors
            .pop()
            .unwrap_or_else(|| operational("connection failed: no address"));
        if count > 1 {
            last.message += "\nMultiple connection attempts failed.";
        }
        Err(last)
    }

    fn attempt(
        params: &ConnectParams,
        addr: SocketAddr,
        tls: Option<&TlsSetup>,
        deadline: Option<Instant>,
    ) -> Result<Self, PgError> {
        let mut stream = open_stream(addr, &params.host, tls, deadline)?;
        match Self::startup(params, addr, tls, deadline, &mut stream) {
            Ok(connection) => Ok(connection.with_stream(stream)),
            Err(error) => {
                drop_stream(stream);
                Err(error)
            }
        }
    }

    fn with_stream(mut self, stream: Stream) -> Self {
        if let Ok(mut socket) = self.cancel.socket.lock() {
            *socket = stream.socket().try_clone().ok();
        }
        self.stream = Some(stream);
        self
    }

    fn startup(
        params: &ConnectParams,
        addr: SocketAddr,
        tls: Option<&TlsSetup>,
        deadline: Option<Instant>,
        stream: &mut Stream,
    ) -> Result<Self, PgError> {
        let tls_in_use = tls.is_some();
        let mut out = BytesMut::new();
        let mut startup: Vec<(&str, &str)> =
            vec![("user", &params.user), ("database", &params.dbname)];
        if !params.options.is_empty() {
            startup.push(("options", &params.options));
        }
        if !params.application_name.is_empty() {
            startup.push(("application_name", &params.application_name));
        }
        frontend::startup_message(startup, &mut out).map_err(|e| operational(e.to_string()))?;
        let failed = |e: io::Error| io_failed("connection failed", &e);
        stream
            .write_all(&out)
            .and_then(|()| stream.flush())
            .map_err(failed)?;
        let mut buf = BytesMut::new();
        let mut scram: Option<ScramSha256> = None;
        let (mut scram_done, mut authenticated) = (false, false);
        let mut parameters = Vec::new();
        let (mut pid, mut key) = (0, 0);
        let refuse = |what: &str| {
            operational(format!(
                "connection failed: authentication method requirement \"scram-sha-256\" failed: server {what}"
            ))
        };
        loop {
            let most = if authenticated { i32::MAX } else { LOGIN_BYTES };
            let message = read_message(stream, &mut buf, deadline, most).map_err(failed)?;
            out.clear();
            match message {
                Message::AuthenticationOk => {
                    if params.require_scram && !scram_done {
                        return Err(refuse("did not complete authentication"));
                    }
                    authenticated = true;
                }
                // A server that skips the login has proved nothing.
                Message::ParameterStatus(_)
                | Message::BackendKeyData(_)
                | Message::ReadyForQuery(_)
                    if !authenticated =>
                {
                    return Err(refuse("did not complete authentication"));
                }
                Message::AuthenticationCleartextPassword if params.require_scram => {
                    return Err(refuse("requested a cleartext password"));
                }
                Message::AuthenticationMd5Password(_) if params.require_scram => {
                    return Err(refuse("requested a hashed password"));
                }
                Message::AuthenticationGss
                | Message::AuthenticationSspi
                | Message::AuthenticationKerberosV5 => {
                    return Err(refuse("requested GSSAPI or SSPI authentication"));
                }
                Message::AuthenticationCleartextPassword
                | Message::AuthenticationMd5Password(_) => {
                    return Err(operational(
                        "connection failed: password authentication is not supported",
                    ));
                }
                Message::AuthenticationSasl(body) => {
                    use fallible_iterator::FallibleIterator;
                    let mut mechanisms = body.mechanisms();
                    let (mut plain, mut plus) = (false, false);
                    while let Some(m) = mechanisms.next().map_err(failed)? {
                        plain |= m == "SCRAM-SHA-256";
                        plus |= m == "SCRAM-SHA-256-PLUS";
                    }
                    if plus && !tls_in_use {
                        return Err(operational(
                            "connection failed: server offered SCRAM-SHA-256-PLUS authentication over a non-SSL connection",
                        ));
                    }
                    let use_plus = plus && tls_in_use && params.channel_binding_required;
                    if params.channel_binding_required && !use_plus {
                        return Err(operational(
                            "connection failed: channel binding is required, but server did not offer an authentication method that supports channel binding",
                        ));
                    }
                    if !use_plus && !plain {
                        return Err(operational(
                            "connection failed: none of the server's SASL authentication mechanisms are supported",
                        ));
                    }
                    let binding = if use_plus {
                        let Stream::Tls(tls_stream) = &*stream else {
                            return Err(operational("connection failed: no TLS"));
                        };
                        let cert = tls_stream
                            .conn
                            .peer_certificates()
                            .and_then(|c| c.first())
                            .ok_or_else(|| {
                                operational("connection failed: no server certificate")
                            })?;
                        ChannelBinding::tls_server_end_point(tls::server_end_point(cert)?)
                    } else {
                        // libpq's "y,," needs channel_binding=prefer, which Pietto never sets.
                        ChannelBinding::unrequested()
                    };
                    let mechanism = if use_plus {
                        "SCRAM-SHA-256-PLUS"
                    } else {
                        "SCRAM-SHA-256"
                    };
                    let state = ScramSha256::new(params.password.as_bytes(), binding);
                    frontend::sasl_initial_response(mechanism, state.message(), &mut out)
                        .map_err(failed)?;
                    scram = Some(state);
                }
                Message::AuthenticationSaslContinue(body) => {
                    let state = scram.as_mut().ok_or_else(|| {
                        operational("connection failed: unexpected SASL continue")
                    })?;
                    state
                        .update(body.data())
                        .map_err(|e| operational(format!("connection failed: {e}")))?;
                    frontend::sasl_response(state.message(), &mut out).map_err(failed)?;
                }
                Message::AuthenticationSaslFinal(body) => {
                    let state = scram
                        .as_mut()
                        .ok_or_else(|| operational("connection failed: unexpected SASL final"))?;
                    state.finish(body.data()).map_err(|_| {
                        operational("connection failed: incorrect server signature")
                    })?;
                    scram_done = true;
                }
                Message::ParameterStatus(body) => {
                    let (name, value) =
                        (body.name().map_err(failed)?, body.value().map_err(failed)?);
                    parameters.retain(|(n, _): &(String, String)| n != name);
                    parameters.push((name.to_owned(), value.to_owned()));
                }
                Message::BackendKeyData(body) => {
                    pid = body.process_id();
                    key = body.secret_key();
                }
                Message::ReadyForQuery(body) => {
                    let closed = Arc::new(AtomicBool::new(false));
                    let _ = stream.socket().set_read_timeout(None);
                    let _ = stream.socket().set_write_timeout(None);
                    return Ok(Self {
                        stream: None,
                        buf,
                        parameters,
                        pid,
                        status: status_of(body.status()),
                        prepared: PrepareManager::default(),
                        cancel: Arc::new(CancelHandle {
                            addr,
                            host: params.host.clone(),
                            tls: tls.cloned(),
                            pid,
                            key,
                            closed: closed.clone(),
                            socket: Mutex::new(None),
                            waiting: AtomicBool::new(false),
                            rows_open: AtomicBool::new(false),
                        }),
                        closed,
                        most_bytes: None,
                        until: None,
                    });
                }
                Message::ErrorResponse(body) => {
                    let (_, text) = error_text(&mut body.fields());
                    return Err(operational(format!("connection failed: {text}")));
                }
                Message::NoticeResponse(_) => {}
                _ => {
                    return Err(operational(
                        "connection failed: unexpected message from server during startup",
                    ));
                }
            }
            if !out.is_empty() {
                stream
                    .write_all(&out)
                    .and_then(|()| stream.flush())
                    .map_err(failed)?;
            }
        }
    }

    /// `connection.closed` (`pgconn.status == BAD`).
    #[must_use]
    pub fn closed(&self) -> bool {
        self.stream.is_none()
    }

    /// `connection.info.backend_pid`.
    #[must_use]
    pub fn backend_pid(&self) -> i32 {
        self.pid
    }

    /// `connection.info.transaction_status`.
    #[must_use]
    pub fn transaction_status(&self) -> TransactionStatus {
        if self.stream.is_none() {
            TransactionStatus::Unknown
        } else {
            self.status
        }
    }

    /// `connection.info.parameter_status(name)`.
    #[must_use]
    pub fn parameter_status(&self, name: &str) -> Option<&str> {
        self.parameters
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The handle `cancel_safe` needs, for another thread.
    #[must_use]
    pub fn cancel_handle(&self) -> Arc<CancelHandle> {
        self.cancel.clone()
    }

    /// From here on a call that waits for the server at `until` gives it up and closes the
    /// connection.
    pub fn answer_by(&mut self, until: Instant) {
        self.until = Some(until);
    }

    /// The zone psycopg's `get_tzinfo` reads from `TimeZone`.
    #[must_use]
    pub fn timezone(&self) -> Tz {
        // psycopg's `_timezones` maps None and "UTC" to `timezone.utc`, other names to ZoneInfo.
        match self.parameter_status("TimeZone") {
            None | Some("UTC") => Tz::Utc,
            Some(zone) => Tz::Zone(zone.to_owned()),
        }
    }

    /// `connection.close()` (`pgconn.finish()`): `Terminate`, TLS close_notify, socket closed.
    pub fn close(&mut self) {
        if let Some(mut stream) = self.release() {
            let mut out = BytesMut::new();
            frontend::terminate(&mut out);
            let _ = stream.write_all(&out);
            if let Stream::Tls(tls_stream) = &mut stream {
                tls_stream.conn.send_close_notify();
            }
            let _ = stream.flush();
            let _ = stream.socket().shutdown(Shutdown::Both);
        }
    }

    fn lost(&mut self, error: &io::Error) -> PgError {
        self.release();
        operational(format!("consuming input failed: {error}"))
    }

    /// Takes the stream out of the connection and its handle, whose own descriptor would hold the
    /// socket open: the server hears of the end once the stream is dropped.
    fn release(&mut self) -> Option<Stream> {
        self.closed.store(true, Ordering::SeqCst);
        if let Ok(mut socket) = self.cancel.socket.lock() {
            *socket = None;
        }
        self.stream.take()
    }

    pub(crate) fn send(&mut self, out: &BytesMut) -> Result<(), PgError> {
        let Some(stream) = self.stream.as_mut() else {
            return Err(operational("the connection is closed"));
        };
        self.cancel.waiting.store(true, Ordering::SeqCst);
        if let Err(error) = stream.write_all(out).and_then(|()| stream.flush()) {
            self.cancel.waiting.store(false, Ordering::SeqCst);
            self.release();
            return Err(operational(format!("sending query failed: {error}")));
        }
        self.status = TransactionStatus::Active;
        Ok(())
    }

    fn set_parameter(&mut self, body: &ParameterStatusBody) {
        if let (Ok(name), Ok(value)) = (body.name(), body.value()) {
            let (name, value) = (name.to_owned(), value.to_owned());
            self.parameters.retain(|(n, _)| *n != name);
            self.parameters.push((name, value));
        }
    }

    /// Reads until `count` bytes of the answer are at hand.
    fn fill(&mut self, count: usize) -> Result<(), PgError> {
        while self.buf.len() < count {
            let mut chunk = [0u8; 16 * 1024];
            let n = self.read(&mut chunk)?;
            self.buf.extend_from_slice(&chunk[..n]);
        }
        Ok(())
    }

    /// One read of the open answer. A connection that fails has none any more.
    fn read(&mut self, into: &mut [u8]) -> Result<usize, PgError> {
        let Some(stream) = self.stream.as_mut() else {
            return Err(operational("the connection is closed"));
        };
        let error = match stream.read(into, self.until) {
            Ok(0) => io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "server closed the connection unexpectedly",
            ),
            // Another thread reads too once it has given the connection up.
            Ok(_) if self.closed.load(Ordering::SeqCst) => io::ErrorKind::ConnectionAborted.into(),
            Ok(n) => return Ok(n),
            Err(error) => error,
        };
        self.end_rows();
        Err(self.lost(&error))
    }

    fn end_rows(&self) {
        self.cancel.rows_open.store(false, Ordering::SeqCst);
        self.cancel.waiting.store(false, Ordering::SeqCst);
    }

    /// Whether the server still sends the rows of [`Cursor::execute_rows`]. No other statement
    /// runs until then.
    #[must_use]
    pub fn rows_open(&self) -> bool {
        self.cancel.rows_open.load(Ordering::SeqCst)
    }

    /// The bytes of the next row of [`Cursor::execute_rows`], before any of them is held; `None`
    /// at the end of the rows.
    ///
    /// # Errors
    /// The server's, after which the rows have ended; the connection's.
    pub fn row_size(&mut self) -> Result<Option<usize>, PgError> {
        let mut failed = None;
        while self.rows_open() {
            // A server that ends the session says why before it closes the connection.
            if let Err(lost) = self.fill(5) {
                return Err(failed.unwrap_or(lost));
            }
            let length = [self.buf[1], self.buf[2], self.buf[3], self.buf[4]];
            let length = u32::from_be_bytes(length) as usize;
            if self.buf[0] == b'D' {
                let size = length.checked_sub(4);
                return Ok(Some(size.ok_or_else(|| operational("invalid message"))?));
            }
            if let Err(lost) = self.fill(length.saturating_add(1)) {
                return Err(failed.unwrap_or(lost));
            }
            match Message::parse(&mut self.buf) {
                Ok(Some(Message::ReadyForQuery(body))) => {
                    self.status = status_of(body.status());
                    self.end_rows();
                }
                Ok(Some(Message::ErrorResponse(body))) => {
                    let (code, text) = error_text(&mut body.fields());
                    failed.get_or_insert(PgError::from_server(&code, text));
                }
                Ok(Some(Message::ParameterStatus(body))) => self.set_parameter(&body),
                Ok(_) => {}
                Err(error) => {
                    self.end_rows();
                    let lost = self.lost(&error);
                    return Err(failed.unwrap_or(lost));
                }
            }
        }
        failed.map_or(Ok(None), Err)
    }

    /// The next row, whose size [`Self::row_size`] told.
    ///
    /// # Errors
    /// The connection's; `OperationalError` for a message that is no row.
    pub fn row(&mut self) -> Result<Row, PgError> {
        let Some(size) = self.row_size()? else {
            return Err(operational("the rows have ended"));
        };
        let _ = self.buf.split_to(5);
        // The room of the row alone, which it gives back when it is dropped.
        let mut data = vec![0; size];
        let mut at = size.min(self.buf.len());
        data[..at].copy_from_slice(&self.buf.split_to(at));
        while at < size {
            at += self.read(&mut data[at..])?;
        }
        Row::of(data).ok_or_else(|| operational("invalid message"))
    }

    /// Ends rows that nobody reads any more, and tells whether there were any: the statement is
    /// canceled, and what the server has sent of it is read and dropped. A server that has not
    /// ended it within `wait` loses the connection.
    pub fn stop_rows(&mut self, wait: Duration) -> bool {
        if !self.rows_open() {
            return false;
        }
        let until = Instant::now() + wait;
        let before = self.until;
        self.until = Some(before.map_or(until, |before| before.min(until)));
        // Without a cancel the statement runs to its end, or to the end of the wait.
        let _ = self.cancel.cancel_safe(wait);
        while let Ok(Some(size)) = self.row_size() {
            if self.skip(size + 5).is_err() {
                break;
            }
        }
        self.until = before;
        true
    }

    fn skip(&mut self, mut size: usize) -> Result<(), PgError> {
        loop {
            let held = size.min(self.buf.len());
            let _ = self.buf.split_to(held);
            size -= held;
            if size == 0 {
                return Ok(());
            }
            self.fill(1)?;
        }
    }

    /// Every result until `ReadyForQuery` (`generators.execute`).
    pub(crate) fn results(&mut self) -> Result<Vec<PgResult>, PgError> {
        let results = self.read_results(false);
        self.cancel.waiting.store(false, Ordering::SeqCst);
        results
    }

    /// With `rows` it stops where the first row can come, which opens them ([`Self::row_size`]).
    fn read_results(&mut self, rows: bool) -> Result<Vec<PgResult>, PgError> {
        let mut results = Vec::new();
        let mut current: Option<PgResult> = None;
        let mut held = 0;
        loop {
            let Some(stream) = self.stream.as_mut() else {
                return Err(operational("the connection is closed"));
            };
            let message = match read_message(stream, &mut self.buf, self.until, i32::MAX) {
                Ok(m) => m,
                // A server error then the close (a FATAL such as 57P01): libpq
                // returns the error result and the connection is BAD.
                Err(e) if results.iter().any(|r: &PgResult| r.status == FATAL_ERROR) => {
                    let _ = self.lost(&e);
                    return Ok(results);
                }
                Err(e) => return Err(self.lost(&e)),
            };
            match message {
                Message::ParseComplete
                | Message::BindComplete
                | Message::CloseComplete
                | Message::NoticeResponse(_) => {}
                Message::ParameterDescription(_) | Message::NotificationResponse(_) => {}
                Message::ParameterStatus(body) => self.set_parameter(&body),
                Message::RowDescription(body) => {
                    use fallible_iterator::FallibleIterator;
                    let mut result = PgResult::new(TUPLES_OK);
                    let mut fields = body.fields();
                    while let Ok(Some(f)) = fields.next() {
                        result.fields.push(Field {
                            name: f.name().to_owned(),
                            type_oid: f.type_oid(),
                            type_size: f.type_size(),
                            type_modifier: f.type_modifier(),
                        });
                    }
                    if rows {
                        self.cancel.rows_open.store(true, Ordering::SeqCst);
                        results.push(result);
                        return Ok(results);
                    }
                    current = Some(result);
                }
                Message::NoData => current = Some(PgResult::new(COMMAND_OK)),
                Message::DataRow(body) => {
                    use fallible_iterator::FallibleIterator;
                    let buffer = body.buffer();
                    let mut row = Vec::new();
                    let mut ranges = body.ranges();
                    let result = current.get_or_insert_with(|| PgResult::new(TUPLES_OK));
                    held += buffer.len();
                    if self.most_bytes.is_some_and(|most| held > most) {
                        // The rest of the result is read and dropped: the session stays usable.
                        result.rows = Vec::new();
                        result.status = FATAL_ERROR;
                        result.error = Some(PgError::client(RESULT_SIZE, "too large a result"));
                        continue;
                    }
                    while let Ok(Some(range)) = ranges.next() {
                        row.push(range.map(|r| buffer[r].to_vec()));
                    }
                    result.rows.push(row);
                }
                Message::CommandComplete(body) => {
                    let mut result = current.take().unwrap_or_else(|| PgResult::new(COMMAND_OK));
                    result.command_status = Some(
                        body.tag()
                            .map(|t| t.as_bytes().to_vec())
                            .unwrap_or_default(),
                    );
                    results.push(result);
                }
                Message::EmptyQueryResponse => {
                    current = None;
                    results.push(PgResult::new(EMPTY_QUERY));
                }
                Message::ErrorResponse(body) => {
                    let (code, text) = error_text(&mut body.fields());
                    let mut result = PgResult::new(FATAL_ERROR);
                    result.error = Some(PgError::from_server(&code, text));
                    current = None;
                    results.push(result);
                }
                Message::CopyInResponse(_) => results.push(PgResult::new(COPY_IN)),
                Message::CopyOutResponse(_) => results.push(PgResult::new(COPY_OUT)),
                Message::ReadyForQuery(body) => {
                    self.status = status_of(body.status());
                    // A `Describe` without `Execute` (`PQdescribePrepared`):
                    // a COMMAND_OK result carrying the row description.
                    if let Some(mut described) = current.take() {
                        described.status = COMMAND_OK;
                        results.push(described);
                    }
                    return Ok(results);
                }
                _ => {}
            }
        }
    }

    /// `_deallocate(name)` for the manager's pending maintenance.
    fn maintain(&mut self) -> Result<(), PgError> {
        for flush in self.prepared.take_flush() {
            let mut out = BytesMut::new();
            match flush {
                Some(name) => {
                    frontend::close(b'S', &name, &mut out)
                        .map_err(|e| operational(e.to_string()))?;
                    frontend::sync(&mut out);
                }
                None => frontend::query("DEALLOCATE ALL", &mut out)
                    .map_err(|e| operational(e.to_string()))?,
            }
            self.send(&out)?;
            let results = self.results()?;
            match results.last() {
                None => {
                    return Err(PgError::client(
                        "InternalError",
                        "no result from deallocate command",
                    ));
                }
                Some(r) if r.status == FATAL_ERROR => {
                    return Err(r.error.clone().unwrap_or_else(|| operational("error")));
                }
                Some(r) if r.status != COMMAND_OK => {
                    return Err(PgError::client(
                        "InterfaceError",
                        "unexpected result from sending closing prepared statement message",
                    ));
                }
                Some(_) => {}
            }
        }
        Ok(())
    }
}

fn status_of(byte: u8) -> TransactionStatus {
    match byte {
        b'I' => TransactionStatus::Idle,
        b'T' => TransactionStatus::InTrans,
        b'E' => TransactionStatus::InError,
        _ => TransactionStatus::Unknown,
    }
}

/// libpq's `PQsendQueryGuts` messages: `Parse` (when `parse`), `Bind`,
/// `Describe` portal, `Execute`, `Sync`; text results.
fn extended(
    out: &mut BytesMut,
    statement: &str,
    sql: &str,
    params: &[Dumped],
    parse: bool,
) -> Result<(), PgError> {
    let failed = |e: io::Error| operational(e.to_string());
    if parse {
        frontend::parse(statement, sql, params.iter().map(|p| p.oid), out).map_err(failed)?;
    }
    let values: Vec<Option<&[u8]>> = params.iter().map(|p| p.data.as_deref()).collect();
    frontend::bind(
        "",
        statement,
        params.iter().map(|p| p.format),
        values,
        |value, buf| match value {
            Some(bytes) => {
                buf.extend_from_slice(bytes);
                Ok(IsNull::No)
            }
            None => Ok(IsNull::Yes),
        },
        [0i16],
        out,
    )
    .map_err(|_| operational("bind failed"))?;
    frontend::describe(b'P', "", out).map_err(failed)?;
    frontend::execute("", 0, out).map_err(failed)?;
    frontend::sync(out);
    Ok(())
}

impl CancelHandle {
    /// `connection.cancel_safe(timeout=...)`: a no-op on a closed connection;
    /// else a new connection to the same address, TLS as the original, then
    /// `CancelRequest`, waiting for the server to close it.
    ///
    /// # Errors
    /// `CancellationTimeout` past `timeout`, `OperationalError` when the
    /// cancel connection fails.
    pub fn cancel_safe(&self, timeout: Duration) -> Result<(), PgError> {
        if self.closed.load(Ordering::SeqCst) {
            return Ok(());
        }
        let deadline = Some(Instant::now() + timeout);
        let expired = |e: PgError| {
            if e.class == "ConnectionTimeout" {
                PgError::client("CancellationTimeout", "cancellation timeout expired")
            } else {
                PgError::client(
                    "OperationalError",
                    format!("cancellation failed: {}", e.message),
                )
            }
        };
        let mut stream =
            open_stream(self.addr, &self.host, self.tls.as_ref(), deadline).map_err(expired)?;
        let mut out = BytesMut::new();
        frontend::cancel_request(self.pid, self.key, &mut out);
        stream
            .write_all(&out)
            .and_then(|()| stream.flush())
            .map_err(|e| expired(io_failed("cancellation failed", &e)))?;
        let mut sink = [0u8; 64];
        loop {
            match stream.read(&mut sink, deadline) {
                Ok(0) => return Ok(()),
                Ok(_) => {}
                // A TLS peer that closes without close_notify is still a close.
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
                Err(e) => return Err(expired(io_failed("cancellation failed", &e))),
            }
        }
    }

    /// Whether a call on the connection waits for the server at this moment.
    #[must_use]
    pub fn waiting(&self) -> bool {
        self.waiting.load(Ordering::SeqCst)
    }

    /// Give the connection up from another thread: a call that waits for the server fails, and so
    /// does every later one.
    ///
    /// A server that sends rows which nobody reads waits in its send, where it heeds neither a
    /// cancel nor a closed connection. So what it still sends is read and dropped, until it ends
    /// or pauses.
    pub fn give_up(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Ok(guard) = self.socket.lock()
            && let Some(mut socket) = guard.as_ref()
        {
            if self.rows_open.load(Ordering::SeqCst) && socket.set_read_timeout(Some(PAUSE)).is_ok()
            {
                let _ = socket.shutdown(Shutdown::Write);
                let (since, mut dropped) = (Instant::now(), [0; 64 * 1024]);
                while since.elapsed() < DROPPING && matches!(socket.read(&mut dropped), Ok(1..)) {}
            }
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

/// How long [`CancelHandle::give_up`] waits for more of the rows, and how long it drops them.
const PAUSE: Duration = Duration::from_millis(100);
const DROPPING: Duration = Duration::from_millis(500);

/// The class of the error of a result that [`Cursor::execute_within`] does not hold.
pub const RESULT_SIZE: &str = "ResultSizeError";

/// A `psycopg.RawCursor` on a connection: results are fully buffered at
/// `execute`, rows are loaded from text when fetched.
#[derive(Debug, Default)]
pub struct Cursor {
    results: Vec<PgResult>,
    pos: usize,
    closed: bool,
    tz: Option<Tz>,
}

impl Cursor {
    /// `connection.cursor()`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `cursor.close()`.
    pub fn close(&mut self) {
        self.closed = true;
    }

    /// `cursor.closed`.
    #[must_use]
    pub fn closed(&self) -> bool {
        self.closed
    }

    /// `cursor.execute(sql, params, prepare=prepare)`.
    ///
    /// # Errors
    /// The psycopg exception: a dumper's, the server's (class by SQLSTATE),
    /// or the connection's.
    pub fn execute(
        &mut self,
        conn: &mut Connection,
        sql: &str,
        params: Option<&[Param]>,
        prepare: Option<bool>,
    ) -> Result<(), PgError> {
        self.run(conn, sql, params, prepare, false)?;
        conn.maintain()
    }

    /// [`Self::execute`] of a query whose rows are read one by one ([`Connection::row_size`],
    /// [`Connection::row`]) while the server sends them: none is held here. The connection runs
    /// nothing else until they end.
    ///
    /// # Errors
    /// As [`Self::execute`]'s; what the server meets later comes with the rows.
    pub fn execute_rows(
        &mut self,
        conn: &mut Connection,
        sql: &str,
        params: Option<&[Param]>,
        prepare: Option<bool>,
    ) -> Result<(), PgError> {
        self.run(conn, sql, params, prepare, true)
    }

    fn run(
        &mut self,
        conn: &mut Connection,
        sql: &str,
        params: Option<&[Param]>,
        prepare: Option<bool>,
        rows: bool,
    ) -> Result<(), PgError> {
        if conn.stream.is_none() {
            return Err(operational("the connection is closed"));
        }
        if self.closed {
            return Err(PgError::client("InterfaceError", "the cursor is closed"));
        }
        if conn.rows_open() {
            return Err(operational("another command is already in progress"));
        }
        self.results.clear();
        self.pos = 0;
        let dumped: Vec<Dumped> = params
            .unwrap_or(&[])
            .iter()
            .map(adapt::dump)
            .collect::<Result<_, _>>()?;
        let key: Key = (
            sql.as_bytes().to_vec(),
            dumped.iter().map(|d| d.oid).collect(),
        );
        let (prep, name) = conn.prepared.get(&key, prepare);
        let mut out = BytesMut::new();
        if prep == Prepare::No {
            if dumped.is_empty() {
                frontend::query(sql, &mut out).map_err(|e| operational(e.to_string()))?;
            } else {
                extended(&mut out, "", sql, &dumped, true)?;
            }
        } else {
            if prep == Prepare::Should {
                frontend::parse(&name, sql, dumped.iter().map(|d| d.oid), &mut out)
                    .map_err(|e| operational(e.to_string()))?;
                frontend::sync(&mut out);
                conn.send(&out)?;
                out.clear();
                for result in conn.results()? {
                    if result.status == FATAL_ERROR {
                        return Err(result.error.unwrap_or_else(|| operational("error")));
                    }
                }
            }
            extended(&mut out, &name, sql, &dumped, false)?;
        }
        conn.send(&out)?;
        let added = conn.prepared.maybe_add_to_cache(&key, prep, &name);
        let results = if rows {
            let results = conn.read_results(true);
            if !conn.rows_open() {
                conn.end_rows();
            }
            results?
        } else {
            conn.results()?
        };
        if added {
            let outcomes: Vec<Outcome<'_>> = results
                .iter()
                .map(|r| Outcome {
                    status: r.status,
                    command_status: r.command_status.as_deref(),
                })
                .collect();
            conn.prepared.validate(&key, prep, &outcomes);
        }
        if results.is_empty() {
            return Err(PgError::client(
                "InternalError",
                "got no result from the query",
            ));
        }
        for result in &results {
            match result.status {
                TUPLES_OK | COMMAND_OK | EMPTY_QUERY | COPY_BOTH => {}
                FATAL_ERROR => {
                    return Err(result.error.clone().unwrap_or_else(|| operational("error")));
                }
                COPY_IN | COPY_OUT => {
                    return Err(PgError::client(
                        "ProgrammingError",
                        "COPY cannot be used with this method; use copy() instead",
                    ));
                }
                _ => return Err(PgError::client("InternalError", "unexpected result status")),
            }
        }
        self.results = results;
        self.tz = Some(conn.timezone());
        Ok(())
    }

    /// A cell of a row of [`Self::execute_rows`], loaded as [`adapt::load_stored`] does.
    ///
    /// # Errors
    /// A loader's.
    pub fn value(&self, row: &Row, index: usize) -> Result<Value, PgError> {
        match row.cell(index) {
            None => Ok(Value::None),
            Some(data) => adapt::load_stored(self.type_oid(index)?, data, self.tz()),
        }
    }

    /// The elements of a cell that holds an array of one dimension; `None` for NULL.
    ///
    /// # Errors
    /// `DataError` for a cell that holds none.
    pub fn elements<'a>(
        &'a self,
        row: &'a Row,
        index: usize,
    ) -> Result<Option<adapt::Elements<'a>>, PgError> {
        (row.cell(index))
            .map(|data| adapt::elements(self.type_oid(index)?, data, self.tz()))
            .transpose()
    }

    fn type_oid(&self, index: usize) -> Result<u32, PgError> {
        let field = self.pgresult().and_then(|result| result.fields.get(index));
        field
            .map(|field| field.type_oid)
            .ok_or_else(|| PgError::client("ProgrammingError", "no result available"))
    }

    fn tz(&self) -> &Tz {
        self.tz.as_ref().unwrap_or(&Tz::Utc)
    }

    /// [`Self::execute`] without a parameter, whose result is held to `most` bytes; the row that
    /// passes them is the last one held.
    ///
    /// # Errors
    /// As [`Self::execute`]'s; [`RESULT_SIZE`] for a larger result, with the session as usable as
    /// after a result.
    pub fn execute_within(
        &mut self,
        conn: &mut Connection,
        sql: &str,
        most: usize,
    ) -> Result<(), PgError> {
        conn.most_bytes = Some(most);
        let ran = self.execute(conn, sql, None, None);
        conn.most_bytes = None;
        ran
    }

    /// `cursor.pgresult`.
    #[must_use]
    pub fn pgresult(&self) -> Option<&PgResult> {
        self.results.first()
    }

    /// `cursor.description` (`None` without a `RowDescription`).
    #[must_use]
    pub fn description(&self) -> Option<Vec<Column>> {
        let result = self.pgresult()?;
        if result.fields.is_empty() && result.status != TUPLES_OK {
            return None;
        }
        Some(
            result
                .fields
                .iter()
                .enumerate()
                .map(|(i, f)| Column {
                    name: if f.name.is_empty() {
                        format!("column_{}", i + 1)
                    } else {
                        f.name.clone()
                    },
                    type_code: f.type_oid,
                    display_size: adapt::display_size(f.type_oid, f.type_modifier),
                    internal_size: adapt::internal_size(f.type_size),
                    precision: adapt::precision(f.type_oid, f.type_modifier),
                    scale: adapt::scale(f.type_oid, f.type_modifier),
                })
                .collect(),
        )
    }

    fn check_fetch(&self) -> Result<&PgResult, PgError> {
        if self.closed {
            return Err(PgError::client("InterfaceError", "the cursor is closed"));
        }
        let result = self
            .pgresult()
            .ok_or_else(|| PgError::client("ProgrammingError", "no result available"))?;
        match result.status {
            TUPLES_OK => Ok(result),
            FATAL_ERROR => Err(result.error.clone().unwrap_or_else(|| operational("error"))),
            _ => Err(PgError::client(
                "ProgrammingError",
                "the last operation didn't produce records",
            )),
        }
    }

    fn load_rows(
        &self,
        result: &PgResult,
        start: usize,
        end: usize,
        stored: bool,
    ) -> Result<Vec<Vec<Value>>, PgError> {
        let tz = self.tz();
        let load = if stored {
            adapt::load_stored
        } else {
            adapt::load
        };
        result.rows[start..end]
            .iter()
            .map(|row| {
                row.iter()
                    .zip(&result.fields)
                    .map(|(cell, field)| match cell {
                        None => Ok(Value::None),
                        Some(data) => load(field.type_oid, data, tz),
                    })
                    .collect()
            })
            .collect()
    }

    /// `cursor.fetchone()`.
    ///
    /// # Errors
    /// As psycopg: a closed cursor, no result, a non-row result, a loader error.
    pub fn fetchone(&mut self) -> Result<Option<Vec<Value>>, PgError> {
        let result = self.check_fetch()?;
        if self.pos >= result.rows.len() {
            return Ok(None);
        }
        let mut rows = self.load_rows(result, self.pos, self.pos + 1, false)?;
        self.pos += 1;
        Ok(rows.pop())
    }

    /// `cursor.fetchmany(size)`.
    ///
    /// # Errors
    /// As `fetchone`.
    pub fn fetchmany(&mut self, size: usize) -> Result<Vec<Vec<Value>>, PgError> {
        self.fetch(size, false)
    }

    /// `cursor.fetchall()`.
    ///
    /// # Errors
    /// As `fetchone`.
    pub fn fetchall(&mut self) -> Result<Vec<Vec<Value>>, PgError> {
        self.fetch(usize::MAX, false)
    }

    /// [`Self::fetchmany`], each value loaded as [`adapt::load_stored`] does.
    ///
    /// # Errors
    /// As `fetchone`, but for a value that Python's type does not hold.
    pub fn fetchmany_stored(&mut self, size: usize) -> Result<Vec<Vec<Value>>, PgError> {
        self.fetch(size, true)
    }

    /// [`Self::fetchall`], each value loaded as [`adapt::load_stored`] does.
    ///
    /// # Errors
    /// As [`Self::fetchmany_stored`]'s.
    pub fn fetchall_stored(&mut self) -> Result<Vec<Vec<Value>>, PgError> {
        self.fetch(usize::MAX, true)
    }

    fn fetch(&mut self, size: usize, stored: bool) -> Result<Vec<Vec<Value>>, PgError> {
        let result = self.check_fetch()?;
        let end = self.pos.saturating_add(size).min(result.rows.len());
        let rows = self.load_rows(result, self.pos, end, stored)?;
        self.pos = end;
        Ok(rows)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::handshake::scripted::late_record;

    /// The parameters of a connection to a scripted server on `port`.
    fn to(port: u16, sslmode: SslMode, require_scram: bool) -> ConnectParams {
        ConnectParams {
            host: "127.0.0.1".to_owned(),
            port,
            dbname: "d".to_owned(),
            user: "u".to_owned(),
            password: "p".to_owned(),
            sslmode,
            ca_file: None,
            channel_binding_required: false,
            require_scram,
            connect_timeout: 2,
            options: String::new(),
            application_name: String::new(),
        }
    }

    /// Lets one client in: AuthenticationOk, BackendKeyData, ReadyForQuery.
    fn let_in(peer: &std::net::TcpListener) -> TcpStream {
        let (mut tcp, _) = peer.accept().unwrap();
        tcp.write_all(b"R\0\0\0\x08\0\0\0\0K\0\0\0\x0c\0\0\0\x01\0\0\0\x02Z\0\0\0\x05I")
            .unwrap();
        tcp
    }

    /// What a connection to a server that answers the startup message with `answer` ends with.
    fn answered(answer: Vec<u8>, require_scram: bool) -> Result<Connection, PgError> {
        let peer = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = peer.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut tcp, _) = peer.accept().unwrap();
            let _ = tcp.write_all(&answer);
            let _ = tcp.read_to_end(&mut Vec::new());
        });
        Connection::connect(&to(port, SslMode::Disable, require_scram))
    }

    /// A message of `size` bytes after its type, and the first ones of its text.
    fn message(kind: u8, size: usize, text: &[u8]) -> Vec<u8> {
        let mut message = vec![kind];
        message.extend(u32::try_from(size).unwrap().to_be_bytes());
        message.extend(text);
        message
    }

    /// The parameters, the key and the end of a login prove nothing without its beginning.
    #[test]
    fn a_server_that_skips_the_login_is_refused() {
        let ready = message(b'Z', 5, b"I");
        let key = message(b'K', 12, &[0, 0, 0, 1, 0, 0, 0, 2]);
        let parameter = message(b'S', 8, b"a\0b\0");
        for answer in [&ready, &key, &parameter] {
            let answer = [answer.as_slice(), &ready].concat();
            for require_scram in [true, false] {
                let refused = answered(answer.clone(), require_scram).unwrap_err();
                assert!(
                    refused.message.contains("did not complete authentication"),
                    "{refused:?}"
                );
            }
        }
        let login = [message(b'R', 8, &[0; 4]), parameter, key, ready].concat();
        let connection = answered(login, false).unwrap();
        assert_eq!(connection.parameter_status("a"), Some("b"));
    }

    /// The client keeps no long message of a server that has not logged it in, and does not wait for
    /// one. The longest that libpq reads is read, and after the login a longer one.
    #[test]
    fn a_message_before_the_login_is_short() {
        for (kind, size) in [(b'R', 30_001), (b'E', 1 << 30), (b'N', u32::MAX as usize)] {
            // One that waits for the rest is a ConnectionTimeout.
            let refused = answered(message(kind, size, b""), true).unwrap_err();
            assert_eq!(refused.class, "OperationalError", "{refused:?}");
        }
        let mut told = message(b'E', 30_000, b"SFATAL\0C28000\0M");
        told.resize(30_000 - 1, b'x');
        told.extend(b"\0\0");
        let told = answered(told, true).unwrap_err();
        assert!(told.message.len() > 29_900, "{told:?}");
        let mut notice = message(b'N', 100_000, b"M");
        notice.resize(100_000 - 1, b'x');
        notice.extend(b"\0\0");
        let ready = message(b'Z', 5, b"I");
        let login = [message(b'R', 8, &[0; 4]), notice, ready].concat();
        assert!(answered(login, false).is_ok());
    }

    /// Two threads that read one socket each get a part of what comes, so the rows of a connection
    /// that another thread has given up are none, although more bytes arrive.
    #[test]
    fn a_connection_that_is_given_up_has_no_rows() {
        let peer = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = peer.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut tcp = let_in(&peer);
            while tcp.write_all(b"D\0\0\0\x06\0\0").is_ok() {}
        });
        let mut connection = Connection::connect(&to(port, SslMode::Disable, false)).unwrap();
        connection.cancel.rows_open.store(true, Ordering::SeqCst);
        assert_eq!(connection.row_size().unwrap(), Some(2));
        connection.closed.store(true, Ordering::SeqCst);
        let ended = (0..100_000).any(|_| connection.row().is_err());
        assert!(ended && connection.closed() && !connection.rows_open());
        server.join().unwrap();
    }

    /// The end of a connection reaches the server although its handle lives on, which others keep:
    /// one that is lost, and one that is closed while the server's send waits for a reader.
    #[test]
    fn the_handle_of_an_ended_connection_holds_no_socket() {
        for lost in [true, false] {
            let peer = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = peer.local_addr().unwrap().port();
            let (ended, end) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut tcp = let_in(&peer);
                if lost {
                    let _ = tcp.read_to_end(&mut Vec::new());
                } else {
                    while tcp.write_all(&[0; 64 * 1024]).is_ok() {}
                }
                ended.send(()).unwrap();
            });
            let mut connection = Connection::connect(&to(port, SslMode::Disable, false)).unwrap();
            let handle = connection.cancel_handle();
            std::thread::sleep(Duration::from_millis(500));
            if lost {
                connection.lost(&io::ErrorKind::TimedOut.into());
            } else {
                connection.close();
            }
            let heard = end.recv_timeout(Duration::from_secs(2));
            assert!(heard.is_ok(), "lost: {lost}");
            drop(handle);
        }
    }

    /// A server that stops in the middle of a message, or of the TLS record that holds one, just
    /// before the end of the wait: one deadline, not one wait for each part.
    #[test]
    fn a_message_that_stops_half_way_ends_at_the_deadline() {
        for sslmode in [SslMode::Disable, SslMode::Require] {
            let peer = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = peer.local_addr().unwrap().port();
            let server = std::thread::spawn(move || {
                let (mut tcp, _) = peer.accept().unwrap();
                if sslmode == SslMode::Require {
                    tcp.read_exact(&mut [0; 8]).unwrap();
                    tcp.write_all(b"S").unwrap();
                    late_record(&mut tcp, b"R\0\0\0\x08\0\0\0\0", Some(20));
                } else {
                    std::thread::sleep(Duration::from_millis(1500));
                    tcp.write_all(&[b'R', 0, 0, 0, 8, 0]).unwrap();
                }
                let _ = tcp.read_to_end(&mut Vec::new());
            });
            let since = Instant::now();
            let refused = Connection::connect(&to(port, sslmode, true));
            assert!(since.elapsed() < Duration::from_secs(3), "{sslmode:?}");
            assert_eq!(refused.err().map(|e| e.class), Some("ConnectionTimeout"));
            server.join().unwrap();
        }
    }
}
