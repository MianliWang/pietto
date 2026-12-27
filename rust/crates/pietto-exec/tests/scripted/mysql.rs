//! A scripted MySQL 8.4 server for pietto-drivers' `mysql::conn::Connection` (mysql-connector-
//! python 26.10.0 semantics): protocol 10 handshake, the client's SSL request then TLS, a
//! `caching_sha2_password` fast-auth success, then one reply per command. The case's script
//! answers first; when it declines (`None`), [`healthy`] answers as a consistent session over the
//! case's [`World`]. Every login and command is recorded in [`Server::events`].

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use super::{Stream, identifiers, literals};

pub const VERSION: &str = "8.4.12";
pub const SQL_MODE: &str = "ONLY_FULL_GROUP_BY,STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION";

// Capability flags.
pub const CONNECT_WITH_DB: u32 = 1 << 3;
pub const SSL: u32 = 1 << 11;
pub const PLUGIN_AUTH: u32 = 1 << 19;
pub const CONNECT_ATTRS: u32 = 1 << 20;
pub const QUERY_ATTRIBUTES: u32 = 1 << 27;
/// What the server advertises: MySQL 8.4's set without compression or MFA.
const ADVERTISED: u32 = 1
    | 2
    | 4
    | CONNECT_WITH_DB
    | (1 << 9)
    | SSL
    | (1 << 13)
    | (1 << 15)
    | (1 << 16)
    | (1 << 17)
    | (1 << 18)
    | PLUGIN_AUTH
    | CONNECT_ATTRS
    | (1 << 21)
    | (1 << 24)
    | QUERY_ATTRIBUTES;

// Column types and flags.
pub const TINY: u8 = 1;
pub const DOUBLE: u8 = 5;
pub const LONGLONG: u8 = 8;
pub const DATE: u8 = 10;
pub const NEWDECIMAL: u8 = 246;
pub const VAR_STRING: u8 = 253;
pub const NOT_NULL: u16 = 1;
pub const BINARY: u16 = 63;
pub const UTF8MB4_BIN: u16 = 309;
const UTF8MB4: u16 = 255;

// Server status.
pub const IN_TRANS: u16 = 1;
pub const AUTOCOMMIT: u16 = 2;
pub const MORE_RESULTS: u16 = 8;
pub const READ_ONLY: u16 = 8192;

/// A command the client sent.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Query(String),
    Prepare(String),
    Execute(u32),
    CloseStmt(u32),
    Ping,
    Quit,
    Other(u8),
}

/// The client's handshake response.
#[derive(Clone, Debug)]
pub struct Login {
    pub conn: usize,
    pub flags: u32,
    pub user: String,
    pub database: String,
    pub plugin: String,
    /// Connection attributes followed the plugin name.
    pub attributes: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    Login(Login),
    Cmd(usize, Cmd),
    /// A `COM_QUERY` carried query attributes (their count).
    Attributes(usize, u64),
    /// The client closed the connection (or the server hung up).
    Gone(usize),
}

/// What the server does with one command.
pub enum Reply {
    /// These payloads, numbered from 1.
    Packets(Vec<Vec<u8>>),
    /// Nothing: the client waits for its read timeout.
    Silent,
    /// Close the socket.
    HangUp,
}

/// One result column, and of its `information_schema.COLUMNS` row the `EXTRA` and the six type
/// cells, from `DATA_TYPE` on: by default the type of the corpus contract's column of that protocol
/// type.
#[derive(Clone, Debug)]
pub struct Col {
    pub name: String,
    pub ty: u8,
    pub flags: u16,
    pub charset: u16,
    pub extra: &'static str,
    pub catalog: [Option<&'static str>; 6],
}

#[must_use]
pub fn col(name: &str, ty: u8, flags: u16, charset: u16) -> Col {
    Col {
        name: name.to_owned(),
        ty,
        flags,
        charset,
        extra: "",
        catalog: match ty {
            TINY => [
                Some("tinyint"),
                Some("tinyint"),
                None,
                Some("3"),
                Some("0"),
                None,
            ],
            DOUBLE => [Some("double"), Some("double"), None, Some("22"), None, None],
            NEWDECIMAL => {
                let (precision, scale) = (Some("9"), Some("2"));
                [
                    Some("decimal"),
                    Some("decimal(9,2)"),
                    None,
                    precision,
                    scale,
                    None,
                ]
            }
            VAR_STRING => {
                let charset = Some("utf8mb4");
                [
                    Some("varchar"),
                    Some("varchar(64)"),
                    Some("64"),
                    None,
                    None,
                    charset,
                ]
            }
            _ => [
                Some("bigint"),
                Some("bigint"),
                None,
                Some("19"),
                Some("0"),
                None,
            ],
        },
    }
}

/// A binary-protocol value.
#[derive(Clone, Debug)]
pub enum Bin {
    Null,
    Int(i64),
    Tiny(i8),
    Double(f64),
    /// A length-coded string: VAR_STRING and NEWDECIMAL.
    Text(String),
}

/// One catalog object: `information_schema.TABLES`' type and engine, the `SHOW CREATE` row after
/// its name, and its columns (the probes' metadata, `information_schema.COLUMNS`' names).
#[derive(Clone, Debug)]
pub struct Relation {
    pub kind: String,
    pub engine: Option<String>,
    pub show: Vec<String>,
    pub columns: Vec<Col>,
}

/// The healthy session's facts.
#[derive(Clone, Debug)]
pub struct World {
    pub account: String,
    pub roles: String,
    pub database: String,
    pub server_uuid: String,
    pub packet: i64,
    pub relations: HashMap<(String, String), Relation>,
    /// Each R2 registry relation's row: provider, version_tag, active, revision.
    pub registry: HashMap<(String, String), Vec<Option<String>>>,
    /// The statement the owner prepares, its parameter count, result columns and rows.
    pub query: String,
    pub params: usize,
    pub result: Vec<Col>,
    pub rows: Vec<Vec<Bin>>,
    /// Hang up this connection (accept order) after TLS, before authenticating.
    pub cut: Option<usize>,
}

/// One connection's state.
#[derive(Debug)]
pub struct Session {
    /// Accept order: 0 is the owner's data connection, 1 its control connection.
    pub conn: usize,
    pub id: u32,
    pub in_trans: bool,
    pub isolation: String,
    pub statements: u32,
}

impl Session {
    #[must_use]
    pub fn status(&self) -> u16 {
        AUTOCOMMIT
            | if self.in_trans {
                IN_TRANS | READ_ONLY
            } else {
                0
            }
    }
}

type Script = dyn Fn(&mut Session, &Cmd) -> Option<Reply> + Send + Sync;
/// What every connection's thread shares.
type Shared = (World, Box<Script>, Arc<Mutex<Vec<Event>>>);

pub struct Server {
    pub port: u16,
    pub events: Arc<Mutex<Vec<Event>>>,
}

impl Server {
    /// Listen on 127.0.0.1; connection `n` gets the session id `7 + n`.
    pub fn start(
        world: World,
        script: impl Fn(&mut Session, &Cmd) -> Option<Reply> + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        let events = Arc::new(Mutex::new(Vec::new()));
        let shared: Arc<Shared> = Arc::new((world, Box::new(script), events.clone()));
        std::thread::spawn(move || {
            for (conn, stream) in listener.incoming().enumerate() {
                let Ok(stream) = stream else { continue };
                // Each packet is a write of its own: without this each reply waits 40 ms for the
                // client's acknowledgement, and 128 views took the attempt's whole limit.
                let _ = stream.set_nodelay(true);
                let shared = shared.clone();
                std::thread::spawn(move || {
                    let _ = serve(conn, stream, &shared.0, &*shared.1, &shared.2);
                    shared.2.lock().expect("events").push(Event::Gone(conn));
                });
            }
        });
        Self { port, events }
    }

    #[must_use]
    pub fn logins(&self) -> Vec<Login> {
        (self.events.lock().expect("events").iter())
            .filter_map(|e| match e {
                Event::Login(l) => Some(l.clone()),
                _ => None,
            })
            .collect()
    }

    /// Connection `conn`'s commands in order.
    #[must_use]
    pub fn commands(&self, conn: usize) -> Vec<Cmd> {
        (self.events.lock().expect("events").iter())
            .filter_map(|e| match e {
                Event::Cmd(c, cmd) if *c == conn => Some(cmd.clone()),
                _ => None,
            })
            .collect()
    }

    /// Every event in order.
    #[must_use]
    pub fn events(&self) -> Vec<Event> {
        self.events.lock().expect("events").clone()
    }

    /// Connection `conn`'s text queries in order.
    #[must_use]
    pub fn queries(&self, conn: usize) -> Vec<String> {
        (self.commands(conn).into_iter())
            .filter_map(|c| match c {
                Cmd::Query(sql) => Some(sql),
                _ => None,
            })
            .collect()
    }
}

fn read_packet(stream: &mut Stream) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0u8; 4];
    stream.read_exact(&mut head)?;
    let len = usize::from(head[0]) | usize::from(head[1]) << 8 | usize::from(head[2]) << 16;
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload)?;
    Ok((head[3], payload))
}

fn write_packet(stream: &mut Stream, seq: u8, payload: &[u8]) -> io::Result<()> {
    let mut frame = (payload.len() as u32).to_le_bytes()[..3].to_vec();
    frame.push(seq);
    frame.extend_from_slice(payload);
    stream.write_all(&frame)?;
    stream.flush()
}

fn handshake(id: u32) -> Vec<u8> {
    let mut p = vec![10];
    p.extend_from_slice(VERSION.as_bytes());
    p.push(0);
    p.extend(id.to_le_bytes());
    p.extend_from_slice(b"scripted");
    p.push(0);
    p.extend(&ADVERTISED.to_le_bytes()[..2]);
    p.push(UTF8MB4 as u8);
    p.extend(AUTOCOMMIT.to_le_bytes());
    p.extend(&ADVERTISED.to_le_bytes()[2..]);
    p.push(21);
    p.extend([0u8; 10]);
    p.extend_from_slice(b"nonce-tail12");
    p.push(0);
    p.extend_from_slice(b"caching_sha2_password\0");
    p
}

fn cstring(buf: &mut &[u8]) -> String {
    let at = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    let s = String::from_utf8_lossy(&buf[..at]).into_owned();
    *buf = buf.get(at + 1..).unwrap_or(&[]);
    s
}

fn lc_int(buf: &mut &[u8]) -> u64 {
    let (value, used) = match buf.first() {
        Some(&b @ 0..=250) => (u64::from(b), 1),
        Some(252) => (u64::from(u16::from_le_bytes([buf[1], buf[2]])), 3),
        Some(253) => (
            u64::from_le_bytes([buf[1], buf[2], buf[3], 0, 0, 0, 0, 0]),
            4,
        ),
        Some(254) => (
            u64::from_le_bytes(buf[1..9].try_into().expect("8 bytes")),
            9,
        ),
        _ => (0, 1),
    };
    *buf = buf.get(used..).unwrap_or(&[]);
    value
}

fn login(conn: usize, payload: &[u8]) -> Login {
    let flags = u32::from_le_bytes(payload[..4].try_into().expect("flags"));
    let mut rest = &payload[32..];
    let user = cstring(&mut rest);
    let auth = lc_int(&mut rest) as usize;
    rest = &rest[auth.min(rest.len())..];
    let database = if flags & CONNECT_WITH_DB != 0 {
        cstring(&mut rest)
    } else {
        String::new()
    };
    let plugin = if flags & PLUGIN_AUTH != 0 {
        cstring(&mut rest)
    } else {
        String::new()
    };
    Login {
        conn,
        flags,
        user,
        database,
        plugin,
        attributes: !rest.is_empty(),
    }
}

/// The command and, for a `COM_QUERY`, its query attribute count.
fn command(payload: &[u8], flags: u32) -> (Cmd, u64) {
    let id = || u32::from_le_bytes(payload[1..5].try_into().expect("statement id"));
    let cmd = match payload.first() {
        Some(3) => {
            let mut sql = &payload[1..];
            if flags & QUERY_ATTRIBUTES != 0 {
                // parameter_count, parameter_set_count; attributes follow a nonzero count.
                let count = lc_int(&mut sql);
                let _ = lc_int(&mut sql);
                if count != 0 {
                    return (Cmd::Other(3), count);
                }
            }
            Cmd::Query(String::from_utf8_lossy(sql).into_owned())
        }
        Some(22) => Cmd::Prepare(String::from_utf8_lossy(&payload[1..]).into_owned()),
        Some(23) => Cmd::Execute(id()),
        Some(25) => Cmd::CloseStmt(id()),
        Some(14) => Cmd::Ping,
        Some(1) => Cmd::Quit,
        other => Cmd::Other(other.copied().unwrap_or(0)),
    };
    (cmd, 0)
}

fn serve(
    conn: usize,
    tcp: TcpStream,
    world: &World,
    script: &Script,
    events: &Mutex<Vec<Event>>,
) -> io::Result<()> {
    let id = 7 + conn as u32;
    let mut stream = Stream::Plain(tcp);
    write_packet(&mut stream, 0, &handshake(id))?;
    let (_, request) = read_packet(&mut stream)?;
    if request.len() == 32 && u32::from_le_bytes(request[..4].try_into().expect("flags")) & SSL != 0
    {
        stream = stream.upgrade();
    }
    if world.cut == Some(conn) {
        // Complete TLS (the client's first encrypted packet), then hang up.
        let _ = read_packet(&mut stream);
        stream.hang_up();
        return Ok(());
    }
    let (seq, response) = read_packet(&mut stream)?;
    let login = login(conn, &response);
    let flags = login.flags;
    events.lock().expect("events").push(Event::Login(login));
    write_packet(&mut stream, seq.wrapping_add(1), &[1, 3])?;
    write_packet(&mut stream, seq.wrapping_add(2), &ok(AUTOCOMMIT, 0))?;
    let mut session = Session {
        conn,
        id,
        in_trans: false,
        isolation: "REPEATABLE READ".to_owned(),
        statements: 0,
    };
    loop {
        let Ok((_, packet)) = read_packet(&mut stream) else {
            return Ok(());
        };
        let (cmd, attributes) = command(&packet, flags);
        if attributes != 0 {
            events
                .lock()
                .expect("events")
                .push(Event::Attributes(conn, attributes));
        }
        events
            .lock()
            .expect("events")
            .push(Event::Cmd(conn, cmd.clone()));
        if cmd == Cmd::Quit {
            return Ok(());
        }
        match script(&mut session, &cmd).unwrap_or_else(|| healthy(world, &mut session, &cmd)) {
            Reply::Packets(payloads) => {
                for (i, payload) in payloads.iter().enumerate() {
                    write_packet(&mut stream, (i + 1) as u8, payload)?;
                }
            }
            Reply::Silent => {}
            Reply::HangUp => {
                stream.hang_up();
                return Ok(());
            }
        }
    }
}

fn lc(n: usize) -> Vec<u8> {
    if n < 251 {
        vec![n as u8]
    } else if n < 1 << 16 {
        let mut v = vec![252];
        v.extend(&(n as u16).to_le_bytes());
        v
    } else {
        let mut v = vec![253];
        v.extend(&(n as u32).to_le_bytes()[..3]);
        v
    }
}

fn lcs(bytes: &[u8]) -> Vec<u8> {
    let mut v = lc(bytes.len());
    v.extend_from_slice(bytes);
    v
}

#[must_use]
pub fn ok(status: u16, warnings: u16) -> Vec<u8> {
    let mut p = vec![0, 0, 0];
    p.extend(status.to_le_bytes());
    p.extend(warnings.to_le_bytes());
    p
}

#[must_use]
pub fn eof(status: u16, warnings: u16) -> Vec<u8> {
    let mut p = vec![0xfe];
    p.extend(warnings.to_le_bytes());
    p.extend(status.to_le_bytes());
    p
}

#[must_use]
pub fn err(errno: u16, state: &str, message: &str) -> Vec<u8> {
    let mut p = vec![0xff];
    p.extend(errno.to_le_bytes());
    p.push(b'#');
    p.extend_from_slice(state.as_bytes());
    p.extend_from_slice(message.as_bytes());
    p
}

#[must_use]
pub fn column(c: &Col) -> Vec<u8> {
    let mut p = Vec::new();
    for part in ["def", "", "", ""] {
        p.extend(lcs(part.as_bytes()));
    }
    p.extend(lcs(c.name.as_bytes()));
    p.extend(lcs(c.name.as_bytes()));
    p.push(0x0c);
    p.extend(c.charset.to_le_bytes());
    p.extend(255u32.to_le_bytes());
    p.push(c.ty);
    p.extend(c.flags.to_le_bytes());
    p.extend([0, 0, 0]);
    p
}

/// A text-protocol result set: count, columns, EOF, rows, EOF.
#[must_use]
pub fn text_result(cols: &[Col], rows: &[Vec<Option<String>>], status: u16) -> Vec<Vec<u8>> {
    let mut out = vec![lc(cols.len())];
    out.extend(cols.iter().map(column));
    out.push(eof(status, 0));
    for row in rows {
        let mut p = Vec::new();
        for cell in row {
            match cell {
                None => p.push(0xfb),
                Some(text) => p.extend(lcs(text.as_bytes())),
            }
        }
        out.push(p);
    }
    out.push(eof(status, 0));
    out
}

/// A text result of string columns (`VAR_STRING`) and integer columns (`LONGLONG`, cells whose
/// text parses as an integer); `None` is NULL.
#[must_use]
pub fn simple_result(names: &[&str], rows: &[Vec<Option<String>>], status: u16) -> Vec<Vec<u8>> {
    let cols: Vec<Col> = (names.iter().enumerate())
        .map(|(i, name)| {
            let int = rows
                .first()
                .and_then(|r| r[i].as_deref())
                .is_some_and(|t| t.parse::<i64>().is_ok());
            if int {
                col(name, LONGLONG, 0, BINARY)
            } else {
                col(name, VAR_STRING, 0, UTF8MB4)
            }
        })
        .collect();
    text_result(&cols, rows, status)
}

/// A binary-protocol row.
#[must_use]
pub fn binary_row(values: &[Bin]) -> Vec<u8> {
    let mut bitmap = vec![0u8; (values.len() + 7 + 2) / 8];
    let mut data = Vec::new();
    for (i, v) in values.iter().enumerate() {
        match v {
            Bin::Null => bitmap[(i + 2) / 8] |= 1 << ((i + 2) % 8),
            Bin::Int(n) => data.extend(n.to_le_bytes()),
            Bin::Tiny(n) => data.extend(n.to_le_bytes()),
            Bin::Double(x) => data.extend(x.to_le_bytes()),
            Bin::Text(t) => data.extend(lcs(t.as_bytes())),
        }
    }
    let mut p = vec![0];
    p.extend(bitmap);
    p.extend(data);
    p
}

/// `COM_STMT_PREPARE`'s OK, parameter and column definitions (their EOFs carry `status`).
#[must_use]
pub fn prepared(id: u32, cols: &[Col], params: usize, warnings: u16, status: u16) -> Vec<Vec<u8>> {
    let mut head = vec![0];
    head.extend(id.to_le_bytes());
    head.extend((cols.len() as u16).to_le_bytes());
    head.extend((params as u16).to_le_bytes());
    head.push(0);
    head.extend(warnings.to_le_bytes());
    let mut out = vec![head];
    if params > 0 {
        out.extend((0..params).map(|_| column(&col("?", VAR_STRING, 0, BINARY))));
        out.push(eof(status, 0));
    }
    if !cols.is_empty() {
        out.extend(cols.iter().map(column));
        out.push(eof(status, 0));
    }
    out
}

/// `COM_STMT_EXECUTE`'s count, columns and metadata EOF.
#[must_use]
pub fn binary_head(cols: &[Col], status: u16) -> Vec<Vec<u8>> {
    let mut out = vec![lc(cols.len())];
    out.extend(cols.iter().map(column));
    out.push(eof(status, 0));
    out
}

fn s(text: impl Into<String>) -> Option<String> {
    Some(text.into())
}

/// The healthy session's answer to one command.
pub fn healthy(world: &World, session: &mut Session, cmd: &Cmd) -> Reply {
    let status = session.status();
    let packets = match cmd {
        Cmd::Ping => vec![ok(status, 0)],
        Cmd::Query(sql) => return answer(world, session, sql),
        Cmd::Prepare(sql) if *sql == world.query => {
            session.statements += 1;
            prepared(session.statements, &world.result, world.params, 0, status)
        }
        Cmd::Prepare(_) => vec![err(1064, "42000", "scripted: an unexpected statement")],
        Cmd::Execute(_) => {
            let mut out = binary_head(&world.result, status);
            out.extend(world.rows.iter().map(|r| binary_row(r)));
            out.push(eof(status, 0));
            out
        }
        Cmd::CloseStmt(_) | Cmd::Quit => return Reply::Silent,
        Cmd::Other(_) => vec![err(1047, "08S01", "Unknown command")],
    };
    Reply::Packets(packets)
}

impl World {
    /// The epoch row `native_epoch` reads (same on every connection).
    #[must_use]
    pub fn epoch(&self, isolation: &str) -> Vec<Option<String>> {
        vec![
            s("107"),
            s("11"),
            s("ACTIVE"),
            s("READ ONLY"),
            s(isolation),
            s("NO"),
            s(&self.server_uuid),
            s(&self.account),
            s(&self.roles),
            s(&self.database),
        ]
    }

    /// The context row `native_context` reads.
    #[must_use]
    pub fn context(&self, session: &Session) -> Vec<Option<String>> {
        vec![
            s(VERSION),
            s(&self.account),
            s(&self.roles),
            s(session.id.to_string()),
            s(&self.database),
            s(session.isolation.replace(' ', "-")),
            s("utf8mb4"),
            s("utf8mb4"),
            s("utf8mb4"),
            s("utf8mb4_0900_bin"),
            s(SQL_MODE),
            s("+00:00"),
            s("0"),
            s("1000"),
            s(&self.server_uuid),
            s(self.packet.to_string()),
            s("TempTable"),
        ]
    }
}

const EPOCH_COLUMNS: [&str; 10] = [
    "THREAD_ID",
    "EVENT_ID",
    "STATE",
    "ACCESS_MODE",
    "ISOLATION_LEVEL",
    "AUTOCOMMIT",
    "@@server_uuid",
    "CURRENT_USER()",
    "CURRENT_ROLE()",
    "DATABASE()",
];

const CONTEXT_COLUMNS: [&str; 17] = [
    "VERSION()",
    "CURRENT_USER()",
    "CURRENT_ROLE()",
    "CONNECTION_ID()",
    "DATABASE()",
    "@@transaction_isolation",
    "@@character_set_client",
    "@@character_set_connection",
    "@@character_set_results",
    "@@collation_connection",
    "@@sql_mode",
    "@@time_zone",
    "@@lower_case_table_names",
    "@@cte_max_recursion_depth",
    "@@server_uuid",
    "@@max_allowed_packet",
    "@@internal_tmp_mem_storage_engine",
];

fn answer(world: &World, session: &mut Session, sql: &str) -> Reply {
    let status = session.status();
    let relation = |key: Option<(String, String)>| key.and_then(|k| world.relations.get(&k));
    let packets = if let Some(level) = sql.strip_prefix("SET SESSION TRANSACTION ISOLATION LEVEL ")
    {
        session.isolation = level.to_owned();
        vec![ok(status, 0)]
    } else if sql.starts_with("SET ") || sql.starts_with("KILL QUERY ") {
        vec![ok(status, 0)]
    } else if sql.starts_with("START TRANSACTION") {
        session.in_trans = true;
        vec![ok(session.status(), 0)]
    } else if sql == "COMMIT" || sql == "ROLLBACK" {
        session.in_trans = false;
        vec![ok(session.status(), 0)]
    } else if sql.starts_with("SELECT VERSION(),CURRENT_USER()") {
        simple_result(&CONTEXT_COLUMNS, &[world.context(session)], status)
    } else if sql.starts_with("SELECT t.THREAD_ID") {
        simple_result(&EPOCH_COLUMNS, &[world.epoch(&session.isolation)], status)
    } else if sql == "SELECT @@session.sql_mode" {
        simple_result(&["@@session.sql_mode"], &[vec![s(SQL_MODE)]], status)
    } else if sql == "SELECT @@sql_quote_show_create" {
        simple_result(&["@@sql_quote_show_create"], &[vec![s("1")]], status)
    } else if sql.contains("information_schema.TABLES") {
        let key = <[String; 2]>::try_from(literals(sql))
            .ok()
            .map(|[a, b]| (a, b));
        let rows: Vec<_> = relation(key)
            .map(|r| vec![s(&r.kind), r.engine.clone()])
            .into_iter()
            .collect();
        text_result(
            &[
                col("TABLE_TYPE", VAR_STRING, 0, UTF8MB4),
                col("ENGINE", VAR_STRING, 0, UTF8MB4),
            ],
            &rows,
            status,
        )
    } else if let Some((_, filter)) = sql.split_once(" FROM information_schema.COLUMNS") {
        let key = <[String; 2]>::try_from(literals(filter))
            .ok()
            .map(|[a, b]| (a, b));
        let rows: Vec<_> = (relation(key).iter())
            .flat_map(|r| r.columns.iter())
            .map(|c| {
                let mut row = vec![s(&c.name), s(c.extra), s("")];
                row.extend(c.catalog.map(|cell| cell.map(str::to_owned)));
                row.push(c.catalog[5].map(|_| "utf8mb4_0900_ai_ci".to_owned()));
                row.push(None); // No ENUM among these columns.
                row
            })
            .collect();
        let types = ["DATA_TYPE", "COLUMN_TYPE"].map(|n| col(n, VAR_STRING, 0, UTF8MB4));
        let sizes = [
            "CHARACTER_MAXIMUM_LENGTH",
            "NUMERIC_PRECISION",
            "NUMERIC_SCALE",
        ]
        .map(|n| col(n, LONGLONG, 0, BINARY));
        let names = ["COLUMN_NAME", "EXTRA", "GENERATION_EXPRESSION"]
            .map(|n| col(n, VAR_STRING, 0, UTF8MB4));
        let charset = ["CHARACTER_SET_NAME", "COLLATION_NAME", "enum_duplicate"]
            .map(|n| col(n, VAR_STRING, 0, UTF8MB4));
        text_result(
            &[&names[..], &types, &sizes, &charset].concat(),
            &rows,
            status,
        )
    } else if sql.contains("information_schema.VIEW_") {
        // The witnesses of a view's text: what the user may see of them is nothing.
        simple_result(&["TABLE_SCHEMA", "TABLE_NAME"], &[], status)
    } else if sql.starts_with("SHOW CREATE ") {
        let names = identifiers(sql, '`');
        let key = <[String; 2]>::try_from(names).ok().map(|[a, b]| (a, b));
        let name = key.as_ref().map(|k| k.1.clone()).unwrap_or_default();
        let rows: Vec<_> = relation(key)
            .map(|r| {
                std::iter::once(s(&name))
                    .chain(r.show.iter().map(s))
                    .collect()
            })
            .into_iter()
            .collect();
        let heads = [
            "View",
            "Create View",
            "character_set_client",
            "collation_connection",
        ];
        let width = rows.first().map_or(2, Vec::len);
        let cols: Vec<_> = (heads[..width].iter())
            .map(|n| col(n, VAR_STRING, 0, UTF8MB4))
            .collect();
        text_result(&cols, &rows, status)
    } else if sql.starts_with("SELECT provider,version_tag,active,revision FROM ") {
        let key = <[String; 2]>::try_from(identifiers(sql, '`'))
            .ok()
            .map(|[a, b]| (a, b));
        let row = key.and_then(|k| world.registry.get(&k)).cloned();
        let names = ["provider", "version_tag", "active", "revision"];
        simple_result(&names, &Vec::from_iter(row), status)
    } else if let Some(select) = sql.strip_suffix(" LIMIT 0").or_else(|| {
        // The R2 tokens' collision probe: a healthy token is injective, so no rows.
        (sql.split_once(" GROUP BY "))
            .filter(|_| sql.ends_with(" OR COUNT(*)<>1 LIMIT 1"))
            .map(|(head, _)| head)
    }) {
        // `SELECT `c0` AS `a0`,... FROM `schema`.`name``, or the tokens' `SELECT `c0`,... FROM ...`.
        let names = identifiers(select, '`');
        let (pairs, key) = names.split_at(names.len().saturating_sub(2));
        let key = <[String; 2]>::try_from(key.to_vec())
            .ok()
            .map(|[a, b]| (a, b));
        let step = if select.contains("` AS `") { 2 } else { 1 };
        match relation(key) {
            None => vec![err(1146, "42S02", "scripted: no such relation")],
            Some(r) => {
                let cols: Vec<Col> = (pairs.chunks(step))
                    .filter_map(|p| {
                        let c = r.columns.iter().find(|c| c.name == p[0])?;
                        Some(Col {
                            name: p[step - 1].clone(),
                            ..c.clone()
                        })
                    })
                    .collect();
                text_result(&cols, &[], status)
            }
        }
    } else {
        vec![err(1064, "42000", "scripted: an unexpected query")]
    };
    Reply::Packets(packets)
}
