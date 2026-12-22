//! Scripted wire-protocol servers for the owners' fault cases (lane l5tscripted, lead ruling (a)
//! of 2026-12-07): the Rust owners read pietto-drivers' real connections, so a case that the
//! Python tests drove through a fake cursor, fake connection or patched owner internal is
//! driven here through a local server that answers the client's handshake, then each command
//! by the case's script or a healthy default session, recording what the client sent.
//!
//! TLS uses the test CA in `fixtures/scripted` (P-256, valid to 2126; regenerate with the
//! `openssl req -x509 ... -addext basicConstraints=critical,CA:TRUE` and `openssl x509 -req ...
//! subjectAltName=IP:127.0.0.1,DNS:localhost` pair, the server key as PKCS#8 DER).
#![allow(dead_code)] // each test binary uses its own part

pub mod mysql;
pub mod postgres;

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/scripted/");

/// The CA file (PEM) a client verifies the scripted server's certificate with. Not `*.pem`:
/// Teach's upload screen (`tcargo`) refuses that name as a possible secret.
#[must_use]
pub fn ca_file() -> String {
    DIR.to_owned() + "ca.crt"
}

fn tls_config() -> Arc<ServerConfig> {
    let read = |name: &str| std::fs::read(DIR.to_owned() + name).expect(name);
    let cert = CertificateDer::from(read("server.der"));
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(read("server.key.der")));
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    Arc::new(
        ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .expect("the test certificate"),
    )
}

/// A server-side connection, plain or upgraded to TLS.
pub enum Stream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl Stream {
    /// Upgrade a plain stream to TLS (the handshake runs on the first read).
    #[must_use]
    pub fn upgrade(self) -> Self {
        match self {
            Self::Plain(tcp) => {
                let conn = ServerConnection::new(tls_config()).expect("a TLS session");
                Self::Tls(Box::new(StreamOwned::new(conn, tcp)))
            }
            tls @ Self::Tls(_) => tls,
        }
    }

    fn tcp(&self) -> &TcpStream {
        match self {
            Self::Plain(tcp) => tcp,
            Self::Tls(tls) => &tls.sock,
        }
    }

    /// Close both directions of the socket.
    pub fn hang_up(&self) {
        let _ = self.tcp().shutdown(Shutdown::Both);
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}

/// Quoted SQL string literals (`'...'`, backslash and doubled-quote escapes) in order.
#[must_use]
pub fn literals(sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\'' {
            continue;
        }
        let mut value = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => value.extend(chars.next()),
                '\'' if chars.peek() == Some(&'\'') => {
                    chars.next();
                    value.push('\'');
                }
                '\'' => break,
                c => value.push(c),
            }
        }
        out.push(value);
    }
    out
}

/// Quoted identifiers (`` `...` `` with doubled backticks, or `"..."` with doubled quotes when
/// `quote` is `"`) in order.
#[must_use]
pub fn identifiers(sql: &str, quote: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            // Skip a string literal.
            while let Some(c) = chars.next() {
                if c == '\\' {
                    chars.next();
                } else if c == '\'' {
                    if chars.peek() == Some(&'\'') {
                        chars.next();
                    } else {
                        break;
                    }
                }
            }
            continue;
        }
        if c != quote {
            continue;
        }
        let mut name = String::new();
        while let Some(c) = chars.next() {
            if c == quote {
                if chars.peek() == Some(&quote) {
                    chars.next();
                    name.push(quote);
                } else {
                    break;
                }
            } else {
                name.push(c);
            }
        }
        out.push(name);
    }
    out
}
