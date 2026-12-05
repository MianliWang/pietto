//! A synchronous PostgreSQL client shaped like psycopg 3.3.9 over libpq 18.6
//! as Pietto's `postgres_rows` route drives it: `psycopg.connect(...,
//! autocommit=True, cursor_factory=RawCursor)`, client-side cursors over
//! fully buffered text results, `cancel_safe`, `close`.
//!
//! The wire traffic is libpq's for the same calls: SSLRequest then TLS,
//! the StartupMessage parameters in libpq's order, SCRAM-SHA-256(-PLUS) only
//! (`require_auth=scram-sha-256`: no password leaves for any other request,
//! and an `AuthenticationOk` before SCRAM finished is refused), `Query` for
//! an execution without parameters, `Parse`/`Bind`/`Describe`/`Execute`/
//! `Sync` with them, `Parse`+`Sync` then `Bind`... for a prepared one
//! (psycopg's `PrepareManager`), `Close` for an evicted name, `Terminate`
//! and a TLS close_notify on close, and the libpq 17+ encrypted cancel
//! connection for `cancel_safe`.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::BytesMut;
use postgres_protocol::IsNull;
use postgres_protocol::authentication::sasl::{ChannelBinding, ScramSha256};
use postgres_protocol::message::backend::{ErrorFields, Message};
use postgres_protocol::message::frontend;
use rustls::{ClientConnection, StreamOwned};

use super::adapt::{self, Dumped, Param, Tz, Value};
use super::errors::PgError;
use super::preparing::{Key, Outcome, Prepare, PrepareManager};
use super::tls;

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
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(s) => s.read(buf),
            Stream::Tls(s) => s.read(buf),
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
    tls_in_use: bool,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("pid", &self.pid)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

fn read_message(stream: &mut Stream, buf: &mut BytesMut) -> io::Result<Message> {
    loop {
        if let Some(message) = Message::parse(buf)? {
            return Ok(message);
        }
        let mut chunk = [0u8; 16 * 1024];
        let n = stream.read(&mut chunk)?;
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
    let tcp = match remaining(deadline)? {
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
    let set_timeouts = |tcp: &TcpStream| -> Result<(), PgError> {
        let left = remaining(deadline)?;
        let _ = tcp.set_read_timeout(left);
        let _ = tcp.set_write_timeout(left);
        Ok(())
    };
    set_timeouts(&tcp)?;
    let Some(config) = tls else {
        return Ok(Stream::Plain(tcp));
    };
    let mut tcp = tcp;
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
    while client.is_handshaking() {
        set_timeouts(&tcp)?;
        client
            .complete_io(&mut tcp)
            .map_err(|e| io_failed("connection failed: SSL error", &e))?;
    }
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
        let mut scram_done = false;
        let mut parameters = Vec::new();
        let (mut pid, mut key) = (0, 0);
        let refuse = |what: &str| {
            operational(format!(
                "connection failed: authentication method requirement \"scram-sha-256\" failed: server {what}"
            ))
        };
        loop {
            let left = remaining(deadline)?;
            let _ = stream.socket().set_read_timeout(left);
            let message = read_message(stream, &mut buf).map_err(failed)?;
            out.clear();
            match message {
                Message::AuthenticationOk => {
                    if params.require_scram && !scram_done {
                        return Err(refuse("did not complete authentication"));
                    }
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
                        }),
                        closed,
                        tls_in_use,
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

    /// Whether the connection runs over TLS (`pgconn.ssl_in_use`).
    #[must_use]
    pub fn ssl_in_use(&self) -> bool {
        self.tls_in_use
    }

    /// The handle `cancel_safe` needs, for another thread.
    #[must_use]
    pub fn cancel_handle(&self) -> Arc<CancelHandle> {
        self.cancel.clone()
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
        self.closed.store(true, Ordering::SeqCst);
        if let Some(mut stream) = self.stream.take() {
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
        self.stream = None;
        self.closed.store(true, Ordering::SeqCst);
        operational(format!("consuming input failed: {error}"))
    }

    pub(crate) fn send(&mut self, out: &BytesMut) -> Result<(), PgError> {
        let Some(stream) = self.stream.as_mut() else {
            return Err(operational("the connection is closed"));
        };
        if let Err(error) = stream.write_all(out).and_then(|()| stream.flush()) {
            self.stream = None;
            self.closed.store(true, Ordering::SeqCst);
            return Err(operational(format!("sending query failed: {error}")));
        }
        self.status = TransactionStatus::Active;
        Ok(())
    }

    /// Every result until `ReadyForQuery` (`generators.execute`).
    pub(crate) fn results(&mut self) -> Result<Vec<PgResult>, PgError> {
        self.results_until(false)
    }

    fn results_until(&mut self, stop_at_copy_out: bool) -> Result<Vec<PgResult>, PgError> {
        let mut results = Vec::new();
        let mut current: Option<PgResult> = None;
        loop {
            let Some(stream) = self.stream.as_mut() else {
                return Err(operational("the connection is closed"));
            };
            let message = match read_message(stream, &mut self.buf) {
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
                Message::ParameterStatus(body) => {
                    if let (Ok(name), Ok(value)) = (body.name(), body.value()) {
                        let (name, value) = (name.to_owned(), value.to_owned());
                        self.parameters.retain(|(n, _)| *n != name);
                        self.parameters.push((name, value));
                    }
                }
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
                    current = Some(result);
                }
                Message::NoData => current = Some(PgResult::new(COMMAND_OK)),
                Message::DataRow(body) => {
                    use fallible_iterator::FallibleIterator;
                    let buffer = body.buffer();
                    let mut row = Vec::new();
                    let mut ranges = body.ranges();
                    while let Ok(Some(range)) = ranges.next() {
                        row.push(range.map(|r| buffer[r].to_vec()));
                    }
                    current
                        .get_or_insert_with(|| PgResult::new(TUPLES_OK))
                        .rows
                        .push(row);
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
                Message::CopyOutResponse(_) => {
                    results.push(PgResult::new(COPY_OUT));
                    if stop_at_copy_out {
                        return Ok(results);
                    }
                }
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
            let left = remaining(deadline).map_err(expired)?;
            let _ = stream.socket().set_read_timeout(left);
            match stream.read(&mut sink) {
                Ok(0) => return Ok(()),
                Ok(_) => {}
                // A TLS peer that closes without close_notify is still a close.
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
                Err(e) => return Err(expired(io_failed("cancellation failed", &e))),
            }
        }
    }

    /// Shut the connection's socket down from another thread (unblocks a reader).
    pub fn shutdown(&self) {
        if let Ok(guard) = self.socket.lock()
            && let Some(socket) = guard.as_ref()
        {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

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
        if conn.stream.is_none() {
            return Err(operational("the connection is closed"));
        }
        if self.closed {
            return Err(PgError::client("InterfaceError", "the cursor is closed"));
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
        let results = conn.results()?;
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
        conn.maintain()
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
    ) -> Result<Vec<Vec<Value>>, PgError> {
        let tz = self.tz.clone().unwrap_or(Tz::Utc);
        result.rows[start..end]
            .iter()
            .map(|row| {
                row.iter()
                    .zip(&result.fields)
                    .map(|(cell, field)| match cell {
                        None => Ok(Value::None),
                        Some(data) => adapt::load(field.type_oid, data, &tz),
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
        let mut rows = self.load_rows(result, self.pos, self.pos + 1)?;
        self.pos += 1;
        Ok(rows.pop())
    }

    /// `cursor.fetchmany(size)`.
    ///
    /// # Errors
    /// As `fetchone`.
    pub fn fetchmany(&mut self, size: usize) -> Result<Vec<Vec<Value>>, PgError> {
        let result = self.check_fetch()?;
        let end = (self.pos + size).min(result.rows.len());
        let rows = self.load_rows(result, self.pos, end)?;
        self.pos = end;
        Ok(rows)
    }

    /// `cursor.fetchall()`.
    ///
    /// # Errors
    /// As `fetchone`.
    pub fn fetchall(&mut self) -> Result<Vec<Vec<Value>>, PgError> {
        let result = self.check_fetch()?;
        let end = result.rows.len();
        let rows = self.load_rows(result, self.pos, end)?;
        self.pos = end;
        Ok(rows)
    }
}
