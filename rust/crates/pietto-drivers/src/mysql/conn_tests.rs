//! The wire helpers against `tools/drivers/my_wire_dump.py`
//! (mysql-connector-python 26.10.0): statement-execute packets, format
//! parameters, scrambles, ERR packets, length-coded string lists.

use pyvalue::datetime::{Date, Datetime};
use pyvalue::decimal::DecimalValue;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

use super::*;
use crate::handshake::scripted::{SCRIPTED, late_record};

fn fixture() -> Json {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/my_wire.json"
    ))
    .expect("fixture");
    loads(&PyStr::from(text.as_str()), &mut Hooks::default()).expect("json")
}

fn get<'v>(value: &'v Json, name: &str) -> &'v Json {
    let Json::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
        .map(|(_, v)| v)
        .expect("key")
}

fn list(value: &Json) -> &[Json] {
    match value {
        Json::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn text(value: &Json) -> String {
    match value {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not a string: {other:?}"),
    }
}

fn opt_text(value: &Json) -> Option<String> {
    match value {
        Json::Null => None,
        other => Some(text(other)),
    }
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn date(s: &str) -> Date {
    let p: Vec<u32> = s.split('-').map(|x| x.parse().expect("date")).collect();
    Date {
        year: i32::try_from(p[0]).expect("year"),
        month: p[1],
        day: p[2],
    }
}

fn value(spec: &Json) -> Value {
    let [kind, v] = list(spec) else {
        panic!("param")
    };
    let v = text(v);
    match text(kind).as_str() {
        "none" => Value::None,
        "bool" => Value::Bool(v == "True"),
        "int" => Value::Int(PyInt::parse(&PyStr::from(v.as_str())).expect("int")),
        "float" => Value::Float(v.parse().expect("float")),
        "str" => Value::Str(PyStr::from(v.as_str())),
        "bytes" => Value::Bytes(hex(&v)),
        "decimal" => {
            Value::Decimal(DecimalValue::parse(&PyStr::from(v.as_str())).expect("decimal"))
        }
        "date" => Value::Date(date(&v)),
        "datetime" => {
            let (d, t) = v.split_once('T').expect("T");
            let (hms, micro) = t.split_once('.').unwrap_or((t, "0"));
            let h: Vec<u32> = hms.split(':').map(|x| x.parse().expect("time")).collect();
            let dt = Datetime {
                date: date(d),
                hour: h[0],
                minute: h[1],
                second: h[2],
                microsecond: micro.parse().expect("us"),
                utcoffset: None,
            };
            Value::Datetime(dt, None)
        }
        "timedelta" => {
            let p: Vec<i64> = v.split(' ').map(|x| x.parse().expect("td")).collect();
            Value::Timedelta {
                days: p[0],
                seconds: p[1],
                microseconds: p[2],
            }
        }
        other => panic!("kind {other}"),
    }
}

/// `["ok", hex]` or `["raise", class]` against a result.
fn check(expected: &Json, got: Result<Vec<u8>, MyError>) -> bool {
    let [kind, v] = list(expected) else {
        panic!("outcome")
    };
    match (text(kind).as_str(), got) {
        ("ok", Ok(bytes)) => to_hex(&bytes) == text(v),
        ("raise", Err(e)) => e.class == text(v),
        _ => false,
    }
}

#[test]
fn make_stmt_execute_matches_the_connector() {
    let fx = fixture();
    let cases = list(get(&fx, "execute"));
    let mut bad = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        let [params, attrs, expected] = list(case) else {
            panic!("case")
        };
        let params: Vec<Value> = list(params).iter().map(value).collect();
        let attrs = matches!(attrs, Json::Bool(true));
        if !check(
            expected,
            make_stmt_execute(7, &params, params.len(), 0, attrs),
        ) {
            bad.push(i);
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} execute cases differ, first {:?}",
        bad.len(),
        cases.len(),
        &bad[..bad.len().min(5)]
    );
}

#[test]
fn format_parameters_match_the_connector() {
    let fx = fixture();
    let cases = list(get(&fx, "text"));
    let mut bad = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        let [param, mode, expected] = list(case) else {
            panic!("case")
        };
        if !check(expected, text_param(&value(param), &text(mode))) {
            bad.push(i);
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} text cases differ, first {:?}",
        bad.len(),
        cases.len(),
        &bad[..bad.len().min(5)]
    );
}

#[test]
fn scrambles_match_the_plugin() {
    let fx = fixture();
    for case in list(get(&fx, "scramble")) {
        let [pw, nonce, expected] = list(case) else {
            panic!("case")
        };
        assert_eq!(
            to_hex(&scramble(&text(pw), &hex(&text(nonce)))),
            text(expected)
        );
    }
}

#[test]
fn err_packets_match_get_exception() {
    let fx = fixture();
    for case in list(get(&fx, "err")) {
        let [pkt, expected] = list(case) else {
            panic!("case")
        };
        let [class, errno, state, msg] = list(expected) else {
            panic!("expected")
        };
        let e = get_exception(&hex(&text(pkt)));
        let Json::Int(errno) = errno else {
            panic!("errno")
        };
        assert_eq!(
            (
                e.class.to_owned(),
                e.errno.map(i64::from),
                e.sqlstate,
                e.message
            ),
            (
                text(class),
                errno.decimal_unlimited().parse().ok(),
                opt_text(state),
                text(msg)
            ),
            "packet {}",
            text(pkt)
        );
    }
}

#[test]
fn lc_string_lists_match_utils() {
    let fx = fixture();
    for case in list(get(&fx, "lcl")) {
        let [buf, expected] = list(case) else {
            panic!("case")
        };
        let got = read_lc_string_list(&hex(&text(buf))).map(|cells| {
            cells
                .iter()
                .map(|c| c.as_deref().map(to_hex))
                .collect::<Vec<_>>()
        });
        let expected = match expected {
            Json::Null => None,
            other => Some(list(other).iter().map(opt_text).collect::<Vec<_>>()),
        };
        assert_eq!(got, expected, "buffer {}", text(buf));
    }
}

/// A server that stops answering before a cursor's ping is a timeout, as within a statement, after
/// the cursor's own wait; one that has closed the connection is no server.
#[test]
fn a_ping_that_times_out_says_so() {
    for (open, class) in [(false, "OperationalError"), (true, "ReadTimeoutError")] {
        let peer = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = peer.local_addr().expect("address");
        let mut conn = Connection::new();
        conn.read_timeout = Some(30);
        conn.socket = Some(Socket {
            stream: Some(Stream::Plain(TcpStream::connect(address).expect("connect"))),
            tls_failed: false,
            pktnr: 0,
            connecting: None,
            address: String::new(),
        });
        let held = peer.accept().expect("accept");
        let held = open.then_some(held);
        let since = std::time::Instant::now();
        let refused = conn.cursor(Some(1), Some(1)).expect_err("no ping");
        assert_eq!(refused.class, class);
        assert!(since.elapsed() < Duration::from_secs(15));
        drop(held);
    }
}

/// A connection that ends while a statement with parameters asks for the `sql_mode` says so.
#[test]
fn a_sql_mode_that_does_not_come_is_no_fault_of_a_parameter() {
    for (open, class) in [(false, "OperationalError"), (true, "ReadTimeoutError")] {
        let peer = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = peer.local_addr().expect("address");
        let mut conn = Connection::new();
        conn.read_timeout = Some(1);
        conn.socket = Some(Socket {
            stream: Some(Stream::Plain(TcpStream::connect(address).expect("connect"))),
            tls_failed: false,
            pktnr: 0,
            connecting: None,
            address: String::new(),
        });
        let held = peer.accept().expect("accept");
        let held = open.then_some(held);
        let mut cursor = Cursor::new(Some(1), Some(1));
        let asked = cursor.execute(&mut conn, "SELECT %s", &[Value::None]);
        assert_eq!(asked.expect_err("no sql_mode").class, class);
        drop(held);
    }
}

/// An attempt to connect within `seconds` to a server that `serve` plays, and how long it took.
fn connected(
    seconds: u64,
    serve: impl FnOnce(&mut TcpStream) + Send + 'static,
) -> (Result<(), MyError>, Duration) {
    let peer = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = peer.local_addr().expect("address").port();
    let served = std::thread::spawn(move || {
        let (mut tcp, _) = peer.accept().expect("accept");
        serve(&mut tcp);
        let _ = tcp.read_to_end(&mut Vec::new());
    });
    let since = Instant::now();
    let made = Connection::new().connect(&ConnectParams {
        host: "127.0.0.1",
        port,
        database: "",
        user: "u",
        password: "p",
        connection_timeout: seconds,
        read_timeout: 10,
        write_timeout: 10,
        ssl_ca: &(SCRIPTED.to_owned() + "ca.crt"),
        verify_identity: false,
    });
    let took = since.elapsed();
    served.join().expect("the server's side");
    (made, took)
}

/// A server that goes on just before the end of the wait and then falls silent, in each part of a
/// connection: the attempt ends at its one deadline, as a timeout and not as a lost connection.
#[test]
fn a_connection_has_one_deadline() {
    // Protocol 10, the version, 13 bytes, the capability SSL, and nothing else that is read.
    let mut greeting = [&[39, 0, 0, 0, 10][..], b"8.4.13\0", &[0; 31]].concat();
    greeting[4 + 1 + 7 + 14] = 8;
    let (first, rest) = greeting.split_at(20);
    let record = [22, 3, 3, 0, 100, 2];
    let parts = [
        (vec![], vec![]),
        (vec![], first.to_vec()),
        (first.to_vec(), rest.to_vec()),
        (greeting.clone(), record.to_vec()),
    ];
    let mut attempts: Vec<_> = (parts.into_iter())
        .map(|(now, late)| {
            std::thread::spawn(move || {
                connected(2, move |tcp| {
                    tcp.write_all(&now).expect("the first part");
                    std::thread::sleep(Duration::from_millis(1500));
                    tcp.write_all(&late).expect("the second part");
                })
            })
        })
        .collect();
    // Over TLS, after the account: a part of the record that signs in, or all of it and then no
    // answer to the first statement.
    for part in [Some(20), None] {
        let greeting = greeting.clone();
        attempts.push(std::thread::spawn(move || {
            connected(2, move |tcp| {
                tcp.write_all(&greeting).expect("greeting");
                tcp.read_exact(&mut [0; 36]).expect("the request for TLS");
                late_record(tcp, &[7, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0], part);
            })
        }));
    }
    let classes = [
        ["ConnectionTimeoutError"; 5].as_slice(),
        &["ReadTimeoutError"],
    ]
    .concat();
    for (attempt, class) in attempts.into_iter().zip(classes) {
        let (made, took) = attempt.join().expect("an attempt");
        assert_eq!(made.expect_err("a timeout").class, class);
        assert!(took < Duration::from_secs(3), "{class}: {took:?}");
    }
}

/// The peer sees the end of a connection whose read or write timed out, also while another holder
/// of the socket lives (`shutdown_handle`).
#[test]
fn a_timeout_closes_the_connection() {
    let peer = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = peer.local_addr().expect("address");
    for (size, class) in [(1, "ReadTimeoutError"), (32 << 20, "WriteTimeoutError")] {
        let mut conn = Connection::new();
        conn.socket = Some(Socket {
            stream: Some(Stream::Plain(TcpStream::connect(address).expect("connect"))),
            tls_failed: false,
            pktnr: 0,
            connecting: None,
            address: String::new(),
        });
        let held = conn.shutdown_handle();
        let (mut other, _) = peer.accept().expect("accept");
        let sent = conn.send_cmd(QUERY, &vec![b' '; size], true, Some(1), Some(1));
        assert_eq!(sent.expect_err("a timeout").class, class);
        assert!(!conn.is_open(), "{class}");
        let _ = other.set_read_timeout(Some(Duration::from_secs(5)));
        assert!(other.read_to_end(&mut Vec::new()).is_ok(), "{class}");
        drop(held);
    }
}
