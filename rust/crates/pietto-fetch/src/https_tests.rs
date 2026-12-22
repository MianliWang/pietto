//! The https transport (addendum J3): the response parser over byte vectors (every split point
//! across reads, truncation at every offset, every TT5 stage), the hosts the location grammar
//! accepts as server names, the CA file, and TLS against an in-process rustls server on
//! 127.0.0.1 with the checked-in test CA of `pietto-execution`'s `forge_l5fp_exec3_tls`
//! fixtures, read by path. Only loopback is contacted.

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pietto_package::_project::package_manifest::{_https_location_refusal, HttpsLocationAuthor};
use rustls::client::Resumption;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{HandshakeKind, NamedGroup, ServerConfig, ServerConnection};

use crate::https::{
    CaFileProblem, Failure, Get, Got, HEAD_BYTES, HEAD_FIELDS, Resolve, Url, client_config,
    read_ca_file, response,
};

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../pietto-execution/tests/fixtures/forge_l5fp_exec3_tls/"
);

pub(crate) fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FIXTURES}{name}")).expect(name)
}

/// The test CA's file, by path.
pub(crate) fn ca_file(name: &str) -> String {
    format!("{FIXTURES}{name}")
}

/// A 200 response carrying `body`.
pub(crate) fn ok(body: &[u8]) -> Vec<u8> {
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
    [head.as_bytes(), body].concat()
}

/// What the test server does with one connection.
pub(crate) enum Reply {
    /// After the handshake and the request's head: these bytes, then close_notify or not.
    Send(Vec<u8>, bool),
    /// Holds the connection after the handshake, sending nothing, until the client leaves.
    Silent,
    /// The complete response arrives after SHORT, within one ordinary socket slice.
    Late,
    /// Holds the TCP connection without a TLS byte until the client leaves.
    Mute,
    /// A partial handshake that makes progress within each socket timeout.
    SlowHandshake,
}

/// What the server saw: each request head, and each completed handshake's kind and key
/// exchange group.
#[derive(Debug, Default)]
pub(crate) struct Served {
    pub(crate) requests: Vec<String>,
    pub(crate) handshakes: Vec<Option<HandshakeKind>>,
    pub(crate) groups: Vec<Option<NamedGroup>>,
}

/// A TLS server on 127.0.0.1 presenting the fixture `certificate` (`server`, `elsewhere`,
/// `common`, `other_ip`): one connection for each reply, in order, then it returns what it saw.
pub(crate) fn serve(certificate: &str, replies: Vec<Reply>) -> (u16, JoinHandle<Served>) {
    let cert = CertificateDer::from(fixture(&format!("{certificate}.der")));
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(fixture(&format!(
        "{certificate}.key.der"
    ))));
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = Arc::new(
        ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .expect("the test certificate"),
    );
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("its address").port();
    let server = std::thread::spawn(move || {
        let mut served = Served::default();
        for reply in replies {
            let (mut socket, _) = listener.accept().expect("a connection");
            if let Reply::Mute = reply {
                until_closed(&mut socket);
                continue;
            }
            if let Reply::SlowHandshake = reply {
                // Drip a TLS record header and close. A per-read timeout alone would
                // reach EOF and report a failed handshake instead of the GET deadline.
                for byte in [22, 3, 3, 0, 12] {
                    std::thread::sleep(SHORT / 3);
                    if socket.write_all(&[byte]).is_err() {
                        break;
                    }
                }
                continue;
            }
            let mut tls = ServerConnection::new(Arc::clone(&config)).expect("a TLS session");
            let mut shaken = true;
            while shaken && tls.is_handshaking() {
                shaken = tls.complete_io(&mut socket).is_ok();
            }
            if !shaken {
                continue;
            }
            served.handshakes.push(tls.handshake_kind());
            served.groups.push(
                tls.negotiated_key_exchange_group()
                    .map(|group| group.name()),
            );
            let mut stream = rustls::Stream::new(&mut tls, &mut socket);
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                head.push(byte[0]);
            }
            served
                .requests
                .push(String::from_utf8_lossy(&head).into_owned());
            match reply {
                Reply::Send(bytes, close_notify) => {
                    let _ = stream.write_all(&bytes);
                    if close_notify {
                        stream.conn.send_close_notify();
                    }
                    let _ = stream.flush();
                }
                Reply::Silent => until_closed(stream.sock),
                Reply::Late => {
                    std::thread::sleep(SHORT * 2);
                    let _ = stream.write_all(&ok(b"late"));
                    let _ = stream.flush();
                }
                Reply::Mute | Reply::SlowHandshake => unreachable!(),
            }
        }
        served
    });
    (port, server)
}

/// Reads and drops bytes until the client closes the connection.
fn until_closed(socket: &mut std::net::TcpStream) {
    let mut buffer = [0; 4096];
    while socket.read(&mut buffer).is_ok_and(|read| read > 0) {}
}

/// A resolver that maps `elsewhere.invalid` to 127.0.0.1 at `port` and records each name.
pub(crate) fn loopback(port: u16, names: &Arc<std::sync::Mutex<Vec<String>>>) -> Resolve {
    let names = Arc::clone(names);
    Arc::new(move |host: &str, _| {
        names.lock().unwrap().push(host.to_owned());
        if host == "elsewhere.invalid" {
            Ok(vec![SocketAddr::from(([127, 0, 0, 1], port))])
        } else {
            Err(std::io::ErrorKind::NotFound.into())
        }
    })
}

fn never(_: &str, _: u16) -> std::io::Result<Vec<SocketAddr>> {
    panic!("an IP literal never reaches the resolver")
}

/// One GET of `<location>/pin` with the CA file `ca` and a deadline `within` from now.
fn get(location: &str, ca: &str, resolve: &Resolve, within: Duration) -> Got {
    get_interrupted(location, ca, resolve, within, &|| false)
}

fn get_interrupted(
    location: &str,
    ca: &str,
    resolve: &Resolve,
    within: Duration,
    interrupted: &dyn Fn() -> bool,
) -> Got {
    let config = client_config(&fixture(ca)).expect("the CA file");
    Get {
        config: &config,
        resolve,
        interrupted,
        deadline: Instant::now() + within,
        cap: 1 << 20,
    }
    .get(&Url::parse(location), "pin")
}

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(300);

/// The outcome of `bytes` as one response, read in the chunks that `sizes` cut (the rest in
/// one), then the end of the stream; a cap of 16 bytes.
fn parse(bytes: &[u8], sizes: &mut dyn Iterator<Item = usize>) -> Got {
    let mut rest = bytes;
    let mut read = |buffer: &mut [u8]| {
        let size = sizes
            .next()
            .unwrap_or(rest.len())
            .min(rest.len())
            .min(buffer.len());
        buffer[..size].copy_from_slice(&rest[..size]);
        rest = &rest[size..];
        Ok::<_, Failure>(size)
    };
    response(&mut read, 16)
}

fn malformed(stage: &'static str) -> Got {
    Err(Failure::Malformed(stage))
}

/// Response vectors and their outcomes, each defect alone.
fn vectors() -> Vec<(Vec<u8>, Got)> {
    let body = |head: &str| [head.as_bytes(), b"abc"].concat();
    let ok3 = Ok(Some(b"abc".to_vec()));
    let mut vectors = vec![
        (
            body("HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n"),
            ok3.clone(),
        ),
        (
            body("HTTP/1.0 200\r\ncontent-length:3\r\n\r\n"),
            ok3.clone(),
        ),
        (
            body("HTTP/1.1 200 \tO\u{80}K\r\nX-A: \t b c \t\r\nContent-Length:  3 \r\n\r\n"),
            ok3.clone(),
        ),
        (
            body("HTTP/1.1 200 OK\r\nContent-Encoding: IDENTITY\r\nContent-Length: 3\r\n\r\n"),
            ok3.clone(),
        ),
        (
            body("HTTP/1.1 200 OK\r\nContent-Length: 0000000000000000003\r\n\r\n"),
            ok3.clone(),
        ),
        // Nothing after the body is read.
        (
            body("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n"),
            Ok(Some(b"ab".to_vec())),
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec(),
            Ok(Some(Vec::new())),
        ),
        // Interim responses, skipped.
        (
            body(
                "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\nLink: </x>\r\n\r\n\
                 HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n",
            ),
            ok3.clone(),
        ),
        (
            body(&format!(
                "{}HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n",
                "HTTP/1.1 100 Continue\r\n\r\n".repeat(4)
            )),
            ok3,
        ),
        (
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\n".to_vec(),
            Ok(None),
        ),
        (
            b"HTTP/1.1 410 Gone\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec(),
            Ok(None),
        ),
        (
            b"HTTP/1.1 302 Found\r\nLocation: https://x.example/y\r\n\r\n".to_vec(),
            Err(Failure::Status(302)),
        ),
        (
            b"HTTP/1.1 101 Switching\r\n\r\n".to_vec(),
            Err(Failure::Status(101)),
        ),
        (
            b"HTTP/1.1 500 Oops\r\n\r\n".to_vec(),
            Err(Failure::Status(500)),
        ),
        (b"HTTP/1.1 042\r\n\r\n".to_vec(), Err(Failure::Status(42))),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 17\r\n\r\n".to_vec(),
            Err(Failure::TooLarge),
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 9999999999999999999\r\n\r\n".to_vec(),
            Err(Failure::TooLarge),
        ),
        (
            body("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n"),
            malformed("incomplete body"),
        ),
        (
            format!(
                "HTTP/1.1 100 Continue\r\n\r\n{}HTTP/1.1 200 OK\r\n",
                "HTTP/1.1 100 Continue\r\n\r\n".repeat(4)
            )
            .into_bytes(),
            malformed("interim responses"),
        ),
    ];
    for (head, stage) in [
        ("HTTP/2 200 OK\r\n", "status line"),
        ("HTTP/1.1 20 OK\r\n", "status line"),
        ("HTTP/1.1 2000 OK\r\n", "status line"),
        ("HTTP/1.1 200OK\r\n", "status line"),
        ("HTTP/1.1 2x0 OK\r\n", "status line"),
        ("http/1.1 200 OK\r\n", "status line"),
        ("HTTP/1.1 200 O\x01K\r\n", "status line"),
        ("\r\nHTTP/1.1 200 OK\r\n", "status line"),
        ("HTTP/1.1 200 OK\n", "status line"),
        ("HTTP/1.1 200 O\rK\r\n", "status line"),
        ("HTTP/1.1 200 OK\r\nX : y\r\n", "header line"),
        ("HTTP/1.1 200 OK\r\nX: y\r\n folded\r\n", "header line"),
        ("HTTP/1.1 200 OK\r\nX\r\n", "header line"),
        ("HTTP/1.1 200 OK\r\n: y\r\n", "header line"),
        ("HTTP/1.1 200 OK\r\nX(: y\r\n", "header line"),
        ("HTTP/1.1 200 OK\r\nX: a\x01b\r\n", "header line"),
        ("HTTP/1.1 200 OK\r\nX: a\x7fb\r\n", "header line"),
        ("HTTP/1.1 200 OK\r\nX: \u{e9}\r\n", "header line"),
        ("HTTP/1.1 200 OK\r\nX: a\rb\r\n", "header line"),
        ("HTTP/1.1 200 OK\r\nX: a\nb\r\n", "header line"),
        ("HTTP/1.1 200 OK\r\n\n", "header line"),
        ("HTTP/1.1 200 OK\r\n\r\n", "content length"),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nContent-Length: 3\r\n\r\n",
            "content length",
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: +3\r\n\r\n",
            "content length",
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: -3\r\n\r\n",
            "content length",
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 3, 3\r\n\r\n",
            "content length",
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 3 3\r\n\r\n",
            "content length",
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length:\r\n\r\n",
            "content length",
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 0x3\r\n\r\n",
            "content length",
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 00000000000000000003\r\n\r\n",
            "content length",
        ),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 3\r\n\r\n",
            "transfer encoding",
        ),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: identity\r\n\r\n",
            "transfer encoding",
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 3\r\n\r\n",
            "content encoding",
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Encoding: identity, gzip\r\nContent-Length: 3\r\n\r\n",
            "content encoding",
        ),
    ] {
        vectors.push((body(head), malformed(stage)));
    }
    vectors.push((
        head_of(HEAD_FIELDS + 1, 4096),
        malformed("too many header fields"),
    ));
    vectors
}

/// A 200 head of `fields` fields (`Content-Length: 3` the last) and `bytes` bytes in all, then
/// the body `abc`.
fn head_of(fields: usize, bytes: usize) -> Vec<u8> {
    let mut head = b"HTTP/1.1 200 OK\r\n".to_vec();
    for field in 1..fields {
        head.extend_from_slice(format!("X-{field}: v\r\n").as_bytes());
    }
    let last = b"Content-Length: 3\r\n\r\n";
    let padding = bytes - head.len() - last.len();
    let filler = head.len() - 3;
    head.splice(filler..filler, std::iter::repeat_n(b'v', padding));
    head.extend_from_slice(last);
    assert_eq!(head.len(), bytes);
    head.extend_from_slice(b"abc");
    head
}

#[test]
fn every_vector_has_its_outcome_however_its_bytes_are_split() {
    for (bytes, expected) in vectors() {
        let name = String::from_utf8_lossy(&bytes[..bytes.len().min(80)]).into_owned();
        assert_eq!(parse(&bytes, &mut std::iter::empty()), expected, "{name:?}");
        assert_eq!(
            parse(&bytes, &mut std::iter::repeat(1)),
            expected,
            "{name:?}"
        );
        for split in 1..bytes.len() {
            assert_eq!(
                parse(&bytes, &mut std::iter::once(split)),
                expected,
                "{name:?} split at {split}"
            );
        }
    }
}

#[test]
fn a_truncated_response_is_an_incomplete_body_until_its_outcome_is_decided() {
    for (bytes, expected) in vectors() {
        let name = String::from_utf8_lossy(&bytes[..bytes.len().min(80)]).into_owned();
        let mut decided = false;
        for end in 0..=bytes.len() {
            let got = parse(&bytes[..end], &mut std::iter::empty());
            if got == expected {
                decided = true;
            } else {
                assert!(
                    !decided && got == malformed("incomplete body"),
                    "{name:?} cut at {end}: {got:?}"
                );
            }
        }
        assert!(decided, "{name:?}");
    }
}

#[test]
fn the_announced_length_neither_allocates_the_body_nor_expands_a_read() {
    // This cap is for the test only. A Vec sized from this header would overflow
    // its capacity before the first body byte. EOF must just mean an incomplete body.
    let length = isize::MAX as usize + 1;
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n");
    let mut input = head.as_bytes();
    let mut read = |out: &mut [u8]| Ok(input.read(out).unwrap());
    assert_eq!(response(&mut read, length), malformed("incomplete body"));

    // Consume only the framed body, even when a later read could return more.
    let mut reads = 0;
    let mut read = |out: &mut [u8]| {
        reads += 1;
        let bytes: &[u8] = match reads {
            1 => b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\na",
            2 => {
                assert_eq!(out.len(), 1);
                b"b"
            }
            _ => panic!("read after the complete body"),
        };
        out[..bytes.len()].copy_from_slice(bytes);
        Ok(bytes.len())
    };
    assert_eq!(response(&mut read, 16), Ok(Some(b"ab".to_vec())));
}

#[test]
fn the_head_limits_hold_at_their_values() {
    let largest = head_of(HEAD_FIELDS, HEAD_BYTES);
    let ok = Ok(Some(b"abc".to_vec()));
    assert_eq!(parse(&largest, &mut std::iter::empty()), ok);
    assert_eq!(parse(&largest, &mut std::iter::once(HEAD_BYTES)), ok);
    let over = head_of(HEAD_FIELDS, HEAD_BYTES + 1);
    let too_large = malformed("header section too large");
    assert_eq!(parse(&over, &mut std::iter::empty()), too_large);
    assert_eq!(
        parse(&over[..HEAD_BYTES + 1], &mut std::iter::empty()),
        too_large
    );
    assert_eq!(
        parse(&over[..HEAD_BYTES], &mut std::iter::empty()),
        malformed("incomplete body")
    );
}

#[test]
fn the_largest_head_fed_one_byte_per_read_is_parsed_in_linear_time() {
    let head = head_of(HEAD_FIELDS, HEAD_BYTES);
    let (done, finished) = mpsc::channel();
    // A rescanning parser examines about HEAD_BYTES^2 / 2 bytes per head: about 2^31, 32 times.
    std::thread::spawn(move || {
        for _ in 0..32 {
            let got = parse(&head, &mut std::iter::repeat(1));
            assert_eq!(got, Ok(Some(b"abc".to_vec())));
        }
        done.send(()).unwrap();
    });
    finished
        .recv_timeout(Duration::from_secs(60))
        .expect("32 heads of 64 KiB, one byte per read, are parsed within 60 s");
}

#[test]
fn every_host_the_grammar_accepts_converts_to_a_server_name() {
    let alphabet = ["a", "0", "-", "x"];
    let mut labels: Vec<String> = alphabet.iter().map(|c| (*c).to_owned()).collect();
    for _ in 0..2 {
        let longer: Vec<String> = labels
            .iter()
            .flat_map(|label| alphabet.iter().map(move |c| format!("{label}{c}")))
            .collect();
        labels.extend(longer);
        labels.sort();
        labels.dedup();
    }
    let label63 = "a".repeat(63);
    let mut hosts: Vec<String> = labels
        .iter()
        .flat_map(|first| labels.iter().map(move |last| format!("{first}.{last}")))
        .collect();
    hosts.extend([
        format!("{label63}.{label63}.{label63}.{}", "b".repeat(61)),
        "xn--bcher-kva.example".to_owned(),
        "a.b.c.d.e.f".to_owned(),
        "0.0.0.0".to_owned(),
        "255.255.255.255".to_owned(),
        "127.0.0.1".to_owned(),
    ]);
    let mut accepted = 0;
    for host in hosts {
        if _https_location_refusal(&format!("https://{host}"), HttpsLocationAuthor::CommandLine)
            .is_some()
        {
            continue;
        }
        accepted += 1;
        let ip = host.parse::<std::net::Ipv4Addr>().is_ok();
        match ServerName::try_from(host.clone()) {
            Ok(ServerName::DnsName(_)) if !ip => {}
            Ok(ServerName::IpAddress(_)) if ip => {}
            other => panic!("{host}: {other:?}"),
        }
    }
    assert!(accepted > 2000, "{accepted}");
}

#[test]
fn a_ca_file_loads_every_certificate_or_names_the_first_that_does_not() {
    let ca = fixture("ca.crt");
    let other = fixture("other_ca.crt");
    assert!(client_config(&ca).is_ok());
    assert!(client_config(&[ca.clone(), other.clone()].concat()).is_ok());
    let crl = "-----BEGIN X509 CRL-----\nAAAA\n-----END X509 CRL-----\n";
    let not_a_certificate = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
    let not_base64 = "-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----\n";
    let unended = "-----BEGIN CERTIFICATE-----\nAAAA\n";
    let mut padded = ca.clone();
    padded.resize(1 << 20, b'\n');
    assert!(client_config(&padded).is_ok());
    padded.push(b'\n');
    for (bytes, problem) in [
        (Vec::new(), CaFileProblem::NoCertificate),
        (crl.as_bytes().to_vec(), CaFileProblem::NoCertificate),
        (b"no pem here\n".to_vec(), CaFileProblem::NoCertificate),
        (padded, CaFileProblem::Size),
        (
            not_a_certificate.as_bytes().to_vec(),
            CaFileProblem::Certificate(1),
        ),
        (
            [&ca, not_a_certificate.as_bytes(), &other].concat(),
            CaFileProblem::Certificate(2),
        ),
        (
            [&ca, &other, not_base64.as_bytes()].concat(),
            CaFileProblem::Certificate(3),
        ),
        (
            [&ca, unended.as_bytes()].concat(),
            CaFileProblem::Certificate(2),
        ),
    ] {
        assert_eq!(client_config(&bytes).err(), Some(problem));
    }
    assert_eq!(
        read_ca_file(std::path::Path::new(&ca_file("missing.crt"))).err(),
        Some(CaFileProblem::Read)
    );
    assert_eq!(
        read_ca_file(std::path::Path::new(FIXTURES)).err(),
        Some(CaFileProblem::Read)
    );
}

#[test]
fn a_get_by_ip_sends_exactly_the_five_lines_and_takes_the_body() {
    let (port, server) = serve("server", vec![Reply::Send(ok(b"abc"), true)]);
    let got = get(
        &format!("https://127.0.0.1:{port}/streams/v1"),
        "ca.crt",
        &(Arc::new(never) as Resolve),
        LONG,
    );
    assert_eq!(got, Ok(Some(b"abc".to_vec())));
    assert_eq!(
        server.join().unwrap().requests,
        [format!(
            "GET /streams/v1/pin HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept-Encoding: \
             identity\r\nConnection: close\r\nUser-Agent: pietto\r\n\r\n"
        )]
    );
}

#[test]
fn the_client_offers_aws_lc_rs_groups_post_quantum_first_and_agrees_it() {
    let names = |provider: &rustls::crypto::CryptoProvider| -> Vec<NamedGroup> {
        provider
            .kx_groups
            .iter()
            .map(|group| group.name())
            .collect()
    };
    let defaults = names(&rustls::crypto::aws_lc_rs::default_provider());
    assert_eq!(defaults.first(), Some(&NamedGroup::X25519MLKEM768));
    let config = client_config(&fixture("ca.crt")).unwrap();
    assert_eq!(names(config.crypto_provider()), defaults);
    let (port, server) = serve("server", vec![Reply::Send(ok(b"abc"), true)]);
    let resolve = Arc::new(never) as Resolve;
    let got = get(
        &format!("https://127.0.0.1:{port}"),
        "ca.crt",
        &resolve,
        LONG,
    );
    assert_eq!(got, Ok(Some(b"abc".to_vec())));
    assert_eq!(
        server.join().unwrap().groups,
        [Some(NamedGroup::X25519MLKEM768)]
    );
}

#[test]
fn a_get_by_name_goes_through_the_resolver_and_checks_the_name() {
    let names = Arc::default();
    let (port, server) = serve("elsewhere", vec![Reply::Send(ok(b"abc"), true)]);
    let got = get(
        &format!("https://elsewhere.invalid:{port}"),
        "ca.crt",
        &loopback(port, &names),
        LONG,
    );
    assert_eq!(got, Ok(Some(b"abc".to_vec())));
    assert_eq!(*names.lock().unwrap(), ["elsewhere.invalid"]);
    assert_eq!(
        server.join().unwrap().requests,
        [format!(
            "GET /pin HTTP/1.1\r\nHost: elsewhere.invalid:{port}\r\nAccept-Encoding: \
             identity\r\nConnection: close\r\nUser-Agent: pietto\r\n\r\n"
        )]
    );
}

#[test]
fn a_certificate_outside_the_ca_file_or_for_another_host_is_refused() {
    let never = Arc::new(never) as Resolve;
    for (certificate, ca) in [
        ("server", "other_ca.crt"),
        ("other_ip", "ca.crt"),
        // The common name says 127.0.0.1, the subject alternative name does not.
        ("common", "ca.crt"),
        ("elsewhere", "ca.crt"),
    ] {
        let (port, server) = serve(certificate, vec![Reply::Send(ok(b"abc"), true)]);
        let got = get(&format!("https://127.0.0.1:{port}"), ca, &never, LONG);
        assert_eq!(got, Err(Failure::Tls("certificate")), "{certificate} {ca}");
        assert!(server.join().unwrap().requests.is_empty());
    }
}

#[test]
fn the_body_ends_at_its_length_and_an_early_end_is_an_incomplete_body() {
    let never = Arc::new(never) as Resolve;
    let early = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nabc".to_vec();
    for (reply, expected) in [
        // No close_notify after the whole body: ignored, the body is length-framed.
        (Reply::Send(ok(b"abc"), false), Ok(Some(b"abc".to_vec()))),
        (
            Reply::Send(early.clone(), true),
            malformed("incomplete body"),
        ),
        (Reply::Send(early, false), malformed("incomplete body")),
        (Reply::Send(Vec::new(), false), malformed("incomplete body")),
        (
            Reply::Send(b"HTTP/1.1 302 Found\r\nLocation: /x\r\n\r\n".to_vec(), true),
            Err(Failure::Status(302)),
        ),
    ] {
        let (port, server) = serve("server", vec![reply]);
        let got = get(&format!("https://127.0.0.1:{port}"), "ca.crt", &never, LONG);
        assert_eq!(got, expected);
        server.join().unwrap();
    }
}

/// The handshake kinds a server saw for two GETs with `config`.
fn two_gets(config: &Arc<rustls::ClientConfig>) -> Vec<Option<HandshakeKind>> {
    let replies = (0..2).map(|_| Reply::Send(ok(b"abc"), true)).collect();
    let (port, server) = serve("server", replies);
    let location = Url::parse(&format!("https://127.0.0.1:{port}"));
    for _ in 0..2 {
        let got = Get {
            config,
            resolve: &(Arc::new(never) as Resolve),
            interrupted: &|| false,
            deadline: Instant::now() + LONG,
            cap: 16,
        }
        .get(&location, "pin");
        assert_eq!(got, Ok(Some(b"abc".to_vec())));
    }
    server.join().unwrap().handshakes
}

#[test]
fn every_connection_makes_a_full_handshake() {
    let config = client_config(&fixture("ca.crt")).unwrap();
    let full = Some(HandshakeKind::Full);
    assert_eq!(two_gets(&config), [full, full]);
    // The same server resumes a client that keeps its session: the witness tells them apart.
    let mut resuming = (*config).clone();
    resuming.resumption = Resumption::default();
    assert_eq!(
        two_gets(&Arc::new(resuming)),
        [full, Some(HandshakeKind::Resumed)]
    );
}

#[test]
fn an_expired_run_does_not_start_a_new_lookup() {
    let (started, observed) = mpsc::channel();
    let resolve: Resolve = Arc::new(move |_, _| {
        let _ = started.send(());
        Ok(Vec::new())
    });
    assert_eq!(
        get("https://pkgs.example", "ca.crt", &resolve, Duration::ZERO),
        Err(Failure::TimedOut)
    );
    drop(resolve);
    // Disconnection proves the resolver has been dropped without a lookup, even
    // if a background thread outlived the GET.
    assert_eq!(
        observed.recv_timeout(LONG),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

#[test]
fn the_deadline_bounds_silence_and_slow_progress() {
    let never = Arc::new(never) as Resolve;
    for reply in [
        Reply::Mute,
        Reply::Silent,
        Reply::SlowHandshake,
        Reply::Late,
    ] {
        let (port, server) = serve("server", vec![reply]);
        let got = get(
            &format!("https://127.0.0.1:{port}"),
            "ca.crt",
            &never,
            SHORT,
        );
        assert_eq!(got, Err(Failure::TimedOut));
        server.join().unwrap();
    }
    let (hold, held) = mpsc::channel::<()>();
    let held = Arc::new(std::sync::Mutex::new(held));
    let stuck: Resolve = Arc::new(move |_, _| {
        let _ = held.lock().unwrap().recv();
        Ok(Vec::new())
    });
    let got = get("https://pkgs.example/streams", "ca.crt", &stuck, SHORT);
    assert_eq!(got, Err(Failure::TimedOut));
    drop(hold); // ends the abandoned resolver thread
}

#[test]
fn an_interrupt_during_a_wait_ends_the_get_within_a_slice() {
    let never = Arc::new(never) as Resolve;
    let (port, server) = serve("server", vec![Reply::Mute]);
    let polls = std::cell::Cell::new(0);
    let interrupted = || {
        polls.set(polls.get() + 1);
        polls.get() == 2
    };
    let got = get_interrupted(
        &format!("https://127.0.0.1:{port}"),
        "ca.crt",
        &never,
        LONG,
        &interrupted,
    );
    assert_eq!((got, polls.get()), (Err(Failure::Interrupted), 2));
    server.join().unwrap();
}

#[test]
fn a_name_without_an_address_or_a_closed_port_fails_before_tls() {
    let none: Resolve = Arc::new(|_, _| Ok(Vec::new()));
    let names = Arc::default();
    for resolve in [none, loopback(1, &names)] {
        let got = get("https://pkgs.example", "ca.crt", &resolve, LONG);
        assert_eq!(got, Err(Failure::Resolve));
    }
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let got = get(
        &format!("https://127.0.0.1:{port}"),
        "ca.crt",
        &(Arc::new(never) as Resolve),
        LONG,
    );
    assert_eq!(got, Err(Failure::Connect));
    // Every resolved address is tried in order: a closed one, then the server.
    let (open, server) = serve("elsewhere", vec![Reply::Send(ok(b"abc"), true)]);
    let two: Resolve = Arc::new(move |_, _| {
        Ok(vec![
            SocketAddr::from(([127, 0, 0, 1], port)),
            SocketAddr::from(([127, 0, 0, 1], open)),
        ])
    });
    let got = get("https://elsewhere.invalid", "ca.crt", &two, LONG);
    assert_eq!(got, Ok(Some(b"abc".to_vec())));
    server.join().unwrap();
}
