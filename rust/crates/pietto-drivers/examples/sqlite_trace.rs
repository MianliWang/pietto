//! `tools/drivers/sqlite_trace.py` through pietto-drivers: the same scenario,
//! the same JSON lines (compared byte for byte by `tools/drivers/sqlite_trace.sh`).
//!
//! `cargo run --example sqlite_trace -- SCENARIO.json DB_FILE`

use std::sync::{Arc, Mutex};

use pietto_drivers::Value;
use pietto_drivers::sqlite::{AuthCall, Config, Connection, Session, SqliteError};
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

fn int(value: &Json) -> i64 {
    match value {
        Json::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        other => panic!("not an int: {other:?}"),
    }
}

fn text(value: &Json) -> String {
    match value {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not a string: {other:?}"),
    }
}

fn str_(s: &str) -> Json {
    Json::Str(PyStr::from(s))
}

fn opt_str(s: Option<&str>) -> Json {
    s.map_or(Json::Null, str_)
}

/// The scenario's `py(v)`.
fn arg(spec: &Json) -> Value {
    match spec {
        Json::Null => Value::None,
        Json::Bool(b) => Value::Bool(*b),
        Json::Int(i) => Value::Int(i.clone()),
        Json::Float(f) => Value::Float(*f),
        Json::Str(s) => Value::Str(s.clone()),
        Json::Object(pairs) => {
            let (Key::Str(kind), v) = &pairs[0] else {
                panic!("{spec:?}")
            };
            let v = text(v);
            match kind.as_str().expect("utf-8") {
                "bytes" => Value::Bytes(
                    (0..v.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&v[i..i + 2], 16).expect("hex"))
                        .collect(),
                ),
                "float" => Value::Float(v.parse().expect("float")),
                _ => Value::Int(PyInt::parse(&PyStr::from(v.as_str())).expect("int")),
            }
        }
        other => panic!("{other:?}"),
    }
}

fn error_of(e: &SqliteError) -> Json {
    Json::Array(vec![
        str_(e.class),
        e.sqlite_errorcode
            .map_or(Json::Null, |c| Json::Int(PyInt::from(c))),
        opt_str(e.sqlite_errorname),
        str_(&e.message),
    ])
}

fn row_repr(row: &[Value]) -> Json {
    let items: Vec<String> = row.iter().map(Value::repr).collect();
    str_(&if items.len() == 1 {
        format!("({},)", items[0])
    } else {
        format!("({})", items.join(", "))
    })
}

#[derive(Default)]
struct State {
    auth: Vec<Json>,
    progress: i64,
    interrupt_after: Option<i64>,
    deny: Vec<i64>,
}

type Shared = Arc<Mutex<State>>;

fn progress_handler(state: &Shared) -> Box<dyn FnMut() -> bool + Send> {
    let state = state.clone();
    Box::new(move || {
        let mut s = state.lock().expect("state");
        s.progress += 1;
        s.interrupt_after.is_some_and(|limit| s.progress >= limit)
    })
}

/// `Path(path).absolute().as_uri()`.
fn as_uri(path: &str) -> String {
    let absolute = std::path::absolute(path).expect("absolute");
    let mut uri = "file://".to_owned();
    for &c in absolute.to_str().expect("utf-8").as_bytes() {
        if c.is_ascii_alphanumeric() || b"/_.-~".contains(&c) {
            uri.push(c as char);
        } else {
            uri += &format!("%{c:02X}");
        }
    }
    uri
}

/// The `session()` facts, on `session` (the connection's statement cache).
fn open(
    conn: &Connection,
    session: &Session<'_>,
    steps: i64,
    state: &Shared,
    out: &mut Vec<(&'static str, Json)>,
) -> Result<(), SqliteError> {
    let options = [
        (Config::Defensive, true),
        (Config::TrustedSchema, false),
        (Config::EnableLoadExtension, false),
    ];
    for (option, value) in options {
        conn.setconfig(option, value)?;
    }
    let pragmas = [("cell_size_check", 1), ("mmap_size", 0), ("query_only", 1)];
    for (pragma, value) in pragmas {
        session.execute(&format!("PRAGMA {pragma} = {value}"), &[], |_| ())?;
    }
    let config = options
        .iter()
        .map(|(o, _)| conn.getconfig(*o).map(Json::Bool))
        .collect::<Result<_, _>>()?;
    let mut read = Vec::new();
    for (pragma, _) in pragmas {
        read.push(rows_json(
            &session.fetchall(&format!("PRAGMA {pragma}"), &[])?,
        ));
    }
    conn.set_progress_handler(
        Some(progress_handler(state)),
        i32::try_from(steps).expect("i32"),
    )?;
    session.execute("PRAGMA busy_timeout = 5000", &[], |_| ())?;
    let auth = state.clone();
    conn.set_authorizer(Some(Box::new(move |call: &AuthCall<'_>| {
        let mut s = auth.lock().expect("state");
        s.auth.push(Json::Array(vec![
            Json::Int(PyInt::from(call.action)),
            opt_str(call.arg1),
            opt_str(call.arg2),
            opt_str(call.database),
            opt_str(call.inner),
        ]));
        !s.deny.contains(&i64::from(call.action))
    })))?;
    session.execute("BEGIN", &[], |_| ())?;
    session.fetchall("PRAGMA schema_version", &[])?;
    out.push(("config", Json::Array(config)));
    out.push(("pragmas", Json::Array(read)));
    out.push(("in_transaction", Json::Bool(conn.in_transaction()?)));
    Ok(())
}

fn rows_json(rows: &[Vec<Value>]) -> Json {
    Json::Array(
        rows.iter()
            .map(|r| Json::Array(r.iter().map(value_json).collect()))
            .collect(),
    )
}

/// A fetched value as `json.dumps` writes the Python value (the PRAGMA reads).
fn value_json(v: &Value) -> Json {
    match v {
        Value::None => Json::Null,
        Value::Int(i) => Json::Int(i.clone()),
        Value::Float(f) => Json::Float(*f),
        Value::Str(s) => Json::Str(s.clone()),
        other => panic!("not JSON: {other:?}"),
    }
}

fn sql_step(
    session: &Result<Session<'_>, SqliteError>,
    step: &Json,
    out: &mut Vec<(&'static str, Json)>,
) -> Result<(), SqliteError> {
    let session = session.as_ref().map_err(Clone::clone)?;
    let args: Vec<Value> = field(step, "args").map_or_else(Vec::new, |a| match a {
        Json::Array(items) => items.iter().map(arg).collect(),
        other => panic!("{other:?}"),
    });
    let fetch = field(step, "fetch").map_or(2, int);
    let max_batches = field(step, "max_batches").map_or(1000, int);
    session.execute(&text(field(step, "sql").expect("sql")), &args, |cursor| {
        let description = cursor.description().map_or(Json::Null, |names| {
            Json::Array(
                names
                    .iter()
                    .map(|n| {
                        let mut entry = vec![str_(n)];
                        entry.resize(7, Json::Null);
                        Json::Array(entry)
                    })
                    .collect(),
            )
        });
        out.push(("description", description));
        let mut batches = Vec::new();
        loop {
            let chunk = cursor.fetchmany(usize::try_from(fetch).expect("size"))?;
            if chunk.is_empty() {
                break;
            }
            batches.push(Json::Array(chunk.iter().map(|r| row_repr(r)).collect()));
            if batches.len() as i64 >= max_batches {
                break;
            }
        }
        out.push(("rows", Json::Array(batches)));
        Ok(())
    })?
}

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    let scenario = loads(
        &PyStr::from(
            std::fs::read_to_string(&argv[1])
                .expect("scenario")
                .as_str(),
        ),
        &mut Hooks::default(),
    )
    .expect("json");
    let Json::Array(steps) = scenario else {
        panic!("scenario")
    };
    let state: Shared = Arc::default();
    let mut conn: Option<Connection> = None;
    let mut i = 0;
    let emit = |i: usize, out: Vec<(&'static str, Json)>, state: &Shared| {
        let mut s = state.lock().expect("state");
        let mut pairs = vec![(Key::Str(PyStr::from("step")), Json::Int(PyInt::from(i)))];
        pairs.extend(out.into_iter().map(|(k, v)| (Key::Str(PyStr::from(k)), v)));
        pairs.push((
            Key::Str(PyStr::from("auth")),
            Json::Array(std::mem::take(&mut s.auth)),
        ));
        pairs.push((
            Key::Str(PyStr::from("progress")),
            Json::Int(PyInt::from(s.progress)),
        ));
        println!(
            "{}",
            dumps(&Json::Object(pairs), &DumpsOptions::default())
                .expect("dumps")
                .as_str()
                .expect("utf-8")
        );
    };
    let reset = |step: &Json, state: &Shared| {
        let mut s = state.lock().expect("state");
        s.auth.clear();
        s.progress = 0;
        s.interrupt_after = field(step, "interrupt_after").map(int);
        s.deny = field(step, "deny").map_or_else(Vec::new, |d| match d {
            Json::Array(items) => items.iter().map(int).collect(),
            other => panic!("{other:?}"),
        });
    };
    while i < steps.len() {
        // One segment: an open (or the steps after a close), on one session, up to a close.
        let opening = field(&steps[i], "open");
        if let Some(spec) = opening {
            reset(&steps[i], &state);
            let suffix = field(spec, "path_suffix").map_or_else(String::new, text);
            match Connection::connect(&(as_uri(&(argv[2].clone() + &suffix)) + "?mode=ro")) {
                Ok(c) => conn = Some(c),
                Err(e) => {
                    emit(i, vec![("error", error_of(&e))], &state);
                    i += 1;
                    continue;
                }
            }
        }
        let c = conn.as_mut().expect("an open step first");
        let session = c.session();
        if let Some(spec) = opening {
            let mut out = Vec::new();
            let progress_steps = field(spec, "progress_steps").map_or(10, int);
            if let Err(e) = session
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|s| open(c, s, progress_steps, &state, &mut out))
            {
                out.push(("error", error_of(&e)));
            }
            emit(i, out, &state);
            i += 1;
        }
        while i < steps.len()
            && field(&steps[i], "open").is_none()
            && field(&steps[i], "close").is_none()
        {
            let step = &steps[i];
            reset(step, &state);
            let mut out = Vec::new();
            let result = if field(step, "sql").is_some() {
                sql_step(&session, step, &mut out)
            } else if field(step, "in_transaction").is_some() {
                c.in_transaction()
                    .map(|t| out.push(("in_transaction", Json::Bool(t))))
            } else if let Some(n) = field(step, "set_progress") {
                match n {
                    Json::Null => c.set_progress_handler(None, 0),
                    n => c.set_progress_handler(
                        Some(progress_handler(&state)),
                        i32::try_from(int(n)).expect("i32"),
                    ),
                }
            } else {
                panic!("unknown step {step:?}")
            };
            if let Err(e) = result {
                out.push(("error", error_of(&e)));
            }
            emit(i, out, &state);
            i += 1;
        }
        drop(session);
        if i < steps.len() && field(&steps[i], "close").is_some() {
            reset(&steps[i], &state);
            let out = match c.close() {
                Ok(()) => Vec::new(),
                Err(e) => vec![("error", error_of(&e))],
            };
            emit(i, out, &state);
            i += 1;
        }
    }
}
