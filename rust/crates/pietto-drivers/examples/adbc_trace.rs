//! `tools/drivers/adbc_trace.py` through pietto-drivers' `postgres_adbc`:
//! the same scenario, the same JSON lines (compared byte for byte by
//! `tools/drivers/adbc_trace.sh`).
//!
//! `cargo run --example adbc_trace -- SCENARIO.json HOST PORT PASSWORD CA_FILE LIBRARY`

use pietto_drivers::postgres_adbc::{AdbcError, Connection, Database, Param, Statement};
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

fn list(value: &Json) -> &[Json] {
    match value {
        Json::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn str_(s: &str) -> Json {
    Json::Str(PyStr::from(s))
}

fn num(n: usize) -> Json {
    Json::Int(PyInt::from(n as i64))
}

fn obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(
        pairs
            .into_iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
    )
}

fn error_of(e: &AdbcError) -> Json {
    Json::Array(vec![
        str_(e.class()),
        e.sqlstate.as_deref().map_or(Json::Null, str_),
        Json::Null,
        str_(e.status.name()),
    ])
}

fn py_error(class: &str) -> Json {
    Json::Array(vec![str_(class), Json::Null, Json::Null, Json::Null])
}

struct Env {
    host: String,
    port: u16,
    password: String,
    ca_file: String,
    library: std::path::PathBuf,
}

/// `urllib.parse.quote(text, safe="")`.
fn quote(text: &str) -> String {
    (text.bytes())
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn uri_of(spec: &Json, env: &Env) -> String {
    let get = |k: &str, d: &str| field(spec, k).map_or(d.to_owned(), text);
    let ca = get("ca", "") == "good";
    let sslmode = get("sslmode", "require");
    let seconds = field(spec, "seconds")
        .map_or(5, int)
        .clamp(2, 10)
        .to_string();
    let password = if get("password", "good") == "good" {
        env.password.clone()
    } else {
        "wrong".to_owned()
    };
    let settings = [
        ("host", env.host.clone()),
        ("port", env.port.to_string()),
        ("dbname", get("dbname", "pietto")),
        ("user", get("user", "scram_user")),
        ("password", password),
        ("sslmode", if ca { "verify-full".to_owned() } else { sslmode.clone() }),
        ("channel_binding", (if sslmode == "require" { "require" } else { "disable" }).to_owned()),
        ("require_auth", "scram-sha-256".to_owned()),
        ("gssencmode", "disable".to_owned()),
        ("sslcertmode", "disable".to_owned()),
        ("sslrootcert", if ca { env.ca_file.clone() } else { "/dev/null/pietto-ca".to_owned() }),
        ("sslcrl", "/dev/null/pietto-crl".to_owned()),
        ("sslcert", "/dev/null/pietto-cert".to_owned()),
        ("sslkey", "/dev/null/pietto-key".to_owned()),
        ("passfile", "/dev/null".to_owned()),
        ("connect_timeout", seconds),
        ("application_name", "pietto_postgres_adbc".to_owned()),
        ("options", "-c statement_timeout=10000 -c client_encoding=UTF8 -c search_path=pg_catalog -c timezone=UTC -c extra_float_digits=1 -c DateStyle=ISO,MDY -c standard_conforming_strings=on".to_owned()),
    ];
    let pairs: Vec<String> = (settings.iter())
        .map(|(k, v)| format!("{}={}", quote(k), quote(v)))
        .collect();
    format!("postgresql:///?{}", pairs.join("&"))
}

fn param(value: &Json, tag: &str) -> Param {
    let null = matches!(value, Json::Null);
    match tag {
        "Int" => Param::Int((!null).then(|| int(value))),
        "Bool" => Param::Bool((!null).then_some(matches!(value, Json::Bool(true)))),
        "Float" => Param::Float((!null).then(|| match value {
            Json::Float(f) => *f,
            other => int(other) as f64,
        })),
        _ => Param::Text((!null).then(|| text(value))),
    }
}

fn statement(
    connection: &mut Connection,
    step: &Json,
    out: &mut Vec<(&str, Json)>,
) -> Result<(), Json> {
    let adbc = |e: AdbcError| error_of(&e);
    let mut native = Statement::new(connection).map_err(adbc)?;
    native
        .set_use_copy(!matches!(field(step, "copy"), Some(Json::Bool(false))))
        .map_err(adbc)?;
    native
        .set_batch_size_hint_bytes(field(step, "hint").map_or(65536, int))
        .map_err(adbc)?;
    native
        .set_sql_query(&text(field(step, "sql").expect("sql")))
        .map_err(adbc)?;
    native.prepare().map_err(adbc)?;
    let tags: Vec<String> = field(step, "tags")
        .map(|t| list(t).iter().map(text).collect())
        .unwrap_or_default();
    if !tags.is_empty() {
        let args = list(field(step, "args").expect("args"));
        native
            .bind(args.iter().zip(&tags).map(|(v, t)| param(v, t)).collect())
            .map_err(adbc)?;
    }
    let canceller = field(step, "cancel_after").map(|after| {
        let handle = connection.cancel_handle();
        let after = std::time::Duration::from_secs_f64(match after {
            Json::Float(f) => *f,
            other => int(other) as f64,
        });
        std::thread::spawn(move || {
            std::thread::sleep(after);
            let _ = handle.cancel();
        })
    });
    let result = read_all(native.execute_query(), out);
    if let Some(t) = canceller {
        t.join().expect("cancel thread");
    }
    result
}

fn read_all(
    executed: Result<pietto_drivers::postgres_adbc::Reader<'_>, AdbcError>,
    out: &mut Vec<(&str, Json)>,
) -> Result<(), Json> {
    let mut reader = executed.map_err(|e| error_of(&e))?;
    let schema = reader
        .schema()
        .iter()
        .enumerate()
        .map(|(i, f)| {
            Json::Array(vec![
                num(i),
                str_(&f.name),
                str_(&f.type_string()),
                Json::Bool(f.nullable),
                Json::Object(
                    f.metadata
                        .iter()
                        .map(|(k, v)| (Key::Str(PyStr::from(hexs(k).as_str())), str_(&hexs(v))))
                        .collect(),
                ),
            ])
        })
        .collect();
    out.push(("schema", Json::Array(schema)));
    let mut pulls = Vec::new();
    let mut rows = Vec::new();
    let failure = loop {
        match reader.next_batch() {
            Ok(None) => break None,
            Ok(Some(batch)) => {
                pulls.push(Json::Array(vec![
                    num(batch.num_rows),
                    num(batch.nbytes()),
                    num(batch.total_buffer_size()),
                ]));
                let mut failed = None;
                for j in 0..batch.num_rows {
                    match batch.row(j) {
                        Ok(values) => {
                            let items: Vec<String> = values.iter().map(|v| v.repr()).collect();
                            let tuple = if items.len() == 1 {
                                format!("({},)", items[0])
                            } else {
                                format!("({})", items.join(", "))
                            };
                            rows.push(str_(&tuple));
                        }
                        Err(class) => {
                            failed = Some(py_error(class));
                            break;
                        }
                    }
                }
                if failed.is_some() {
                    break failed;
                }
            }
            Err(e) => break Some(error_of(&e)),
        }
    };
    reader.close();
    out.push(("pulls", Json::Array(pulls)));
    out.push(("rows", Json::Array(rows)));
    failure.map_or(Ok(()), Err)
}

fn hexs(s: &[u8]) -> String {
    s.iter().map(|b| format!("{b:02x}")).collect()
}

fn status(c: &mut Connection) -> Json {
    c.transaction_status().map_or_else(|e| error_of(&e), str_)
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
        library: args[6].clone().into(),
    };
    let mut database: Option<Database> = None;
    let mut connection: Option<Connection> = None;
    for (i, step) in list(&scenario).iter().enumerate() {
        let mut out = vec![("step", num(i))];
        if let Some(spec) = field(step, "connect") {
            match Database::new(&env.library, &uri_of(spec, &env)) {
                Err(e) => out.push(("error", error_of(&e))),
                Ok(db) => {
                    let db = database.insert(db);
                    match Connection::new(db) {
                        Err(e) => out.push(("error", error_of(&e))),
                        Ok(mut c) => {
                            out.push(("status", status(&mut c)));
                            connection = Some(c);
                        }
                    }
                }
            }
        } else if field(step, "sql").is_some() {
            let c = connection.as_mut().expect("connection");
            match statement(c, step, &mut out) {
                Ok(()) => out.push(("status", status(c))),
                Err(e) => out.push(("error", e)),
            }
        } else if field(step, "status").is_some() {
            let c = connection.as_mut().expect("connection");
            out.push(("status", status(c)));
        } else if field(step, "close").is_some() {
            if let Some(c) = connection.take() {
                c.close();
            }
            database = None;
        }
        let line = dumps(&obj(out), &DumpsOptions::default()).expect("dumps");
        println!("{}", line.as_str().expect("ascii"));
    }
}
