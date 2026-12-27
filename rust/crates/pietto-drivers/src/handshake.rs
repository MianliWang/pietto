//! The TLS handshake of the drivers that speak to a server, and reads that end by a deadline.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::io::{self, IoSlice, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use rustls::{ClientConnection, StreamOwned};

/// A socket whose reads and writes all end by one deadline, or as its own timeouts say where there
/// is none. A timeout alone begins again with each read, and a peer that stops in the middle of a
/// message makes rustls read again.
pub(crate) struct Until<'a>(pub(crate) &'a TcpStream, pub(crate) Option<Instant>);

impl Until<'_> {
    fn limit(&self, set: fn(&TcpStream, Option<Duration>) -> io::Result<()>) -> io::Result<()> {
        if let Some(deadline) = self.1 {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            // A socket that takes no timeout has ended, and the read or write says how.
            let _ = set(self.0, Some(left));
        }
        Ok(())
    }
}

impl Read for Until<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.limit(TcpStream::set_read_timeout)?;
        self.0.read(buf)
    }
}

impl Write for Until<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.limit(TcpStream::set_write_timeout)?;
        self.0.write(buf)
    }

    /// All parts at once: after an error rustls writes no more than once, its alert behind the rest.
    fn write_vectored(&mut self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        self.limit(TcpStream::set_write_timeout)?;
        self.0.write_vectored(bufs)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// One read of `tls`, which ends by `deadline` also where the peer stops in the middle of a record.
///
/// # Errors
/// The socket's or rustls' error; `TimedOut` or `WouldBlock` at the deadline.
pub(crate) fn read_tls(
    tls: &mut StreamOwned<ClientConnection, TcpStream>,
    buf: &mut [u8],
    deadline: Option<Instant>,
) -> io::Result<usize> {
    rustls::Stream::new(&mut tls.conn, &mut Until(&tls.sock, deadline)).read(buf)
}

/// The handshake of `client` over `tcp`, to its end or until `deadline`.
///
/// # Errors
/// The socket's or rustls' error; `TimedOut` or `WouldBlock` at the deadline.
pub(crate) fn handshake(
    client: &mut ClientConnection,
    tcp: &TcpStream,
    deadline: Option<Instant>,
) -> io::Result<()> {
    let mut tcp = Until(tcp, deadline);
    while client.is_handshaking() {
        client.complete_io(&mut tcp)?;
    }
    Ok(())
}

/// The server's side of the TLS tests of both drivers.
#[cfg(test)]
#[allow(clippy::expect_used)]
pub(crate) mod scripted {
    use super::*;
    use rustls::ServerConfig;
    use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
    use std::sync::Arc;

    pub(crate) const SCRIPTED: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../pietto-exec/tests/fixtures/scripted/"
    );

    /// The handshake over `tcp`, a first message of the client and 1.5 seconds later the record
    /// that holds `plain`, or its first `part` bytes alone.
    pub(crate) fn late_record(tcp: &mut TcpStream, plain: &[u8], part: Option<usize>) {
        let read = |name: &str| std::fs::read(SCRIPTED.to_owned() + name).expect(name);
        let cert = CertificateDer::from(read("server.der"));
        let key = PrivatePkcs8KeyDer::from(read("server.key.der"));
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert], key.into())
            .expect("the test certificate");
        let server = rustls::ServerConnection::new(Arc::new(config)).expect("a server");
        let mut tls = StreamOwned::new(server, tcp);
        assert!(tls.read(&mut [0; 512]).expect("a first message") > 0);
        tls.conn.writer().write_all(plain).expect("plain text");
        let mut record = Vec::new();
        tls.conn.write_tls(&mut record).expect("a record");
        std::thread::sleep(Duration::from_millis(1500));
        let end = part.unwrap_or(record.len());
        tls.sock.write_all(&record[..end]).expect("the record");
    }
}

#[cfg(all(test, feature = "postgres"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::postgres::tls;

    /// A peer that sends a part of its first message and no more: one wait, not one for each read.
    #[test]
    fn a_handshake_that_stops_half_way_ends_at_its_deadline() {
        let peer = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let tcp = TcpStream::connect(peer.local_addr().unwrap()).unwrap();
        let (mut other, _) = peer.accept().unwrap();
        other.write_all(&[22, 3, 3, 0, 100, 2]).unwrap();
        let name = tls::server_name("localhost").unwrap();
        let mut client = ClientConnection::new(tls::client_config(None).unwrap(), name).unwrap();
        let started = Instant::now();
        let deadline = Some(started + Duration::from_secs(1));
        let error = handshake(&mut client, &tcp, deadline).unwrap_err();
        assert!(
            matches!(
                error.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ),
            "{error}"
        );
        assert!(started.elapsed() < Duration::from_millis(1800));
    }
}
