//! The `sqlite_file` route's attempt (`_sqlite.prepare`, then the attempt read to its end and
//! through its ResultHandle, with the lifecycle scenarios) against the oracle:
//! `tools/execution/dump_sqlite.py` wrote `tests/fixtures/sqlite.vectors` (or
//! `PIETTO_SQLITE_VECTORS`) over every exec baseline call that reaches prepare with a regular
//! file, with each file in `tests/fixtures/sqlite-dbs/`; every prepare and run reads a fresh copy.
//! The projects are read from the exec baseline (`tests/fixtures/projects`).
// `Value` holds the skeleton's template types, which are not Send/Sync yet (as execution_oracle).
#![allow(clippy::arc_with_non_send_sync)]

#[path = "common/projects.rs"]
mod projects;
#[path = "common/words.rs"]
mod words;

use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::types::{Float64Type, Int64Type};
use arrow_array::{Array, RecordBatch};
use arrow_schema::DataType;
use pietto_execution::execution::_access::{ExecutionLimits, SQLiteFileInput};
use pietto_execution::execution::_errors::Failure;
use pietto_execution::execution::{_query, _sqlite};
use pietto_execution::py::{Scalar, Value};
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pietto_project_core::ports::{Date, Datetime, DecimalValue, PyValue};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use sha2::Sha256;

fn get<'a>(line: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = line else {
        panic!("object")
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no key {key}"))
}

fn has(line: &Json, key: &str) -> bool {
    matches!(line, Json::Object(pairs)
        if pairs.iter().any(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key))))
}

fn pystr(value: &Json) -> PyStr {
    let Json::Str(s) = value else {
        panic!("str: {value:?}")
    };
    s.clone()
}

fn string(value: &Json) -> String {
    pystr(value).as_str().expect("no surrogates").to_owned()
}

fn items(value: &Json) -> &[Json] {
    let Json::Array(items) = value else {
        panic!("array: {value:?}")
    };
    items
}

fn int(value: &Json) -> i64 {
    let Json::Int(n) = value else {
        panic!("int: {value:?}")
    };
    n.decimal_unlimited().parse().unwrap()
}

/// A caller value from `dump_execution.value`'s encoding (the kinds these calls pass).
fn value(v: &Json) -> Value {
    let parts = items(v);
    match string(&parts[0]).as_str() {
        "none" => Value::None,
        "bool" => Value::Bool(matches!(parts[1], Json::Bool(true))),
        "int" => Value::Int(pyvalue::PyInt::parse(&pystr(&parts[1])).unwrap()),
        "float" => Value::Float(pyvalue::float::fromhex(&pystr(&parts[1])).unwrap()),
        "str" => Value::Str(pystr(&parts[1])),
        "tuple" => Value::Tuple(items(&parts[1]).iter().map(value).collect()),
        "bytes" => {
            let hex = string(&parts[1]);
            Value::Bytes(
                (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect(),
            )
        }
        "dict" => Value::Dict(
            items(&parts[1])
                .iter()
                .map(|pair| (value(&items(pair)[0]), value(&items(pair)[1])))
                .collect(),
        ),
        "scalar" => Value::Scalar(Scalar {
            value: scalar(items(&parts[3])),
            type_name: string(&parts[1]),
            repr: string(&parts[2]),
        }),
        "other" => Value::Other {
            type_name: string(&parts[1]),
            repr: string(&parts[2]),
        },
        kind => panic!("value kind {kind}"),
    }
}

/// The `PyValue` of an exact Decimal, date or datetime from its dumped fields.
fn scalar(payload: &[Json]) -> PyValue {
    let date = |at: usize| {
        Date::new(
            int(&payload[at]) as i32,
            int(&payload[at + 1]) as u32,
            int(&payload[at + 2]) as u32,
        )
        .unwrap()
    };
    match string(&payload[0]).as_str() {
        "decimal" => {
            let text = string(&payload[1]);
            PyValue::Decimal(match text.trim_start_matches('-') {
                "Infinity" => DecimalValue::Infinite {
                    negative: text.starts_with('-'),
                },
                rest if rest.contains("NaN") => DecimalValue::NaN {
                    negative: text.starts_with('-'),
                    signaling: rest.starts_with('s'),
                    payload: rest.trim_start_matches('s')[3..].to_owned(),
                },
                _ => {
                    DecimalValue::Finite(pyvalue::decimal::PyDecimal::from_literal(&text).unwrap())
                }
            })
        }
        "date" => PyValue::Date(date(1)),
        "datetime" => PyValue::Datetime(Datetime {
            date: date(1),
            hour: int(&payload[4]) as u32,
            minute: int(&payload[5]) as u32,
            second: int(&payload[6]) as u32,
            microsecond: int(&payload[7]) as u32,
            utcoffset: match &payload[8] {
                Json::Null => None,
                offset => Some(int(offset)),
            },
        }),
        kind => panic!("scalar kind {kind}"),
    }
}

fn fields(f: &Failure) -> Vec<Option<String>> {
    vec![
        Some(f.code.clone()),
        Some(f.category.clone()),
        f.detail.clone(),
        f.phase.clone(),
        f.sqlstate.clone(),
        f.cause.clone(),
    ]
}

fn type_text(kind: &DataType) -> String {
    match kind {
        DataType::Int64 => "int64".to_owned(),
        DataType::Utf8 => "string".to_owned(),
        DataType::Boolean => "bool".to_owned(),
        DataType::Float64 => "double".to_owned(),
        other => panic!("type {other:?}"),
    }
}

/// The dump's `column` of one column: each item, `None` for a null.
fn cells(array: &dyn Array) -> Vec<Option<Json>> {
    let item = |i: usize| -> Option<Json> {
        if array.is_null(i) {
            return None;
        }
        let text = |s: String| Json::Str(PyStr::from(s.as_str()));
        Some(match array.data_type() {
            DataType::Int64 => text(array.as_primitive::<Int64Type>().value(i).to_string()),
            DataType::Float64 => {
                text((array.as_primitive::<Float64Type>().value(i).to_bits() as i64).to_string())
            }
            DataType::Boolean => Json::Bool(array.as_boolean().value(i)),
            DataType::Utf8 => text(array.as_string::<i32>().value(i).to_owned()),
            other => panic!("type {other:?}"),
        })
    };
    (0..array.len()).map(item).collect()
}

/// Defence 9: the qualified SQLite identity is a Linux x86-64 fact; every other target refuses
/// `sqlite_file` with PIE-R2002 SQLITE_BUILD. (On Linux x86-64 it also needs the qualified
/// toolchain's `COMPILER=`, which the qualification campaign binds per release toolchain.)
#[test]
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn off_linux_x86_64_the_build_is_refused() {
    assert!(!_sqlite::qualified_build());
}

/// The cell that runs `--include-ignored` (the campaign, Gate 2) proves its build is the qualified
/// one, so sqlite_attempts_match_the_oracle compared the attempts and their runs there.
#[test]
#[ignore = "needs the qualified SQLite build (PL.123 campaign)"]
fn the_sqlite_build_is_qualified() {
    assert!(
        _sqlite::qualified_build(),
        "the linked SQLite is not QUALIFIED_SQLITE_BUILD"
    );
}

#[test]
fn sqlite_attempts_match_the_oracle() {
    // The oracle venv had every pinned extra installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    // The vectors are the porting host's answers with the qualified SQLite build (as
    // execution_oracle). Off it the oracle's refusals stand and defence 9, the last check, refuses
    // every attempt the oracle made; nothing runs.
    let qualified = _sqlite::qualified_build();
    let unqualified: Vec<Option<String>> = vec![
        Some("PIE-R2002".to_owned()),
        Some("DRIVER_PROFILE".to_owned()),
        Some("engine_build_mismatch".to_owned()),
        None,
        None,
        None,
    ];
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let path = std::env::var("PIETTO_SQLITE_VECTORS")
        .map_or_else(|_| fixtures.join("sqlite.vectors"), Into::into);
    let projects = projects::Projects::read();
    let scratch = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("sqlite-oracle-{}", std::process::id()));
    let made = std::cell::Cell::new(0_usize);
    // A new directory holding the line's files under its base name; the main file's path.
    let fresh = |line: &Json| {
        made.set(made.get() + 1);
        let directory = scratch.join(made.get().to_string());
        std::fs::create_dir_all(&directory).unwrap();
        let name = string(get(line, "name"));
        for pair in items(get(line, "files")) {
            let (suffix, stored) = (string(&items(pair)[0]), string(&items(pair)[1]));
            let copied = std::fs::copy(
                fixtures.join("sqlite-dbs").join(stored),
                directory.join(format!("{name}{suffix}")),
            );
            // Windows cannot name a file `o?mode=rwc&immutable=1#x.db` (ERROR_INVALID_NAME): prepare
            // reads no file and only the qualified build (Linux x86-64) runs one, so the path serves.
            if !(cfg!(windows)
                && copied
                    .as_ref()
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::InvalidFilename))
            {
                copied.unwrap();
            }
        }
        SQLiteFileInput {
            path: Value::Str(PyStr::from(directory.join(name).to_str().unwrap())),
        }
    };
    let text = std::fs::read_to_string(&path).unwrap();
    let supported: Vec<CompiledValue> = (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let mut queries = std::collections::BTreeMap::<String, Arc<_query::CompiledQuery>>::new();
    let (mut equal, mut differ) = (0, Vec::new());
    let (mut run_equal, mut run_differ) = (0, Vec::<String>::new());
    for (number, raw) in text.lines().enumerate() {
        // 0.2.3 had one label for a NULL and for another value that the source's fields do not
        // admit, and one for `batch_bytes` and for the limits of the whole result. Line 1223 passes
        // `batch_bytes` without `vary`; the second batch of line 1235 passes `max_rows`.
        let raw = if raw.contains("/null-in-a-non-null-field\"") {
            raw.replace("SQLITE_SOURCE_VALUES", "SQLITE_SOURCE_NULL")
        } else if number + 1 == 1223
            || raw.contains("\"vary\": [\"batch_bytes\"") && number + 1 != 1235
        {
            raw.replace("EXECUTION_RESOURCE_LIMIT", "LIMIT")
        } else {
            raw.to_owned()
        };
        let line = pyvalue::json_read::loads(&PyStr::from(raw.as_str()), &mut Default::default());
        let line = words::public(line.unwrap());
        let input = string(get(&line, "input"));
        let query = queries.entry(input.clone()).or_insert_with(|| {
            let args = get(&line, "args");
            let arg = |key: &str| Value::Str(pystr(get(args, key)));
            let policy = if has(args, "literal_policy") {
                arg("literal_policy")
            } else {
                Value::Str(PyStr::from("preserve"))
            };
            // The harness's exec driver compiles with the input directory as the working directory.
            std::env::set_current_dir(projects.join(&input)).unwrap();
            _query::compile_query(
                &arg("project"),
                &arg("module"),
                &arg("kind"),
                &arg("name"),
                &arg("dialect"),
                &arg("emission_contract"),
                &policy,
                &supported,
            )
            .unwrap_or_else(|_| panic!("{input}: compile"))
        });
        let given: Vec<Value> = items(get(&line, "limits")).iter().map(value).collect();
        let limits = ExecutionLimits {
            batch_rows: given[0].clone(),
            batch_bytes: given[1].clone(),
            max_rows: given[2].clone(),
            max_bytes: given[3].clone(),
            seconds: given[4].clone(),
        };
        let parameters = match value(get(&line, "parameters")) {
            Value::None => None,
            Value::Dict(pairs) => Some(pairs),
            other => panic!("parameters {other:?}"),
        };
        let (isolation, values) = (value(get(&line, "isolation")), value(get(&line, "values")));
        let prepare = || {
            _sqlite::prepare(
                &query._template,
                &fresh(&line),
                &limits,
                &isolation,
                &values,
                parameters.as_deref(),
                &supported,
            )
        };
        let got = prepare();
        let out = items(get(&line, "out"));
        let at = format!(
            "line {}: {input} call {}{}",
            number + 1,
            int(get(&line, "call")),
            if has(&line, "vary") {
                format!(" {:?}", get(&line, "vary"))
            } else {
                String::new()
            }
        );
        let same = match (string(&out[0]).as_str(), &got) {
            ("refused", Err(refusal)) => {
                let want: Vec<Option<String>> = (out[1..].iter())
                    .map(|v| (!matches!(v, Json::Null)).then(|| string(v)))
                    .collect();
                fields(refusal) == want
            }
            ("attempt", Err(refusal)) if !qualified => fields(refusal) == unqualified,
            ("attempt", Ok(attempt)) if qualified => {
                let arguments: Vec<String> = (items(&out[1]).iter())
                    .map(|a| format!("{:?}", value(a).py_value()))
                    .collect();
                let got_arguments: Vec<String> = (attempt._arguments.iter())
                    .map(|a| format!("{a:?}"))
                    .collect();
                let l = &attempt.limits;
                let counts = [l.batch_rows, l.batch_bytes, l.max_rows, l.max_bytes];
                let want = items(&out[2]);
                arguments == got_arguments
                    // shortcut (as `ExecutionLimits::verified`): a count past i64 saturates.
                    && (0..4).all(|k| {
                        let n: i128 = string(&want[k]).parse().unwrap();
                        counts[k] == i64::try_from(n).unwrap_or(if n < 0 { i64::MIN } else { i64::MAX })
                    })
                    && l.seconds.to_bits()
                        == pyvalue::float::fromhex(&pystr(&want[4])).unwrap().to_bits()
            }
            _ => false,
        };
        if same && qualified && has(&line, "runs") {
            let runs = get(&line, "runs");
            for name in runs::NAMES.iter().filter(|name| has(runs, name)) {
                let run = get(runs, name);
                match runs::scenario(prepare().unwrap(), name) {
                    got if &got == run => run_equal += 1,
                    got => run_differ.push(format!("{at} {name}: want {run:?}, got {got:?}")),
                }
            }
        }
        if same {
            equal += 1;
        } else {
            let shown = match &got {
                Ok(a) => format!("attempt {:?}", a._arguments),
                Err(f) => format!("refused {:?}", fields(f)),
            };
            differ.push(format!("{at}: want {out:?}, got {shown}"));
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    eprintln!(
        "sqlite prepare (qualified build: {qualified}): {equal} equal, {} differ",
        differ.len()
    );
    for d in differ.iter().take(20) {
        eprintln!("{d}");
    }
    eprintln!(
        "sqlite attempt runs: {run_equal} equal, {} differ",
        run_differ.len()
    );
    for d in run_differ.iter().take(20) {
        eprintln!("{}", &d[..d.len().min(1500)]);
    }
    assert!(differ.is_empty() && run_differ.is_empty());
}

/// `dump_duckdb.py`'s `scenario` and `handled` over a SQLite attempt.
mod runs {
    use super::{Json, PyStr, RecordBatch, Sha256};
    use pietto_exec::_project::project_execution::ExecutionFailure;
    use pietto_execution::execution::_errors::{ExecutionError, Failure, Raised};
    use pietto_execution::execution::_handle::{self, Outcome};
    use pietto_execution::execution::_sqlite::SQLiteAttempt;
    use sha2::Digest;

    pub const NAMES: &[&str] = &[
        "next",
        "cancel_first",
        "close_first",
        "twice",
        "exit",
        "cancel_open",
        "handle",
        "handle_cancel",
        "handle_exit",
    ];

    fn text(s: &str) -> Json {
        Json::Str(PyStr::from(s))
    }

    fn int(n: i64) -> Json {
        Json::Int(pyvalue::PyInt::from(n))
    }

    fn failure(f: Option<&ExecutionFailure>) -> Json {
        match f {
            None => Json::Null,
            Some(ExecutionFailure::ExecutionFailureBase(f)) => Json::Array(vec![
                text(&f.phase),
                text(&f.kind),
                f.sqlstate.as_deref().map_or(Json::Null, text),
            ]),
            Some(other) => panic!("{other:?}"),
        }
    }

    fn outcome(a: &SQLiteAttempt) -> Json {
        let o = a.outcome();
        let deadline = a.state.lock().unwrap().deadline_expired;
        Json::Array(vec![
            text(&o.source),
            text(&o.transaction),
            text(&o.delivery),
            text(&o.cleanup),
            int(o.rows),
            int(o.batches),
            int(o.bytes),
            failure(o.primary.as_ref()),
            Json::Array(
                o.cleanup_failures
                    .iter()
                    .map(|c| failure(Some(c)))
                    .collect(),
            ),
            Json::Bool(o.cancel_requested),
            Json::Bool(o.cancel_sent),
            Json::Bool(o.cancel_observed),
            Json::Bool(deadline),
        ])
    }

    /// The dump's `Content`: a digest of every delivered batch in order.
    struct Content(Sha256);

    impl Content {
        fn text(&mut self, value: &str) {
            self.0.update((value.len() as u64).to_le_bytes());
            self.0.update(value.as_bytes());
        }
        fn add(&mut self, batch: &RecordBatch) {
            self.0.update(b"B");
            for f in batch.schema().fields() {
                self.0.update(b"F");
                self.text(f.name());
                self.text(&super::type_text(f.data_type()));
                self.0.update(if f.is_nullable() { b"1" } else { b"0" });
            }
            for c in batch.columns() {
                self.0.update(b"C");
                for item in super::cells(c.as_ref()) {
                    match item {
                        None => self.0.update(b"N"),
                        Some(Json::Bool(b)) => {
                            self.0.update(b"V");
                            self.text(if b { "1" } else { "0" });
                        }
                        Some(Json::Str(value)) => {
                            self.0.update(b"V");
                            self.text(value.as_str().unwrap());
                        }
                        Some(other) => panic!("item {other:?}"),
                    }
                }
            }
        }
        fn shown(self) -> Json {
            let hex: String = (self.0.finalize().iter())
                .map(|b| format!("{b:02x}"))
                .collect();
            text(&format!("sha256:{hex}"))
        }
    }

    struct Steps(Vec<Json>, Content);

    impl Steps {
        fn ok(&mut self, label: &str, value: Json) -> bool {
            self.0
                .push(Json::Array(vec![text(label), text("ok"), value]));
            true
        }
        fn stop(&mut self, label: &str) -> bool {
            self.0.push(Json::Array(vec![text(label), text("stop")]));
            false
        }
        fn raised(&mut self, label: &str, e: &Raised) -> bool {
            self.0.push(Json::Array(vec![
                text(label),
                text("raised"),
                text(&e.module),
                text(&e.name),
                text(&e.text),
            ]));
            false
        }
        fn open(&mut self, a: &SQLiteAttempt) -> bool {
            match a.open() {
                Ok(()) => self.ok("open", Json::Null),
                Err(e) => self.raised("open", &e),
            }
        }
        fn next(&mut self, a: &SQLiteAttempt) -> bool {
            match a.__next__() {
                Ok(None) => self.stop("next"),
                Ok(Some(b)) => {
                    self.1.add(b.batch());
                    let rows = int(b.batch().num_rows() as i64);
                    self.ok("next", Json::Array(vec![text("batch"), rows]))
                }
                Err(e) => self.raised("next", &e),
            }
        }
        fn cancel(&mut self, a: &SQLiteAttempt) -> bool {
            let r = a.cancel(false);
            let pair = |k: &str, v: bool| Json::Array(vec![text(k), Json::Bool(v)]);
            self.ok(
                "cancel",
                Json::Array(vec![
                    pair("late", r.late),
                    pair("observed", r.observed),
                    pair("requested", r.requested),
                    pair("sent", r.sent),
                ]),
            )
        }
        fn close(&mut self, a: &SQLiteAttempt) -> bool {
            a.close();
            self.ok("close", Json::Null)
        }
    }

    fn fields(schema: &arrow_schema::Schema) -> Json {
        Json::Array(
            (schema.fields().iter())
                .map(|f| {
                    Json::Array(vec![
                        text(f.name()),
                        text(&super::type_text(f.data_type())),
                        Json::Bool(f.is_nullable()),
                    ])
                })
                .collect(),
        )
    }

    fn opt(value: Option<&str>) -> Json {
        value.map_or(Json::Null, text)
    }

    fn failure_of(f: &Failure) -> Json {
        Json::Array(vec![
            text(&f.code),
            text(&f.category),
            opt(f.detail.as_deref()),
            opt(f.phase.as_deref()),
            opt(f.sqlstate.as_deref()),
            opt(f.cause.as_deref()),
        ])
    }

    /// The dump's `public`: the Outcome's fields but its attempt id.
    fn public(o: &Outcome) -> Json {
        let b = Json::Bool;
        Json::Array(vec![
            text(&o.route),
            text(&o.end),
            text(&o.source),
            text(&o.transaction),
            text(&o.delivery),
            text(&o.cleanup),
            text(&o.remote_source_use_end),
            int(o.rows),
            int(o.batches),
            int(o.bytes),
            b(o.deadline_expired),
            b(o.cancel_requested),
            b(o.cancel_sent),
            b(o.cancel_observed),
            o.primary.as_ref().map_or(Json::Null, failure_of),
            Json::Array(o.cleanup_failures.iter().map(failure_of).collect()),
            text(&o.premise_compliance),
            text(&o.native_definition_lifetime_exclusion),
        ])
    }

    fn counted(steps: Vec<Json>) -> Json {
        // Consecutive equal steps as one [count, step], as the dump writes them.
        let mut out: Vec<(i64, Json)> = Vec::new();
        for step in steps {
            match out.last_mut() {
                Some((count, last)) if *last == step => *count += 1,
                _ => out.push((1, step)),
            }
        }
        Json::Array(
            out.into_iter()
                .map(|(n, step)| Json::Array(vec![int(n), step]))
                .collect(),
        )
    }

    fn keyed(outcome: Json, s: Steps) -> Json {
        let key = |k: &str| pyvalue::json::Key::Str(PyStr::from(k));
        Json::Object(vec![
            (key("content"), s.1.shown()),
            (key("outcome"), outcome),
            (key("steps"), counted(s.0)),
        ])
    }

    /// The dump's `handled`: the attempt read through its ResultHandle.
    pub fn handled(a: SQLiteAttempt, name: &str) -> Json {
        let handle = _handle::_handle(std::sync::Arc::new(a), "sqlite_file");
        let attempt = handle.attempt();
        let mut s = Steps(Vec::new(), Content(Sha256::new()));
        let raised = |s: &mut Steps, label: &str, e: &ExecutionError| {
            let (class, failure, owner, outcome) = match e {
                ExecutionError::AttemptFailed(e) => {
                    ("AttemptFailed", &e.failure, &e.attempt, &e.outcome)
                }
                ExecutionError::HandleMisuse(e) => {
                    ("HandleMisuse", &e.failure, &e.attempt, &e.outcome)
                }
                other => panic!("{other:?}"),
            };
            s.0.push(Json::Array(vec![
                text(label),
                text("raised"),
                text("pietto.execution._errors"),
                text(class),
                text(&failure.__str__().unwrap()),
                failure_of(failure),
                Json::Bool(owner.as_deref() == Some(attempt.as_str())),
                outcome.as_deref().map_or(Json::Null, public),
            ]));
            false
        };
        let shown = |h: &_handle::ResultHandle| text(&h.__repr__().replace(&attempt, "<attempt>"));
        let next = |s: &mut Steps| match handle.__next__() {
            Ok(None) => s.stop("next"),
            Ok(Some(batch)) => {
                s.1.add(&batch.__arrow_c_array__().unwrap());
                let mut got = vec![text(&batch.__repr__()), int(batch.num_rows())];
                batch.close();
                got.push(text(&batch.__repr__()));
                got.push(match batch.__arrow_c_array__() {
                    Ok(_) => Json::Null,
                    Err(e) => failure_of(&e.failure),
                });
                s.ok("next", Json::Array(got))
            }
            Err(e) => raised(s, "next", &e),
        };
        s.ok("repr", shown(&handle));
        match handle.__arrow_c_schema__() {
            Ok(schema) => s.ok("schema", fields(&schema)),
            Err(e) => raised(&mut s, "schema", &ExecutionError::HandleMisuse(e.into())),
        };
        let entered = match handle.__enter__() {
            Ok(_) => s.ok("enter", Json::Null),
            Err(e) => raised(&mut s, "enter", &e),
        };
        if entered {
            let mut first = true;
            while next(&mut s) {
                if first && name == "handle_cancel" {
                    handle.cancel();
                    s.ok("cancel", Json::Null);
                }
                if first && name == "handle_exit" {
                    let exited = handle.__exit__(Some(("ValueError", true)));
                    s.ok("exit", Json::Bool(exited));
                }
                first = false;
            }
            let exited = handle.__exit__(None);
            s.ok("exit", Json::Bool(exited));
        }
        s.ok("closed", Json::Bool(handle.closed()));
        s.ok("repr", shown(&handle));
        next(&mut s);
        keyed(public(&handle.outcome()), s)
    }

    /// `{"outcome", "steps"}` as the dump writes them (keys sorted).
    pub fn scenario(a: SQLiteAttempt, name: &str) -> Json {
        if name.starts_with("handle") {
            return handled(a, name);
        }
        let mut s = Steps(Vec::new(), Content(Sha256::new()));
        match name {
            "next" => {
                if s.open(&a) {
                    while s.next(&a) {}
                }
            }
            "cancel_first" => {
                s.cancel(&a);
                s.open(&a);
            }
            "close_first" => {
                s.close(&a);
                s.open(&a);
                s.next(&a);
            }
            "twice" => {
                s.open(&a);
                s.open(&a);
            }
            "exit" => {
                s.open(&a);
                let exited = a.__exit__(Some("ValueError"));
                s.ok("exit", Json::Bool(exited));
                s.next(&a);
            }
            "cancel_open" => {
                s.open(&a);
                s.cancel(&a);
                s.next(&a);
                s.cancel(&a);
            }
            other => panic!("scenario {other}"),
        }
        keyed(outcome(&a), s)
    }
}

/// PIE-R2002 `engine_build_mismatch` names the wheel's SQLite build, not a driver or PyArrow.
#[test]
fn a_sqlite_build_refusal_names_the_measured_build() {
    use pietto_execution::execution::_errors::failure;
    assert_eq!(
        failure("PIE-R2002", Some("SQLITE_BUILD"), None, None, None)
            .__str__()
            .unwrap(),
        "PIE-R2002 DRIVER_PROFILE: the SQLite built into this Pietto wheel is not the measured \
         build, SQLite 3.53.1 compiled by gcc-14.2.1 20250110 (Red Hat 14.2.1-11) for Linux x86-64, \
         which a wheel of the release recipe carries; the driver and PyArrow are not involved \
         (detail=engine_build_mismatch)"
    );
    // Another detail keeps the code's explanation.
    assert!(
        failure(
            "PIE-R2002",
            Some("pyarrow_version_mismatch"),
            None,
            None,
            None
        )
        .__str__()
        .unwrap()
        .contains("the importable driver or PyArrow")
    );
}
