//! `tools/drivers/pg_trace.py` through pietto-drivers: the same scenario,
//! the same JSON lines (compared byte for byte by `tools/drivers/pg_trace.sh`).
//!
//! `cargo run --example pg_trace -- SCENARIO.json HOST PORT PASSWORD CA_FILE`

use std::time::Duration;

use pietto_drivers::postgres::adapt::{Param, bytes_repr};
use pietto_drivers::postgres::conn::{ConnectParams, Connection, Cursor, SslMode};
use pietto_drivers::postgres::errors::PgError;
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

fn float(value: &Json) -> f64 {
    match value {
        Json::Int(i) => i.decimal_unlimited().parse().expect("f64"),
        Json::Float(f) => *f,
        other => panic!("not a number: {other:?}"),
    }
}

fn list(value: &Json) -> &[Json] {
    match value {
        Json::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

fn param(spec: &Json) -> Param {
    let v = field(spec, "v");
    let s = || PyStr::from(text(v.expect("v")).as_str());
    match text(field(spec, "t").expect("t")).as_str() {
        "none" => Param::None,
        "bool" => Param::Bool(matches!(v, Some(Json::Bool(true)))),
        "int" => Param::Int(PyInt::parse(&s()).expect("int")),
        "float" => Param::Float(pyvalue::float::fromhex(&s()).expect("hex")),
        "str" => match v.expect("v") {
            Json::Str(s) => Param::Str(s.clone()),
            other => panic!("{other:?}"),
        },
        "decimal" => Param::Decimal(DecimalValue::parse(&s()).expect("decimal")),
        "date" => {
            let f: Vec<i64> = list(v.expect("v")).iter().map(int).collect();
            Param::Date(Date::new(f[0], f[1], f[2]).expect("date"))
        }
        "datetime" => {
            let f = list(v.expect("v"));
            let n: Vec<i64> = f[..7].iter().map(int).collect();
            Param::Datetime(Datetime {
                date: Date::new(n[0], n[1], n[2]).expect("date"),
                hour: n[3] as u32,
                minute: n[4] as u32,
                second: n[5] as u32,
                microsecond: n[6] as u32,
                utcoffset: match &f[7] {
                    Json::Null => None,
                    o => Some(int(o)),
                },
            })
        }
        "uuid" => Param::Uuid(pyvalue::uuid::parse(&s()).expect("uuid")),
        "bytes" => Param::Bytes(hex(&text(v.expect("v")))),
        other => panic!("kind {other}"),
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

fn opt_int<T: Into<i64>>(v: Option<T>) -> Json {
    v.map_or(Json::Null, |i| Json::Int(PyInt::from(i.into())))
}

fn error_of(e: &PgError) -> Json {
    Json::Array(vec![
        str_(e.class),
        e.sqlstate.as_deref().map_or(Json::Null, str_),
    ])
}

struct Env {
    host: String,
    port: u16,
    password: String,
    ca_file: String,
}

fn connect(spec: &Json, env: &Env) -> Result<Connection, PgError> {
    let get = |name: &str| field(spec, name);
    let sslmode = get("sslmode").map_or("require".to_owned(), text);
    let ca = if get("ca").is_some_and(|c| text(c) == "good") {
        Some(env.ca_file.clone())
    } else {
        get("ca_path").map(text)
    };
    let seconds = get("seconds").map_or(5.0, float);
    let rows = !matches!(get("rows"), Some(Json::Bool(false)));
    let timeout_ms = ((seconds * 1000.0).ceil() as i64).clamp(1, 10000);
    let params = ConnectParams {
        host: get("host").map_or(env.host.clone(), text),
        port: get("port").map_or(env.port, |p| int(p) as u16),
        dbname: get("dbname").map_or("pietto".to_owned(), text),
        user: get("user").map_or("scram_user".to_owned(), text),
        password: get("password").map_or(env.password.clone(), text),
        sslmode: match (sslmode.as_str(), &ca) {
            ("disable", _) => SslMode::Disable,
            (_, Some(_)) => SslMode::VerifyFull,
            _ => SslMode::Require,
        },
        ca_file: ca,
        channel_binding_required: sslmode == "require",
        require_scram: true,
        connect_timeout: (seconds.ceil() as u32).clamp(2, 10),
        options: format!(
            "-c statement_timeout={timeout_ms} -c client_encoding=UTF8 -c search_path=pg_catalog -c extra_float_digits=1 -c DateStyle=ISO,MDY{}",
            if rows {
                " -c timezone=UTC -c standard_conforming_strings=on"
            } else {
                ""
            }
        ),
        application_name: "pietto_private_execution".to_owned(),
    };
    Connection::connect(&params)
}

fn rows_json(rows: &[Vec<pietto_drivers::postgres::adapt::Value>]) -> Json {
    Json::Array(
        rows.iter()
            .map(|r| Json::Array(r.iter().map(|v| str_(&v.repr())).collect()))
            .collect(),
    )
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
    };
    let mut conn: Option<Connection> = None;
    for (i, step) in list(&scenario).iter().enumerate() {
        let mut out = vec![("step", Json::Int(PyInt::from(i as i64)))];
        if let Some(spec) = field(step, "connect") {
            if let Some(mut c) = conn.take() {
                c.close();
            }
            match connect(spec, &env) {
                Ok(c) => {
                    conn = Some(c);
                    out.push(("connect", str_("ok")));
                }
                Err(e) => out.push(("connect", error_of(&e))),
            }
        } else if let Some(sql) = field(step, "execute") {
            let c = conn.as_mut().expect("connection");
            let params: Option<Vec<Param>> =
                field(step, "params").map(|p| list(p).iter().map(param).collect());
            let prepare = match field(step, "prepare") {
                Some(Json::Bool(b)) => Some(*b),
                _ => None,
            };
            let canceller = field(step, "cancel_after").map(|after| {
                let handle = c.cancel_handle();
                let after = Duration::from_secs_f64(float(after));
                std::thread::spawn(move || {
                    std::thread::sleep(after);
                    let _ = handle.cancel_safe(Duration::from_secs(2));
                })
            });
            let mut cursor = Cursor::new();
            let executed = cursor.execute(c, &text(sql), params.as_deref(), prepare);
            if let Some(t) = canceller {
                t.join().expect("cancel thread");
            }
            match &executed {
                Ok(()) => out.push(("error", Json::Null)),
                Err(e) => out.push(("error", error_of(e))),
            }
            if executed.is_ok()
                && let Some(result) = cursor.pgresult()
            {
                out.push(("status", Json::Int(PyInt::from(i64::from(result.status)))));
                out.push(("ntuples", Json::Int(PyInt::from(result.ntuples() as i64))));
                out.push((
                    "command_status",
                    str_(
                        &result
                            .command_status
                            .as_deref()
                            .map_or("None".to_owned(), bytes_repr),
                    ),
                ));
                let description = cursor.description().map_or(Json::Null, |d| {
                    Json::Array(
                        d.iter()
                            .map(|col| {
                                Json::Array(vec![
                                    str_(&col.name),
                                    Json::Int(PyInt::from(i64::from(col.type_code))),
                                    opt_int(col.display_size),
                                    opt_int(col.internal_size),
                                    opt_int(col.precision),
                                    opt_int(col.scale),
                                    Json::Null,
                                ])
                            })
                            .collect(),
                    )
                });
                out.push(("description", description));
                if let Some(fetch) = field(step, "fetch") {
                    let f = list(fetch);
                    let fetched = match text(&f[0]).as_str() {
                        "one" => cursor.fetchone().map(|row| {
                            row.map_or(Json::Null, |r| {
                                Json::Array(r.iter().map(|v| str_(&v.repr())).collect())
                            })
                        }),
                        "many" => cursor
                            .fetchmany(int(&f[1]) as usize)
                            .map(|rows| rows_json(&rows)),
                        _ => cursor.fetchall().map(|rows| rows_json(&rows)),
                    };
                    let fetched = fetched.unwrap_or_else(|e| error_of(&e));
                    out.push(("fetched", fetched));
                }
            }
            cursor.close();
        } else if field(step, "close").is_some() {
            if let Some(c) = conn.as_mut() {
                c.close();
            }
        } else if let Some(s) = field(step, "sleep") {
            std::thread::sleep(Duration::from_secs_f64(float(s)));
        }
        if let Some(c) = &conn {
            out.push(("closed", Json::Bool(c.closed())));
            out.push(("tx", Json::Int(PyInt::from(c.transaction_status() as i64))));
        }
        let line = dumps(&obj(out), &DumpsOptions::default()).expect("dumps");
        println!("{}", line.as_str().expect("ascii"));
    }
}
