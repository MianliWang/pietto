//! The https transport (Phase84 S3; addendum section 3): one GET of `<location>/<pin>` per
//! TCP and TLS connection, one connection at a time, with no proxy, credential, cookie,
//! redirect, retry, compression or environment read.
//!
//! TLS: rustls on aws-lc-rs, TLS 1.3 and 1.2, a root store holding only the `--ca-file`
//! certificates, SNI from the parsed host (none for an IP literal), ALPN `http/1.1`, no session
//! resumption, early data, key log or client authentication. The response head is parsed
//! incrementally byte by byte, so each byte is examined once; nothing is sized from a header,
//! and the body is exactly `Content-Length` bytes, which the caller hashes against the pin
//! before any byte is decoded.
//!
//! Each step waits at most [`SLICE`] at a time and polls the interrupt between waits, until the
//! stream's deadline: name resolution (on a helper thread, abandoned at the deadline holding
//! only the host name), the TLS handshake, the request and the response. A connection attempt
//! waits up to the deadline.
#![cfg_attr(not(unix), allow(dead_code))] // fetch is refused on Windows; its tests still run

use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use rustls::client::Resumption;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore};

/// Resolves a host name and port to the addresses fetch tries, in order (the shell passes
/// [`crate::system_resolve`]). An IP literal never reaches it.
pub type Resolve = Arc<dyn Fn(&str, u16) -> io::Result<Vec<SocketAddr>> + Send + Sync>;

/// The most bytes of a CA file.
pub(crate) const CA_FILE_BYTES: u64 = 1 << 20;
/// The most bytes of a response head, interim responses included.
pub(crate) const HEAD_BYTES: usize = 64 << 10;
/// The most header fields of a response, interim responses included.
pub(crate) const HEAD_FIELDS: usize = 100;
/// The most interim (1xx) responses skipped before the final one.
pub(crate) const INTERIM_RESPONSES: usize = 4;
/// The longest single wait, so the interrupt is polled at least this often.
pub(crate) const SLICE: Duration = Duration::from_secs(1);

const INCOMPLETE: &str = "incomplete body";

/// One https location: `https://` AUTHORITY PATH, split after the grammar accepted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Url {
    /// HOST, or HOST `:` PORT, as written: the `Host` header.
    pub(crate) authority: String,
    pub(crate) host: String,
    pub(crate) port: u16,
    /// Empty, or `/` and the segments.
    pub(crate) path: String,
}

impl Url {
    /// Splits a location that `_https_location_refusal` accepts.
    pub(crate) fn parse(location: &str) -> Self {
        let rest = location.strip_prefix("https://").unwrap_or(location);
        let (authority, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
        let (host, port) = authority.split_once(':').unwrap_or((authority, "443"));
        Self {
            authority: authority.to_owned(),
            host: host.to_owned(),
            port: port.parse().unwrap_or(443),
            path: path.to_owned(),
        }
    }
}

/// Why a CA file is unusable (TT7's reason).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CaFileProblem {
    Read,
    Size,
    NoCertificate,
    /// The 1-based position of the certificate that does not load.
    Certificate(usize),
}

/// The client configuration that trusts exactly the certificates in `bytes`, the CA file's
/// content: every PEM certificate must load, and there must be at least one.
pub(crate) fn client_config(bytes: &[u8]) -> Result<Arc<ClientConfig>, CaFileProblem> {
    if bytes.len() as u64 > CA_FILE_BYTES {
        return Err(CaFileProblem::Size);
    }
    let mut roots = RootCertStore::empty();
    for (index, certificate) in CertificateDer::pem_slice_iter(bytes).enumerate() {
        certificate
            .ok()
            .and_then(|certificate| roots.add(certificate).ok())
            .ok_or(CaFileProblem::Certificate(index + 1))?;
    }
    if roots.is_empty() {
        return Err(CaFileProblem::NoCertificate);
    }
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .expect("aws-lc-rs supports TLS 1.3 and 1.2")
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    config.resumption = Resumption::disabled();
    Ok(Arc::new(config))
}

/// Reads a CA file: at most [`CA_FILE_BYTES`], then [`client_config`].
pub(crate) fn read_ca_file(path: &std::path::Path) -> Result<Arc<ClientConfig>, CaFileProblem> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(CA_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| CaFileProblem::Read)?;
    client_config(&bytes)
}

/// How one GET ended without a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failure {
    /// TT1: no address for the host.
    Resolve,
    /// TT2: no address accepted a connection.
    Connect,
    /// TT3: `certificate` or `handshake`.
    Tls(&'static str),
    /// TT4: a final status other than 200, 404 and 410.
    Status(u16),
    /// TT5: the stage.
    Malformed(&'static str),
    /// TT6: the deadline passed.
    TimedOut,
    /// TC1: the announced length is over the stream cap.
    TooLarge,
    /// The interrupt check answered true.
    Interrupted,
}

/// What a GET found: the stream, or `None` for 404 and 410 (absent here).
pub(crate) type Got = Result<Option<Vec<u8>>, Failure>;

/// One GET's context: the CA's configuration, the resolver, the interrupt and the deadline.
pub(crate) struct Get<'a> {
    pub(crate) config: &'a Arc<ClientConfig>,
    pub(crate) resolve: &'a Resolve,
    pub(crate) interrupted: &'a dyn Fn() -> bool,
    pub(crate) deadline: Instant,
    /// The stream cap.
    pub(crate) cap: usize,
}

impl Get<'_> {
    /// How long the next wait may last: at most [`SLICE`], TT6 once the deadline has passed.
    fn slice(&self) -> Result<Duration, Failure> {
        Ok(self.remaining()?.min(SLICE))
    }

    fn remaining(&self) -> Result<Duration, Failure> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            Err(Failure::TimedOut)
        } else {
            Ok(remaining)
        }
    }

    fn poll(&self) -> Result<(), Failure> {
        if (self.interrupted)() {
            Err(Failure::Interrupted)
        } else {
            Ok(())
        }
    }

    /// GETs `<url>/<pin>`.
    pub(crate) fn get(&self, url: &Url, pin: &str) -> Got {
        // An exhausted run may still use local streams. Do not start a DNS request
        // for a later https location when there is no time left even to wait for it.
        self.remaining()?;
        let socket = self.connect(url)?;
        let name = ServerName::try_from(url.host.clone())
            .expect("the location grammar accepts only server names");
        let mut tls = ClientConnection::new(Arc::clone(self.config), name)
            .map_err(|_| Failure::Tls("handshake"))?;
        let mut handshake = Handshake {
            get: self,
            socket: &socket,
            stopped: None,
        };
        while tls.is_handshaking() {
            if let Err(error) = tls.complete_io(&mut handshake) {
                return Err(handshake
                    .stopped
                    .unwrap_or_else(|| Failure::Tls(tls_reason(&error))));
            }
        }
        let request = format!(
            "GET {}/{pin} HTTP/1.1\r\nHost: {}\r\nAccept-Encoding: identity\r\n\
             Connection: close\r\nUser-Agent: pietto\r\n\r\n",
            url.path, url.authority
        );
        // Plaintext into rustls' buffer, then out as records; after the handshake every failure
        // to send or receive is an incomplete response.
        let mut sent = tls.writer().write_all(request.as_bytes()).is_ok();
        while sent && tls.wants_write() {
            sent = self.step(&socket, || tls.write_tls(&mut &socket))?.is_ok();
        }
        if !sent {
            return Err(Failure::Malformed(INCOMPLETE));
        }
        let mut read = |buffer: &mut [u8]| -> Result<usize, Failure> {
            loop {
                match tls.reader().read(buffer) {
                    Ok(read) => return Ok(read),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                    // The peer closed without close_notify, or the connection failed.
                    Err(_) => return Ok(0),
                }
                if self.step(&socket, || tls.read_tls(&mut &socket))?.is_err()
                    || tls.process_new_packets().is_err()
                {
                    return Ok(0);
                }
            }
        };
        response(&mut read, self.cap)
    }

    /// Resolves (unless the host is an IP literal), then connects to each address in turn.
    fn connect(&self, url: &Url) -> Result<TcpStream, Failure> {
        let addresses = match url.host.parse::<Ipv4Addr>() {
            Ok(address) => vec![SocketAddr::from((address, url.port))],
            Err(_) => self.resolve(url)?,
        };
        for address in addresses {
            match TcpStream::connect_timeout(&address, self.remaining()?) {
                Ok(socket) => return Ok(socket),
                Err(error) if timed_out(&error) => return Err(Failure::TimedOut),
                Err(_) => self.poll()?,
            }
        }
        Err(Failure::Connect)
    }

    /// The resolver's addresses, from a helper thread that the deadline abandons.
    fn resolve(&self, url: &Url) -> Result<Vec<SocketAddr>, Failure> {
        let (sender, receiver) = mpsc::channel();
        let (resolve, host, port) = (Arc::clone(self.resolve), url.host.clone(), url.port);
        std::thread::Builder::new()
            .name("pietto-fetch-resolve".to_owned())
            .spawn(move || sender.send(resolve(&host, port)))
            .map_err(|_| Failure::Resolve)?;
        loop {
            match receiver.recv_timeout(self.slice()?) {
                Ok(Ok(addresses)) if !addresses.is_empty() => return Ok(addresses),
                Ok(_) | Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Failure::Resolve),
                Err(mpsc::RecvTimeoutError::Timeout) => self.poll()?,
            }
        }
    }

    /// Runs one socket step, each wait at most a slice; a wait that ends without progress polls
    /// the interrupt and runs the step again, until the deadline. Other outcomes are the step's.
    fn step<T>(
        &self,
        socket: &TcpStream,
        mut step: impl FnMut() -> io::Result<T>,
    ) -> Result<io::Result<T>, Failure> {
        loop {
            self.poll()?;
            let slice = self.slice()?;
            if socket.set_read_timeout(Some(slice)).is_err()
                || socket.set_write_timeout(Some(slice)).is_err()
            {
                return Ok(Err(io::ErrorKind::Other.into()));
            }
            match step() {
                Err(error) if timed_out(&error) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                outcome => return Ok(outcome),
            }
        }
    }
}

/// `complete_io` can perform several reads and writes without returning. Bound each wait
/// independently, even when the peer keeps sending a little data just before each timeout.
struct Handshake<'a> {
    get: &'a Get<'a>,
    socket: &'a TcpStream,
    stopped: Option<Failure>,
}

impl Handshake<'_> {
    fn step(
        &mut self,
        mut operation: impl FnMut(&TcpStream) -> io::Result<usize>,
    ) -> io::Result<usize> {
        self.get
            .step(self.socket, || operation(self.socket))
            .unwrap_or_else(|failure| {
                // rustls takes an io::Error. Keep the original deadline or interrupt outcome.
                self.stopped = Some(failure);
                Err(io::ErrorKind::Other.into())
            })
    }
}

impl io::Read for Handshake<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.step(|mut socket| socket.read(bytes))
    }
}

impl io::Write for Handshake<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.step(|mut socket| socket.write(bytes))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

/// A wait that ended at its timeout: `WouldBlock` on Unix, `TimedOut` on Windows.
fn timed_out(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// TT3's reason: `certificate` when the server's certificate is refused, else `handshake`.
fn tls_reason(error: &io::Error) -> &'static str {
    match error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
    {
        Some(rustls::Error::InvalidCertificate(_)) => "certificate",
        _ => "handshake",
    }
}

/// One response from `read` (which answers 0 at the end of the stream): the body of a 200,
/// `None` for 404 and 410, and every other final status as [`Failure::Status`]. The end of the
/// stream before the last body byte is `incomplete body`; nothing after the body is read.
pub(crate) fn response(
    read: &mut dyn FnMut(&mut [u8]) -> Result<usize, Failure>,
    cap: usize,
) -> Got {
    let mut buffer = [0; 16 << 10];
    let mut head = Head::default();
    let (status, body) = loop {
        let read = read(&mut buffer)?;
        if read == 0 {
            return Err(Failure::Malformed(INCOMPLETE));
        }
        if let Some((status, used)) = head.feed(&buffer[..read]).map_err(Failure::Malformed)? {
            break (status, used..read);
        }
    };
    let length = match status {
        Status::Body(length) => length,
        Status::Absent => return Ok(None),
        Status::Other(status) => return Err(Failure::Status(status)),
    };
    let length = usize::try_from(length)
        .ok()
        .filter(|length| *length <= cap)
        .ok_or(Failure::TooLarge)?;
    let mut stream = Vec::new();
    stream.extend_from_slice(&buffer[body.start..body.end.min(body.start + length)]);
    while stream.len() < length {
        let want = (length - stream.len()).min(buffer.len());
        let read = read(&mut buffer[..want])?;
        if read == 0 {
            return Err(Failure::Malformed(INCOMPLETE));
        }
        stream.extend_from_slice(&buffer[..read]);
    }
    Ok(Some(stream))
}

/// A final response, judged from its head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    /// 200, with its `Content-Length`.
    Body(u64),
    /// 404 or 410.
    Absent,
    /// Any other final status (101 included).
    Other(u16),
}

/// The response head parser: fed bytes as they arrive, each examined once; the current line is
/// kept until its CR LF, and the counts span the interim responses.
#[derive(Default)]
pub(crate) struct Head {
    line: Vec<u8>,
    cr: bool,
    bytes: usize,
    fields: usize,
    interim: usize,
    /// The status of the response being read, once its status line is in.
    status: Option<u16>,
    /// That response's framing fields.
    lengths: usize,
    length: Option<u64>,
    transfer_encoding: bool,
    content_encoding: bool,
}

impl Head {
    /// Feeds the next bytes: once the final response's head ends in them, its status and how
    /// many of them the head took (the rest are body bytes); the TT5 stage when it is refused.
    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Result<Option<(Status, usize)>, &'static str> {
        for (index, &byte) in bytes.iter().enumerate() {
            self.bytes += 1;
            if self.bytes > HEAD_BYTES {
                return Err("header section too large");
            }
            if self.cr {
                if byte != b'\n' {
                    return Err(self.stage());
                }
                self.cr = false;
                if let Some(status) = self.line_end()? {
                    return Ok(Some((status, index + 1)));
                }
            } else if byte == b'\r' {
                self.cr = true;
            } else if byte == b'\n' {
                return Err(self.stage());
            } else {
                self.line.push(byte);
            }
        }
        Ok(None)
    }

    fn stage(&self) -> &'static str {
        if self.status.is_some() {
            "header line"
        } else {
            "status line"
        }
    }

    fn line_end(&mut self) -> Result<Option<Status>, &'static str> {
        let Some(status) = self.status else {
            self.status = Some(status_line(&self.line).ok_or("status line")?);
            self.line.clear();
            return Ok(None);
        };
        if !self.line.is_empty() {
            self.fields += 1;
            if self.fields > HEAD_FIELDS {
                return Err("too many header fields");
            }
            let (name, value) = field(&self.line).ok_or("header line")?;
            if name.eq_ignore_ascii_case(b"content-length") {
                self.lengths += 1;
                self.length = (1..=19)
                    .contains(&value.len())
                    .then(|| std::str::from_utf8(value).ok()?.parse().ok())
                    .flatten()
                    .filter(|_| value.iter().all(u8::is_ascii_digit));
            } else if name.eq_ignore_ascii_case(b"transfer-encoding") {
                self.transfer_encoding = true;
            } else if name.eq_ignore_ascii_case(b"content-encoding") {
                self.content_encoding |= !value.eq_ignore_ascii_case(b"identity");
            }
            self.line.clear();
            return Ok(None);
        }
        // The end of one response's head.
        if (100..200).contains(&status) && status != 101 {
            self.interim += 1;
            if self.interim > INTERIM_RESPONSES {
                return Err("interim responses");
            }
            let (bytes, fields, interim) = (self.bytes, self.fields, self.interim);
            *self = Self {
                bytes,
                fields,
                interim,
                ..Self::default()
            };
            return Ok(None);
        }
        Ok(Some(match status {
            200 if self.transfer_encoding => return Err("transfer encoding"),
            200 => match (self.lengths, self.length) {
                (1, Some(length)) if !self.content_encoding => Status::Body(length),
                (1, Some(_)) => return Err("content encoding"),
                _ => return Err("content length"),
            },
            404 | 410 => Status::Absent,
            status => Status::Other(status),
        }))
    }
}

/// `HTTP/1.1` or `HTTP/1.0`, SP, three digits, then nothing or SP and a reason phrase that is
/// never read (no control but HTAB).
fn status_line(line: &[u8]) -> Option<u16> {
    let rest = line
        .strip_prefix(b"HTTP/1.1 ")
        .or_else(|| line.strip_prefix(b"HTTP/1.0 "))?;
    let (code, reason) = rest.split_at_checked(3)?;
    let reason_ok = reason.is_empty()
        || reason[0] == b' '
            && reason
                .iter()
                .all(|&byte| byte == b'\t' || !byte.is_ascii_control());
    (code.iter().all(u8::is_ascii_digit) && reason_ok).then(|| {
        code.iter()
            .fold(0, |code, digit| code * 10 + u16::from(digit - b'0'))
    })
}

/// `name: value` with a token name (nothing before the colon), optional spaces or tabs around
/// the value, and value bytes that are HTAB, SP or visible ASCII.
fn field(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = line.iter().position(|&byte| byte == b':')?;
    let (name, value) = (&line[..colon], &line[colon + 1..]);
    let token = |byte: &u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(byte);
    let blank = |byte: &u8| matches!(byte, b' ' | b'\t');
    if name.is_empty()
        || !name.iter().all(token)
        || !value
            .iter()
            .all(|&byte| byte == b'\t' || (b' '..=b'~').contains(&byte))
    {
        return None;
    }
    let start = value
        .iter()
        .position(|byte| !blank(byte))
        .unwrap_or(value.len());
    let end = value
        .iter()
        .rposition(|byte| !blank(byte))
        .map_or(start, |end| end + 1);
    Some((name, &value[start..end]))
}
