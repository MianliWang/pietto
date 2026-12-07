//! `tools/drivers/my_trace.py` through pietto-drivers: the same scenario,
//! the same JSON lines with every packet the client wrote (compared byte for
//! byte by `tools/drivers/my_trace.sh`).
//!
//! `cargo run --example my_trace -- SCENARIO.json HOST PORT PASSWORD CA_FILE OTHER_CA_FILE`

use pietto_drivers::Value;
use pietto_drivers::mysql::conn::{BinaryResult, ConnectParams, Connection, Status, scramble};
use pietto_drivers::mysql::conversion::Field;
use pietto_drivers::mysql::errors::MyError;
use pyvalue::datetime::{Date, Datetime};
use pyvalue::decimal::DecimalValue;
use pyvalue::json::{DumpsOptions, Key, Value as Json, dumps};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn field<'v>(value: &'v Json, name: &str) -> Option<&'v Json> {
    let Json::Object(pairs) = value else {
        return None;
    };
    pairs
        .iter()
        .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
        .map(|(_, v)| v)
}

fn text(value: &Json) -> String {
    match value {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not a string: {other:?}"),
    }
}

fn int(value: &Json) -> i64 {
    match value {
        Json::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        other => panic!("not an int: {other:?}"),
    }
}

fn str_(s: &str) -> Json {
    Json::Str(PyStr::from(s))
}

fn obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(
        pairs
            .into_iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
    )
}

fn num<T: Into<i64>>(v: T) -> Json {
    Json::Int(PyInt::from(v.into()))
}

fn opt_u64(v: Option<u64>) -> Json {
    v.map_or(Json::Null, |i| Json::Int(PyInt::from(i)))
}

fn date(s: &str) -> Date {
    let p: Vec<u32> = s.split('-').map(|x| x.parse().expect("date")).collect();
    Date {
        year: p[0] as i32,
        month: p[1],
        day: p[2],
    }
}

fn py(v: &Json) -> Value {
    match v {
        Json::Null => Value::None,
        Json::Bool(b) => Value::Bool(*b),
        Json::Int(i) => Value::Int(i.clone()),
        Json::Str(s) => Value::Str(s.clone()),
        Json::Object(pairs) => {
            let (Key::Str(kind), value) = &pairs[0] else {
                panic!("kind")
            };
            let value = text(value);
            match kind.as_str().expect("kind") {
                "decimal" => Value::Decimal(
                    DecimalValue::parse(&PyStr::from(value.as_str())).expect("decimal"),
                ),
                "bytes" => Value::Bytes(
                    (0..value.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&value[i..i + 2], 16).expect("hex"))
                        .collect(),
                ),
                "date" => Value::Date(date(&value)),
                "datetime" => {
                    let (d, t) = value.split_once('T').expect("T");
                    let (hms, micro) = t.split_once('.').unwrap_or((t, "0"));
                    let h: Vec<u32> = hms.split(':').map(|x| x.parse().expect("time")).collect();
                    Value::Datetime(
                        Datetime {
                            date: date(d),
                            hour: h[0],
                            minute: h[1],
                            second: h[2],
                            microsecond: micro.parse().expect("us"),
                            utcoffset: None,
                        },
                        None,
                    )
                }
                "float" => Value::Float(value.parse().expect("float")),
                other => panic!("kind {other}"),
            }
        }
        other => panic!("param {other:?}"),
    }
}

fn error_of(e: &MyError) -> Json {
    let mut out = vec![
        str_(e.class),
        e.errno.map_or(Json::Null, num),
        e.sqlstate.as_deref().map_or(Json::Null, str_),
    ];
    if e.sqlstate.is_some() || e.class == "ExecutionError" {
        out.push(str_(&e.message));
    }
    Json::Array(out)
}

fn tuple_repr(items: &[String]) -> String {
    match items {
        [one] => format!("({one},)"),
        _ => format!("({})", items.join(", ")),
    }
}

fn row_repr(row: &[Value]) -> Json {
    str_(&tuple_repr(
        &row.iter().map(Value::repr).collect::<Vec<_>>(),
    ))
}

fn field_repr(f: &Field) -> Json {
    str_(&format!(
        "({}, {}, None, None, None, None, {}, {}, {})",
        pyvalue::repr::repr_str(&PyStr::from(f.name.as_str())),
        f.type_code,
        f.null_ok,
        f.flags,
        f.charset
    ))
}

fn description(meta: Option<&[Field]>) -> Json {
    meta.map_or(Json::Null, |m| {
        Json::Array(m.iter().map(field_repr).collect())
    })
}

fn packet_dict(p: &Status) -> Json {
    match p {
        Status::Ok {
            field_count,
            affected_rows,
            insert_id,
            status_flag,
            warning_count,
            info_msg,
        } => {
            let mut pairs = vec![
                ("field_count", num(*field_count)),
                ("affected_rows", opt_u64(*affected_rows)),
                ("insert_id", opt_u64(*insert_id)),
                ("status_flag", num(*status_flag)),
                ("warning_count", num(*warning_count)),
            ];
            if let Some(m) = info_msg {
                pairs.push(("info_msg", str_(m)));
            }
            obj(pairs)
        }
        Status::Eof {
            warning_count,
            status_flag,
        } => obj(vec![
            ("warning_count", num(*warning_count)),
            ("status_flag", num(*status_flag)),
        ]),
    }
}

struct Env {
    host: String,
    port: u16,
    password: String,
    ca_file: String,
    other_ca: String,
}

fn replace(hay: &[u8], needle: &[u8], with: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return hay.to_vec();
    }
    let mut out = Vec::with_capacity(hay.len());
    let mut i = 0;
    while i < hay.len() {
        if hay[i..].starts_with(needle) {
            out.extend_from_slice(with);
            i += needle.len();
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    out
}

struct Mask {
    password: String,
    nonce: Option<Vec<u8>>,
}

fn sent(packets: Vec<Vec<u8>>, mask: &Mask) -> Json {
    Json::Array(
        packets
            .into_iter()
            .map(|mut pkt| {
                if let Some(nonce) = mask.nonce.as_deref().filter(|n| !n.is_empty()) {
                    let s = scramble(&mask.password, nonce);
                    if !s.is_empty() {
                        pkt = replace(&pkt, &s, b"<SCRAMBLE>");
                    }
                }
                pkt = replace(&pkt, mask.password.as_bytes(), b"<PASSWORD>");
                str_(&pkt.iter().map(|b| format!("{b:02x}")).collect::<String>())
            })
            .collect(),
    )
}

fn state(conn: &Connection) -> Json {
    obj(vec![
        ("ssl_active", Json::Bool(conn.ssl_active())),
        ("tls_version", conn.tls_version().map_or(Json::Null, str_)),
        ("strategy", conn.auth_strategy().map_or(Json::Null, str_)),
        (
            "connection_id",
            Json::Bool(conn.connection_id().is_some_and(|i| i > 0)),
        ),
        ("in_transaction", Json::Bool(conn.in_transaction())),
        ("unread_result", Json::Bool(conn.unread_result())),
    ])
}

fn connect(spec: &Json, env: &Env, mask: &mut Mask) -> (Connection, Result<(), MyError>) {
    let s = |k: &str| field(spec, k).map(text);
    let ca = match s("ca").as_deref() {
        None | Some("good") => env.ca_file.clone(),
        Some("other") => env.other_ca.clone(),
        Some(path) => path.to_owned(),
    };
    let control = matches!(field(spec, "control"), Some(Json::Bool(true)));
    let host = s("host").unwrap_or_else(|| env.host.clone());
    let password = s("password").unwrap_or_else(|| env.password.clone());
    let database = s("database").unwrap_or_else(|| "pietto".to_owned());
    let user = s("user").unwrap_or_else(|| "sha2_user".to_owned());
    mask.password.clone_from(&password);
    mask.nonce = None;
    let params = ConnectParams {
        host: &host,
        port: field(spec, "port").map_or(env.port, |p| int(p) as u16),
        database: &database,
        user: &user,
        password: &password,
        connection_timeout: 5,
        read_timeout: if control { 2 } else { 10 },
        write_timeout: 2,
        ssl_ca: &ca,
        verify_identity: matches!(field(spec, "verify_identity"), Some(Json::Bool(true))),
    };
    let mut conn = Connection::new();
    conn.set_trace(true);
    let result = conn.connect(&params);
    mask.nonce = conn.nonce().map(<[u8]>::to_vec);
    if result.is_err() {
        conn.close();
    }
    (conn, result)
}

fn opt_secs(step: &Json, default: u64) -> Option<u64> {
    Some(field(step, "read_timeout").map_or(default, |v| int(v) as u64))
}

fn query(conn: &mut Connection, step: &Json) -> Vec<(&'static str, Json)> {
    let mut out = Vec::new();
    let mut cursor = match conn.cursor(opt_secs(step, 10), Some(2)) {
        Ok(c) => c,
        Err(e) => return vec![("cursor", error_of(&e))],
    };
    let params: Vec<Value> = field(step, "params")
        .map(|p| match p {
            Json::Array(items) => items.iter().map(py).collect(),
            _ => panic!("params"),
        })
        .unwrap_or_default();
    let sql = text(field(step, "query").expect("query"));
    let mode = field(step, "fetch").map_or_else(|| "many".to_owned(), text);
    let batch = field(step, "batch").map_or(2, |b| int(b) as usize);
    let body = (|| -> Result<(), MyError> {
        cursor.execute(conn, &sql, &params)?;
        out.push(("description", description(cursor.description())));
        let mut rows = Vec::new();
        if cursor.description().is_some_and(|d| !d.is_empty()) {
            match mode.as_str() {
                "many" => loop {
                    let got = cursor.fetchmany(conn, batch)?;
                    let done = got.is_empty();
                    rows.push(Json::Array(got.iter().map(|r| row_repr(r)).collect()));
                    if done {
                        break;
                    }
                },
                "one" => loop {
                    let row = cursor.fetchone(conn)?;
                    rows.push(row.as_deref().map_or_else(|| str_("None"), row_repr));
                    if row.is_none() {
                        break;
                    }
                },
                _ => rows.push(Json::Array(
                    cursor.fetchall(conn)?.iter().map(|r| row_repr(r)).collect(),
                )),
            }
        }
        out.push(("rows", Json::Array(rows)));
        out.push(("warning_count", num(cursor.warning_count())));
        out.push(("unread_result", Json::Bool(conn.unread_result())));
        Ok(())
    })();
    if let Err(e) = body {
        out.push(("error", error_of(&e)));
    }
    out.push((
        "close",
        cursor
            .close(conn)
            .map_or_else(|e| error_of(&e), |_| str_("ok")),
    ));
    out
}

fn statement(conn: &mut Connection, step: &Json) -> Vec<(&'static str, Json)> {
    let mut out = Vec::new();
    let mut statement_id = None;
    let timeout = opt_secs(step, 10);
    let body = (|| -> Result<(), MyError> {
        let sql = text(field(step, "prepare").expect("prepare"));
        let prepared = conn.cmd_stmt_prepare(sql.as_bytes(), timeout, Some(2))?;
        statement_id = Some(prepared.statement_id);
        out.push((
            "prepared",
            obj(vec![
                ("statement_id", num(prepared.statement_id)),
                ("num_columns", num(prepared.num_columns)),
                ("num_params", num(prepared.num_params)),
                ("warning_count", num(prepared.warning_count)),
                (
                    "columns",
                    Json::Array(prepared.columns.iter().map(field_repr).collect()),
                ),
                (
                    "parameters",
                    Json::Array(prepared.parameters.iter().map(field_repr).collect()),
                ),
            ]),
        ));
        let args: Vec<Value> = field(step, "args")
            .map(|a| match a {
                Json::Array(items) => items.iter().map(py).collect(),
                _ => panic!("args"),
            })
            .unwrap_or_default();
        match conn.cmd_stmt_execute(
            prepared.statement_id,
            &args,
            prepared.parameters.len(),
            0,
            timeout,
            Some(2),
        )? {
            BinaryResult::Rows(count, columns, eof) => {
                out.push((
                    "result",
                    Json::Array(vec![
                        opt_u64(Some(count)),
                        description(Some(&columns)),
                        packet_dict(&eof),
                    ]),
                ));
                conn.set_unread_result(true);
                let mut batches = Vec::new();
                let mut terminal = None;
                let result = (|| -> Result<(), MyError> {
                    while terminal.is_none() {
                        let (rows, t) = conn.get_rows(Some(1), true, &columns, timeout)?;
                        batches.push(Json::Array(rows.iter().map(|r| row_repr(r)).collect()));
                        terminal = t;
                    }
                    Ok(())
                })();
                if result.is_ok() {
                    out.push(("rows", Json::Array(batches)));
                    out.push((
                        "terminal",
                        terminal.as_ref().map_or(Json::Null, packet_dict),
                    ));
                }
                result?;
            }
            BinaryResult::Status(status) => out.push(("result", packet_dict(&status))),
        }
        Ok(())
    })();
    if let Err(e) = body {
        out.push(("error", error_of(&e)));
    }
    out.push(("unread_result", Json::Bool(conn.unread_result())));
    if let Some(id) = statement_id
        && !conn.unread_result()
    {
        out.push((
            "close",
            conn.cmd_stmt_close(id, Some(2), Some(2))
                .map_or_else(|e| error_of(&e), |()| str_("ok")),
        ));
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let scenario_text = std::fs::read_to_string(&args[1]).expect("scenario");
    let scenario =
        loads(&PyStr::from(scenario_text.as_str()), &mut Hooks::default()).expect("json");
    let env = Env {
        host: args[2].clone(),
        port: args[3].parse().expect("port"),
        password: args[4].clone(),
        ca_file: args[5].clone(),
        other_ca: args[6].clone(),
    };
    let mut mask = Mask {
        password: String::new(),
        nonce: None,
    };
    let mut conn: Option<Connection> = None;
    let Json::Array(steps) = &scenario else {
        panic!("scenario")
    };
    for (i, step) in steps.iter().enumerate() {
        let mut out = vec![("step", num(i as i64))];
        if let Some(spec) = field(step, "connect") {
            if let Some(mut old) = conn.take() {
                old.close();
            }
            let (mut c, result) = connect(spec, &env, &mut mask);
            match result {
                Ok(()) => {
                    out.push(("connect", str_("ok")));
                    out.push(("state", state(&c)));
                    out.push(("sent", sent(c.take_trace(), &mask)));
                    conn = Some(c);
                }
                Err(e) => {
                    out.push(("connect", error_of(&e)));
                    out.push(("sent", sent(c.take_trace(), &mask)));
                }
            }
        } else {
            let c = conn.as_mut().expect("connection");
            if field(step, "query").is_some() {
                out.extend(query(c, step));
            } else if field(step, "prepare").is_some() {
                out.extend(statement(c, step));
            } else if field(step, "state").is_some() {
                out.push(("state", state(c)));
            } else if field(step, "shutdown").is_some() {
                c.shutdown();
                out.push(("shutdown", str_("ok")));
            } else if field(step, "close").is_some() {
                c.close();
                out.push(("close", str_("ok")));
            }
            out.push(("sent", sent(c.take_trace(), &mask)));
            if field(step, "shutdown").is_some() || field(step, "close").is_some() {
                conn = None;
            }
        }
        println!(
            "{}",
            dumps(&obj(out), &DumpsOptions::default())
                .expect("dumps")
                .as_str()
                .expect("utf-8")
        );
    }
    if let Some(mut c) = conn {
        c.close();
    }
}
