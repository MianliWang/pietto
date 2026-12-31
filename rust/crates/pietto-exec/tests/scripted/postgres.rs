//! A scripted PostgreSQL 18 server for the `postgres_adbc` route (the pinned ADBC driver's
//! libpq) and pietto-drivers' `postgres` client: protocol 3.0 startup without TLS, SCRAM-SHA-256
//! (the client's proof is checked against the case's password), then the simple and extended
//! query protocols and `COPY (...) TO STDOUT (FORMAT binary)`. Each statement (a simple query,
//! an executed portal, a COPY's inner query) goes to the case's script first; when it declines
//! (`None`), the healthy session answers from the [`World`]. Every login, message and cancel
//! request is recorded in [`Server::events`].

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use aws_lc_rs::{digest, hmac, pbkdf2};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;

use super::Stream;

pub const BOOL: u32 = 16;
pub const INT8: u32 = 20;
pub const INT2: u32 = 21;
pub const INT4: u32 = 23;
pub const TEXT: u32 = 25;
pub const FLOAT8: u32 = 701;
pub const NUMERIC: u32 = 1700;
pub const DATE: u32 = 1082;
pub const TIMESTAMPTZ: u32 = 1184;

/// `(oid, typname, typreceive, typarray)` the driver's type resolver reads.
const TYPES: &[(u32, &str, &str, u32)] = &[
    (16, "bool", "boolrecv", 1000),
    (17, "bytea", "bytearecv", 1001),
    (18, "char", "charrecv", 1002),
    (19, "name", "namerecv", 1003),
    (20, "int8", "int8recv", 1016),
    (21, "int2", "int2recv", 1005),
    (23, "int4", "int4recv", 1007),
    (25, "text", "textrecv", 1009),
    (26, "oid", "oidrecv", 1028),
    (700, "float4", "float4recv", 1021),
    (701, "float8", "float8recv", 1022),
    (1043, "varchar", "varcharrecv", 1015),
    (1082, "date", "date_recv", 1182),
    (1114, "timestamp", "timestamp_recv", 1115),
    (1184, "timestamptz", "timestamptz_recv", 1185),
    (1700, "numeric", "numeric_recv", 1231),
    (2950, "uuid", "uuid_recv", 2951),
];

/// A result value.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Null,
    Int(i64),
    Bool(bool),
    Float(f64),
    Text(String),
    /// Decimal text.
    Numeric(String),
}

/// Result rows: column names and type OIDs, rows.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    pub cols: Vec<(String, u32)>,
    pub rows: Vec<Vec<Cell>>,
}

impl Rows {
    #[must_use]
    pub fn new(cols: &[(&str, u32)], rows: Vec<Vec<Cell>>) -> Self {
        Self {
            cols: cols.iter().map(|(n, t)| ((*n).to_owned(), *t)).collect(),
            rows,
        }
    }
}

/// The answer to one statement.
#[derive(Clone, Debug)]
pub enum Reply {
    Rows(Rows),
    /// A command's tag (`BEGIN`, `SET`, ...).
    Command(String),
    /// An ErrorResponse: SQLSTATE and message.
    Error(String, String),
    /// Rows, then an ErrorResponse in place of their end.
    Cut(Rows, String, String),
    /// The rows again and again until a cancel ends the statement.
    Endless(Rows),
    /// The columns, and of a row of so many bytes the first five: the server sends no more of it.
    Stalled(Rows, u32),
    /// Close the connection without answering.
    HangUp,
}

/// A frontend message.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Query(String),
    Parse {
        name: String,
        sql: String,
        types: Vec<u32>,
    },
    /// Each parameter's format code and bytes, and the result format codes.
    Bind {
        statement: String,
        params: Vec<(i16, Option<Vec<u8>>)>,
        results: Vec<i16>,
    },
    /// `S` and a statement's name, or `P`.
    Describe(u8, String),
    Execute,
    Sync,
    Close,
    Flush,
    Terminate,
    Other(u8),
}

/// A startup: its parameters, and whether the SCRAM proof matched the world's password.
#[derive(Clone, Debug)]
pub struct Login {
    pub conn: usize,
    pub params: Vec<(String, String)>,
    pub password_ok: bool,
}

impl Login {
    #[must_use]
    pub fn param(&self, name: &str) -> Option<&str> {
        (self.params.iter())
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Login(Login),
    Msg(usize, Msg),
    /// A statement the server ran (simple query, executed portal, COPY's inner query), with its
    /// text parameters.
    Statement(usize, String, Vec<Option<String>>),
    /// A CancelRequest: the backend process id it named.
    Cancel(i32),
    Gone(usize),
}

/// A statement's text, its text parameters (`None`: any) and its rows.
pub type Answer = (String, Option<Vec<Option<String>>>, Rows);

/// The healthy session's facts.
#[derive(Clone, Debug)]
pub struct World {
    pub password: String,
    /// Statement text (as sent), its text parameters (`None`: any) and its rows.
    pub answers: Vec<Answer>,
}

/// One connection's state.
#[derive(Debug)]
pub struct Session {
    /// Accept order (CancelRequest connections count too).
    pub conn: usize,
    pub pid: i32,
    /// ReadyForQuery's status: `I`, `T` or `E`.
    pub status: u8,
    events: Arc<Mutex<Vec<Event>>>,
}

impl Session {
    /// Whether the server has had a CancelRequest.
    fn has_cancel(&self) -> bool {
        let events = self.events.lock().expect("events");
        events.iter().any(|e| matches!(e, Event::Cancel(_)))
    }

    /// Wait until the server has had `count` CancelRequests; false when they do not come.
    pub fn canceled(&self, count: usize) -> bool {
        let seen = || {
            let events = self.events.lock().expect("events");
            events
                .iter()
                .filter(|e| matches!(e, Event::Cancel(_)))
                .count()
        };
        (0..2000).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            seen() >= count
        })
    }
}

type Script = dyn Fn(&mut Session, &str, &[Option<String>]) -> Option<Reply> + Send + Sync;
/// What every connection's thread shares.
type Shared = (World, Box<Script>, Arc<Mutex<Vec<Event>>>);

pub struct Server {
    pub port: u16,
    pub events: Arc<Mutex<Vec<Event>>>,
}

impl Server {
    /// Listen on 127.0.0.1 (the world is made for the port); connection `n` gets the backend
    /// pid `200 + n`.
    pub fn start(
        world: impl FnOnce(u16) -> World,
        script: impl Fn(&mut Session, &str, &[Option<String>]) -> Option<Reply> + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        let events = Arc::new(Mutex::new(Vec::new()));
        let shared: Arc<Shared> = Arc::new((world(port), Box::new(script), events.clone()));
        std::thread::spawn(move || {
            for (conn, stream) in listener.incoming().enumerate() {
                let Ok(stream) = stream else { continue };
                let shared = shared.clone();
                std::thread::spawn(move || {
                    let _ = serve(conn, stream, &shared);
                    shared.2.lock().expect("events").push(Event::Gone(conn));
                });
            }
        });
        Self { port, events }
    }

    #[must_use]
    pub fn events(&self) -> Vec<Event> {
        self.events.lock().expect("events").clone()
    }

    #[must_use]
    pub fn logins(&self) -> Vec<Login> {
        (self.events().into_iter())
            .filter_map(|e| match e {
                Event::Login(l) => Some(l),
                _ => None,
            })
            .collect()
    }

    /// The statements every connection ran, in order.
    #[must_use]
    pub fn statements(&self) -> Vec<(String, Vec<Option<String>>)> {
        (self.events().into_iter())
            .filter_map(|e| match e {
                Event::Statement(_, sql, params) => Some((sql, params)),
                _ => None,
            })
            .collect()
    }

    /// The statements' texts, in order.
    #[must_use]
    pub fn sql(&self) -> Vec<String> {
        self.statements().into_iter().map(|(s, _)| s).collect()
    }

    /// The parameter type OIDs of every Parse whose text is `sql`.
    #[must_use]
    pub fn parse_types(&self, sql: &str) -> Vec<Vec<u32>> {
        (self.events().into_iter())
            .filter_map(|e| match e {
                Event::Msg(_, Msg::Parse { sql: s, types, .. }) if s == sql => Some(types),
                _ => None,
            })
            .collect()
    }
}

fn read_n(stream: &mut Stream, n: usize) -> io::Result<Vec<u8>> {
    let mut buf = vec![0u8; n];
    stream.read_exact(&mut buf)?;
    Ok(buf)
}

fn be32(b: &[u8]) -> i32 {
    i32::from_be_bytes(b[..4].try_into().expect("4 bytes"))
}

fn be16(b: &[u8]) -> i16 {
    i16::from_be_bytes(b[..2].try_into().expect("2 bytes"))
}

/// A backend message.
fn msg(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(((body.len() + 4) as u32).to_be_bytes());
    out.extend_from_slice(body);
    out
}

fn cstr(text: &str) -> Vec<u8> {
    let mut out = text.as_bytes().to_vec();
    out.push(0);
    out
}

fn take_cstr(buf: &mut &[u8]) -> String {
    let at = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    let s = String::from_utf8_lossy(&buf[..at]).into_owned();
    *buf = buf.get(at + 1..).unwrap_or(&[]);
    s
}

fn auth(code: i32, data: &[u8]) -> Vec<u8> {
    let mut body = code.to_be_bytes().to_vec();
    body.extend_from_slice(data);
    msg(b'R', &body)
}

fn error(sqlstate: &str, message: &str) -> Vec<u8> {
    let mut body = Vec::new();
    for (field, value) in [
        (b'S', "ERROR"),
        (b'V', "ERROR"),
        (b'C', sqlstate),
        (b'M', message),
    ] {
        body.push(field);
        body.extend(cstr(value));
    }
    body.push(0);
    msg(b'E', &body)
}

fn ready(status: u8) -> Vec<u8> {
    msg(b'Z', &[status])
}

fn complete(tag: &str) -> Vec<u8> {
    msg(b'C', &cstr(tag))
}

fn row_description(cols: &[(String, u32)], format: i16) -> Vec<u8> {
    let mut body = (cols.len() as i16).to_be_bytes().to_vec();
    for (name, oid) in cols {
        body.extend(cstr(name));
        body.extend(0i32.to_be_bytes());
        body.extend(0i16.to_be_bytes());
        body.extend(oid.to_be_bytes());
        let size: i16 = match *oid {
            INT8 | FLOAT8 => 8,
            INT4 => 4,
            BOOL => 1,
            _ => -1,
        };
        body.extend(size.to_be_bytes());
        body.extend((-1i32).to_be_bytes());
        body.extend(format.to_be_bytes());
    }
    msg(b'T', &body)
}

/// PostgreSQL's binary `numeric`: base-10000 digits around the decimal point.
fn numeric_binary(text: &str) -> Vec<u8> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |d| (true, d));
    let (int, frac) = digits.split_once('.').unwrap_or((digits, ""));
    let int = int.trim_start_matches('0');
    let pad = (4 - int.len() % 4) % 4;
    let int = "0".repeat(pad) + int;
    let frac_pad = (4 - frac.len() % 4) % 4;
    let frac_full = frac.to_owned() + &"0".repeat(frac_pad);
    let groups = |s: &str| -> Vec<i16> {
        (s.as_bytes().chunks(4))
            .map(|c| {
                std::str::from_utf8(c)
                    .expect("ASCII")
                    .parse()
                    .expect("digits")
            })
            .collect()
    };
    let mut all = groups(&int);
    let mut weight = all.len() as i16 - 1;
    all.extend(groups(&frac_full));
    while all.first() == Some(&0) {
        all.remove(0);
        weight -= 1;
    }
    while all.last() == Some(&0) {
        all.pop();
    }
    if all.is_empty() {
        weight = 0;
    }
    let mut out = (all.len() as i16).to_be_bytes().to_vec();
    out.extend(weight.to_be_bytes());
    out.extend((if negative { 0x4000u16 } else { 0 }).to_be_bytes());
    out.extend((frac.len() as i16).to_be_bytes());
    for d in all {
        out.extend(d.to_be_bytes());
    }
    out
}

/// A cell's bytes in the text or binary format for its column type.
fn encode(cell: &Cell, oid: u32, binary: bool) -> Option<Vec<u8>> {
    Some(match (cell, binary) {
        (Cell::Null, _) => return None,
        (Cell::Int(n), true) if [INT4, DATE].contains(&oid) => (*n as i32).to_be_bytes().to_vec(),
        (Cell::Int(n), true) => n.to_be_bytes().to_vec(),
        (Cell::Bool(b), true) => vec![u8::from(*b)],
        (Cell::Float(x), true) => x.to_be_bytes().to_vec(),
        (Cell::Numeric(s), true) => numeric_binary(s),
        (Cell::Int(n), false) => n.to_string().into_bytes(),
        (Cell::Bool(b), false) => if *b { "t" } else { "f" }.into(),
        (Cell::Float(x), false) => x.to_string().into_bytes(),
        (Cell::Text(s) | Cell::Numeric(s), _) => s.clone().into_bytes(),
    })
}

fn data_row(row: &[Cell], cols: &[(String, u32)], binary: bool) -> Vec<u8> {
    let mut body = (row.len() as i16).to_be_bytes().to_vec();
    for (cell, (_, oid)) in row.iter().zip(cols) {
        match encode(cell, *oid, binary) {
            None => body.extend((-1i32).to_be_bytes()),
            Some(bytes) => {
                body.extend((bytes.len() as i32).to_be_bytes());
                body.extend(bytes);
            }
        }
    }
    msg(b'D', &body)
}

/// The binary COPY stream of `rows` as PostgreSQL sends it: one CopyData per tuple (the header
/// with the first), then the trailer.
fn copy_data(rows: &Rows) -> Vec<Vec<u8>> {
    let mut data = b"PGCOPY\n\xff\r\n\0".to_vec();
    data.extend(0i32.to_be_bytes());
    data.extend(0i32.to_be_bytes());
    let mut out = Vec::new();
    for row in &rows.rows {
        data.extend((row.len() as i16).to_be_bytes());
        for (cell, (_, oid)) in row.iter().zip(&rows.cols) {
            match encode(cell, *oid, true) {
                None => data.extend((-1i32).to_be_bytes()),
                Some(bytes) => {
                    data.extend((bytes.len() as i32).to_be_bytes());
                    data.extend(bytes);
                }
            }
        }
        out.push(std::mem::take(&mut data));
    }
    data.extend((-1i16).to_be_bytes());
    out.push(data);
    out
}

/// A bound parameter as text: a binary one decoded by its declared type.
fn param_text(bytes: &[u8], format: i16, oid: u32) -> String {
    match (format, oid, bytes.len()) {
        (1, INT8, 8) => i64::from_be_bytes(bytes.try_into().expect("8 bytes")).to_string(),
        (1, INT4, 4) => be32(bytes).to_string(),
        (1, INT2, 2) => be16(bytes).to_string(),
        (1, BOOL, 1) => if bytes[0] == 0 { "f" } else { "t" }.to_owned(),
        (1, FLOAT8, 8) => f64::from_be_bytes(bytes.try_into().expect("8 bytes")).to_string(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// The query inside `COPY (...) TO STDOUT (FORMAT binary)`.
fn copy_inner(sql: &str) -> Option<&str> {
    (sql.strip_prefix("COPY (")).and_then(|s| s.strip_suffix(") TO STDOUT (FORMAT binary)"))
}

/// A binary COPY OUT of `rows`: CopyOutResponse, one CopyData, CopyDone, CommandComplete.
fn copy_out(rows: &Rows) -> Vec<u8> {
    let mut head = vec![1u8];
    head.extend((rows.cols.len() as i16).to_be_bytes());
    for _ in &rows.cols {
        head.extend(1i16.to_be_bytes());
    }
    let mut out = msg(b'H', &head);
    for data in copy_data(rows) {
        out.extend(msg(b'd', &data));
    }
    out.extend(msg(b'c', b""));
    out.extend(complete(&format!("COPY {}", rows.rows.len())));
    out
}

/// The tag of a statement that returns rows, or a command's.
fn tag(sql: &str, rows: usize) -> String {
    let word = sql.split_whitespace().next().unwrap_or("").to_uppercase();
    match word.as_str() {
        "SELECT" | "WITH" | "VALUES" | "TABLE" => format!("SELECT {rows}"),
        other => other.to_owned(),
    }
}

/// The healthy session's answer.
fn healthy(
    world: &World,
    session: &mut Session,
    sql: &str,
    params: &[Option<String>],
    describe: bool,
) -> Reply {
    let upper = sql.trim_start().to_uppercase();
    if upper.starts_with("BEGIN") {
        return Reply::Command("BEGIN".to_owned());
    }
    if upper == "COMMIT" || upper == "ROLLBACK" {
        return Reply::Command(upper);
    }
    if upper.starts_with("SAVEPOINT ") {
        return Reply::Command("SAVEPOINT".to_owned());
    }
    if upper.starts_with("LOCK TABLE ") {
        return Reply::Command("LOCK TABLE".to_owned());
    }
    if upper.starts_with("ROLLBACK TO ") {
        session.status = b'T';
        return Reply::Command("ROLLBACK".to_owned());
    }
    if sql == "SELECT version();" || sql == "SELECT version()" {
        let v = "PostgreSQL 18.6 on x86_64-pc-linux-gnu, compiled by gcc, 64-bit";
        return Reply::Rows(Rows::new(
            &[("version", TEXT)],
            vec![vec![Cell::Text(v.into())]],
        ));
    }
    if sql.contains("FROM pg_catalog.pg_type WHERE (typreceive != 0") {
        let rows = (TYPES.iter())
            .map(|(oid, name, recv, array)| {
                vec![
                    Cell::Int(i64::from(*oid)),
                    Cell::Text((*name).to_owned()),
                    Cell::Text((*recv).to_owned()),
                    Cell::Int(0),
                    Cell::Int(0),
                    Cell::Int(i64::from(*array)),
                ]
            })
            .collect();
        let cols = [
            ("oid", 26),
            ("typname", 19),
            ("typreceive", TEXT),
            ("typbasetype", 26),
            ("typrelid", 26),
            ("typarray", 26),
        ];
        return Reply::Rows(Rows::new(&cols, rows));
    }
    if sql.contains("pg_catalog.pg_attribute") && params.is_empty() && !sql.contains("$1") {
        let cols = [("attrelid", 26), ("attnum", 21), ("atttypid", 26)];
        return Reply::Rows(Rows::new(&cols, Vec::new()));
    }
    // The arguments tell most answers apart sooner than the long texts of the catalog's reads.
    let found = (world.answers.iter())
        .find(|(s, p, _)| (describe || p.as_ref().is_none_or(|p| p == params)) && s == sql);
    if let Some((_, _, rows)) = found {
        return Reply::Rows(rows.clone());
    }
    Reply::Error(
        "42601".to_owned(),
        format!("scripted: no answer for {sql:?} {params:?}"),
    )
}

/// The statement's reply and the session's status after it.
fn run(shared: &Shared, session: &mut Session, sql: &str, params: &[Option<String>]) -> Reply {
    shared.2.lock().expect("events").push(Event::Statement(
        session.conn,
        sql.to_owned(),
        params.to_vec(),
    ));
    let reply = (shared.1)(session, sql, params)
        .unwrap_or_else(|| healthy(&shared.0, session, sql, params, false));
    match &reply {
        Reply::Error(..) | Reply::Cut(..) | Reply::Endless(_) | Reply::Stalled(..)
            if session.status == b'T' =>
        {
            session.status = b'E';
        }
        Reply::Command(t) if t == "BEGIN" => session.status = b'T',
        Reply::Command(t) if t == sql && (t == "COMMIT" || t == "ROLLBACK") => {
            session.status = b'I';
        }
        _ => {}
    }
    reply
}

/// SCRAM-SHA-256 (RFC 7677) with the world's password: true when the client's proof matches.
fn scram(stream: &mut Stream, password: &str) -> io::Result<bool> {
    stream.write_all(&auth(10, b"SCRAM-SHA-256\0\0"))?;
    stream.flush()?;
    let (_, body) = frontend(stream)?;
    let mut rest = &body[..];
    let _mechanism = take_cstr(&mut rest);
    let first = String::from_utf8_lossy(&rest[4..]).into_owned();
    let bare = first.splitn(3, ',').nth(2).unwrap_or("").to_owned();
    let client_nonce = bare
        .split(',')
        .find_map(|p| p.strip_prefix("r="))
        .unwrap_or("");
    let salt = b"scripted-salt-16";
    let iterations = 4096u32;
    let nonce = format!("{client_nonce}scriptedservernonce");
    let server_first = format!("r={nonce},s={},i={iterations}", B64.encode(salt));
    stream.write_all(&auth(11, server_first.as_bytes()))?;
    stream.flush()?;
    let (_, body) = frontend(stream)?;
    let last = String::from_utf8_lossy(&body).into_owned();
    let (without_proof, proof) = last.rsplit_once(",p=").unwrap_or((&last, ""));
    let mut salted = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        std::num::NonZeroU32::new(iterations).expect("nonzero"),
        salt,
        password.as_bytes(),
        &mut salted,
    );
    let key = hmac::Key::new(hmac::HMAC_SHA256, &salted);
    let client_key = hmac::sign(&key, b"Client Key");
    let stored = digest::digest(&digest::SHA256, client_key.as_ref());
    let message = format!("{bare},{server_first},{without_proof}");
    let signature = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, stored.as_ref()),
        message.as_bytes(),
    );
    let proof = B64.decode(proof).unwrap_or_default();
    let ok = proof.len() == 32 && {
        let recovered: Vec<u8> = (proof.iter().zip(signature.as_ref()))
            .map(|(a, b)| a ^ b)
            .collect();
        digest::digest(&digest::SHA256, &recovered).as_ref() == stored.as_ref()
    };
    if !ok {
        stream.write_all(&error("28P01", "password authentication failed"))?;
        stream.flush()?;
        return Ok(false);
    }
    let server_key = hmac::sign(&key, b"Server Key");
    let verifier = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, server_key.as_ref()),
        message.as_bytes(),
    );
    let last = format!("v={}", B64.encode(verifier.as_ref()));
    stream.write_all(&auth(12, last.as_bytes()))?;
    Ok(true)
}

/// One tagged frontend message.
fn frontend(stream: &mut Stream) -> io::Result<(u8, Vec<u8>)> {
    let head = read_n(stream, 5)?;
    let len = be32(&head[1..]) as usize;
    Ok((head[0], read_n(stream, len.saturating_sub(4))?))
}

fn serve(conn: usize, tcp: TcpStream, shared: &Shared) -> io::Result<()> {
    let mut stream = Stream::Plain(tcp);
    let events = &shared.2;
    let push = |e: Event| events.lock().expect("events").push(e);
    // Startup, after refused SSL or GSS encryption requests.
    let params = loop {
        let len = be32(&read_n(&mut stream, 4)?) as usize;
        let body = read_n(&mut stream, len - 4)?;
        match be32(&body) {
            80_877_103 | 80_877_104 => stream.write_all(b"N")?,
            80_877_102 => {
                push(Event::Cancel(be32(&body[4..])));
                return Ok(());
            }
            _ => {
                let mut rest = &body[4..];
                let mut params = Vec::new();
                while rest.first().is_some_and(|b| *b != 0) {
                    let k = take_cstr(&mut rest);
                    let v = take_cstr(&mut rest);
                    params.push((k, v));
                }
                break params;
            }
        }
    };
    let password_ok = scram(&mut stream, &shared.0.password)?;
    push(Event::Login(Login {
        conn,
        params: params.clone(),
        password_ok,
    }));
    if !password_ok {
        return Ok(());
    }
    let mut session = Session {
        conn,
        pid: 200 + conn as i32,
        status: b'I',
        events: shared.2.clone(),
    };
    let mut out = auth(0, b"");
    let param = |k: &str| {
        (params.iter())
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
    };
    for (k, v) in [
        (
            "application_name",
            param("application_name").unwrap_or_default(),
        ),
        ("client_encoding", "UTF8".to_owned()),
        ("DateStyle", "ISO, MDY".to_owned()),
        ("default_transaction_read_only", "off".to_owned()),
        ("in_hot_standby", "off".to_owned()),
        ("integer_datetimes", "on".to_owned()),
        ("IntervalStyle", "postgres".to_owned()),
        ("is_superuser", "off".to_owned()),
        ("scram_iterations", "4096".to_owned()),
        ("search_path", "pg_catalog".to_owned()),
        ("server_encoding", "UTF8".to_owned()),
        ("server_version", "18.6".to_owned()),
        ("session_authorization", param("user").unwrap_or_default()),
        ("standard_conforming_strings", "on".to_owned()),
        ("TimeZone", "UTC".to_owned()),
    ] {
        let mut body = cstr(k);
        body.extend(cstr(&v));
        out.extend(msg(b'S', &body));
    }
    let mut key = session.pid.to_be_bytes().to_vec();
    key.extend(7i32.to_be_bytes());
    out.extend(msg(b'K', &key));
    out.extend(ready(b'I'));
    stream.write_all(&out)?;
    stream.flush()?;
    // Extended protocol state.
    let mut statements: HashMap<String, (String, Vec<u32>)> = HashMap::new();
    let mut portals: HashMap<String, (String, Vec<Option<String>>, bool)> = HashMap::new();
    let mut skipping = false;
    loop {
        let (kind, body) = frontend(&mut stream)?;
        let mut rest = &body[..];
        let message = match kind {
            b'Q' => Msg::Query(take_cstr(&mut rest)),
            b'P' => {
                let name = take_cstr(&mut rest);
                let sql = take_cstr(&mut rest);
                let n = be16(rest) as usize;
                let types = (0..n).map(|i| be32(&rest[2 + 4 * i..]) as u32).collect();
                Msg::Parse { name, sql, types }
            }
            b'B' => {
                let _portal = take_cstr(&mut rest);
                let statement = take_cstr(&mut rest);
                let nf = be16(rest) as usize;
                let formats: Vec<i16> = (0..nf).map(|i| be16(&rest[2 + 2 * i..])).collect();
                rest = &rest[2 + 2 * nf..];
                let n = be16(rest) as usize;
                rest = &rest[2..];
                let mut params = Vec::new();
                for i in 0..n {
                    let len = be32(rest);
                    rest = &rest[4..];
                    let format = formats
                        .get(if nf == 1 { 0 } else { i })
                        .copied()
                        .unwrap_or(0);
                    if len < 0 {
                        params.push((format, None));
                    } else {
                        params.push((format, Some(rest[..len as usize].to_vec())));
                        rest = &rest[len as usize..];
                    }
                }
                let nr = be16(rest) as usize;
                let results = (0..nr).map(|i| be16(&rest[2 + 2 * i..])).collect();
                Msg::Bind {
                    statement,
                    params,
                    results,
                }
            }
            b'D' => {
                let what = rest[0];
                rest = &rest[1..];
                Msg::Describe(what, take_cstr(&mut rest))
            }
            b'E' => Msg::Execute,
            b'S' => Msg::Sync,
            b'C' => Msg::Close,
            b'H' => Msg::Flush,
            b'X' => Msg::Terminate,
            other => Msg::Other(other),
        };
        push(Event::Msg(conn, message.clone()));
        let mut out = Vec::new();
        match message {
            Msg::Terminate => return Ok(()),
            Msg::Sync => {
                skipping = false;
                out.extend(ready(session.status));
            }
            _ if skipping => {}
            Msg::Query(sql) => {
                let copy = copy_inner(&sql);
                match run(shared, &mut session, copy.unwrap_or(&sql), &[]) {
                    Reply::HangUp => return Ok(()),
                    Reply::Error(state, text) => out.extend(error(&state, &text)),
                    Reply::Command(t) => out.extend(complete(&t)),
                    Reply::Cut(..) | Reply::Endless(_) | Reply::Stalled(..) => {
                        unreachable!("a prepared statement's")
                    }
                    Reply::Rows(rows) if copy.is_some() => out.extend(copy_out(&rows)),
                    Reply::Rows(rows) => {
                        out.extend(row_description(&rows.cols, 0));
                        for row in &rows.rows {
                            out.extend(data_row(row, &rows.cols, false));
                        }
                        out.extend(complete(&tag(&sql, rows.rows.len())));
                    }
                }
                out.extend(ready(session.status));
            }
            Msg::Parse { name, sql, types } => {
                statements.insert(name, (sql, types));
                out.extend(msg(b'1', b""));
            }
            Msg::Bind {
                statement,
                params,
                results,
            } => {
                let (sql, types) = statements.get(&statement).cloned().unwrap_or_default();
                let text = (params.into_iter().enumerate())
                    .map(|(i, (format, bytes))| {
                        bytes.map(|b| param_text(&b, format, types.get(i).copied().unwrap_or(0)))
                    })
                    .collect();
                portals.insert(String::new(), (sql, text, results.contains(&1)));
                out.extend(msg(b'2', b""));
            }
            Msg::Describe(what, name) => {
                let sql = if what == b'S' {
                    let (sql, types) = statements.get(&name).cloned().unwrap_or_default();
                    let count = (1..=99)
                        .take_while(|i| sql.contains(&format!("${i}")))
                        .count();
                    let mut body = (count as i16).to_be_bytes().to_vec();
                    for i in 0..count {
                        body.extend(
                            types
                                .get(i)
                                .copied()
                                .filter(|t| *t != 0)
                                .unwrap_or(TEXT)
                                .to_be_bytes(),
                        );
                    }
                    out.extend(msg(b't', &body));
                    sql
                } else {
                    portals.get("").map(|p| p.0.clone()).unwrap_or_default()
                };
                let scripted = (shared.1)(&mut session, &sql, &[]);
                let reply = match scripted {
                    Some(
                        Reply::Rows(r)
                        | Reply::Cut(r, ..)
                        | Reply::Endless(r)
                        | Reply::Stalled(r, _),
                    ) => Reply::Rows(r),
                    _ => healthy(&shared.0, &mut session, &sql, &[], true),
                };
                match reply {
                    Reply::Rows(rows) => {
                        out.extend(row_description(&rows.cols, i16::from(what == b'P')))
                    }
                    _ => out.extend(msg(b'n', b"")),
                }
            }
            Msg::Execute => {
                let (sql, params, binary) = portals.get("").cloned().unwrap_or_default();
                let copy = copy_inner(&sql);
                match run(shared, &mut session, copy.unwrap_or(&sql), &params) {
                    Reply::HangUp => return Ok(()),
                    Reply::Error(state, text) => {
                        out.extend(error(&state, &text));
                        skipping = true;
                    }
                    Reply::Cut(rows, state, text) => {
                        for row in &rows.rows {
                            out.extend(data_row(row, &rows.cols, binary));
                        }
                        out.extend(error(&state, &text));
                        skipping = true;
                    }
                    Reply::Endless(rows) => {
                        while !session.has_cancel() {
                            for row in &rows.rows {
                                out.extend(data_row(row, &rows.cols, binary));
                            }
                            stream.write_all(&out)?;
                            out.clear();
                        }
                        out.extend(error("57014", "canceling statement due to user request"));
                        skipping = true;
                    }
                    Reply::Stalled(_, size) => {
                        out.push(b'D');
                        out.extend((size + 4).to_be_bytes());
                        stream.write_all(&out)?;
                        // The client gives this connection up.
                        return io::copy(&mut stream, &mut io::sink()).map(drop);
                    }
                    Reply::Command(t) => out.extend(complete(&t)),
                    Reply::Rows(rows) if copy.is_some() => out.extend(copy_out(&rows)),
                    Reply::Rows(rows) => {
                        for row in &rows.rows {
                            out.extend(data_row(row, &rows.cols, binary));
                        }
                        out.extend(complete(&tag(&sql, rows.rows.len())));
                    }
                }
            }
            Msg::Close => out.extend(msg(b'3', b"")),
            Msg::Flush | Msg::Other(_) => {}
        }
        if !out.is_empty() {
            stream.write_all(&out)?;
            stream.flush()?;
        }
    }
}
